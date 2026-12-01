//! Claude Code analytics provider.
//! Auth: AgentHarbor's own sign-in first (refreshed on its own chain), then the
//! Claude Code CLI login borrowed read-only, else a "paused" state with next
//! steps. See "Login sources" below.
//! API: api.anthropic.com/api/oauth/usage + /api/oauth/profile + /api/oauth/account

use crate::analytics::claude_account;
use crate::analytics::http;
use crate::analytics::http::HttpCallError;
use crate::analytics::token_store;
use crate::analytics::types::*;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::Mutex;

// ── In-memory cache (300s TTL, shorter when limits are tight) ───────────────

struct ClaudeCacheEntry {
    data: ProviderAnalytics,
    fetched_at: std::time::Instant,
    /// Fingerprint of the credential the snapshot was fetched with — a
    /// mismatch means the user switched accounts and the entry is dead.
    cred_fp: u64,
}

struct AccountSnapshot {
    raw: serde_json::Value,
    fetched_at: std::time::Instant,
}

lazy_static::lazy_static! {
    static ref CLAUDE_CACHE: Mutex<Option<ClaudeCacheEntry>> = Mutex::new(None);
    /// Single-flight guard: without it, the tray cycle, analytics page, and
    /// popover can all miss the cache in the same instant and fire concurrent
    /// /usage calls — tripping Anthropic's burst limiter on our own traffic.
    static ref CLAUDE_FETCH_FLIGHT: Mutex<()> = Mutex::new(());
    /// Last successful `/api/oauth/account` payload — reused as a fallback
    /// when the endpoint starts 429-ing (Anthropic does this aggressively
    /// once a token is `out_of_credits`). Without it we'd lose the friendlier
    /// "monthly usage limit reached" state and just show "rate limited".
    static ref LAST_ACCOUNT_CACHE: Mutex<Option<AccountSnapshot>> = Mutex::new(None);
}

// 300s (was 60s) so it no longer lines up with TRAY_REFRESH_INTERVAL_SECS (60s,
// analytics/commands.rs) — that alignment guaranteed a cache miss (and a full
// ~/.claude/projects rescan via enrich_with_today_stats) on every single tray
// cycle. The tray now serves slightly-stale Claude data between misses; other
// providers still refresh every 60s.
const CLAUDE_CACHE_TTL_SECS: u64 = 300;
const CLAUDE_CACHE_TTL_SHORT_SECS: u64 = 60; // when approaching / reached limits
/// Never serve Claude API-backed analytics older than this — limits how long
/// we show a "healthy" snapshot after OAuth tokens are rotated or expired.
const CLAUDE_CACHE_MAX_STALE_SECS: u64 = 300;
const ACCOUNT_FALLBACK_TTL_SECS: u64 = 3600; // hold last-good account up to 1h

use std::fs;
use std::io;
use std::path::PathBuf;

// ── API response types ──────────────────────────────────────────────────────

#[derive(Deserialize, Debug)]
struct UsageWindow {
    utilization: Option<f64>,
    resets_at: Option<String>,
}

#[derive(Deserialize, Debug)]
struct ApiLimitScopeName {
    display_name: Option<String>,
}

#[derive(Deserialize, Debug)]
struct ApiLimitScope {
    model: Option<ApiLimitScopeName>,
    surface: Option<ApiLimitScopeName>,
}

#[derive(Deserialize, Debug)]
struct ApiLimitEntry {
    kind: Option<String>,
    percent: Option<f64>,
    resets_at: Option<String>,
    scope: Option<ApiLimitScope>,
    #[serde(default)]
    severity: Option<String>,
    #[serde(default)]
    is_active: Option<bool>,
}

#[derive(Deserialize, Debug)]
struct ExtraUsage {
    is_enabled: Option<bool>,
    monthly_limit: Option<f64>,
    used_credits: Option<f64>,
    utilization: Option<f64>,
    currency: Option<String>,
    #[serde(default)]
    disabled_reason: Option<String>,
    #[serde(default)]
    credits_ever_enabled: Option<bool>,
}

#[derive(Deserialize, Debug)]
struct ClaudeUsageResponse {
    five_hour: Option<UsageWindow>,
    seven_day: Option<UsageWindow>,
    seven_day_oauth_apps: Option<UsageWindow>,
    seven_day_opus: Option<UsageWindow>,
    seven_day_sonnet: Option<UsageWindow>,
    seven_day_cowork: Option<UsageWindow>,
    #[serde(default)]
    seven_day_omelette: Option<UsageWindow>,
    #[serde(default)]
    tangelo: Option<UsageWindow>,
    #[serde(default)]
    iguana_necktie: Option<UsageWindow>,
    #[serde(default)]
    omelette_promotional: Option<UsageWindow>,
    /// Modern generic shape: per-model windows appear here as `weekly_scoped`
    /// entries while the named `seven_day_*` fields above are null.
    #[serde(default)]
    limits: Option<Vec<ApiLimitEntry>>,
    extra_usage: Option<ExtraUsage>,
    #[serde(default)]
    spend: Option<Spend>,
}

/// Minor-unit money amount, e.g. `{ amount_minor: 500, exponent: 2 }` = $5.00.
#[derive(Deserialize, Debug)]
struct MinorMoney {
    amount_minor: Option<f64>,
    #[serde(default)]
    exponent: Option<i32>,
}

impl MinorMoney {
    fn to_major(&self) -> Option<f64> {
        let amt = self.amount_minor?;
        let exp = self.exponent.unwrap_or(2);
        Some(amt / 10f64.powi(exp))
    }
}

/// The `spend` block drives the official "Usage credits" panel: spent this
/// cycle, the monthly spend limit, and remaining balance. `enabled` flips to
/// false with `disabled_reason: "out_of_credits"` once the balance is depleted,
/// but the limit and ledger stay valid — the panel is still shown.
#[derive(Deserialize, Debug)]
struct Spend {
    used: Option<MinorMoney>,
    limit: Option<MinorMoney>,
    #[serde(default)]
    percent: Option<f64>,
    #[serde(default)]
    balance: Option<MinorMoney>,
    #[serde(default)]
    enabled: Option<bool>,
    #[serde(default)]
    disabled_reason: Option<String>,
}

#[derive(Deserialize, Debug)]
struct ProfileAccount {
    uuid: Option<String>,
    full_name: Option<String>,
    display_name: Option<String>,
    email: Option<String>,
    has_claude_max: Option<bool>,
    has_claude_pro: Option<bool>,
    created_at: Option<String>,
}

#[derive(Deserialize, Debug)]
struct ProfileOrg {
    uuid: Option<String>,
    name: Option<String>,
    organization_type: Option<String>,
    seat_tier: Option<String>,
    billing_type: Option<String>,
    rate_limit_tier: Option<String>,
    has_extra_usage_enabled: Option<bool>,
    subscription_status: Option<String>,
    subscription_created_at: Option<String>,
    #[serde(default)]
    claude_code_trial_ends_at: Option<String>,
    #[serde(default)]
    claude_code_trial_duration_days: Option<i64>,
}

#[derive(Deserialize, Debug)]
struct ProfileApp {
    name: Option<String>,
    slug: Option<String>,
}

#[derive(Deserialize, Debug)]
struct ClaudeProfileResponse {
    account: Option<ProfileAccount>,
    organization: Option<ProfileOrg>,
    application: Option<ProfileApp>,
}

// ── Auth result types (for Tauri commands) ──────────────────────────────────

#[derive(Serialize, Clone, Debug)]
pub struct SilentCheckResult {
    pub found: bool,
    /// "agentharbor-sign-in", "claude-code-login", "paused" or "none".
    pub method: String,
}

/// Result of the "Use my Claude Code login" button. `message` is written for
/// the user and always says what to do next.
#[derive(Serialize, Clone, Debug)]
pub struct CliLoginResult {
    pub success: bool,
    pub message: String,
}

// ── Login sources ───────────────────────────────────────────────────────────
//
// AgentHarbor can use two Claude logins and never mixes them:
//
// 1. Its OWN sign-in ("Sign in with Claude"). This is a separate OAuth grant
//    (its own ticket chain), so AgentHarbor may refresh it freely. Stored in
//    the token store with `auth-source = own`.
// 2. The Claude Code CLI login, BORROWED read-only: the macOS Keychain entry
//    for the current user, or `~/.claude/.credentials.json` elsewhere. Used
//    only while its access token is still valid. AgentHarbor never refreshes
//    it, never writes it back and never saves a copy: refresh tokens rotate,
//    so spending the CLI's copy would log the CLI out a few hours later.
//
// When neither is usable the provider reports a "paused" state with a
// plain-language reason and the time of the next automatic check. Claude
// Desktop keeps its login encrypted for its own use, so Desktop-only users
// rely on (1).

const PROVIDER_KEY: &str = "claude-code";
const KEY_ACCESS: &str = "access-token";
const KEY_REFRESH: &str = "refresh-token";
/// Access-token expiry of our own sign-in, epoch milliseconds.
const KEY_EXPIRES_AT: &str = "expires-at";
/// "own" marks tokens that came from AgentHarbor's own sign-in.
const KEY_SOURCE: &str = "auth-source";
const OWN_SOURCE: &str = "own";
/// Set after Anthropic rejected our own refresh token.
const KEY_SIGNIN_EXPIRED: &str = "signin-expired";
/// Set after the user pressed Disconnect: stop borrowing the CLI login until
/// they press "Use my Claude Code login" or sign in again.
const KEY_CLI_BORROW_OFF: &str = "cli-borrow-off";

#[cfg(target_os = "macos")]
const CLI_KEYCHAIN_SERVICE: &str = "Claude Code-credentials";
/// Treat tokens as expired this long before they really are, so a request
/// never runs out halfway.
const TOKEN_EXPIRY_MARGIN_MS: i64 = 5 * 60 * 1000;
/// How long one read of the CLI login is reused (each read spawns a process).
const CLI_READ_TTL_SECS: u64 = 15;
/// Background Keychain reads must never hang the tray loop on a macOS dialog.
const KEYCHAIN_READ_TIMEOUT_BACKGROUND_SECS: u64 = 5;
/// The explicit button waits for the user to answer the macOS dialog.
const KEYCHAIN_READ_TIMEOUT_INTERACTIVE_SECS: u64 = 90;
/// While paused, how soon the app checks again. Matches the tray refresh loop
/// (`TRAY_REFRESH_INTERVAL_SECS` in analytics/commands.rs).
pub const PAUSED_RECHECK_SECS: i64 = 60;

#[derive(Clone)]
struct BorrowedLogin {
    access_token: String,
    expires_at_ms: Option<i64>,
    subscription_type: Option<String>,
}

/// Hand-written so a stray `{:?}` in a log can never print the token.
impl std::fmt::Debug for BorrowedLogin {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("BorrowedLogin")
            .field("access_token", &"<redacted>")
            .field("expires_at_ms", &self.expires_at_ms)
            .field("subscription_type", &self.subscription_type)
            .finish()
    }
}

#[derive(Clone, Debug)]
enum CliLoginRead {
    Found(BorrowedLogin),
    Missing,
    /// macOS refused the read or nobody answered its dialog in time.
    NeedsPermission,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum LoginSource {
    Own,
    Cli,
}

impl LoginSource {
    fn method(self) -> &'static str {
        match self {
            LoginSource::Own => "agentharbor-sign-in",
            LoginSource::Cli => "claude-code-login",
        }
    }
}

/// Why no login is usable right now. Each reason carries user-facing copy
/// that says what to do next (no jargon).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PausedReason {
    /// The CLI login exists but its access token expired (CLI idle).
    CliIdle,
    /// Anthropic rejected AgentHarbor's own sign-in.
    SignInExpired,
    /// A token that looked valid was refused (signed out or switched account).
    Rejected,
    /// Refreshing failed for a temporary reason (network or server trouble).
    Offline,
    /// No login anywhere.
    NotSetUp,
}

