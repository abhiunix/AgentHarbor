//! Provider token storage (analytics OAuth tokens, API keys, refresh tokens).
//!
//! All tokens live in ONE encrypted file in the app data dir,
//! `provider-tokens.enc.json`, sealed with AES-256-GCM (which both hides the
//! data and detects any tampering). The 256-bit key is random, created once,
//! and kept in the OS keychain as a single item ("AgentHarbor Safe Storage").
//! The file is useless without the user's login keychain, and the app reads
//! the keychain once per launch. This is the same pattern Chrome, VS Code and
//! Claude Desktop use. One keychain item per token was avoided on purpose:
//! unsigned or re-built dev binaries get a password prompt per item.
//!
//! Older versions wrote `provider-tokens.json` in plain text and copied every
//! token into the keychain as a "backup" that also showed up (revealable) in
//! the Secrets Manager. On first load the plain-text file is encrypted and
//! deleted, and those backups are removed from the Secrets Manager list.

use base64::{engine::general_purpose::STANDARD as B64, Engine as _};
use ring::aead::{Aad, LessSafeKey, Nonce, UnboundKey, AES_256_GCM, NONCE_LEN};
use ring::rand::{SecureRandom, SystemRandom};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;
use std::sync::Mutex;

const PREFIX: &str = "analytics";

/// Single keychain item that holds the file key (base64 of 32 random bytes).
/// Deliberately outside the Secrets Manager service so it is never listed,
/// revealed or deleted from the UI.
const KEYCHAIN_SERVICE: &str = "AgentHarbor Safe Storage";
const KEYCHAIN_ACCOUNT: &str = "provider-token-key";

const ENVELOPE_VERSION: u32 = 1;
const ALGORITHM: &str = "AES-256-GCM";
/// Binds the ciphertext to this file's purpose, so it cannot be swapped with
/// another blob sealed under the same key.
const AAD: &[u8] = b"agentharbor/provider-tokens/v1";

type Key = [u8; 32];

fn encrypted_path() -> PathBuf {
    crate::utils::paths::app_data_dir().join("provider-tokens.enc.json")
}

/// Plain-text file written by older versions. Only ever read for migration.
fn legacy_plaintext_path() -> PathBuf {
    crate::utils::paths::app_data_dir().join("provider-tokens.json")
}

// ── Encryption (pure, unit-tested) ──────────────────────────────────────────

/// On-disk format. Everything except `ciphertext` is public metadata.
#[derive(Serialize, Deserialize, Debug, Clone)]
struct Envelope {
    version: u32,
    algorithm: String,
    /// Base64 of a fresh random 96-bit nonce (new for every write).
    nonce: String,
    /// Base64 of the encrypted JSON map plus the 16-byte GCM tag.
    ciphertext: String,
}

fn aead_key(key: &Key) -> Result<LessSafeKey, String> {
    UnboundKey::new(&AES_256_GCM, key)
        .map(LessSafeKey::new)
        .map_err(|_| "invalid encryption key".to_string())
}

fn seal(key: &Key, plaintext: &[u8]) -> Result<Envelope, String> {
    let mut nonce_bytes = [0u8; NONCE_LEN];
    SystemRandom::new()
        .fill(&mut nonce_bytes)
        .map_err(|_| "could not generate a nonce".to_string())?;
    let mut in_out = plaintext.to_vec();
    aead_key(key)?
        .seal_in_place_append_tag(
            Nonce::assume_unique_for_key(nonce_bytes),
            Aad::from(AAD),
            &mut in_out,
        )
        .map_err(|_| "encryption failed".to_string())?;
    Ok(Envelope {
        version: ENVELOPE_VERSION,
        algorithm: ALGORITHM.to_string(),
        nonce: B64.encode(nonce_bytes),
        ciphertext: B64.encode(in_out),
    })
}

/// Decrypt and authenticate. Fails on a wrong key or any modified byte.
fn open(key: &Key, envelope: &Envelope) -> Result<Vec<u8>, String> {
    if envelope.version != ENVELOPE_VERSION || envelope.algorithm != ALGORITHM {
        return Err("unsupported token file format".into());
    }
    let nonce: [u8; NONCE_LEN] = B64
        .decode(&envelope.nonce)
        .ok()
        .and_then(|n| n.try_into().ok())
        .ok_or_else(|| "bad nonce".to_string())?;
    let mut in_out = B64
        .decode(&envelope.ciphertext)
        .map_err(|_| "bad ciphertext".to_string())?;
    let plain = aead_key(key)?
        .open_in_place(Nonce::assume_unique_for_key(nonce), Aad::from(AAD), &mut in_out)
        .map_err(|_| "token file could not be decrypted".to_string())?;
    Ok(plain.to_vec())
}

