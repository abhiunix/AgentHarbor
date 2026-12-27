use crate::analytics::types::{
    LimitScope, LimitState, ProviderAnalytics, ProviderStatus, RateLimitWindow, TokenCounts,
};
use crate::commands::zcode::{
    build_zcode_overview, zcode_active_agent_count, zcode_connection_status, zcode_source_path,
};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine as _};
use chrono::{Local, TimeZone, Utc};
use reqwest::blocking::{Client, Response};
use reqwest::redirect::Policy;
use ring::aead::{Aad, LessSafeKey, Nonce, UnboundKey, AES_256_GCM, NONCE_LEN};
use serde::Deserialize;
use serde_json::json;
use sha2::{Digest, Sha256};
use std::collections::{hash_map::Entry, HashMap};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

const ENTITLEMENT_CACHE_PREFIX: &[u8] = b"zcode:usage-entitlement:subscription-v2:";
const ENTITLEMENT_CACHE_TTL_MS: i64 = 10 * 60 * 1_000;
const MAX_FUTURE_CLOCK_SKEW_MS: i64 = 5 * 60 * 1_000;
const LIVE_QUOTA_CACHE_TTL: Duration = Duration::from_secs(60);
const ZCODE_CREDENTIAL_KEYCHAIN_SERVICE: &str = "ZCode Credential Encryption";
const ZAI_API_ORIGIN: &str = "https://api.z.ai";
const ZCODE_API_ORIGIN: &str = "https://zcode.z.ai";
const ZAI_QUOTA_URL: &str = "https://api.z.ai/api/monitor/usage/quota/limit";
const ZCODE_MCP_USAGE_URL: &str = "https://zcode.z.ai/api/v1/mcp/usage";
const ZCODE_CLIENT_VERSION: &str = "4.2.1";

type CredentialKey = [u8; 32];

#[derive(Clone)]
struct LiveEntitlement {
    snapshot: EntitlementSnapshot,
    fetched_at_ms: i64,
}

struct CachedProjectToken {
    token: String,
    expires_at: Instant,
    scope_fingerprint: [u8; 32],
}

lazy_static::lazy_static! {
    static ref ZCODE_CREDENTIAL_KEY_CACHE: Mutex<Option<CredentialKey>> = Mutex::new(None);
    static ref ZCODE_PROJECT_TOKEN_CACHE: Mutex<Option<CachedProjectToken>> = Mutex::new(None);
    static ref ZCODE_LIVE_QUOTA_CACHE: Mutex<Option<(Instant, LiveEntitlement)>> = Mutex::new(None);
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct CachedEntitlementEnvelope {
    cached_at: i64,
    snapshot: EntitlementSnapshot,
}

#[derive(Debug, Clone, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
struct EntitlementSnapshot {
    #[serde(default)]
    authenticated: bool,
    #[serde(default)]
    unavailable_reason: Option<String>,
    #[serde(default)]
    context: Option<EntitlementContext>,
    #[serde(default)]
    provider: Option<EntitlementProvider>,
    #[serde(default)]
    subscription: Option<EntitlementSubscription>,
    #[serde(default)]
    quota: Option<QuotaSnapshot>,
    #[serde(default)]
    mcp_quota: Option<McpQuotaSnapshot>,
}

#[derive(Debug, Clone, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
struct EntitlementContext {
    #[serde(default)]
    display_name: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Default)]
struct EntitlementProvider {
    #[serde(default)]
    name: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
struct EntitlementSubscription {
    #[serde(default)]
    identity_masked: Option<String>,
    #[serde(default)]
    details: Vec<EntitlementSubscriptionDetail>,
}

#[derive(Debug, Clone, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
struct EntitlementSubscriptionDetail {
    #[serde(default)]
    product_name: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Default)]
struct QuotaSnapshot {
    #[serde(default)]
    level: Option<String>,
    #[serde(default)]
    limits: Vec<QuotaLimit>,
}

#[derive(Debug, Clone, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
struct McpQuotaSnapshot {
    #[serde(default)]
    aggregate: QuotaLimit,
}