impl PausedReason {
    fn code(self) -> &'static str {
        match self {
            PausedReason::CliIdle => "cli_idle",
            PausedReason::SignInExpired => "signin_expired",
            PausedReason::Rejected => "rejected",
            PausedReason::Offline => "offline",
            PausedReason::NotSetUp => "not_set_up",
        }
    }

    fn title(self) -> &'static str {
        match self {
            PausedReason::CliIdle => "Claude usage is paused",
            PausedReason::SignInExpired => "Your Claude sign-in has expired",
            PausedReason::Rejected => "Claude did not accept the saved login",
            PausedReason::Offline => "Can't reach Claude right now",
            PausedReason::NotSetUp => "Claude is not connected",
        }
    }

    fn message(self) -> &'static str {
        match self {
            PausedReason::CliIdle => {
                "Your Claude Code login has been idle for a while. Open Claude Code and send any \
                 message, and AgentHarbor will reconnect on its own. To stop this from happening, \
                 sign in to AgentHarbor once."
            }
            PausedReason::SignInExpired => {
                "Sign in again to keep seeing your Claude usage. This can happen after a password \
                 change or after signing out on another device."
            }
            PausedReason::Rejected => {
                "This usually happens after signing out of Claude Code or switching accounts. \
                 Sign in again, or open Claude Code and send any message."
            }
            PausedReason::Offline => {
                "Check your internet connection. AgentHarbor will keep trying on its own."
            }
            PausedReason::NotSetUp => {
                "Sign in to see your Claude usage. Already use Claude Code in the terminal? Open \
                 it and send any message, and AgentHarbor will connect on its own."
            }
        }
    }
}

enum TokenResolution {
    Ready { token: String, source: LoginSource },
    Paused(PausedReason),
}

lazy_static::lazy_static! {
    static ref CLI_READ_CACHE: Mutex<Option<(std::time::Instant, CliLoginRead)>> = Mutex::new(None);
    /// Fingerprint of a CLI access token Anthropic refused. It is skipped
    /// until Claude Code writes a new one.
    static ref REJECTED_CLI_TOKEN: Mutex<Option<u64>> = Mutex::new(None);
    /// One refresh of our own sign-in at a time. The tray, the page and the
    /// popover can all ask at once, and a second refresh would spend a ticket
    /// the first one already used.
    static ref OWN_REFRESH_LOCK: Mutex<()> = Mutex::new(());
}

/// Set after macOS refused (or nobody answered) a background Keychain read.
/// Background reads stay off until the user presses "Use my Claude Code
/// login" or restarts the app, so a dialog never pops up every minute.
static CLI_AUTO_READ_BLOCKED: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);
static LEGACY_TOKEN_MIGRATION: std::sync::Once = std::sync::Once::new();

fn now_ms() -> i64 {
    Utc::now().timestamp_millis()
}

fn is_expired(expires_at_ms: Option<i64>) -> bool {
    match expires_at_ms {
        Some(ms) => now_ms() + TOKEN_EXPIRY_MARGIN_MS >= ms,
        // Unknown expiry: try it, a 401 is handled by `handle_rejected_token`.
        None => false,
    }
}

fn token_fingerprint(token: &str) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    token.hash(&mut h);
    h.finish()
}

fn stored(key: &str) -> Option<String> {
    token_store::get_provider_token(PROVIDER_KEY, key)
        .ok()
        .flatten()
        .filter(|s| !s.is_empty())
}

fn store(key: &str, value: &str) {
    let _ = token_store::store_provider_token(PROVIDER_KEY, key, value);
}

fn forget(key: &str) {
    let _ = token_store::delete_provider_token(PROVIDER_KEY, key);
}

// ── Own sign-in (AgentHarbor's own chain) ───────────────────────────────────

struct OwnLogin {
    access_token: Option<String>,
    refresh_token: Option<String>,
    expires_at_ms: Option<i64>,
}

/// Tokens saved before this change carry no `auth-source` marker. They may be
/// copies of the CLI's tokens (from the old Keychain import or the old silent
/// fallback), and spending such a refresh token logs the CLI out, so they are
/// dropped once. A user whose old tokens came from "Sign in with Claude" signs
/// in one more time.
fn migrate_legacy_tokens() {
    LEGACY_TOKEN_MIGRATION.call_once(|| {
        let marked_own = stored(KEY_SOURCE).as_deref() == Some(OWN_SOURCE);
        if !marked_own && (stored(KEY_ACCESS).is_some() || stored(KEY_REFRESH).is_some()) {
            forget(KEY_ACCESS);
            forget(KEY_REFRESH);
            forget(KEY_EXPIRES_AT);
        }
    });
}

fn own_login() -> Option<OwnLogin> {
    migrate_legacy_tokens();
    if stored(KEY_SOURCE).as_deref() != Some(OWN_SOURCE) {
        return None;
    }
    let access_token = stored(KEY_ACCESS);
    let refresh_token = stored(KEY_REFRESH);
    if access_token.is_none() && refresh_token.is_none() {
        return None;
    }
    Some(OwnLogin {
        access_token,
        refresh_token,
        expires_at_ms: stored(KEY_EXPIRES_AT).and_then(|s| s.parse().ok()),
    })
}

fn save_own_tokens(access: &str, refresh: Option<&str>, expires_in_secs: Option<i64>) {
    store(KEY_SOURCE, OWN_SOURCE);
    store(KEY_ACCESS, access);
    if let Some(rt) = refresh.filter(|s| !s.is_empty()) {
        store(KEY_REFRESH, rt);
    }
    match expires_in_secs {
        Some(secs) => store(KEY_EXPIRES_AT, &(now_ms() + secs * 1000).to_string()),
        None => forget(KEY_EXPIRES_AT),
    }
    forget(KEY_SIGNIN_EXPIRED);
}

fn clear_own_login() {
    forget(KEY_ACCESS);
    forget(KEY_REFRESH);
    forget(KEY_EXPIRES_AT);
    forget(KEY_SOURCE);
    forget(KEY_SIGNIN_EXPIRED);
}

fn mark_own_signin_expired() {
    forget(KEY_ACCESS);
    forget(KEY_REFRESH);
    forget(KEY_EXPIRES_AT);
    store(KEY_SIGNIN_EXPIRED, "1");
}

enum RefreshOutcome {
    Refreshed(String),
    Rejected,
    Offline,
}

/// Refresh AgentHarbor's OWN sign-in. The CLI's tokens never reach this
/// function: only `own_login()` tokens (marked `auth-source = own`) do.
fn refresh_own_login() -> RefreshOutcome {
    let _guard = OWN_REFRESH_LOCK.lock().unwrap_or_else(|e| e.into_inner());

    let Some(own) = own_login() else {
        return RefreshOutcome::Rejected;
    };
    // Another caller may have refreshed while we waited for the lock.
    let expires = own.expires_at_ms;
    if let Some(token) = own.access_token.filter(|_| !is_expired(expires)) {
        return RefreshOutcome::Refreshed(token);
    }
    let Some(refresh_token) = own.refresh_token else {
        mark_own_signin_expired();
        return RefreshOutcome::Rejected;
    };

    let Ok(client) = reqwest::blocking::Client::builder()
        .timeout(std::time::Duration::from_secs(10))
        .build()
    else {
        return RefreshOutcome::Offline;
    };
    let body = serde_json::json!({
        "grant_type": "refresh_token",
        "client_id": OAUTH_CLIENT_ID,
        "refresh_token": refresh_token,
    });
    let Ok(resp) = client
        .post(OAUTH_TOKEN_URL)
        .header("Content-Type", "application/json")
        .json(&body)
        .send()
    else {
        return RefreshOutcome::Offline;
    };

    let status = resp.status().as_u16();
    if matches!(status, 400 | 401 | 403) {
        // invalid_grant: the ticket was revoked or already used.
        mark_own_signin_expired();
        return RefreshOutcome::Rejected;
    }
    if !resp.status().is_success() {
        return RefreshOutcome::Offline;
    }
    let Ok(json) = resp.json::<serde_json::Value>() else {
        return RefreshOutcome::Offline;
    };
    let Some(access) = json
        .get("access_token")
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
    else {
        return RefreshOutcome::Offline;
    };
    save_own_tokens(
        access,
        json.get("refresh_token").and_then(|v| v.as_str()),
        json.get("expires_in").and_then(|v| v.as_i64()),
    );
    RefreshOutcome::Refreshed(access.to_string())
}

// ── Borrowed Claude Code login (read-only) ──────────────────────────────────

fn cli_credentials_path() -> PathBuf {
    dirs::home_dir()
        .unwrap_or_default()
        .join(".claude")
        .join(".credentials.json")
}

/// Parse Claude Code's stored login. Accepts the `{"claudeAiOauth": {...}}`
/// wrapper Claude Code writes and a bare `{accessToken, expiresAt}` object.
/// Only the fields AgentHarbor needs are kept; MCP server tokens stored in
/// the same blob are ignored.
fn parse_cli_login(raw: &str) -> Option<BorrowedLogin> {
    let trimmed = raw.trim();
    let value: serde_json::Value = serde_json::from_str(trimmed)
        .ok()
        .or_else(|| decode_hex(trimmed).and_then(|s| serde_json::from_str(&s).ok()))?;
    let oauth = value.get("claudeAiOauth").unwrap_or(&value);
    let access_token = oauth
        .get("accessToken")
        .and_then(|v| v.as_str())
        .filter(|t| !t.is_empty())?
        .to_string();
    Some(BorrowedLogin {
        access_token,
        expires_at_ms: oauth.get("expiresAt").and_then(|v| v.as_i64()),
        subscription_type: oauth
            .get("subscriptionType")
            .and_then(|v| v.as_str())
            .map(str::to_string),
    })
}

/// `security -w` prints the secret as hex when it is not plain text.
fn decode_hex(s: &str) -> Option<String> {
    if s.is_empty() || !s.len().is_multiple_of(2) || !s.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let bytes: Option<Vec<u8>> = (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).ok())
        .collect();
    String::from_utf8(bytes?).ok()
}

fn read_cli_credentials_file() -> Option<BorrowedLogin> {
    let path = cli_credentials_path();
    if !path.exists() {
        return None;
    }
    crate::utils::paths::read_with_sharing(&path)
        .ok()
        .and_then(|s| parse_cli_login(&s))
}

/// Read this user's Claude Code Keychain entry through `/usr/bin/security`,
/// the same tool Claude Code uses, so macOS normally allows it silently.
#[cfg(target_os = "macos")]
fn read_cli_keychain(timeout_secs: u64) -> CliLoginRead {
    use std::io::Read;
    use std::process::{Command, Stdio};
    use std::time::{Duration, Instant};

    // Ask for THIS user's entry. Stale entries left by `sudo claude`
    // (account "root") or other launches share the service name, and without
    // `-a` macOS returns whichever it finds first.
    let account = whoami::username();
    let Ok(mut child) = Command::new("/usr/bin/security")
        .args(["find-generic-password", "-a", &account, "-s", CLI_KEYCHAIN_SERVICE, "-w"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
    else {
        return CliLoginRead::Missing;
    };

    // Drain stdout on a helper thread so a large secret can never fill the
    // pipe and stall the child while we poll it.
    let mut stdout = child.stdout.take();
    let reader = std::thread::spawn(move || {
        let mut out = String::new();
        if let Some(ref mut s) = stdout {
            let _ = s.read_to_string(&mut out);
        }
        out
    });

    let deadline = Instant::now() + Duration::from_secs(timeout_secs);
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Some(status),
            Ok(None) if Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(50));
            }
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                break None;
            }
        }
    };
    let out = reader.join().unwrap_or_default();

    match status {
        Some(s) if s.success() => parse_cli_login(&out)
            .map(CliLoginRead::Found)
            .unwrap_or(CliLoginRead::Missing),
        // 44 = errSecItemNotFound: no Claude Code login for this user.
        Some(s) if s.code() == Some(44) => CliLoginRead::Missing,
        _ => CliLoginRead::NeedsPermission,
    }
}

fn read_cli_login_uncached(timeout_secs: u64) -> CliLoginRead {
    let from_file = read_cli_credentials_file();
    #[cfg(target_os = "macos")]
    let from_keychain = read_cli_keychain(timeout_secs);
    #[cfg(not(target_os = "macos"))]
    let from_keychain = {
        let _ = timeout_secs;
        CliLoginRead::Missing
    };

    match (from_keychain, from_file) {
        // Both present: prefer whichever Claude Code refreshed most recently.
        (CliLoginRead::Found(k), Some(f)) => {
            if f.expires_at_ms.unwrap_or(0) > k.expires_at_ms.unwrap_or(0) {
                CliLoginRead::Found(f)
            } else {
                CliLoginRead::Found(k)
            }
        }
        (CliLoginRead::Found(k), None) => CliLoginRead::Found(k),
        (_, Some(f)) => CliLoginRead::Found(f),
        (other, None) => other,
    }
}

fn cli_borrow_off() -> bool {
    stored(KEY_CLI_BORROW_OFF).is_some()
}