fn decode_key(b64: &str) -> Option<Key> {
    B64.decode(b64.trim()).ok().and_then(|k| k.try_into().ok())
}

// ── Key management ──────────────────────────────────────────────────────────

#[derive(Clone)]
enum KeyState {
    Ready(Key),
    /// The keychain refused or failed. Tokens work in memory for this launch
    /// only; nothing is written to disk, and the encrypted file is left alone.
    Unavailable,
}

fn load_or_create_key() -> KeyState {
    let Ok(entry) = keyring::Entry::new(KEYCHAIN_SERVICE, KEYCHAIN_ACCOUNT) else {
        return KeyState::Unavailable;
    };
    match entry.get_password() {
        Ok(b64) => decode_key(&b64).map(KeyState::Ready).unwrap_or_else(|| {
            // Never overwrite a key we cannot read: that would destroy the file.
            eprintln!("[token_store] keychain key is malformed; tokens stay in memory this launch");
            KeyState::Unavailable
        }),
        Err(keyring::Error::NoEntry) => {
            let mut key: Key = [0u8; 32];
            if SystemRandom::new().fill(&mut key).is_err() {
                return KeyState::Unavailable;
            }
            match entry.set_password(&B64.encode(key)) {
                Ok(()) => KeyState::Ready(key),
                Err(_) => KeyState::Unavailable,
            }
        }
        Err(_) => {
            eprintln!("[token_store] keychain access was refused; tokens stay in memory this launch");
            KeyState::Unavailable
        }
    }
}

// ── Store ───────────────────────────────────────────────────────────────────

struct Store {
    key: KeyState,
    tokens: HashMap<String, String>,
}

lazy_static::lazy_static! {
    /// Loaded on first use. The lock is held across read-modify-write so two
    /// concurrent updates can never overwrite each other.
    static ref STORE: Mutex<Option<Store>> = Mutex::new(None);
}

fn read_encrypted(key: &Key) -> HashMap<String, String> {
    let path = encrypted_path();
    if !path.exists() {
        return HashMap::new();
    }
    let parsed = fs::read_to_string(&path)
        .map_err(|e| e.to_string())
        .and_then(|s| serde_json::from_str::<Envelope>(&s).map_err(|e| e.to_string()))
        .and_then(|env| open(key, &env))
        .and_then(|plain| serde_json::from_slice(&plain).map_err(|e| e.to_string()));
    match parsed {
        Ok(map) => map,
        Err(_) => {
            // Usually the keychain key was deleted and a new one made. The old
            // tokens are unrecoverable; providers ask the user to reconnect.
            eprintln!("[token_store] stored provider tokens could not be decrypted; starting empty");
            HashMap::new()
        }
    }
}