#[derive(Debug, Clone, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
struct QuotaLimit {
    #[serde(default, rename = "type")]
    limit_type: String,
    #[serde(default)]
    unit: Option<f64>,
    #[serde(default)]
    number: Option<f64>,
    #[serde(default)]
    usage: Option<f64>,
    #[serde(default)]
    current_value: Option<f64>,
    #[serde(default)]
    remaining: Option<f64>,
    #[serde(default)]
    percentage: Option<f64>,
    #[serde(default)]
    next_reset_time: Option<i64>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ProjectLocation {
    organization_id: String,
    project_id: String,
    api_key_id: String,
}

#[derive(Debug, Deserialize)]
struct ProjectTokenEnvelope {
    #[serde(default)]
    code: Option<i64>,
    data: Option<ProjectTokenData>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ProjectTokenData {
    #[serde(default)]
    enable: Option<bool>,
    access_token: String,
    #[serde(default)]
    expires_in: Option<u64>,
}

#[derive(Debug, Deserialize)]
struct LiveQuotaEnvelope {
    #[serde(default)]
    code: Option<i64>,
    data: Option<QuotaSnapshot>,
}

#[derive(Debug, Deserialize)]
struct LiveMcpEnvelope {
    code: i64,
    data: Option<LiveMcpData>,
}

#[derive(Debug, Deserialize)]
struct LiveMcpData {
    #[serde(default)]
    level: Option<String>,
    #[serde(default)]
    next_refresh_at: Option<i64>,
    total_usage: Option<LiveMcpUsage>,
}

#[derive(Debug, Deserialize)]
struct LiveMcpUsage {
    used: f64,
    limit: f64,
    remaining: f64,
}

#[derive(Debug, Default)]
struct EntitlementCacheRead {
    fresh: Option<CachedEntitlementEnvelope>,
    latest_verified: Option<CachedEntitlementEnvelope>,
    newest_cached_at: Option<i64>,
    source_path: Option<PathBuf>,
}

pub fn check_connection() -> ProviderStatus {
    let (connected, connection_method, error) = zcode_connection_status();
    ProviderStatus {
        provider_id: "zcode".to_string(),
        provider_name: "Zcode".to_string(),
        connected,
        connection_method,
        account_email: None,
        plan_name: None,
        org_name: None,
        error,
    }
}

fn zcode_credentials_path() -> Result<PathBuf, String> {
    dirs::home_dir()
        .map(|home| home.join(".zcode").join("v2").join("credentials.json"))
        .ok_or_else(|| "Zcode credentials directory is unavailable".to_string())
}

fn sha256_bytes(parts: &[&[u8]]) -> [u8; 32] {
    let mut digest = Sha256::new();
    for part in parts {
        digest.update(part);
    }
    digest.finalize().into()
}

fn sha256_hex(value: &[u8]) -> String {
    sha256_bytes(&[value])
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn load_zcode_credential_key(path: &Path) -> Result<CredentialKey, String> {
    if let Ok(cache) = ZCODE_CREDENTIAL_KEY_CACHE.lock() {
        if let Some(key) = *cache {
            return Ok(key);
        }
    }

    let path_text = path.to_string_lossy();
    let account = sha256_hex(path_text.as_bytes());
    let entry = keyring::Entry::new(ZCODE_CREDENTIAL_KEYCHAIN_SERVICE, &account)
        .map_err(|_| "Zcode Keychain entry could not be opened".to_string())?;
    let encoded = entry
        .get_password()
        .map_err(|_| "macOS Keychain did not release Zcode's credential key".to_string())?;
    let key: CredentialKey = URL_SAFE_NO_PAD
        .decode(encoded.trim())
        .ok()
        .and_then(|bytes| bytes.try_into().ok())
        .ok_or_else(|| "Zcode's credential key has an unsupported format".to_string())?;
    if let Ok(mut cache) = ZCODE_CREDENTIAL_KEY_CACHE.lock() {
        *cache = Some(key);
    }
    Ok(key)
}

fn decrypt_zcode_credential(value: &str, key: &CredentialKey) -> Result<String, String> {
    let Some(encoded) = value.strip_prefix("enc:v2:") else {
        if value.starts_with("enc:") {
            return Err("Zcode credential encryption version is unsupported".to_string());
        }
        return Ok(value.to_string());
    };
    let mut parts = encoded.splitn(3, ':');
    let source = parts.next().unwrap_or_default();
    let fingerprint = parts.next().unwrap_or_default();
    let payload = parts.next().unwrap_or_default();
    if source != "os" || fingerprint.len() != 24 || payload.is_empty() {
        return Err("Zcode credential encryption source is unsupported".to_string());
    }
    if &sha256_hex(key)[..24] != fingerprint {
        return Err("Zcode credential key does not match the credential file".to_string());
    }

    let encrypted_parts = payload.split('.').collect::<Vec<_>>();
    if encrypted_parts.len() != 3 {
        return Err("Zcode credential payload is invalid".to_string());
    }
    let nonce: [u8; NONCE_LEN] = URL_SAFE_NO_PAD
        .decode(encrypted_parts[0])
        .ok()
        .and_then(|bytes| bytes.try_into().ok())
        .ok_or_else(|| "Zcode credential nonce is invalid".to_string())?;
    let tag = URL_SAFE_NO_PAD
        .decode(encrypted_parts[1])
        .map_err(|_| "Zcode credential tag is invalid".to_string())?;
    if tag.len() != AES_256_GCM.tag_len() {
        return Err("Zcode credential tag is invalid".to_string());
    }
    let mut ciphertext = URL_SAFE_NO_PAD
        .decode(encrypted_parts[2])
        .map_err(|_| "Zcode credential ciphertext is invalid".to_string())?;
    ciphertext.extend_from_slice(&tag);
    let unbound = UnboundKey::new(&AES_256_GCM, key)
        .map_err(|_| "Zcode credential key is invalid".to_string())?;
    let plaintext = LessSafeKey::new(unbound)
        .open_in_place(
            Nonce::assume_unique_for_key(nonce),
            Aad::empty(),
            &mut ciphertext,
        )
        .map_err(|_| "Zcode credential could not be decrypted".to_string())?;
    String::from_utf8(plaintext.to_vec())
        .map_err(|_| "Zcode credential contains invalid text".to_string())
}

fn credential_value(
    record: &serde_json::Map<String, serde_json::Value>,
    name: &str,
    key: &CredentialKey,
) -> Result<String, String> {
    let encrypted = record
        .get(name)
        .and_then(serde_json::Value::as_str)
        .ok_or_else(|| format!("Zcode credential '{name}' is unavailable"))?;
    decrypt_zcode_credential(encrypted, key)
}

fn read_zcode_auth() -> Result<(String, String, ProjectLocation), String> {
    let path = zcode_credentials_path()?;
    let source_path = path
        .parent()
        .map(|parent| parent.join("credential-source"))
        .ok_or_else(|| "Zcode credential source path is unavailable".to_string())?;
    let source = fs::read_to_string(source_path)
        .map_err(|_| "Zcode credential source marker is unavailable".to_string())?;
    if source.trim() != "os" {
        return Err("Zcode is not using the operating-system credential store".to_string());
    }
    let record = fs::read_to_string(&path)
        .map_err(|_| "Zcode credentials could not be read".to_string())?
        .parse::<serde_json::Value>()
        .ok()
        .and_then(|value| value.as_object().cloned())
        .ok_or_else(|| "Zcode credentials file is invalid".to_string())?;
    let key = load_zcode_credential_key(&path)?;

    if let Some(active_provider) = record
        .get("oauth:active_provider")
        .and_then(serde_json::Value::as_str)
    {
        let active_provider = decrypt_zcode_credential(active_provider, &key)?;
        if !active_provider.trim().eq_ignore_ascii_case("zai") {
            return Err("Live Zcode limits currently support the active Z.ai account".to_string());
        }
    }

    let oauth_token = credential_value(&record, "oauth:zai:access_token", &key)?
        .trim()
        .trim_start_matches("Bearer ")
        .to_string();
    let zcode_jwt = credential_value(&record, "zcodejwttoken", &key)?
        .trim()
        .trim_start_matches("Bearer ")
        .to_string();
    if oauth_token.is_empty() || zcode_jwt.is_empty() {
        return Err("Zcode login credentials are empty".to_string());
    }

    let location = record
        .iter()
        .filter(|(name, _)| name.starts_with("project-key-location:v2:"))
        .filter_map(|(_, value)| value.as_str())
        .find_map(|value| {
            decrypt_zcode_credential(value, &key)
                .ok()
                .and_then(|json| serde_json::from_str::<ProjectLocation>(&json).ok())
        })
        .ok_or_else(|| {
            "Zcode project location is unavailable; open Zcode once and retry".to_string()
        })?;
    Ok((oauth_token, zcode_jwt, location))
}

fn ensure_zcode_api_url(url: &str) -> Result<(), String> {
    let parsed = reqwest::Url::parse(url).map_err(|_| "Zcode API URL is invalid".to_string())?;
    let origin = parsed.origin().ascii_serialization();
    let allowed_origin = origin == ZAI_API_ORIGIN || origin == ZCODE_API_ORIGIN;
    if parsed.scheme() != "https"
        || !allowed_origin
        || parsed.username() != ""
        || parsed.password().is_some()
    {
        return Err("Zcode API host is not allowed".to_string());
    }
    Ok(())
}

fn zcode_http_client() -> Result<Client, String> {
    Client::builder()
        .timeout(Duration::from_secs(15))
        .redirect(Policy::none())
        .build()
        .map_err(|_| "Zcode API client could not be created".to_string())
}

fn response_json<T: for<'de> Deserialize<'de>>(
    response: Response,
    operation: &str,
) -> Result<T, String> {
    let status = response.status();
    if !status.is_success() {
        return Err(format!(
            "Zcode {operation} request returned HTTP {}",
            status.as_u16()
        ));
    }
    response
        .json::<T>()
        .map_err(|_| format!("Zcode {operation} response was invalid"))
}

fn project_token_scope_fingerprint(oauth_token: &str, location: &ProjectLocation) -> [u8; 32] {
    sha256_bytes(&[
        oauth_token.as_bytes(),
        b"\0",
        location.organization_id.as_bytes(),
        b"\0",
        location.project_id.as_bytes(),
        b"\0",
        location.api_key_id.as_bytes(),
    ])
}

fn project_access_token(
    client: &Client,
    oauth_token: &str,
    location: &ProjectLocation,
) -> Result<String, String> {
    let fingerprint = project_token_scope_fingerprint(oauth_token, location);
    let mut cache = ZCODE_PROJECT_TOKEN_CACHE
        .lock()
        .map_err(|_| "Zcode project token cache is unavailable".to_string())?;
    if let Some(cached) = cache.as_ref() {
        if cached.scope_fingerprint == fingerprint
            && cached.expires_at > Instant::now() + Duration::from_secs(60)
        {
            return Ok(cached.token.clone());
        }
    }

    let url = format!(
        "{ZAI_API_ORIGIN}/api/biz/v1/organization/{}/projects/{}/api_keys/{}/access_tokens",
        urlencoding::encode(&location.organization_id),
        urlencoding::encode(&location.project_id),
        urlencoding::encode(&location.api_key_id),
    );
    ensure_zcode_api_url(&url)?;
    let response = client
        .post(url)
        .header("Authorization", format!("Bearer {oauth_token}"))
        .json(&json!({
            "clientType": "zcode",
            "clientVersion": ZCODE_CLIENT_VERSION,
        }))
        .send()
        .map_err(|_| "Zcode project token request failed".to_string())?;
    let envelope: ProjectTokenEnvelope = response_json(response, "project token")?;
    if !matches!(envelope.code, None | Some(0) | Some(200)) {
        return Err("Zcode project token request was rejected".to_string());
    }
    let data = envelope
        .data
        .ok_or_else(|| "Zcode project token response had no data".to_string())?;
    if data.enable == Some(false) || data.access_token.trim().is_empty() {
        return Err("Zcode project token is disabled".to_string());
    }
    let ttl = data.expires_in.unwrap_or(300).clamp(60, 24 * 60 * 60);
    let token = data.access_token.trim().to_string();
    *cache = Some(CachedProjectToken {
        token: token.clone(),
        expires_at: Instant::now() + Duration::from_secs(ttl),
        scope_fingerprint: fingerprint,
    });
    Ok(token)
}

fn live_mcp_limit(data: LiveMcpData) -> Result<(QuotaLimit, Option<String>), String> {
    let usage = data
        .total_usage
        .ok_or_else(|| "Zcode MCP quota response had no usage data".to_string())?;
    if !usage.used.is_finite()
        || !usage.limit.is_finite()
        || !usage.remaining.is_finite()
        || usage.limit <= 0.0
    {
        return Err("Zcode MCP quota response contained invalid values".to_string());
    }
    let used_percent = (100.0 - usage.remaining / usage.limit * 100.0).clamp(0.0, 100.0);
    let next_reset_time = data
        .next_refresh_at
        .and_then(|seconds| seconds.checked_mul(1_000));
    Ok((
        QuotaLimit {
            limit_type: "MCP_USAGE_LIMIT".to_string(),
            current_value: Some(usage.used),
            usage: Some(usage.used),
            remaining: Some(usage.remaining),
            percentage: Some(used_percent),
            next_reset_time,
            ..QuotaLimit::default()
        },
        data.level,
    ))
}

fn fetch_live_zcode_entitlement_uncached() -> Result<LiveEntitlement, String> {
    let (oauth_token, zcode_jwt, location) = read_zcode_auth()?;
    let client = zcode_http_client()?;
    let project_token = project_access_token(&client, &oauth_token, &location)?;

    ensure_zcode_api_url(ZAI_QUOTA_URL)?;
    let quota_response = client
        .get(ZAI_QUOTA_URL)
        .header("authorization", project_token)
        .send()
        .map_err(|_| "Zcode plan quota request failed".to_string())?;
    let quota_envelope: LiveQuotaEnvelope = response_json(quota_response, "plan quota")?;
    if !matches!(quota_envelope.code, None | Some(0) | Some(200)) {
        return Err("Zcode plan quota request was rejected".to_string());
    }
    let quota = quota_envelope
        .data
        .filter(|data| !data.limits.is_empty())
        .ok_or_else(|| "Zcode plan quota response had no limits".to_string())?;

    ensure_zcode_api_url(ZCODE_MCP_USAGE_URL)?;
    let mcp_response = client
        .get(ZCODE_MCP_USAGE_URL)
        .header("Authorization", format!("Bearer {zcode_jwt}"))
        .header("X-Bigmodel-Authorization", format!("Bearer {oauth_token}"))
        .header("Bigmodel-Target-Type", "PERSONAL")
        .send()
        .map_err(|_| "Zcode MCP quota request failed".to_string())?;
    let mcp_envelope: LiveMcpEnvelope = response_json(mcp_response, "MCP quota")?;
    if mcp_envelope.code != 0 {
        return Err("Zcode MCP quota request was rejected".to_string());
    }
    let (mcp_limit, _mcp_level) = live_mcp_limit(
        mcp_envelope
            .data
            .ok_or_else(|| "Zcode MCP quota response had no data".to_string())?,
    )?;
    let display_name = quota.level.as_ref().map(|level| {
        let mut chars = level.chars();
        let title = chars
            .next()
            .map(|first| first.to_uppercase().collect::<String>() + chars.as_str())
            .unwrap_or_default();
        format!("GLM Coding {title}")
    });

    Ok(LiveEntitlement {
        snapshot: EntitlementSnapshot {
            authenticated: true,
            context: Some(EntitlementContext { display_name }),
            provider: Some(EntitlementProvider {
                name: Some("Z.ai".to_string()),
            }),
            quota: Some(quota),
            mcp_quota: Some(McpQuotaSnapshot {
                aggregate: mcp_limit,
            }),
            ..EntitlementSnapshot::default()
        },
        fetched_at_ms: Utc::now().timestamp_millis(),
    })
}

fn fetch_live_zcode_entitlement() -> Result<LiveEntitlement, String> {
    let mut cache = ZCODE_LIVE_QUOTA_CACHE
        .lock()
        .map_err(|_| "Zcode live quota cache is unavailable".to_string())?;
    if let Some((fetched_at, value)) = cache.as_ref() {
        if fetched_at.elapsed() < LIVE_QUOTA_CACHE_TTL {
            return Ok(value.clone());
        }
    }
    let value = fetch_live_zcode_entitlement_uncached()?;
    *cache = Some((Instant::now(), value.clone()));
    Ok(value)
}

fn local_storage_leveldb_path() -> Option<PathBuf> {
    let mut candidates = Vec::new();
    for base in [dirs::data_dir(), dirs::config_dir()].into_iter().flatten() {
        for product in ["ZCode", "zcode"] {
            candidates.push(
                base.join(product)
                    .join("session")
                    .join("Local Storage")
                    .join("leveldb"),
            );
        }
    }
    candidates.into_iter().find(|path| path.is_dir())
}

fn contains_bytes(value: &[u8], needle: &[u8]) -> bool {
    !needle.is_empty() && value.windows(needle.len()).any(|window| window == needle)
}

fn parse_cached_entitlement(value: &[u8]) -> Option<CachedEntitlementEnvelope> {
    let payload = match value.first() {
        Some(1) => value.get(1..).unwrap_or_default(),
        Some(b'{') => value,
        _ => return None,
    };
    serde_json::from_slice(payload).ok()
}

fn entitlement_has_usage(snapshot: &EntitlementSnapshot) -> bool {
    snapshot
        .quota
        .as_ref()
        .is_some_and(|quota| !quota.limits.is_empty())
        || snapshot.mcp_quota.is_some()
}

fn read_entitlement_cache(now_ms: i64) -> Result<EntitlementCacheRead, String> {
    let Some(path) = local_storage_leveldb_path() else {
        return Ok(EntitlementCacheRead::default());
    };
    let records = leveldb_core::read_dir(&path)
        .map_err(|error| format!("Failed to read the Zcode usage cache: {error}"))?;
    let mut latest_by_key = HashMap::new();
    for record in records {
        if !contains_bytes(&record.key, ENTITLEMENT_CACHE_PREFIX) {
            continue;
        }
        match latest_by_key.entry(record.key.clone()) {
            Entry::Vacant(entry) => {
                entry.insert(record);
            }
            Entry::Occupied(mut entry) if record.seq > entry.get().seq => {
                entry.insert(record);
            }
            Entry::Occupied(_) => {}
        }
    }

    let mut result = EntitlementCacheRead {
        source_path: Some(path),
        ..EntitlementCacheRead::default()
    };
    for record in latest_by_key.into_values().filter(|record| !record.deleted) {
        let Some(candidate) = parse_cached_entitlement(&record.value) else {
            continue;
        };
        result.newest_cached_at = Some(
            result
                .newest_cached_at
                .map_or(candidate.cached_at, |current| {
                    current.max(candidate.cached_at)
                }),
        );
        let age = now_ms.saturating_sub(candidate.cached_at);
        let clock_is_valid = candidate.cached_at <= now_ms + MAX_FUTURE_CLOCK_SKEW_MS;
        let verified = candidate.snapshot.authenticated
            && candidate.snapshot.unavailable_reason.is_none()
            && entitlement_has_usage(&candidate.snapshot)
            && clock_is_valid;
        if verified
            && result
                .latest_verified
                .as_ref()
                .is_none_or(|current| candidate.cached_at > current.cached_at)
        {
            result.latest_verified = Some(candidate.clone());
        }
        if verified
            && age <= ENTITLEMENT_CACHE_TTL_MS
            && result
                .fresh
                .as_ref()
                .is_none_or(|current| candidate.cached_at > current.cached_at)
        {
            result.fresh = Some(candidate);
        }
    }
    Ok(result)
}

fn millis_to_rfc3339(value: i64) -> Option<String> {
    Utc.timestamp_millis_opt(value)
        .single()
        .map(|timestamp| timestamp.to_rfc3339())
}

fn normalized_percent(limit: &QuotaLimit) -> Option<f64> {
    if let Some(percent) = limit.percentage.filter(|value| value.is_finite()) {
        return Some(percent.clamp(0.0, 100.0));
    }
    let remaining = limit.remaining.filter(|value| value.is_finite())?;
    if limit.limit_type == "MCP_USAGE_LIMIT" {
        let used = limit
            .current_value
            .or(limit.usage)
            .filter(|value| value.is_finite())?;
        let total = used + remaining;
        return (total > 0.0).then_some((used / total * 100.0).clamp(0.0, 100.0));
    }
    let total = limit.usage.filter(|value| value.is_finite())?;
    (total > 0.0).then_some(((total - remaining) / total * 100.0).clamp(0.0, 100.0))
}

fn quota_label(limit: &QuotaLimit) -> String {
    let unit = limit.unit.map(|value| value.round() as i64);
    let number = limit.number.map(|value| value.round() as i64);
    match (limit.limit_type.as_str(), unit, number) {
        ("TOKENS_LIMIT" | "CREDIT_LIMIT", Some(3), Some(5)) => "Tokens (5h)".to_string(),
        ("TOKENS_LIMIT" | "CREDIT_LIMIT", Some(6), _) => "Tokens (weekly)".to_string(),
        ("TIME_LIMIT", Some(5), Some(1)) => "Tool calls (monthly)".to_string(),
        ("MCP_USAGE_LIMIT", _, _) => "MCP tools (daily)".to_string(),
        (kind, _, _) if !kind.trim().is_empty() => kind
            .trim()
            .replace('_', " ")
            .to_ascii_lowercase()
            .split_whitespace()
            .map(|part| {
                let mut chars = part.chars();
                chars
                    .next()
                    .map(|first| first.to_uppercase().collect::<String>() + chars.as_str())
                    .unwrap_or_default()
            })
            .collect::<Vec<_>>()
            .join(" "),
        _ => "Plan usage".to_string(),
    }
}

fn quota_window_seconds(limit: &QuotaLimit) -> Option<i64> {
    let unit = limit.unit.map(|value| value.round() as i64);
    let number = limit.number.map(|value| value.round() as i64);
    match (limit.limit_type.as_str(), unit, number) {
        ("TOKENS_LIMIT" | "CREDIT_LIMIT", Some(3), Some(5)) => Some(5 * 60 * 60),
        ("TOKENS_LIMIT" | "CREDIT_LIMIT", Some(6), _) => Some(7 * 24 * 60 * 60),
        ("TIME_LIMIT", Some(5), Some(1)) => Some(30 * 24 * 60 * 60),
        ("MCP_USAGE_LIMIT", _, _) => Some(24 * 60 * 60),
        _ => None,
    }
}

fn rate_limit_from_quota(limit: &QuotaLimit, now_ms: i64) -> Option<RateLimitWindow> {
    let used_percent = normalized_percent(limit)?;
    let resets_at = limit.next_reset_time.and_then(millis_to_rfc3339);
    let resets_in_seconds = limit
        .next_reset_time
        .map(|reset| reset.saturating_sub(now_ms).saturating_div(1_000).max(0));
    Some(RateLimitWindow {
        provider_id: "zcode".to_string(),
        label: quota_label(limit),
        used_percent,
        remaining_percent: 100.0 - used_percent,
        resets_at,
        resets_in_seconds,
        window_seconds: quota_window_seconds(limit),
    })
}

fn quota_total_and_remaining(limit: &QuotaLimit) -> (Option<f64>, Option<f64>) {
    let remaining = limit.remaining.filter(|value| value.is_finite());
    let total = if limit.limit_type == "MCP_USAGE_LIMIT" {
        limit
            .current_value
            .or(limit.usage)
            .zip(remaining)
            .map(|(used, left)| used + left)
    } else {
        limit.usage.filter(|value| value.is_finite())
    };
    (total, remaining)
}

fn entitlement_quota_limits(snapshot: &EntitlementSnapshot) -> Vec<&QuotaLimit> {
    let mut limits = snapshot
        .quota
        .as_ref()
        .map(|quota| quota.limits.iter().collect::<Vec<_>>())
        .unwrap_or_default();
    if let Some(mcp) = snapshot.mcp_quota.as_ref() {
        limits.push(&mcp.aggregate);
    }
    limits
}

fn quota_details(limits: &[&QuotaLimit]) -> Vec<serde_json::Value> {
    limits
        .iter()
        .map(|limit| {
            let (total, remaining) = quota_total_and_remaining(limit);
            json!({
                "label": quota_label(limit),
                "total": total,
                "remaining": remaining,
                "used_percent": normalized_percent(limit),
            })
        })
        .collect()
}

fn stale_quota_limit_is_in_same_window(limit: &QuotaLimit, now_ms: i64) -> bool {
    limit
        .next_reset_time
        .is_some_and(|next_reset_time| next_reset_time > now_ms)
}

fn add_entitlement_metadata(
    extra: &mut HashMap<String, serde_json::Value>,
    snapshot: &EntitlementSnapshot,
) {
    if let Some(provider) = snapshot
        .provider
        .as_ref()
        .and_then(|provider| provider.name.clone())
    {
        extra.insert("quota_provider".to_string(), json!(provider));
    }
    if let Some(level) = snapshot
        .quota
        .as_ref()
        .and_then(|quota| quota.level.as_ref())
    {
        extra.insert("quota_level".to_string(), json!(level));
    }
}

fn derive_limit_state(rate_limits: &[RateLimitWindow]) -> Option<LimitState> {
    let worst = rate_limits.iter().max_by(|left, right| {
        left.used_percent
            .partial_cmp(&right.used_percent)
            .unwrap_or(std::cmp::Ordering::Equal)
    })?;
    let scope = LimitScope::Custom(worst.label.to_ascii_lowercase());
    if worst.used_percent >= 100.0 {
        Some(LimitState::Reached {
            scope,
            used_pct: worst.used_percent,
            cap: None,
            resets_at: worst.resets_at.clone(),
        })
    } else if worst.used_percent >= 80.0 {
        Some(LimitState::Approaching {
            worst_pct: worst.used_percent,
            label: worst.label.clone(),
            resets_at: worst.resets_at.clone(),
            scope,
        })
    } else {
        Some(LimitState::Healthy)
    }
}

fn plan_name(snapshot: &EntitlementSnapshot) -> Option<String> {
    snapshot
        .context
        .as_ref()
        .and_then(|context| context.display_name.clone())
        .or_else(|| {
            snapshot
                .subscription
                .as_ref()
                .and_then(|subscription| subscription.details.first())
                .and_then(|detail| detail.product_name.clone())
        })
        .or_else(|| {
            snapshot.quota.as_ref().and_then(|quota| {
                quota.level.as_ref().map(|level| {
                    let mut chars = level.chars();
                    let title = chars
                        .next()
                        .map(|first| first.to_uppercase().collect::<String>() + chars.as_str())
                        .unwrap_or_default();
                    format!("GLM Coding {title}")
                })
            })
        })
}

fn apply_current_entitlement(
    status: &mut ProviderStatus,
    extra: &mut HashMap<String, serde_json::Value>,
    snapshot: &EntitlementSnapshot,
    now_ms: i64,
) -> (Vec<RateLimitWindow>, Option<LimitState>) {
    status.plan_name = plan_name(snapshot);
    status.account_email = snapshot
        .subscription
        .as_ref()
        .and_then(|subscription| subscription.identity_masked.clone());
    add_entitlement_metadata(extra, snapshot);
    let limits = entitlement_quota_limits(snapshot);
    let rate_limits = limits
        .iter()
        .filter_map(|limit| rate_limit_from_quota(limit, now_ms))
        .collect::<Vec<_>>();
    extra.insert("quota_details".to_string(), json!(quota_details(&limits)));
    let limit_state = derive_limit_state(&rate_limits);
    (rate_limits, limit_state)
}

pub fn fetch_zcode_analytics() -> ProviderAnalytics {
    let mut status = check_connection();
    let mut extra = HashMap::new();
    if let Some(path) = zcode_source_path() {
        extra.insert("source_path".to_string(), json!(path));
    }

    let mut rate_limits = Vec::new();
    let mut limit_state = None;
    let now_ms = Utc::now().timestamp_millis();
    match fetch_live_zcode_entitlement() {
        Ok(entitlement) => {
            extra.insert("quota_source".to_string(), json!("live_api"));
            extra.insert("quota_cache_status".to_string(), json!("live"));
            if let Some(fetched_at) = millis_to_rfc3339(entitlement.fetched_at_ms) {
                extra.insert("quota_cached_at".to_string(), json!(fetched_at));
            }
            let applied =
                apply_current_entitlement(&mut status, &mut extra, &entitlement.snapshot, now_ms);
            rate_limits = applied.0;
            limit_state = applied.1;
        }
        Err(live_error) => {
            extra.insert("quota_source".to_string(), json!("live_api_failed"));
            extra.insert("quota_live_error".to_string(), json!(live_error));
            match read_entitlement_cache(now_ms) {
                Ok(cache) => {
                    if let Some(path) = cache.source_path.as_ref() {
                        extra.insert(
                            "quota_source_path".to_string(),
                            json!(path.to_string_lossy().to_string()),
                        );
                    }
                    if let Some(cached_at) = cache
                        .latest_verified
                        .as_ref()
                        .map(|entitlement| entitlement.cached_at)
                    {
                        if let Some(cached_at_rfc3339) = millis_to_rfc3339(cached_at) {
                            extra.insert("quota_cached_at".to_string(), json!(cached_at_rfc3339));
                        }
                        extra.insert(
                            "quota_age_seconds".to_string(),
                            json!(now_ms.saturating_sub(cached_at).saturating_div(1_000)),
                        );
                    }
                    if let Some(entitlement) = cache.fresh.as_ref() {
                        extra.insert("quota_cache_status".to_string(), json!("fresh_fallback"));
                        extra.insert("quota_source".to_string(), json!("local_cache_fallback"));
                        let applied = apply_current_entitlement(
                            &mut status,
                            &mut extra,
                            &entitlement.snapshot,
                            now_ms,
                        );
                        rate_limits = applied.0;
                        limit_state = applied.1;
                    } else if let Some(entitlement) = cache.latest_verified.as_ref() {
                        add_entitlement_metadata(&mut extra, &entitlement.snapshot);
                        if let Some(name) = plan_name(&entitlement.snapshot) {
                            extra.insert("last_reported_plan_name".to_string(), json!(name));
                        }
                        let active_limits = entitlement_quota_limits(&entitlement.snapshot)
                            .into_iter()
                            .filter(|limit| stale_quota_limit_is_in_same_window(limit, now_ms))
                            .collect::<Vec<_>>();
                        let last_reported_rate_limits = active_limits
                            .iter()
                            .filter_map(|limit| rate_limit_from_quota(limit, now_ms))
                            .collect::<Vec<_>>();
                        if last_reported_rate_limits.is_empty() {
                            extra.insert("quota_cache_status".to_string(), json!("expired"));
                        } else {
                            extra.insert("quota_cache_status".to_string(), json!("stale"));
                            extra.insert(
                                "last_reported_rate_limits".to_string(),
                                json!(last_reported_rate_limits),
                            );
                            extra.insert(
                                "last_reported_quota_details".to_string(),
                                json!(quota_details(&active_limits)),
                            );
                        }
                    } else if cache.newest_cached_at.is_some() {
                        extra.insert("quota_cache_status".to_string(), json!("invalid"));
                    } else {
                        extra.insert("quota_cache_status".to_string(), json!("missing"));
                    }
                }
                Err(error) => {
                    extra.insert("quota_cache_status".to_string(), json!("unavailable"));
                    extra.insert("quota_cache_error".to_string(), json!(error));
                }
            }
        }
    }

    let mut token_counts = None;
    if status.connected {
        match build_zcode_overview("all") {
            Ok(overview) => {
                token_counts = Some(TokenCounts {
                    input_tokens: overview.totals.input_tokens,
                    output_tokens: overview.totals.output_tokens,
                    cache_read_tokens: overview.totals.cache_read_tokens,
                    cache_write_tokens: overview.totals.cache_write_tokens,
                    estimated_cost_usd: None,
                });
                extra.insert(
                    "total_sessions".to_string(),
                    json!(overview.totals.sessions),
                );
                extra.insert(
                    "total_messages".to_string(),
                    json!(overview.totals.messages),
                );
                extra.insert("total_turns".to_string(), json!(overview.totals.turns));
                extra.insert("total_tokens".to_string(), json!(overview.totals.tokens));
                extra.insert(
                    "total_tool_calls".to_string(),
                    json!(overview.totals.tool_calls),
                );
                extra.insert(
                    "total_tool_errors".to_string(),
                    json!(overview.totals.tool_errors),
                );
                extra.insert(
                    "total_projects".to_string(),
                    json!(overview.totals.projects),
                );
                extra.insert("total_models".to_string(), json!(overview.totals.models));
                extra.insert(
                    "active_agent_count".to_string(),
                    json!(overview
                        .active_agents
                        .iter()
                        .filter(|agent| agent.can_stop)
                        .count()),
                );
                extra.insert(
                    "models".to_string(),
                    serde_json::to_value(&overview.models).unwrap_or_default(),
                );
                extra.insert(
                    "tools".to_string(),
                    serde_json::to_value(&overview.tools).unwrap_or_default(),
                );
                let today = Local::now().format("%Y-%m-%d").to_string();
                if let Some(point) = overview.daily.iter().find(|point| point.date == today) {
                    extra.insert("today_sessions".to_string(), json!(point.sessions));
                    extra.insert("today_turns".to_string(), json!(point.turns));
                    extra.insert("today_tokens".to_string(), json!(point.tokens));
                    extra.insert("today_tool_calls".to_string(), json!(point.tool_calls));
                }
            }
            Err(error) => {
                extra.insert("local_error".to_string(), json!(error));
            }
        }
    } else {
        extra.insert(
            "active_agent_count".to_string(),
            json!(zcode_active_agent_count()),
        );
    }

    ProviderAnalytics {
        provider_id: "zcode".to_string(),
        provider_name: "Zcode".to_string(),
        status,
        rate_limits,
        credit_usage: None,
        token_counts,
        limit_state,
        extra,
        fetched_at: Utc::now().to_rfc3339(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_chromium_local_storage_entitlement_value() {
        let raw = br#"{"cachedAt":1797909782158,"snapshot":{"authenticated":true,"context":{"displayName":"GLM Coding Lite"},"quota":{"level":"lite","limits":[{"type":"CREDIT_LIMIT","unit":3,"number":5,"usage":2000,"remaining":1227,"percentage":38,"nextResetTime":1797574708387}]}}}"#;
        let mut encoded = vec![1];
        encoded.extend_from_slice(raw);
        let parsed = parse_cached_entitlement(&encoded).expect("cache should parse");
        assert_eq!(parsed.cached_at, 1_797_909_782_158);
        assert_eq!(
            plan_name(&parsed.snapshot).as_deref(),
            Some("GLM Coding Lite")
        );
        assert_eq!(parsed.snapshot.quota.unwrap().limits.len(), 1);
    }

    #[test]
    fn maps_zcode_token_windows_without_guessing() {
        let five_hour = QuotaLimit {
            limit_type: "CREDIT_LIMIT".to_string(),
            unit: Some(3.0),
            number: Some(5.0),
            usage: Some(2_000.0),
            remaining: Some(1_200.0),
            percentage: Some(40.0),
            next_reset_time: Some(1_797_574_708_387),
            ..QuotaLimit::default()
        };
        let weekly = QuotaLimit {
            limit_type: "CREDIT_LIMIT".to_string(),
            unit: Some(6.0),
            number: Some(1.0),
            usage: Some(10_000.0),
            remaining: Some(5_700.0),
            percentage: Some(43.0),
            ..QuotaLimit::default()
        };
        let five_hour_window =
            rate_limit_from_quota(&five_hour, 1_797_500_000_000).expect("5h quota");
        let weekly_window =
            rate_limit_from_quota(&weekly, 1_797_500_000_000).expect("weekly quota");
        assert_eq!(five_hour_window.label, "Tokens (5h)");
        assert_eq!(five_hour_window.window_seconds, Some(18_000));
        assert_eq!(weekly_window.label, "Tokens (weekly)");
        assert_eq!(weekly_window.window_seconds, Some(604_800));
        assert_eq!(weekly_window.used_percent, 43.0);
    }

    #[test]
    fn maps_mcp_usage_from_used_and_remaining_when_percentage_is_missing() {
        let mcp = QuotaLimit {
            limit_type: "MCP_USAGE_LIMIT".to_string(),
            current_value: Some(250.0),
            remaining: Some(750.0),
            ..QuotaLimit::default()
        };
        assert_eq!(normalized_percent(&mcp), Some(25.0));
        assert_eq!(quota_label(&mcp), "MCP tools (daily)");
    }

    #[test]
    fn stale_snapshot_only_keeps_limits_before_their_recorded_reset() {
        let now_ms = 1_797_911_631_000;
        let active = QuotaLimit {
            limit_type: "CREDIT_LIMIT".to_string(),
            percentage: Some(41.0),
            next_reset_time: Some(now_ms + 60_000),
            ..QuotaLimit::default()
        };
        let expired = QuotaLimit {
            limit_type: "CREDIT_LIMIT".to_string(),
            percentage: Some(41.0),
            next_reset_time: Some(now_ms - 1),
            ..QuotaLimit::default()
        };
        let unknown_window = QuotaLimit {
            limit_type: "CREDIT_LIMIT".to_string(),
            percentage: Some(41.0),
            ..QuotaLimit::default()
        };

        assert!(stale_quota_limit_is_in_same_window(&active, now_ms));
        assert!(!stale_quota_limit_is_in_same_window(&expired, now_ms));
        assert!(!stale_quota_limit_is_in_same_window(
            &unknown_window,
            now_ms
        ));
    }

    #[test]
    fn last_reported_rate_limit_uses_the_current_reset_countdown() {
        let now_ms = 1_797_911_631_000;
        let limit = QuotaLimit {
            limit_type: "CREDIT_LIMIT".to_string(),
            unit: Some(3.0),
            number: Some(5.0),
            percentage: Some(41.0),
            next_reset_time: Some(now_ms + 90_000),
            ..QuotaLimit::default()
        };

        let window = rate_limit_from_quota(&limit, now_ms).expect("last reported window");
        assert_eq!(window.used_percent, 41.0);
        assert_eq!(window.resets_in_seconds, Some(90));
        assert_eq!(window.label, "Tokens (5h)");
    }

    #[test]
    fn decrypts_zcode_aes_gcm_credential_format() {
        let key = [7u8; 32];
        let nonce_bytes = [9u8; NONCE_LEN];
        let mut encrypted = b"test-secret".to_vec();
        let unbound = UnboundKey::new(&AES_256_GCM, &key).expect("test key");
        LessSafeKey::new(unbound)
            .seal_in_place_append_tag(
                Nonce::assume_unique_for_key(nonce_bytes),
                Aad::empty(),
                &mut encrypted,
            )
            .expect("seal test value");
        let tag = encrypted.split_off(encrypted.len() - AES_256_GCM.tag_len());
        let payload = format!(
            "{}.{}.{}",
            URL_SAFE_NO_PAD.encode(nonce_bytes),
            URL_SAFE_NO_PAD.encode(tag),
            URL_SAFE_NO_PAD.encode(encrypted),
        );
        let value = format!("enc:v2:os:{}:{payload}", &sha256_hex(&key)[..24]);

        assert_eq!(
            decrypt_zcode_credential(&value, &key).as_deref(),
            Ok("test-secret")
        );
    }

    #[test]
    fn allows_only_official_zcode_https_api_origins() {
        assert!(ensure_zcode_api_url(ZAI_QUOTA_URL).is_ok());
        assert!(ensure_zcode_api_url(ZCODE_MCP_USAGE_URL).is_ok());
        assert!(ensure_zcode_api_url("http://api.z.ai/api/monitor/usage/quota/limit").is_err());
        assert!(ensure_zcode_api_url("https://api.z.ai.example/usage").is_err());
        assert!(ensure_zcode_api_url("https://user@api.z.ai/usage").is_err());
    }

    #[test]
    fn maps_live_mcp_remaining_to_used_percentage() {
        let (limit, level) = live_mcp_limit(LiveMcpData {
            level: Some("lite".to_string()),
            next_refresh_at: Some(1_798_000_000),
            total_usage: Some(LiveMcpUsage {
                used: 2.0,
                limit: 10.0,
                remaining: 8.0,
            }),
        })
        .expect("MCP quota");

        assert_eq!(level.as_deref(), Some("lite"));
        assert_eq!(limit.percentage, Some(20.0));
        assert_eq!(limit.next_reset_time, Some(1_798_000_000_000));
    }

    #[test]
    #[ignore = "uses the signed-in local Zcode account and live network"]
    fn live_api_returns_plan_and_mcp_limits() {
        let entitlement = fetch_live_zcode_entitlement_uncached().expect("live Zcode limits");
        let limits = entitlement_quota_limits(&entitlement.snapshot);
        assert!(limits
            .iter()
            .any(|limit| quota_label(limit) == "Tokens (5h)"));
        assert!(limits
            .iter()
            .any(|limit| quota_label(limit) == "Tokens (weekly)"));
        assert!(limits
            .iter()
            .any(|limit| quota_label(limit) == "MCP tools (daily)"));
    }
}