/// The CLI login, read-only. Cached briefly because each read spawns
/// `security`. The secret stays in memory and is never written anywhere.
fn read_cli_login() -> CliLoginRead {
    use std::sync::atomic::Ordering;
    if cli_borrow_off() {
        return CliLoginRead::Missing;
    }
    if CLI_AUTO_READ_BLOCKED.load(Ordering::Relaxed) {
        return CliLoginRead::NeedsPermission;
    }
    if let Ok(guard) = CLI_READ_CACHE.lock() {
        if let Some((at, value)) = guard.as_ref() {
            if at.elapsed().as_secs() < CLI_READ_TTL_SECS {
                return value.clone();
            }
        }
    }
    let value = read_cli_login_uncached(KEYCHAIN_READ_TIMEOUT_BACKGROUND_SECS);
    if matches!(value, CliLoginRead::NeedsPermission) {
        CLI_AUTO_READ_BLOCKED.store(true, Ordering::Relaxed);
    }
    if let Ok(mut guard) = CLI_READ_CACHE.lock() {
        *guard = Some((std::time::Instant::now(), value.clone()));
    }
    value
}

fn forget_cli_read_cache() {
    if let Ok(mut guard) = CLI_READ_CACHE.lock() {
        *guard = None;
    }
}

fn cli_token_rejected(token: &str) -> bool {
    REJECTED_CLI_TOKEN
        .lock()
        .map(|g| *g == Some(token_fingerprint(token)))
        .unwrap_or(false)
}

/// Drop every cached Claude snapshot so the next fetch reflects a sign-in,
/// sign-out or account switch right away.
fn invalidate_claude_caches() {
    forget_cli_read_cache();
    if let Ok(mut guard) = CLAUDE_CACHE.lock() {
        *guard = None;
    }
    if let Ok(mut guard) = LAST_ACCOUNT_CACHE.lock() {
        *guard = None;
    }
}

// ── Resolution ──────────────────────────────────────────────────────────────

/// Pick the login to use right now:
/// 1. AgentHarbor's own sign-in (refreshed here when needed; own chain only).
/// 2. Claude Code's login, borrowed read-only while its token is valid.
/// 3. Otherwise a paused reason the UI can explain.
fn resolve_claude_login() -> TokenResolution {
    let mut offline = false;

    if let Some(own) = own_login() {
        let expires = own.expires_at_ms;
        if let Some(token) = own.access_token.filter(|_| !is_expired(expires)) {
            return TokenResolution::Ready { token, source: LoginSource::Own };
        }
        match refresh_own_login() {
            RefreshOutcome::Refreshed(token) => {
                return TokenResolution::Ready { token, source: LoginSource::Own };
            }
            RefreshOutcome::Offline => offline = true,
            RefreshOutcome::Rejected => {}
        }
    }

    let cli = read_cli_login();
    if let CliLoginRead::Found(ref login) = cli {
        if !is_expired(login.expires_at_ms) && !cli_token_rejected(&login.access_token) {
            return TokenResolution::Ready {
                token: login.access_token.clone(),
                source: LoginSource::Cli,
            };
        }
    }

    TokenResolution::Paused(if offline {
        PausedReason::Offline
    } else if stored(KEY_SIGNIN_EXPIRED).is_some() {
        PausedReason::SignInExpired
    } else {
        match cli {
            CliLoginRead::Found(ref l) if cli_token_rejected(&l.access_token) => {
                PausedReason::Rejected
            }
            CliLoginRead::Found(_) => PausedReason::CliIdle,
            _ => PausedReason::NotSetUp,
        }
    })
}

/// Anthropic answered 401 to `token`. Make sure the next resolution does not
/// hand back the same token.
fn handle_rejected_token(token: &str, source: LoginSource) {
    match source {
        LoginSource::Own => {
            if stored(KEY_REFRESH).is_some() {
                // Drop only the access token; the next resolution refreshes
                // our own chain.
                forget(KEY_ACCESS);
                forget(KEY_EXPIRES_AT);
            } else {
                mark_own_signin_expired();
            }
        }
        LoginSource::Cli => {
            if let Ok(mut guard) = REJECTED_CLI_TOKEN.lock() {
                *guard = Some(token_fingerprint(token));
            }
            forget_cli_read_cache();
        }
    }
}

fn paused_limit_state(reason: PausedReason) -> LimitState {
    LimitState::Unauthenticated {
        message: reason.message().into(),
        title: Some(reason.title().into()),
        reason: Some(reason.code().into()),
        next_check_at: Some(
            (Utc::now() + chrono::Duration::seconds(PAUSED_RECHECK_SECS)).to_rfc3339(),
        ),
    }
}

/// Analytics for "no usable login". No network call was made. `connected`
/// stays true when a login exists but is paused, so the UI shows the banner
/// with next steps instead of the first-run connect screen.
fn paused_analytics(reason: PausedReason) -> ProviderAnalytics {
    let set_up = reason != PausedReason::NotSetUp;
    ProviderAnalytics {
        provider_id: "claude-code".into(),
        provider_name: "Claude Code".into(),
        status: ProviderStatus {
            provider_id: "claude-code".into(),
            provider_name: "Claude Code".into(),
            connected: set_up,
            connection_method: if set_up { "paused" } else { "none" }.into(),
            account_email: None,
            plan_name: None,
            org_name: None,
            error: if set_up { None } else { Some(reason.message().into()) },
        },
        rate_limits: vec![],
        credit_usage: None,
        token_counts: None,
        limit_state: if set_up { Some(paused_limit_state(reason)) } else { None },
        extra: HashMap::new(),
        fetched_at: Utc::now().to_rfc3339(),
    }
}

/// Cheap fingerprint of the login that would be used right now (no network,
/// no refresh). Changes on sign-in, sign-out, account switch or expiry, so
/// caches drop the previous account's snapshot immediately.
pub fn current_credential_fingerprint() -> u64 {
    if let Some(own) = own_login() {
        if let Some(t) = own.access_token.as_deref() {
            if !is_expired(own.expires_at_ms) {
                return token_fingerprint(t);
            }
        }
    }
    if let CliLoginRead::Found(login) = read_cli_login() {
        if !is_expired(login.expires_at_ms) {
            return token_fingerprint(&login.access_token);
        }
    }
    0
}

// ── OAuth PKCE Flow ─────────────────────────────────────────────────────────

use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine as _};
use sha2::{Digest, Sha256};

const OAUTH_CLIENT_ID: &str = "9d1c250a-e61b-44d9-88ed-5944d1962f5e";
const OAUTH_AUTHORIZE_URL: &str = "https://claude.ai/oauth/authorize";
const OAUTH_TOKEN_URL: &str = "https://api.anthropic.com/v1/oauth/token";
const OAUTH_REDIRECT_URI: &str = "https://console.anthropic.com/oauth/code/callback";
const OAUTH_SCOPES: &str = "org:create_api_key user:profile user:inference";

/// In-memory PKCE state for the current OAuth flow
static OAUTH_STATE: std::sync::Mutex<Option<(String, String)>> = std::sync::Mutex::new(None);
// (code_verifier, state_nonce)

fn generate_pkce() -> (String, String) {
    // Generate 32 random bytes for code_verifier
    let mut verifier_bytes = [0u8; 32];
    getrandom::fill(&mut verifier_bytes).expect("Failed to generate random bytes");
    let code_verifier = URL_SAFE_NO_PAD.encode(verifier_bytes);

    // code_challenge = BASE64URL(SHA256(code_verifier))
    let mut hasher = Sha256::new();
    hasher.update(code_verifier.as_bytes());
    let hash = hasher.finalize();
    let code_challenge = URL_SAFE_NO_PAD.encode(hash);

    (code_verifier, code_challenge)
}

fn generate_state() -> String {
    let mut state_bytes = [0u8; 32];
    getrandom::fill(&mut state_bytes).expect("Failed to generate random bytes");
    URL_SAFE_NO_PAD.encode(state_bytes)
}

// ── Tauri Commands: Auth Flow ───────────────────────────────────────────────

/// Silent check: is any Claude login available? Never shows a dialog. It may
/// refresh AgentHarbor's own sign-in, so it runs off the UI thread.
#[tauri::command]
pub async fn claude_check_silent_credentials() -> SilentCheckResult {
    let status = tauri::async_runtime::spawn_blocking(check_connection)
        .await
        .ok();
    match status {
        Some(s) => SilentCheckResult { found: s.connected, method: s.connection_method },
        None => SilentCheckResult { found: false, method: "none".into() },
    }
}

/// "Use my Claude Code login": turn borrowing back on and read the CLI login
/// now. macOS may show a permission dialog, which is expected because the
/// user pressed the button. Nothing is copied, saved or changed.
#[tauri::command]
pub async fn claude_use_cli_login() -> CliLoginResult {
    tauri::async_runtime::spawn_blocking(use_cli_login_sync)
        .await
        .unwrap_or_else(|_| CliLoginResult {
            success: false,
            message: "Something went wrong. Please try again.".into(),
        })
}

fn use_cli_login_sync() -> CliLoginResult {
    use std::sync::atomic::Ordering;
    forget(KEY_CLI_BORROW_OFF);
    CLI_AUTO_READ_BLOCKED.store(false, Ordering::Relaxed);
    if let Ok(mut guard) = REJECTED_CLI_TOKEN.lock() {
        *guard = None;
    }
    invalidate_claude_caches();

    let read = read_cli_login_uncached(KEYCHAIN_READ_TIMEOUT_INTERACTIVE_SECS);
    if matches!(read, CliLoginRead::NeedsPermission) {
        CLI_AUTO_READ_BLOCKED.store(true, Ordering::Relaxed);
    }
    if let Ok(mut guard) = CLI_READ_CACHE.lock() {
        *guard = Some((std::time::Instant::now(), read.clone()));
    }

    match read {
        CliLoginRead::Found(ref login) if !is_expired(login.expires_at_ms) => CliLoginResult {
            success: true,
            message: "Connected using your Claude Code login.".into(),
        },
        CliLoginRead::Found(_) => CliLoginResult {
            success: true,
            message: "Found your Claude Code login. It is idle right now, so your usage will \
                      appear after you send Claude Code any message."
                .into(),
        },
        CliLoginRead::Missing => CliLoginResult {
            success: false,
            message: "We could not find a Claude Code login for this user. Open Claude Code in \
                      the terminal and sign in, or use Sign in with Claude above."
                .into(),
        },
        CliLoginRead::NeedsPermission => CliLoginResult {
            success: false,
            message: "macOS did not allow access. Press the button again and choose Always \
                      Allow when macOS asks."
                .into(),
        },
    }
}

/// Store an access token the user pasted manually. It has no refresh token,
/// so when it expires the user is asked to sign in again.
#[tauri::command]
pub fn claude_store_manual_token(token: String) -> Result<String, String> {
    let token = token.trim();
    if token.is_empty() {
        return Err("Paste a token first.".into());
    }

    let extra_headers = http::headers(&[("anthropic-beta", "oauth-2025-04-20")]);
    let _profile: serde_json::Value = http::authed_get(
        "https://api.anthropic.com/api/oauth/profile",
        token,
        Some(extra_headers),
    )
    .map_err(|_| "Claude did not accept that token. Check it and try again.".to_string())?;

    forget(KEY_REFRESH);
    save_own_tokens(token, None, None);
    forget(KEY_CLI_BORROW_OFF);
    invalidate_claude_caches();
    Ok("Token saved successfully".into())
}

/// Disconnect: forget AgentHarbor's own sign-in and stop borrowing the
/// Claude Code login until the user turns it back on. Claude Code itself is
/// not touched.
#[tauri::command]
pub fn claude_disconnect() -> Result<(), String> {
    clear_own_login();
    store(KEY_CLI_BORROW_OFF, "1");
    invalidate_claude_caches();
    Ok(())
}

/// Start OAuth PKCE flow: generate URL for the user to open in browser.
#[tauri::command]
pub fn claude_start_oauth() -> Result<String, String> {
    let (code_verifier, code_challenge) = generate_pkce();
    let state = generate_state();

    // Store PKCE state for the exchange step
    if let Ok(mut guard) = OAUTH_STATE.lock() {
        *guard = Some((code_verifier, state.clone()));
    }

    let url = format!(
        "{}?code=true&client_id={}&response_type=code&redirect_uri={}&scope={}&code_challenge={}&code_challenge_method=S256&state={}",
        OAUTH_AUTHORIZE_URL,
        OAUTH_CLIENT_ID,
        urlencoding::encode(OAUTH_REDIRECT_URI),
        urlencoding::encode(OAUTH_SCOPES),
        code_challenge,
        state,
    );

    Ok(url)
}

/// Complete OAuth flow: exchange the pasted code for AgentHarbor's OWN tokens.
/// Runs off the UI thread because it makes a network call.
#[tauri::command]
pub async fn claude_exchange_oauth_code(auth_code: String) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || exchange_oauth_code_sync(auth_code))
        .await
        .map_err(|_| "Something went wrong. Please try again.".to_string())?
}