fn read_legacy_plaintext() -> HashMap<String, String> {
    let path = legacy_plaintext_path();
    if !path.exists() {
        return HashMap::new();
    }
    fs::read_to_string(&path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

fn persist(store: &Store) -> Result<(), String> {
    let KeyState::Ready(ref key) = store.key else {
        // Memory-only launch: never fall back to writing plain text.
        return Ok(());
    };
    let plain = serde_json::to_vec(&store.tokens).map_err(|e| e.to_string())?;
    let envelope = seal(key, &plain)?;
    let json = serde_json::to_string_pretty(&envelope).map_err(|e| e.to_string())?;
    let path = encrypted_path();
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    crate::utils::paths::atomic_write_str(&path, &json)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(&path, fs::Permissions::from_mode(0o600));
    }
    Ok(())
}

fn load_store() -> Store {
    let key = load_or_create_key();
    let mut tokens = match key {
        KeyState::Ready(ref k) => read_encrypted(k),
        KeyState::Unavailable => HashMap::new(),
    };

    // Migrate the plain-text file from older versions.
    let legacy = read_legacy_plaintext();
    let had_legacy = !legacy.is_empty() || legacy_plaintext_path().exists();
    for (k, v) in legacy {
        tokens.entry(k).or_insert(v);
    }
    let store = Store { key, tokens };
    if had_legacy && matches!(store.key, KeyState::Ready(_)) && persist(&store).is_ok() {
        // Only delete once the encrypted copy is safely on disk.
        let _ = fs::remove_file(legacy_plaintext_path());
    }

    // Older versions also listed every token in the Secrets Manager.
    let _ = crate::utils::keychain::unlist_secrets_with_prefix(&format!("{PREFIX}:"));
    store
}

fn with_store<R>(f: impl FnOnce(&mut Store) -> R) -> R {
    let mut guard = STORE.lock().unwrap_or_else(|e| e.into_inner());
    let store = guard.get_or_insert_with(load_store);
    f(store)
}

fn provider_key(provider_id: &str, key_type: &str) -> String {
    format!("{}:{}:{}", PREFIX, provider_id, key_type)
}

// ── Public API (unchanged signatures) ───────────────────────────────────────

/// Store a token for a provider (encrypted on disk, no keychain prompt).
pub fn store_provider_token(provider_id: &str, key_type: &str, value: &str) -> Result<(), String> {
    let key = provider_key(provider_id, key_type);
    with_store(|store| {
        if store.tokens.get(&key).map(String::as_str) == Some(value) {
            return Ok(());
        }
        store.tokens.insert(key, value.to_string());
        persist(store)
    })
}

/// Retrieve a token for a provider.
pub fn get_provider_token(provider_id: &str, key_type: &str) -> Result<Option<String>, String> {
    let key = provider_key(provider_id, key_type);
    Ok(with_store(|store| {
        store.tokens.get(&key).filter(|v| !v.is_empty()).cloned()
    }))
}

/// Delete a provider's stored token.
pub fn delete_provider_token(provider_id: &str, key_type: &str) -> Result<(), String> {
    let key = provider_key(provider_id, key_type);
    with_store(|store| {
        if store.tokens.remove(&key).is_some() {
            persist(store)
        } else {
            Ok(())
        }
    })
}

/// Check if a provider has a stored token.
pub fn has_provider_token(provider_id: &str, key_type: &str) -> bool {
    matches!(get_provider_token(provider_id, key_type), Ok(Some(_)))
}

/// List all analytics-related keys.
pub fn list_provider_tokens() -> Vec<String> {
    with_store(|store| {
        store
            .tokens
            .keys()
            .filter(|k| k.starts_with(PREFIX))
            .cloned()
            .collect()
    })
}

// ── Tests (pure crypto only: no keychain, no app data dir) ──────────────────

#[cfg(test)]
mod tests {
    use super::*;

    fn test_key(byte: u8) -> Key {
        [byte; 32]
    }

    #[test]
    fn round_trip() {
        let key = test_key(7);
        let plain = br#"{"analytics:cursor:access-token":"secret-value"}"#;
        let env = seal(&key, plain).unwrap();
        assert_eq!(open(&key, &env).unwrap(), plain);
    }

    #[test]
    fn file_contents_do_not_reveal_the_token() {
        let env = seal(&test_key(1), br#"{"k":"super-secret-token"}"#).unwrap();
        let on_disk = serde_json::to_string(&env).unwrap();
        assert!(!on_disk.contains("super-secret-token"));
    }

    #[test]
    fn wrong_key_is_rejected() {
        let env = seal(&test_key(1), b"{}").unwrap();
        assert!(open(&test_key(2), &env).is_err());
    }

    #[test]
    fn tampering_is_detected() {
        let key = test_key(3);
        let mut env = seal(&key, br#"{"k":"v"}"#).unwrap();
        let mut bytes = B64.decode(&env.ciphertext).unwrap();
        bytes[0] ^= 0x01;
        env.ciphertext = B64.encode(bytes);
        assert!(open(&key, &env).is_err());
    }

    #[test]
    fn every_write_uses_a_fresh_nonce() {
        let key = test_key(4);
        let a = seal(&key, b"same").unwrap();
        let b = seal(&key, b"same").unwrap();
        assert_ne!(a.nonce, b.nonce);
        assert_ne!(a.ciphertext, b.ciphertext);
    }

    #[test]
    fn unknown_format_is_rejected() {
        let key = test_key(5);
        let mut env = seal(&key, b"{}").unwrap();
        env.version = 99;
        assert!(open(&key, &env).is_err());
        let mut env = seal(&key, b"{}").unwrap();
        env.algorithm = "none".into();
        assert!(open(&key, &env).is_err());
    }

    #[test]
    fn key_decoding_requires_exactly_32_bytes() {
        assert!(decode_key(&B64.encode([9u8; 32])).is_some());
        assert!(decode_key(&B64.encode([9u8; 16])).is_none());
        assert!(decode_key("not base64!").is_none());
    }
}