fn exchange_oauth_code_sync(auth_code: String) -> Result<String, String> {
    const TRY_AGAIN: &str = "Click Sign in with Claude again and paste the new code.";

    let auth_code = auth_code.trim().to_string();
    if auth_code.is_empty() {
        return Err("Paste the code from the Claude page first.".into());
    }

    let (code_verifier, expected_state) = OAUTH_STATE
        .lock()
        .ok()
        .and_then(|guard| guard.clone())
        .ok_or_else(|| {
            "Click Sign in with Claude first, then paste the code it shows you.".to_string()
        })?;

    // The Claude page shows "code#state". When the state is present it must
    // match the sign-in this window started, so a code from someone else's
    // sign-in attempt cannot be slipped in (CSRF protection).
    let (code, pasted_state) = match auth_code.split_once('#') {
        Some((c, s)) => (c.trim().to_string(), Some(s.trim().to_string())),
        None => (auth_code.clone(), None),
    };
    if let Some(ref s) = pasted_state {
        if *s != expected_state {
            return Err(format!("This code belongs to a different sign-in attempt. {TRY_AGAIN}"));
        }
    }
    if code.is_empty() {
        return Err(format!("That code looks empty. {TRY_AGAIN}"));
    }

    // Exchange code for access token via api.anthropic.com (no Cloudflare)
    // NOTE: anthropic-beta header must NOT be included: it causes "Invalid request format"
    // NOTE: state param IS required: without it the endpoint rejects the request
    let client = reqwest::blocking::Client::builder()
        .timeout(std::time::Duration::from_secs(15))
        .build()
        .map_err(|_| "Something went wrong. Please try again.".to_string())?;

    let body = serde_json::json!({
        "grant_type": "authorization_code",
        "client_id": OAUTH_CLIENT_ID,
        "code": code,
        "redirect_uri": OAUTH_REDIRECT_URI,
        "code_verifier": code_verifier,
        "state": expected_state,
    });

    let resp = client
        .post(OAUTH_TOKEN_URL)
        .header("Content-Type", "application/json")
        .json(&body)
        .send()
        .map_err(|_| {
            "Could not reach Claude. Check your internet connection and try again.".to_string()
        })?;

    if !resp.status().is_success() {
        return Err(format!(
            "That code did not work. It may have expired or been copied only partly. {TRY_AGAIN}"
        ));
    }

    let json: serde_json::Value = resp
        .json()
        .map_err(|_| format!("Claude did not finish the sign-in. {TRY_AGAIN}"))?;
    let access_token = json
        .get("access_token")
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
        .ok_or_else(|| format!("Claude did not finish the sign-in. {TRY_AGAIN}"))?;

    save_own_tokens(
        access_token,
        json.get("refresh_token").and_then(|v| v.as_str()),
        json.get("expires_in").and_then(|v| v.as_i64()),
    );
    // Signing in means "connect me": borrowing the CLI login (as a fallback)
    // is allowed again too.
    forget(KEY_CLI_BORROW_OFF);
    invalidate_claude_caches();

    // Clear PKCE state
    if let Ok(mut guard) = OAUTH_STATE.lock() {
        *guard = None;
    }

    Ok("Sign in successful".into())
}

// ── Plan Classification ─────────────────────────────────────────────────────

/// Canonical plan tier derived from `/api/oauth/profile`.
/// `Enterprise` accounts have no 5h/7d windows — usage is reported via
/// `extra_usage` as a $-denominated monthly ledger (cap may be null).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PlanTier {
    Free,
    Pro,
    Max,
    Team,
    Enterprise,
    Unknown,
}

impl PlanTier {
    fn label(self) -> Option<&'static str> {
        match self {
            PlanTier::Free => Some("Free"),
            PlanTier::Pro => Some("Pro"),
            PlanTier::Max => Some("Max"),
            PlanTier::Team => Some("Team"),
            PlanTier::Enterprise => Some("Enterprise"),
            PlanTier::Unknown => None,
        }
    }

    fn is_enterprise(self) -> bool {
        matches!(self, PlanTier::Enterprise)
    }
}

/// Classify the plan using `organization_type` as the primary signal,
/// `seat_tier` and `rate_limit_tier` as confirmations/fallbacks.
/// Designed to keep working for legacy (Pro/Max) accounts even after
/// the Enterprise plan rolled out.
fn classify_plan(org: Option<&ProfileOrg>) -> PlanTier {
    let org = match org {
        Some(o) => o,
        None => return PlanTier::Unknown,
    };

    // Primary signal: organization_type
    if let Some(t) = org.organization_type.as_deref() {
        let t = t.to_ascii_lowercase();
        if t.contains("enterprise") {
            return PlanTier::Enterprise;
        }
        if t.contains("team") {
            return PlanTier::Team;
        }
        if t.contains("max") {
            return PlanTier::Max;
        }
        if t.contains("pro") {
            return PlanTier::Pro;
        }
        if t.contains("free") {
            return PlanTier::Free;
        }
    }

    // Confirmation: seat_tier
    if let Some(s) = org.seat_tier.as_deref() {
        let s = s.to_ascii_lowercase();
        if s.contains("enterprise") {
            return PlanTier::Enterprise;
        }
    }

    // Fallback: rate_limit_tier (legacy heuristic)
    if let Some(t) = org.rate_limit_tier.as_deref() {
        let t = t.to_ascii_lowercase();
        if t.contains("max") {
            return PlanTier::Max;
        }
        if t.contains("pro") {
            return PlanTier::Pro;
        }
    }

    PlanTier::Unknown
}

// ── Rate Limit Parsing ──────────────────────────────────────────────────────

fn parse_window(
    window: &Option<UsageWindow>,
    label: &str,
    window_seconds: Option<i64>,
) -> Option<RateLimitWindow> {
    let w = window.as_ref()?;
    let utilization = w.utilization?;
    Some(RateLimitWindow {
        provider_id: "claude-code".into(),
        label: label.into(),
        used_percent: utilization,
        remaining_percent: (100.0 - utilization).max(0.0),
        resets_at: w.resets_at.clone(),
        resets_in_seconds: None,
        window_seconds,
    })
}

/// Build rate-limit windows from a usage response. Prefers the modern
/// `limits[]` array (which carries per-model `weekly_scoped` windows, e.g.
/// "Fable (7d)"); falls back to the legacy named fields when absent.
#[cfg(test)]
fn build_rate_limits(u: &ClaudeUsageResponse, show_internal: bool) -> Vec<RateLimitWindow> {
    build_rate_limits_with_meta(u, show_internal).0
}

/// Same as `build_rate_limits`, plus a per-label meta map `{ label: { severity,
/// is_active } }` derived from the modern `limits[]` array. The map is keyed by
/// the same label the window carries, so the frontend can look it up to color
/// bars by severity and flag the currently-binding window. Empty for the legacy
/// fallback windows, which don't carry severity.
fn build_rate_limits_with_meta(
    u: &ClaudeUsageResponse,
    show_internal: bool,
) -> (Vec<RateLimitWindow>, serde_json::Value) {
    let mut rate_limits = Vec::new();
    let mut meta = serde_json::Map::new();

    if let Some(ref entries) = u.limits {
        for e in entries {
            let Some(pct) = e.percent else { continue };
            let (label, window_seconds) = match e.kind.as_deref() {
                Some("session") => ("Session (5h)".to_string(), Some(18000)),
                Some("weekly_all") => ("Weekly (All)".to_string(), Some(604800)),
                Some("weekly_scoped") => {
                    let name = e
                        .scope
                        .as_ref()
                        .and_then(|s| s.model.as_ref().or(s.surface.as_ref()))
                        .and_then(|n| n.display_name.clone())
                        .unwrap_or_else(|| "Model".to_string());
                    (format!("{name} (7d)"), Some(604800))
                }
                // Unreleased experiment kinds — ignore rather than chase.
                _ => continue,
            };
            meta.insert(
                label.clone(),
                serde_json::json!({
                    "severity": e.severity.clone(),
                    "is_active": e.is_active.unwrap_or(false),
                }),
            );
            rate_limits.push(RateLimitWindow {
                provider_id: "claude-code".into(),
                label,
                used_percent: pct,
                remaining_percent: (100.0 - pct).max(0.0),
                resets_at: e.resets_at.clone(),
                resets_in_seconds: None,
                window_seconds,
            });
        }
    }

    if rate_limits.is_empty() {
        if let Some(w) = parse_window(&u.five_hour, "Session (5h)", Some(18000)) {
            rate_limits.push(w);
        }
        if let Some(w) = parse_window(&u.seven_day, "Weekly (All)", Some(604800)) {
            rate_limits.push(w);
        }
        if let Some(w) = parse_window(&u.seven_day_opus, "Opus (7d)", Some(604800)) {
            rate_limits.push(w);
        }
        if let Some(w) = parse_window(&u.seven_day_sonnet, "Sonnet (7d)", Some(604800)) {
            rate_limits.push(w);
        }
        if let Some(w) = parse_window(&u.seven_day_oauth_apps, "OAuth Apps (7d)", Some(604800)) {
            rate_limits.push(w);
        }
        if let Some(w) = parse_window(&u.seven_day_cowork, "Cowork (7d)", Some(604800)) {
            rate_limits.push(w);
        }
        if show_internal {
            if let Some(w) = parse_window(&u.seven_day_omelette, "Omelette (7d)", Some(604800)) {
                rate_limits.push(w);
            }
            if let Some(w) = parse_window(&u.tangelo, "Tangelo", Some(604800)) {
                rate_limits.push(w);
            }
            if let Some(w) = parse_window(&u.iguana_necktie, "Iguana Necktie", Some(604800)) {
                rate_limits.push(w);
            }
            if let Some(w) = parse_window(&u.omelette_promotional, "Promotional", Some(18000)) {
                rate_limits.push(w);
            }
        }
    }

    (rate_limits, serde_json::Value::Object(meta))
}

// ── Limit state derivation ─────────────────────────────────────────────────

fn label_to_scope(label: &str) -> LimitScope {
    let l = label.to_lowercase();
    if l.contains("session") || l.contains("5h") {
        return LimitScope::Session5h;
    }
    if l.contains("opus") {
        return LimitScope::WeeklyOpus;
    }
    if l.contains("sonnet") {
        return LimitScope::WeeklySonnet;
    }
    if l.contains("oauth apps") {
        return LimitScope::WeeklyOauthApps;
    }
    if l.contains("cowork") {
        return LimitScope::WeeklyCowork;
    }
    if l.contains("weekly") || l.contains("7d") {
        return LimitScope::WeeklyAll;
    }
    LimitScope::Custom(label.to_string())
}

fn iso_in_future(s: &str) -> bool {
    DateTime::parse_from_rfc3339(s)
        .map(|d| d.with_timezone(&Utc) > Utc::now())
        .unwrap_or(false)
}

fn subscription_is_healthy(status: Option<&str>) -> bool {
    match status.map(|s| s.to_lowercase()).as_deref() {
        None | Some("active") | Some("trialing") => true,
        _ => false,
    }
}

/// Derive limit / billing health for tray + notifications.
fn derive_claude_limit_state(
    usage: &Option<ClaudeUsageResponse>,
    profile: &Option<ClaudeProfileResponse>,
    account: &Option<claude_account::AccountResponse>,
    rate_limits: &[RateLimitWindow],
    oauth_rate_limited: Option<(Option<u64>, String)>,
    oauth_unauthorized: Option<String>,
    plan_tier: PlanTier,
) -> LimitState {
    // If every endpoint that returned an error did so with 401 and we have
    // no usable usage / profile / account data, the stored OAuth token is
    // invalid (the upstream tool likely rotated its credentials). Surface a
    // dedicated "Reconnect" state instead of mislabeling the cascading 429
    // on /usage as plain rate-limiting.
    // `/api/oauth/account` may still deserialize from LAST_ACCOUNT_CACHE after
    // real endpoints return 401 — do not require `account.is_none()` here.
    if let Some(body) = oauth_unauthorized.as_ref() {
        let no_live_usage_or_profile = usage.is_none() && profile.is_none();
        if no_live_usage_or_profile {
            let friendly = serde_json::from_str::<serde_json::Value>(body)
                .ok()
                .and_then(|v| {
                    v.get("error")
                        .and_then(|e| e.get("message"))
                        .and_then(|m| m.as_str())
                        .map(String::from)
                })
                .unwrap_or_else(|| {
                    "Stored Claude credentials are no longer valid.".to_string()
                });
            return LimitState::unauthenticated(friendly);
        }
    }

    let org = profile.as_ref().and_then(|p| p.organization.as_ref());
    let org_uuid = org.and_then(|o| o.uuid.as_deref());
    let org_display = org
        .and_then(|o| o.name.clone())
        .unwrap_or_else(|| "Organization".to_string());

    // Anthropic occasionally leaves `api_disabled_reason: "out_of_credits"`
    // set on a sibling/personal membership row even after the active org
    // has been allocated headroom (e.g. an Enterprise admin sets a per-user
    // cap). Cross-check against the live `extra_usage` data — if the user
    // is clearly under their cap, the flag is stale and we should ignore it.
    // Other api_disabled reasons (trial_expired, payment_failed, etc.) are
    // unrelated to credits and remain authoritative.
    let usage_clearly_within_cap = usage
        .as_ref()
        .and_then(|u| u.extra_usage.as_ref())
        .map(|eu| {
            if let Some(limit) = eu.monthly_limit.filter(|&l| l > 0.0) {
                let used = eu.used_credits.unwrap_or(0.0);
                used < limit * 0.99
            } else if let Some(util) = eu.utilization {
                let pct = if util > 1.0 { util } else { util * 100.0 };
                pct < 99.0
            } else {
                false
            }
        })
        .unwrap_or(false);

    if let Some(acc) = account {
        // Try matched org → parent org → any blocked membership (Enterprise
        // tokens often expose api_disabled_reason on the parent / sibling
        // membership row, not the active profile org).
        let matched = claude_account::org_for_profile_uuid(acc, org_uuid);
        let parent = matched.and_then(|m| claude_account::parent_org(acc, m));
        let blocked = claude_account::first_blocked_org(acc);
        let candidates: Vec<&claude_account::AccountOrg> = matched
            .into_iter()
            .chain(parent.into_iter())
            .chain(blocked.into_iter())
            .collect();

        // Use the active profile org name in the user-facing message — even
        // when the block flag lives on a sibling/parent membership row — so
        // it matches what the user sees in the analytics header.
        for cand in &candidates {
            if let Some(ref reason) = cand.api_disabled_reason {
                if reason.is_empty() {
                    continue;
                }
                // "out_of_credits" is only meaningful for Enterprise plans that
                // have a monthly spend cap. Pro/Max/Team users get this flag set
                // on sibling membership rows as a billing artefact, but they have
                // no dollar cap — their limits are time-windowed rate limits, not
                // credits. Suppress it for non-Enterprise plans entirely.
                if reason.eq_ignore_ascii_case("out_of_credits")
                    && (!plan_tier.is_enterprise() || usage_clearly_within_cap)
                {
                    continue;
                }
                return LimitState::ApiDisabled {
                    reason: reason.clone(),
                    until: cand.api_disabled_until.clone(),
                    org_name: org_display.clone(),
                };
            }
        }
        for cand in &candidates {
            if let Some(ref pu) = cand.billable_usage_paused_until {
                if iso_in_future(pu) {
                    return LimitState::BillablePaused {
                        until: pu.clone(),
                        org_name: org_display.clone(),
                    };
                }
            }
        }
    }

    if let Some(o) = org {
        if let Some(ref st) = o.subscription_status {
            // `subscription_status` tracks the web (Stripe) subscription only.
            // Store-billed plans (Google Play / App Store) report "canceled"
            // here even while the plan is active and paid, so the field is
            // not authoritative for them.
            let store_billed = o.billing_type.as_deref().is_some_and(|b| {
                let b = b.to_ascii_lowercase();
                b.contains("google_play") || b.contains("app_store") || b.contains("apple")
            });
            if !store_billed && !subscription_is_healthy(Some(st.as_str())) {
                return LimitState::SubscriptionIssue {
                    status: st.clone(),
                    org_name: o.name.clone().unwrap_or_else(|| org_display.clone()),
                };
            }
        }
    }

    if let Some((retry, msg)) = oauth_rate_limited {
        return LimitState::RateLimited {
            retry_after_secs: retry,
            message: msg,
        };
    }

    for rl in rate_limits {
        if rl.used_percent >= 100.0 - 1e-6 {
            return LimitState::Reached {
                scope: label_to_scope(&rl.label),
                used_pct: rl.used_percent.min(100.0),
                cap: None,
                resets_at: rl.resets_at.clone(),
            };
        }
    }

    if let Some(ref u) = usage {
        if let Some(ref eu) = u.extra_usage {
            if let Some(limit_cents) = eu.monthly_limit {
                let limit_dollars = limit_cents / 100.0;
                let used_dollars = eu.used_credits.unwrap_or(0.0) / 100.0;
                if limit_dollars > 0.0 && used_dollars + 1e-6 >= limit_dollars {
                    return LimitState::Reached {
                        scope: LimitScope::MonthlySpend,
                        used_pct: ((used_dollars / limit_dollars) * 100.0).min(100.0),
                        cap: Some(limit_dollars),
                        resets_at: None,
                    };
                }
            }
            // Enterprise plans report `monthly_limit: null` ("no cap") even
            // when the org enforces an invisible spend ceiling and the API
            // rejects calls. The server still surfaces utilization.
            if let Some(util) = eu.utilization {
                let pct = if util > 1.0 { util } else { util * 100.0 };
                if pct >= 100.0 - 1e-6 {
                    return LimitState::Reached {
                        scope: LimitScope::MonthlySpend,
                        used_pct: pct.min(100.0),
                        cap: None,
                        resets_at: None,
                    };
                }
            }
        }
    }

    let mut worst: Option<&RateLimitWindow> = None;
    for rl in rate_limits {
        if rl.used_percent >= 80.0 && rl.used_percent < 100.0 {
            worst = Some(match worst {
                None => rl,
                Some(w) => {
                    if rl.used_percent > w.used_percent {
                        rl
                    } else {
                        w
                    }
                }
            });
        }
    }
    if let Some(w) = worst {
        return LimitState::Approaching {
            worst_pct: w.used_percent,
            label: w.label.clone(),
            resets_at: w.resets_at.clone(),
            scope: label_to_scope(&w.label),
        };
    }

    LimitState::Healthy
}

// ── Public API (uses silent resolution only) ────────────────────────────────

/// Fetch Claude Code analytics (rate limits + profile).
/// Uses silent token resolution — never triggers keychain prompt.
/// Results are cached for 300s to avoid repeated API calls (60s when limits
/// are tight, so the user sees recovery faster after reset).
pub fn fetch_claude_analytics() -> ProviderAnalytics {
    let cred_fp = current_credential_fingerprint();
    let mut switched_account = false;
    if let Ok(guard) = CLAUDE_CACHE.lock() {
        if let Some(ref entry) = *guard {
            if entry.cred_fp == cred_fp {
                let ttl_secs = if entry
                    .data
                    .limit_state
                    .as_ref()
                    .map(|s| s.prefers_fast_refresh())
                    .unwrap_or(false)
                {
                    CLAUDE_CACHE_TTL_SHORT_SECS
                } else {
                    CLAUDE_CACHE_TTL_SECS
                };
                let effective_ttl = ttl_secs.min(CLAUDE_CACHE_MAX_STALE_SECS);
                if entry.fetched_at.elapsed().as_secs() < effective_ttl {
                    return entry.data.clone();
                }
            } else {
                switched_account = true;
            }
        }
    }
    // The previous account's payload must not bleed into the new account's
    // limit-state derivation.
    if switched_account {
        if let Ok(mut guard) = LAST_ACCOUNT_CACHE.lock() {
            *guard = None;
        }
    }

    // Single-flight: concurrent callers wait here, then re-check the cache —
    // whoever fetched first has usually just filled it.
    let _flight = CLAUDE_FETCH_FLIGHT.lock();
    if let Ok(guard) = CLAUDE_CACHE.lock() {
        if let Some(ref entry) = *guard {
            if entry.cred_fp == cred_fp {
                let ttl_secs = if entry
                    .data
                    .limit_state
                    .as_ref()
                    .map(|s| s.prefers_fast_refresh())
                    .unwrap_or(false)
                {
                    CLAUDE_CACHE_TTL_SHORT_SECS
                } else {
                    CLAUDE_CACHE_TTL_SECS
                };
                if entry.fetched_at.elapsed().as_secs() < ttl_secs.min(CLAUDE_CACHE_MAX_STALE_SECS) {
                    return entry.data.clone();
                }
            }
        }
    }

    let mut result = fetch_claude_analytics_uncached();

    // A rate-limited cycle produces empty windows; caching it would blank the
    // popover bars for a full TTL. Graft the last good windows and keep the
    // previous cache entry so the next cycle retries (same pattern as Codex).
    let rate_limited = matches!(result.limit_state, Some(LimitState::RateLimited { .. }));
    if rate_limited && result.rate_limits.is_empty() {
        if let Ok(guard) = CLAUDE_CACHE.lock() {
            if let Some(ref prev) = *guard {
                if prev.cred_fp == cred_fp && !prev.data.rate_limits.is_empty() {
                    result.rate_limits = prev.data.rate_limits.clone();
                }
            }
        }
        return result;
    }

    // Cache successful results. A paused result is never cached: while paused
    // every cycle re-checks the logins (locally, no network), so the UI's
    // "next check" countdown is real.
    let paused = matches!(result.limit_state, Some(LimitState::Unauthenticated { .. }));
    if result.status.connected && !paused {
        if let Ok(mut guard) = CLAUDE_CACHE.lock() {
            *guard = Some(ClaudeCacheEntry {
                data: result.clone(),
                fetched_at: std::time::Instant::now(),
                cred_fp,
            });
        }
    }

    result
}

/// One pass of the /usage and /profile calls with a single token.
struct UsageProfileFetch {
    usage: Option<ClaudeUsageResponse>,
    profile: Option<ClaudeProfileResponse>,
    oauth429: Option<(Option<u64>, String)>,
    oauth401: Option<String>,
}

impl UsageProfileFetch {
    /// Anthropic refused the login itself (not just one endpoint).
    fn login_refused(&self) -> bool {
        self.oauth401.is_some() && self.usage.is_none() && self.profile.is_none()
    }
}

fn fetch_usage_and_profile(token: &str) -> UsageProfileFetch {
    let extra_headers = http::headers(&[("anthropic-beta", "oauth-2025-04-20")]);

    // Capture both 429 (rate-limited) and 401 (invalid creds) so the caller
    // can tell a refused login apart from plain rate limiting.
    let mut oauth429: Option<(Option<u64>, String)> = None;
    let mut oauth401: Option<String> = None;

    let mut usage: Option<ClaudeUsageResponse> = match http::authed_get(
        "https://api.anthropic.com/api/oauth/usage",
        token,
        Some(extra_headers.clone()),
    ) {
        Ok(u) => Some(u),
        Err(HttpCallError::RateLimited { retry_after_secs, body, .. }) => {
            oauth429 = Some((retry_after_secs, body));
            None
        }
        Err(HttpCallError::Unsuccessful { status: 401, body, .. }) => {
            oauth401 = Some(body);
            None
        }
        Err(_) => None,
    };

    // A burst 429 with a tiny Retry-After is transient (several local agents
    // share these endpoints): honor it once instead of surfacing a sticky
    // RateLimited state for a whole refresh cycle.
    if usage.is_none() {
        if let Some((Some(retry), _)) = oauth429 {
            if retry <= 5 {
                std::thread::sleep(std::time::Duration::from_secs(retry.clamp(1, 5)));
                match http::authed_get(
                    "https://api.anthropic.com/api/oauth/usage",
                    token,
                    Some(extra_headers.clone()),
                ) {
                    Ok(u) => {
                        usage = Some(u);
                        oauth429 = None;
                    }
                    Err(HttpCallError::RateLimited { retry_after_secs, body, .. }) => {
                        oauth429 = Some((retry_after_secs, body));
                    }
                    Err(HttpCallError::Unsuccessful { status: 401, body, .. }) => {
                        oauth401 = Some(body);
                    }
                    Err(_) => {}
                }
            }
        }
    }

    let profile: Option<ClaudeProfileResponse> = match http::authed_get::<ClaudeProfileResponse>(
        "https://api.anthropic.com/api/oauth/profile",
        token,
        Some(extra_headers),
    ) {
        Ok(p) => Some(p),
        Err(HttpCallError::Unsuccessful { status: 401, body, .. }) => {
            if oauth401.is_none() {
                oauth401 = Some(body);
            }
            None
        }
        Err(_) => None,
    };

    UsageProfileFetch { usage, profile, oauth429, oauth401 }
}

fn fetch_claude_analytics_uncached() -> ProviderAnalytics {
    let now = Utc::now().to_rfc3339();

    let (mut active_token, mut source) = match resolve_claude_login() {
        TokenResolution::Ready { token, source } => (token, source),
        TokenResolution::Paused(reason) => return paused_analytics(reason),
    };

    let mut fetched = fetch_usage_and_profile(&active_token);

    // Only a real 401 means the login was refused. An empty `five_hour`
    // window is normal (Enterprise plans have none) and must NOT trigger a
    // refresh: the old code refreshed on empty data, which could spend a
    // borrowed Claude Code ticket every cycle and log the CLI out.
    if fetched.login_refused() {
        handle_rejected_token(&active_token, source);
        match resolve_claude_login() {
            TokenResolution::Ready { token, source: next } if token != active_token => {
                active_token = token;
                source = next;
                fetched = fetch_usage_and_profile(&active_token);
            }
            TokenResolution::Ready { .. } => {}
            TokenResolution::Paused(reason) => return paused_analytics(reason),
        }
        if fetched.login_refused() {
            handle_rejected_token(&active_token, source);
            return paused_analytics(match resolve_claude_login() {
                TokenResolution::Paused(reason) => reason,
                // A third login exists; the next cycle will try it.
                TokenResolution::Ready { .. } => PausedReason::Rejected,
            });
        }
    }

    let method = source.method().to_string();
    let UsageProfileFetch { usage, profile, oauth429, mut oauth401 } = fetched;

    // Fetch /api/oauth/account; fall back to last successful snapshot when
    // it 429s (Anthropic throttles the account endpoint aggressively once
    // a token is out_of_credits).
    let mut account_raw: Option<serde_json::Value> = match http::authed_get::<serde_json::Value>(
        "https://api.anthropic.com/api/oauth/account",
        &active_token,
        Some(http::headers(&[("anthropic-beta", "oauth-2025-04-20")])),
    ) {
        Ok(v) => Some(v),
        Err(HttpCallError::Unsuccessful { status: 401, body, .. }) => {
            if oauth401.is_none() {
                oauth401 = Some(body);
            }
            None
        }
        Err(_) => None,
    };
    if let Some(ref fresh) = account_raw {
        if let Ok(mut guard) = LAST_ACCOUNT_CACHE.lock() {
            *guard = Some(AccountSnapshot {
                raw: fresh.clone(),
                fetched_at: std::time::Instant::now(),
            });
        }
    } else if oauth401.is_none() {
        // Stale account JSON must not mask HTTP 401 on live OAuth calls.
        if let Ok(guard) = LAST_ACCOUNT_CACHE.lock() {
            if let Some(ref snap) = *guard {
                if snap.fetched_at.elapsed().as_secs() < ACCOUNT_FALLBACK_TTL_SECS {
                    account_raw = Some(snap.raw.clone());
                }
            }
        }
    }
    let account: Option<claude_account::AccountResponse> = account_raw
        .as_ref()
        .and_then(|v| serde_json::from_value(v.clone()).ok());

    let show_internal = crate::commands::config::load_settings()
        .analytics
        .claude_experimental_features;

    // Build rate limits (modern limits[] first, legacy named fields fallback)
    let (rate_limits, rate_limit_meta) = usage
        .as_ref()
        .map(|u| build_rate_limits_with_meta(u, show_internal))
        .unwrap_or_else(|| (Vec::new(), serde_json::Value::Object(Default::default())));

    let had_oauth_401 = oauth401.is_some();
    // Classify plan before deriving limit state so we can suppress plan-irrelevant flags.
    let plan_tier = classify_plan(profile.as_ref().and_then(|p| p.organization.as_ref()));
    let limit_state =
        match derive_claude_limit_state(&usage, &profile, &account, &rate_limits, oauth429, oauth401, plan_tier) {
            // Raw API wording is not for users: swap in the plain-language
            // "paused" state with next steps and the next-check time.
            LimitState::Unauthenticated { .. } => paused_limit_state(PausedReason::Rejected),
            other => other,
        };

    if had_oauth_401 {
        if let Ok(mut guard) = CLAUDE_CACHE.lock() {
            *guard = None;
        }
    }

    // plan_tier already classified above (before derive_claude_limit_state).

    // Build credit usage.
    //   * Pro/Max: extra_usage is the on-demand overage meter (cents). Only
    //     surface it when explicitly enabled by the user.
    //   * Enterprise: extra_usage is the *primary* spend ledger. `monthly_limit`
    //     may be null (uncapped) and amounts are already denominated in dollars
    //     (`used_credits` represents whole dollars × 100, same units as Pro/Max).
    //     Surface it even when `is_enabled` isn't reported, so the UI has data.
    let credit_usage = usage.as_ref().and_then(|u| {
        let extra = u.extra_usage.as_ref()?;
        let enabled = extra.is_enabled.unwrap_or(false);
        if !enabled && !plan_tier.is_enterprise() {
            return None;
        }
        let used_dollars = extra.used_credits.unwrap_or(0.0) / 100.0;
        let limit_dollars = extra.monthly_limit.map(|l| l / 100.0);
        let remaining = match limit_dollars {
            Some(limit) => (limit - used_dollars).max(0.0),
            None => 0.0,
        };
        Some(CreditUsage {
            provider_id: "claude-code".into(),
            used: used_dollars,
            limit: limit_dollars,
            remaining,
            currency: extra.currency.clone().unwrap_or_else(|| "USD".into()),
            billing_cycle_end: None,
            plan_name: plan_tier.label().map(String::from),
        })
    });

    // Build extra data from profile
    let mut extra = HashMap::new();
    let (email, plan, org_name) = if let Some(ref p) = profile {
        let email = p.account.as_ref().and_then(|a| a.email.clone());
        let org = p.organization.as_ref();
        let plan = plan_tier.label().map(String::from).or_else(|| {
            org.and_then(|o| o.rate_limit_tier.clone())
                .or_else(|| org.and_then(|o| o.organization_type.clone()))
        });
        let org_name = org.and_then(|o| o.name.clone());
        let sub_status = org.and_then(|o| o.subscription_status.clone());

        if let Some(ref acct) = p.account {
            if let Some(true) = acct.has_claude_max {
                extra.insert("has_claude_max".into(), serde_json::Value::Bool(true));
            }
            if let Some(ref created) = acct.created_at {
                extra.insert("account_created_at".into(), serde_json::Value::String(created.clone()));
            }
        }
        if let Some(ref s) = sub_status {
            extra.insert("subscription_status".into(), serde_json::Value::String(s.clone()));
        }
        if let Some(ref tier) = org.and_then(|o| o.rate_limit_tier.clone()) {
            extra.insert("rate_limit_tier".into(), serde_json::Value::String(tier.clone()));
        }
        if let Some(ref otype) = org.and_then(|o| o.organization_type.clone()) {
            extra.insert("organization_type".into(), serde_json::Value::String(otype.clone()));
        }
        if let Some(ref seat) = org.and_then(|o| o.seat_tier.clone()) {
            extra.insert("seat_tier".into(), serde_json::Value::String(seat.clone()));
        }
        if let Some(ref billing) = org.and_then(|o| o.billing_type.clone()) {
            extra.insert("billing_type".into(), serde_json::Value::String(billing.clone()));
        }
        if let Some(eu_enabled) = org.and_then(|o| o.has_extra_usage_enabled) {
            extra.insert("has_extra_usage_enabled".into(), serde_json::Value::Bool(eu_enabled));
        }

        // Why extra usage is off (e.g. "out_of_credits"), so the UI can explain
        // the DISABLED badge instead of showing a bare dash.
        if let Some(ref u) = usage {
            if let Some(ref eu) = u.extra_usage {
                if let Some(ref reason) = eu.disabled_reason {
                    extra.insert("extra_usage_disabled_reason".into(), serde_json::json!(reason));
                }
                if let Some(ever) = eu.credits_ever_enabled {
                    extra.insert("extra_usage_credits_ever_enabled".into(), serde_json::Value::Bool(ever));
                }
            }

            // The `spend` block powers the "Usage credits" panel. Surface it
            // whenever a monthly limit exists, even if `enabled` is momentarily
            // false because the balance is depleted (out_of_credits).
            if let Some(ref sp) = u.spend {
                if let Some(used) = sp.used.as_ref().and_then(|m| m.to_major()) {
                    extra.insert("spend_used_usd".into(), serde_json::json!(used));
                }
                if let Some(limit) = sp.limit.as_ref().and_then(|m| m.to_major()) {
                    extra.insert("spend_limit_usd".into(), serde_json::json!(limit));
                }
                if let Some(balance) = sp.balance.as_ref().and_then(|m| m.to_major()) {
                    extra.insert("spend_balance_usd".into(), serde_json::json!(balance));
                }
                if let Some(pct) = sp.percent {
                    extra.insert("spend_percent".into(), serde_json::json!(pct));
                }
                if let Some(enabled) = sp.enabled {
                    extra.insert("spend_enabled".into(), serde_json::Value::Bool(enabled));
                }
                if let Some(ref reason) = sp.disabled_reason {
                    extra.insert("spend_disabled_reason".into(), serde_json::json!(reason));
                }
            }
        }

        // Enterprise-specific spend signals (used by tray / analytics page UI).
        if plan_tier.is_enterprise() {
            extra.insert("is_enterprise".into(), serde_json::Value::Bool(true));
            if let Some(ref u) = usage {
                if let Some(ref eu) = u.extra_usage {
                    let used = eu.used_credits.unwrap_or(0.0) / 100.0;
                    extra.insert(
                        "enterprise_used_usd".into(),
                        serde_json::json!(used),
                    );
                    if let Some(limit) = eu.monthly_limit {
                        extra.insert(
                            "enterprise_limit_usd".into(),
                            serde_json::json!(limit / 100.0),
                        );
                    }
                    if let Some(currency) = eu.currency.clone() {
                        extra.insert(
                            "enterprise_currency".into(),
                            serde_json::Value::String(currency),
                        );
                    }
                }
            }
        }

        (email, plan, org_name)
    } else {
        // Profile unavailable: fall back to the plan Claude Code recorded with
        // its login (read-only, same borrowed read as above).
        let plan = match read_cli_login() {
            CliLoginRead::Found(login) => login.subscription_type,
            _ => None,
        };
        (None, plan, None)
    };

    // Per-window severity + active flag, keyed by label (see build_rate_limits_with_meta).
    if rate_limit_meta.as_object().map(|m| !m.is_empty()).unwrap_or(false) {
        extra.insert("rate_limit_meta".into(), rate_limit_meta.clone());
    }

    // Stash the raw `/api/oauth/account` payload so the analytics page and
    // debug surfaces can see what the API actually returned.
    if let Some(ref raw) = account_raw {
        extra.insert("account_response".into(), raw.clone());
        if let Some(memberships) = raw.get("memberships") {
            extra.insert("account_memberships".into(), memberships.clone());
        }
    }

    // Enrich with today's local session stats
    enrich_with_today_stats(&mut extra);

    ProviderAnalytics {
        provider_id: "claude-code".into(),
        provider_name: "Claude Code".into(),
        status: ProviderStatus {
            provider_id: "claude-code".into(),
            provider_name: "Claude Code".into(),
            connected: true,
            connection_method: method,
            account_email: email,
            plan_name: plan,
            org_name,
            error: None,
        },
        rate_limits,
        credit_usage,
        token_counts: None,
        limit_state: Some(limit_state),
        extra,
        fetched_at: now,
    }
}

/// Token stats accumulator for a time window with model-aware cost tracking.
#[derive(Default, Clone)]
struct WindowStats {
    sessions: i64,
    messages: i64,
    input_tokens: i64,
    output_tokens: i64,
    cache_read: i64,
    cache_write: i64,
    // Model-aware running cost totals
    total_cost: f64,
    input_cost: f64,
    output_cost: f64,
    cache_read_cost: f64,
    cache_write_cost: f64,
}

impl WindowStats {
    fn total_tokens(&self) -> i64 {
        self.input_tokens + self.output_tokens + self.cache_read + self.cache_write
    }

    /// Add token usage with model-aware cost calculation
    fn add_usage(&mut self, model: Option<&str>, inp: i64, outp: i64, cr: i64, cw: i64, cw_1h: i64) {
        self.input_tokens += inp;
        self.output_tokens += outp;
        self.cache_read += cr;
        self.cache_write += cw;

        let c = crate::analytics::cost_engine::estimate_cost_components(
            model,
            &crate::analytics::cost_engine::TokensForCost {
                input: inp.max(0) as u64,
                output: outp.max(0) as u64,
                cache_read: cr.max(0) as u64,
                cache_write: cw.max(0) as u64,
            },
        );
        let premium = crate::analytics::cost_engine::cache_write_1h_premium(
            model,
            cw_1h.clamp(0, cw.max(0)) as u64,
        );
        self.input_cost += c.input;
        self.output_cost += c.output;
        self.cache_read_cost += c.cache_read;
        self.cache_write_cost += c.cache_write + premium;
        self.total_cost += c.total() + premium;
    }

    fn insert_to_extra(&self, prefix: &str, extra: &mut HashMap<String, serde_json::Value>) {
        if self.sessions == 0 { return; }
        extra.insert(format!("{}_sessions", prefix), serde_json::json!(self.sessions));
        extra.insert(format!("{}_messages", prefix), serde_json::json!(self.messages));
        extra.insert(format!("{}_tokens", prefix), serde_json::json!(self.total_tokens()));
        extra.insert(format!("{}_input_tokens", prefix), serde_json::json!(self.input_tokens));
        extra.insert(format!("{}_output_tokens", prefix), serde_json::json!(self.output_tokens));
        extra.insert(format!("{}_cache_read", prefix), serde_json::json!(self.cache_read));
        extra.insert(format!("{}_cache_write", prefix), serde_json::json!(self.cache_write));
        extra.insert(format!("{}_cost", prefix), serde_json::json!(self.total_cost));
        extra.insert(format!("{}_input_cost", prefix), serde_json::json!(self.input_cost));
        extra.insert(format!("{}_output_cost", prefix), serde_json::json!(self.output_cost));
        extra.insert(format!("{}_cache_read_cost", prefix), serde_json::json!(self.cache_read_cost));
        extra.insert(format!("{}_cache_write_cost", prefix), serde_json::json!(self.cache_write_cost));
    }
}

/// Start of the current **calendar day in IST** (Asia/Kolkata, UTC+5:30, no DST), as UTC.
/// Used for tray "Today" and analytics `today` range so midnight matches Indian Standard Time.
pub fn claude_calendar_day_start_ist_utc() -> chrono::DateTime<chrono::Utc> {
    use chrono::{TimeZone, Utc};
    let ist = chrono::FixedOffset::east_opt(5 * 3600 + 30 * 60).expect("IST offset");
    let now_ist = Utc::now().with_timezone(&ist);
    let naive_midnight = now_ist
        .date_naive()
        .and_hms_opt(0, 0, 0)
        .unwrap();
    ist.from_local_datetime(&naive_midnight)
        .single()
        .map(|dt| dt.with_timezone(&Utc))
        .unwrap_or_else(Utc::now)
}

/// Start of local calendar week (Monday 00:00) as file `modified` time floor.
/// JSONL files older than this are skipped in tray stats (`enrich_with_today_stats`) and must be
/// skipped when V2 aggregates the **`today`** (IST calendar day) window so totals match the menu bar.
pub fn projects_jsonl_tray_mtime_floor() -> std::time::SystemTime {
    use chrono::{Datelike, NaiveTime, TimeZone};
    let local_now = chrono::Local::now();
    let weekday = local_now.weekday().num_days_from_monday();
    let monday_naive = (local_now.date_naive() - chrono::Duration::days(weekday as i64))
        .and_time(NaiveTime::from_hms_opt(0, 0, 0).unwrap());
    chrono::Local
        .from_local_datetime(&monday_naive)
        .single()
        .map(|dt| {
            std::time::UNIX_EPOCH + std::time::Duration::from_secs(dt.timestamp() as u64)
        })
        .unwrap_or_else(|| {
            std::time::SystemTime::now() - std::time::Duration::from_secs(86400)
        })
}

/// Enrich extra with local JSONL stats for **today (IST)**, **this week**, and **all time**.
fn enrich_with_today_stats(extra: &mut HashMap<String, serde_json::Value>) {
    let claude_dir = match dirs::home_dir() {
        Some(h) => h.join(".claude").join("projects"),
        None => return,
    };
    if !claude_dir.exists() { return; }

    use chrono::{Datelike, NaiveTime, TimeZone};
    let local_now = chrono::Local::now();
    let utc_now = chrono::Utc::now();

    fn to_z_string(dt: chrono::DateTime<chrono::Utc>) -> String {
        dt.format("%Y-%m-%dT%H:%M:%S%.3fZ").to_string()
    }

    let cutoff_today = to_z_string(claude_calendar_day_start_ist_utc());

    let weekday = local_now.weekday().num_days_from_monday();
    let monday_naive = (local_now.date_naive() - chrono::Duration::days(weekday as i64))
        .and_time(NaiveTime::from_hms_opt(0, 0, 0).unwrap());
    let cutoff_week = chrono::Local.from_local_datetime(&monday_naive).single()
        .map(|dt| to_z_string(dt.with_timezone(&chrono::Utc)))
        .unwrap_or_else(|| to_z_string(utc_now - chrono::Duration::days(7)));

    let week_sys = projects_jsonl_tray_mtime_floor();

    let mut stats_today = WindowStats::default();
    let mut stats_week = WindowStats::default();
    let mut stats_all = WindowStats::default();

    let mut sessions_today = std::collections::HashSet::new();
    let mut sessions_week = std::collections::HashSet::new();
    let mut sessions_all = std::collections::HashSet::new();

    fn collect_jsonl_files(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
        if let Ok(entries) = std::fs::read_dir(dir) {
            for entry in entries.flatten() {
                let path = entry.path();
                if path.is_dir() {
                    collect_jsonl_files(&path, out);
                } else if path.extension().map_or(false, |e| e == "jsonl") {
                    out.push(path);
                }
            }
        }
    }

    let mut all_jsonl: Vec<std::path::PathBuf> = Vec::new();
    collect_jsonl_files(&claude_dir, &mut all_jsonl);

    for path in &all_jsonl {
        let modified_after_week = std::fs::metadata(path)
            .and_then(|m| m.modified())
            .map(|t| t >= week_sys)
            .unwrap_or(false);

        let file = match fs::File::open(path) {
            Ok(f) => f,
            Err(_) => continue,
        };
        let reader = std::io::BufReader::new(file);

        let file_id = path.to_string_lossy().to_string();
        // Per-file dedup: skip duplicate streaming chunks by (message.id, requestId)
        let mut seen_keys: std::collections::HashSet<String> = std::collections::HashSet::new();
        for line in io::BufRead::lines(reader).map_while(Result::ok) {
            let line = line.as_str();
            let ts_ref = {
                let needle1 = "\"timestamp\":\"";
                let needle2 = "\"timestamp\": \"";
                let start_and_len = line.find(needle1).map(|i| (i + needle1.len(), needle1.len()))
                    .or_else(|| line.find(needle2).map(|i| (i + needle2.len(), needle2.len())));
                if let Some((val_start, _)) = start_and_len {
                    let rest = &line[val_start..];
                    rest.find('"').map(|end| &line[val_start..val_start + end])
                } else {
                    None
                }
            };

            let ts_str = match ts_ref {
                Some(s) if !s.is_empty() => s,
                _ => continue,
            };

            let in_week = modified_after_week && ts_str >= cutoff_week.as_str();
            let in_today = modified_after_week && ts_str >= cutoff_today.as_str();

            let is_user = line.contains("\"type\":\"user\"") || line.contains("\"type\": \"user\"");
            let is_assistant = line.contains("\"type\":\"assistant\"") || line.contains("\"type\": \"assistant\"");

            if is_user || is_assistant {
                stats_all.messages += 1; sessions_all.insert(file_id.clone());
                if in_week { stats_week.messages += 1; sessions_week.insert(file_id.clone()); }
                if in_today { stats_today.messages += 1; sessions_today.insert(file_id.clone()); }
            }

            if line.contains("\"usage\"") {
                if let Ok(val) = serde_json::from_str::<serde_json::Value>(line) {
                    // Deduplicate streaming chunks by (message.id, requestId)
                    let msg = val.get("message");
                    let message_id = msg.and_then(|m| m.get("id")).and_then(|v| v.as_str());
                    let request_id = val.get("requestId").and_then(|v| v.as_str());
                    if let (Some(mid), Some(rid)) = (message_id, request_id) {
                        let key = format!("{}:{}", mid, rid);
                        if seen_keys.contains(&key) {
                            continue;
                        }
                        seen_keys.insert(key);
                    }

                    let usage = msg.and_then(|m| m.get("usage"))
                        .or_else(|| val.get("usage"));
                    let model_str = msg.and_then(|m| m.get("model")).and_then(|v| v.as_str());

                    if let Some(usage) = usage {
                        let inp = usage.get("input_tokens").and_then(|v| v.as_i64()).unwrap_or(0);
                        let outp = usage.get("output_tokens").and_then(|v| v.as_i64()).unwrap_or(0);
                        let cr = usage.get("cache_read_input_tokens").and_then(|v| v.as_i64()).unwrap_or(0);
                        let cw = usage.get("cache_creation_input_tokens").and_then(|v| v.as_i64()).unwrap_or(0);
                        let cw_1h = usage
                            .get("cache_creation")
                            .and_then(|c| c.get("ephemeral_1h_input_tokens"))
                            .and_then(|v| v.as_i64())
                            .unwrap_or(0)
                            .min(cw);

                        stats_all.add_usage(model_str, inp, outp, cr, cw, cw_1h);
                        if in_week { stats_week.add_usage(model_str, inp, outp, cr, cw, cw_1h); }
                        if in_today { stats_today.add_usage(model_str, inp, outp, cr, cw, cw_1h); }
                    }
                }
            }
        }
    }

    stats_today.sessions = sessions_today.len() as i64;
    stats_week.sessions = sessions_week.len() as i64;
    stats_all.sessions = sessions_all.len() as i64;

    stats_today.insert_to_extra("start_today", extra);
    stats_week.insert_to_extra("this_week", extra);
    stats_all.insert_to_extra("all_time", extra);
}

/// Fetch the full account data from /api/oauth/account (silent only).
pub fn fetch_claude_account() -> Result<serde_json::Value, String> {
    let token = match resolve_claude_login() {
        TokenResolution::Ready { token, .. } => token,
        TokenResolution::Paused(reason) => return Err(reason.message().into()),
    };
    let extra_headers = http::headers(&[("anthropic-beta", "oauth-2025-04-20")]);
    http::authed_get::<serde_json::Value>(
        "https://api.anthropic.com/api/oauth/account",
        &token,
        Some(extra_headers),
    )
    .map_err(String::from)
}

/// Is any Claude login available? No API calls and no dialogs; it may refresh
/// AgentHarbor's own sign-in. A paused login still counts as connected so the
/// UI explains the next step instead of showing the first-run connect screen.
pub fn check_connection() -> ProviderStatus {
    let (connected, method, error) = match resolve_claude_login() {
        TokenResolution::Ready { source, .. } => (true, source.method().to_string(), None),
        TokenResolution::Paused(PausedReason::NotSetUp) => (
            false,
            "none".to_string(),
            Some(PausedReason::NotSetUp.message().to_string()),
        ),
        TokenResolution::Paused(_) => (true, "paused".to_string(), None),
    };
    ProviderStatus {
        provider_id: "claude-code".into(),
        provider_name: "Claude Code".into(),
        connected,
        connection_method: method,
        account_email: None,
        plan_name: None,
        org_name: None,
        error,
    }
}

#[cfg(test)]
mod derive_limit_state_tests {
    use super::*;
    use crate::analytics::claude_account::AccountResponse;

    fn rl(label: &str, used: f64, rem: f64) -> RateLimitWindow {
        RateLimitWindow {
            provider_id: "claude-code".into(),
            label: label.into(),
            used_percent: used,
            remaining_percent: rem,
            resets_at: None,
            resets_in_seconds: None,
            window_seconds: None,
        }
    }

    #[test]
    fn api_disabled_wins_over_usage() {
        let profile: ClaudeProfileResponse = serde_json::from_value(serde_json::json!({
            "organization": { "uuid": "org-1", "name": "Acme" }
        }))
        .unwrap();
        let account: AccountResponse = serde_json::from_value(serde_json::json!({
            "memberships": [{
                "organization": {
                    "uuid": "org-1",
                    "name": "Acme",
                    "api_disabled_reason": "out_of_credits"
                }
            }]
        }))
        .unwrap();
        let limits = vec![rl("Session (5h)", 50.0, 50.0)];
        // out_of_credits is only surfaced for Enterprise plans
        let s = derive_claude_limit_state(
            &None,
            &Some(profile),
            &Some(account),
            &limits,
            None,
            None,
            PlanTier::Enterprise,
        );
        assert!(matches!(
            s,
            LimitState::ApiDisabled { ref reason, .. } if reason == "out_of_credits"
        ));
    }

    #[test]
    fn oauth_429_maps_to_rate_limited() {
        let profile: ClaudeProfileResponse = serde_json::from_value(serde_json::json!({
            "organization": { "uuid": "org-1", "name": "Acme", "subscription_status": "active" }
        }))
        .unwrap();
        let s = derive_claude_limit_state(
            &None,
            &Some(profile),
            &None,
            &[],
            Some((Some(120), "too many requests".into())),
            None,
            PlanTier::Pro,
        );
        assert!(matches!(
            s,
            LimitState::RateLimited {
                retry_after_secs: Some(120),
                ..
            }
        ));
    }

    #[test]
    fn reached_when_window_at_100() {
        let profile: ClaudeProfileResponse = serde_json::from_value(serde_json::json!({
            "organization": { "uuid": "org-1", "name": "Acme", "subscription_status": "active" }
        }))
        .unwrap();
        let limits = vec![rl("Session (5h)", 100.0, 0.0)];
        let s = derive_claude_limit_state(&None, &Some(profile), &None, &limits, None, None, PlanTier::Pro);
        assert!(matches!(
            s,
            LimitState::Reached { used_pct, .. } if (used_pct - 100.0).abs() < 1e-5
        ));
    }

    #[test]
    fn approaching_over_80() {
        let profile: ClaudeProfileResponse = serde_json::from_value(serde_json::json!({
            "organization": { "uuid": "org-1", "name": "Acme", "subscription_status": "active" }
        }))
        .unwrap();
        let limits = vec![rl("Weekly", 87.0, 13.0)];
        let s = derive_claude_limit_state(&None, &Some(profile), &None, &limits, None, None, PlanTier::Pro);
        assert!(matches!(
            s,
            LimitState::Approaching { worst_pct, .. } if (worst_pct - 87.0).abs() < 1e-5
        ));
    }

    #[test]
    fn subscription_past_due() {
        let profile: ClaudeProfileResponse = serde_json::from_value(serde_json::json!({
            "organization": {
                "uuid": "org-1",
                "name": "Acme",
                "subscription_status": "past_due"
            }
        }))
        .unwrap();
        let s = derive_claude_limit_state(&None, &Some(profile), &None, &[], None, None, PlanTier::Pro);
        assert!(matches!(
            s,
            LimitState::SubscriptionIssue { ref status, .. } if status == "past_due"
        ));
    }

    #[test]
    fn store_billed_canceled_subscription_is_not_an_issue() {
        // Google Play-billed Max plan: Anthropic reports the Stripe-side
        // subscription_status as "canceled" while the plan is active.
        let profile: ClaudeProfileResponse = serde_json::from_value(serde_json::json!({
            "account": { "has_claude_max": true },
            "organization": {
                "uuid": "org-1",
                "name": "abhi's Organization",
                "organization_type": "claude_max",
                "billing_type": "google_play_subscription",
                "rate_limit_tier": "default_claude_max_5x",
                "subscription_status": "canceled"
            }
        }))
        .unwrap();
        let s = derive_claude_limit_state(&None, &Some(profile), &None, &[], None, None, PlanTier::Max);
        assert!(matches!(s, LimitState::Healthy));
    }

    #[test]
    fn stripe_billed_canceled_subscription_still_flags() {
        let profile: ClaudeProfileResponse = serde_json::from_value(serde_json::json!({
            "organization": {
                "uuid": "org-1",
                "name": "Acme",
                "billing_type": "stripe_subscription",
                "subscription_status": "canceled"
            }
        }))
        .unwrap();
        let s = derive_claude_limit_state(&None, &Some(profile), &None, &[], None, None, PlanTier::Pro);
        assert!(matches!(
            s,
            LimitState::SubscriptionIssue { ref status, .. } if status == "canceled"
        ));
    }

    #[test]
    fn modern_limits_array_builds_scoped_windows() {
        // Live response shape (2026-08): legacy seven_day_* null, windows in limits[]
        let usage: ClaudeUsageResponse = serde_json::from_value(serde_json::json!({
            "five_hour": { "utilization": 39.0, "resets_at": "2026-08-02T15:50:00Z" },
            "seven_day": { "utilization": 38.0, "resets_at": "2026-08-06T00:00:00Z" },
            "seven_day_opus": null,
            "seven_day_sonnet": null,
            "limits": [
                { "kind": "session", "group": "session", "percent": 39, "severity": "normal",
                  "resets_at": "2026-08-02T15:50:00Z", "scope": null, "is_active": false },
                { "kind": "weekly_all", "group": "weekly", "percent": 38,
                  "resets_at": "2026-08-06T00:00:00Z", "scope": null },
                { "kind": "weekly_scoped", "group": "weekly", "percent": 57,
                  "resets_at": "2026-08-05T23:59:59Z",
                  "scope": { "model": { "id": null, "display_name": "Fable" }, "surface": null },
                  "is_active": true },
                { "kind": "mystery_experiment", "percent": 12 }
            ]
        }))
        .unwrap();
        let windows = build_rate_limits(&usage, false);
        let labels: Vec<&str> = windows.iter().map(|w| w.label.as_str()).collect();
        assert_eq!(labels, vec!["Session (5h)", "Weekly (All)", "Fable (7d)"]);
        assert!((windows[2].used_percent - 57.0).abs() < 1e-6);
        assert_eq!(windows[2].window_seconds, Some(604800));
    }

    #[test]
    fn legacy_named_fields_build_windows_when_limits_absent() {
        let usage: ClaudeUsageResponse = serde_json::from_value(serde_json::json!({
            "five_hour": { "utilization": 42.0, "resets_at": "2026-08-02T15:50:00Z" },
            "seven_day": { "utilization": 18.0, "resets_at": "2026-08-06T00:00:00Z" },
            "seven_day_opus": { "utilization": 61.0, "resets_at": "2026-08-06T00:00:00Z" }
        }))
        .unwrap();
        let windows = build_rate_limits(&usage, false);
        let labels: Vec<&str> = windows.iter().map(|w| w.label.as_str()).collect();
        assert_eq!(labels, vec!["Session (5h)", "Weekly (All)", "Opus (7d)"]);
    }

    #[test]
    fn unauthenticated_when_all_endpoints_401() {
        let body = r#"{"type":"error","error":{"type":"authentication_error","message":"Invalid authentication credentials"}}"#;
        let s = derive_claude_limit_state(
            &None,
            &None,
            &None,
            &[],
            Some((Some(60), "rate limited".into())),
            Some(body.to_string()),
            PlanTier::Unknown,
        );
        assert!(matches!(
            s,
            LimitState::Unauthenticated { ref message, .. } if message.contains("Invalid authentication credentials")
        ));
    }

    #[test]
    fn unauthenticated_401_still_triggers_with_stale_account_snapshot() {
        let body = r#"{"type":"error","error":{"type":"authentication_error","message":"Invalid authentication credentials"}}"#;
        let account: claude_account::AccountResponse =
            serde_json::from_value(serde_json::json!({ "memberships": [] })).unwrap();
        let s = derive_claude_limit_state(
            &None,
            &None,
            &Some(account),
            &[],
            None,
            Some(body.to_string()),
            PlanTier::Unknown,
        );
        assert!(matches!(s, LimitState::Unauthenticated { .. }));
    }

    #[test]
    fn out_of_credits_suppressed_for_pro_plan() {
        let profile: ClaudeProfileResponse = serde_json::from_value(serde_json::json!({
            "organization": { "uuid": "org-1", "name": "Acme Pro", "subscription_status": "active" }
        }))
        .unwrap();
        let account: claude_account::AccountResponse = serde_json::from_value(serde_json::json!({
            "memberships": [{
                "organization": {
                    "uuid": "org-1",
                    "name": "Acme Pro",
                    "api_disabled_reason": "out_of_credits"
                }
            }]
        }))
        .unwrap();
        let limits = vec![rl("Session (5h)", 50.0, 50.0)];
        // Pro plan — out_of_credits must be silenced
        let s = derive_claude_limit_state(
            &None,
            &Some(profile),
            &Some(account),
            &limits,
            None,
            None,
            PlanTier::Pro,
        );
        // Should fall through to Approaching (50% session usage), not ApiDisabled
        assert!(
            !matches!(s, LimitState::ApiDisabled { .. }),
            "out_of_credits must not show for Pro plans, got: {s:?}"
        );
    }
}

/// Pure helpers of the login logic. Nothing here touches the real token file
/// or the Keychain.
#[cfg(test)]
mod auth_tests {
    use super::*;

    #[test]
    fn parses_claude_code_wrapper_and_ignores_mcp_tokens() {
        let raw = r#"{
            "claudeAiOauth": {"accessToken":"at-1","refreshToken":"rt-1","expiresAt":1900000000000,"subscriptionType":"team"},
            "mcpOAuth": {"srv|1": {"accessToken":"mcp-secret"}}
        }"#;
        let login = parse_cli_login(raw).expect("wrapper should parse");
        assert_eq!(login.access_token, "at-1");
        assert_eq!(login.expires_at_ms, Some(1_900_000_000_000));
        assert_eq!(login.subscription_type.as_deref(), Some("team"));
    }

    #[test]
    fn parses_bare_object_and_hex_encoded_secret() {
        let bare = r#"{"accessToken":"at-2","expiresAt":5}"#;
        assert_eq!(parse_cli_login(bare).unwrap().access_token, "at-2");

        let hex: String = bare.bytes().map(|b| format!("{b:02x}")).collect();
        assert_eq!(parse_cli_login(&hex).unwrap().access_token, "at-2");
    }

    #[test]
    fn mcp_only_credentials_file_is_not_a_claude_login() {
        // The real ~/.claude/.credentials.json on macOS can hold only MCP
        // tokens; it must never be mistaken for a Claude login.
        let raw = r#"{"mcpOAuth":{"srv|1":{"accessToken":"mcp-secret"}}}"#;
        assert!(parse_cli_login(raw).is_none());
        assert!(parse_cli_login("").is_none());
        assert!(parse_cli_login(r#"{"claudeAiOauth":{"accessToken":""}}"#).is_none());
    }

    #[test]
    fn decode_hex_rejects_non_hex() {
        assert_eq!(decode_hex("6869").as_deref(), Some("hi"));
        assert!(decode_hex("abc").is_none()); // odd length
        assert!(decode_hex("zz").is_none());
        assert!(decode_hex("").is_none());
    }

    #[test]
    fn expiry_uses_safety_margin() {
        let now = now_ms();
        assert!(is_expired(Some(now - 1)));
        // Inside the 5-minute margin counts as expired already.
        assert!(is_expired(Some(now + TOKEN_EXPIRY_MARGIN_MS - 1_000)));
        assert!(!is_expired(Some(now + TOKEN_EXPIRY_MARGIN_MS + 60_000)));
        // Unknown expiry: try the token.
        assert!(!is_expired(None));
    }

    #[test]
    fn paused_state_carries_copy_reason_and_next_check() {
        let state = paused_limit_state(PausedReason::CliIdle);
        let LimitState::Unauthenticated { message, title, reason, next_check_at } = state else {
            panic!("expected Unauthenticated");
        };
        assert_eq!(reason.as_deref(), Some("cli_idle"));
        assert_eq!(title.as_deref(), Some("Claude usage is paused"));
        assert!(message.contains("Open Claude Code"));
        let next = chrono::DateTime::parse_from_rfc3339(&next_check_at.unwrap()).unwrap();
        let secs = (next.with_timezone(&Utc) - Utc::now()).num_seconds();
        assert!((PAUSED_RECHECK_SECS - 5..=PAUSED_RECHECK_SECS).contains(&secs), "{secs}");
    }

    #[test]
    fn not_set_up_is_reported_as_disconnected_without_banner() {
        let a = paused_analytics(PausedReason::NotSetUp);
        assert!(!a.status.connected);
        assert!(a.limit_state.is_none());
        assert!(a.status.error.is_some());

        let b = paused_analytics(PausedReason::SignInExpired);
        assert!(b.status.connected, "a paused login should show the banner, not the connect screen");
        assert!(matches!(b.limit_state, Some(LimitState::Unauthenticated { .. })));
    }

    #[test]
    fn user_copy_is_plain_and_unique() {
        let all = [
            PausedReason::CliIdle,
            PausedReason::SignInExpired,
            PausedReason::Rejected,
            PausedReason::Offline,
            PausedReason::NotSetUp,
        ];
        let mut codes = std::collections::HashSet::new();
        for r in all {
            assert!(codes.insert(r.code()), "duplicate code {}", r.code());
            for text in [r.title(), r.message()] {
                assert!(!text.contains('\u{2014}'), "em dash in {:?}", r);
                for jargon in ["OAuth", "token", "401", "Keychain", "credential"] {
                    assert!(!text.contains(jargon), "jargon {jargon:?} in {:?}", r);
                }
            }
        }
    }
}
