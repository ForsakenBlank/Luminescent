//! The vault's crypto, parameter for parameter what `modules/vault_store.py` does, so every vault the Python app
//! made opens here and every vault made here opens there: PBKDF2-HMAC-SHA256 with 480 000 rounds, AES-256-GCM
//! with a random 12-byte nonce in front of the ciphertext and tag, and the same AAD strings.

use aes_gcm::aead::{Aead, KeyInit, Payload};
use aes_gcm::{Aes256Gcm, Nonce};
use sha2::{Digest, Sha256};
use zeroize::Zeroizing;

use crate::VaultError;

pub const PBKDF2_ROUNDS: u32 = 480_000;

/// The smallest sealed blob: a nonce and a tag around nothing.
const SEALED_MIN: usize = 12 + 16;

/// A 32-byte key, wiped from memory when dropped.
pub type Key = Zeroizing<[u8; 32]>;

pub fn derive_key(password: &str, salt: &[u8]) -> Key {
    let mut key = Zeroizing::new([0u8; 32]);
    pbkdf2::pbkdf2_hmac::<Sha256>(password.as_bytes(), salt, PBKDF2_ROUNDS, key.as_mut());
    key
}

pub fn random_bytes<const N: usize>() -> [u8; N] {
    let mut out = [0u8; N];
    // the OS's random source failing leaves nothing safe to do: no key may ever come from anything weaker
    getrandom::fill(&mut out).expect("the system's random number source works");
    out
}

pub fn random_key() -> Key {
    Zeroizing::new(random_bytes::<32>())
}

/// `secrets.token_hex(n)`: `n` random bytes as lower-case hex.
pub fn random_hex(n: usize) -> String {
    let mut bytes = vec![0u8; n];
    getrandom::fill(&mut bytes).expect("the system's random number source works");
    hex(&bytes)
}

pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// How much longer sealed data is than what is in it: the nonce and the tag.
pub const OVERHEAD: u64 = 12 + 16;

pub fn seal(key: &[u8; 32], data: &[u8], aad: &[u8]) -> Vec<u8> {
    seal_with_nonce(key, &random_bytes::<12>(), data, aad)
}

/// Sealing with a given nonce, for tests that compare bytes with the Python app's. Never reuse a nonce with a key.
pub fn seal_with_nonce(key: &[u8; 32], nonce: &[u8; 12], data: &[u8], aad: &[u8]) -> Vec<u8> {
    let cipher = Aes256Gcm::new(key.into());
    let sealed = cipher
        .encrypt(Nonce::from_slice(nonce), Payload { msg: data, aad })
        .expect("AES-GCM only fails to seal inputs over 64 GiB");
    let mut out = Vec::with_capacity(12 + sealed.len());
    out.extend_from_slice(nonce);
    out.extend_from_slice(&sealed);
    out
}

pub fn open(key: &[u8; 32], blob: &[u8], aad: &[u8]) -> Result<Vec<u8>, VaultError> {
    if blob.len() < SEALED_MIN {
        return Err(VaultError::Corrupt);
    }
    let cipher = Aes256Gcm::new(key.into());
    cipher
        .decrypt(Nonce::from_slice(&blob[..12]), Payload { msg: &blob[12..], aad })
        .map_err(|_| VaultError::WrongKey)
}

/// The recovery key typed in (any case, with or without dashes and spaces) as the key that opens `.recovery`:
/// SHA-256 of the salt and the key's letters and digits in upper case. `None` for text Python could not encode
/// as ASCII, which can never be a valid key.
pub fn recovery_key_to_bytes(text: &str, salt: &[u8]) -> Option<Key> {
    let cleaned: String = text.trim().to_uppercase().chars().filter(|c| c.is_alphanumeric()).collect();
    if !cleaned.is_ascii() {
        return None;
    }
    let mut hasher = Sha256::new();
    hasher.update(salt);
    hasher.update(cleaned.as_bytes());
    Some(Zeroizing::new(hasher.finalize().into()))
}

/// Random hex shown in upper case, in groups of 4 joined by dashes.
pub fn format_recovery_key(raw_hex: &str) -> String {
    let upper = raw_hex.to_uppercase();
    let chars: Vec<char> = upper.chars().collect();
    chars.chunks(4).map(|c| c.iter().collect::<String>()).collect::<Vec<_>>().join("-")
}

/// The pre-rewrite vaults' password check, `sha256(salt + password)` as hex.
pub fn old_password_hash(password: &str, salt: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(salt);
    hasher.update(password.as_bytes());
    hex(&hasher.finalize())
}

/// Compares without stopping at the first difference, so how long it takes says nothing about the hash.
pub fn same_secret(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    fn unhex(s: &str) -> Vec<u8> {
        (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).expect("hex")).collect()
    }

    fn key32(s: &str) -> [u8; 32] {
        unhex(s).try_into().expect("32 bytes")
    }

    fn cases() -> Value {
        lum_fixtures::read_json("vault_cases.json")["primitives"].clone()
    }

    #[test]
    fn derive_key_matches_python() {
        let cases = cases();
        assert_eq!(cases["pbkdf2_rounds"], 480_000);
        for case in cases["derive_key"].as_array().expect("cases") {
            let key = derive_key(
                case["password"].as_str().expect("password"),
                &unhex(case["salt"].as_str().expect("salt")),
            );
            assert_eq!(hex(key.as_ref()), case["key"].as_str().expect("key"));
        }
    }

    #[test]
    fn recovery_keys_match_python() {
        let cases = cases();
        for case in cases["recovery_key_to_bytes"].as_array().expect("cases") {
            let key = recovery_key_to_bytes(
                case["text"].as_str().expect("text"),
                &unhex(case["salt"].as_str().expect("salt")),
            )
            .expect("ascii");
            assert_eq!(hex(key.as_ref()), case["key"].as_str().expect("key"));
        }
        for case in cases["format_recovery_key"].as_array().expect("cases") {
            assert_eq!(
                format_recovery_key(case["raw"].as_str().expect("raw")),
                case["text"].as_str().expect("text")
            );
        }
        assert!(recovery_key_to_bytes("ABCD-ÉF01", b"salt").is_none());
    }

    #[test]
    fn sealed_bytes_open_and_match_python() {
        for case in cases()["seal"].as_array().expect("cases") {
            let key = key32(case["key"].as_str().expect("key"));
            let sealed = unhex(case["sealed"].as_str().expect("sealed"));
            let aad = case["aad"].as_str().expect("aad").as_bytes();
            let plain = case["plain"].as_str().expect("plain").as_bytes();
            assert_eq!(open(&key, &sealed, aad).expect("opens"), plain);
            let nonce: [u8; 12] = sealed[..12].try_into().expect("nonce");
            assert_eq!(seal_with_nonce(&key, &nonce, plain, aad), sealed);
            assert!(matches!(open(&key, &sealed, b"other"), Err(VaultError::WrongKey)));
        }
        assert!(matches!(open(&[0; 32], &[0; 27], b""), Err(VaultError::Corrupt)));
    }

    #[test]
    fn random_seals_differ_and_round_trip() {
        let key = random_key();
        let a = seal(&key, b"same", b"index");
        let b = seal(&key, b"same", b"index");
        assert_ne!(a, b);
        assert_eq!(open(&key, &a, b"index").expect("opens"), b"same");
        assert_eq!(random_hex(16).len(), 32);
        assert!(same_secret(b"abc", b"abc"));
        assert!(!same_secret(b"abc", b"abd"));
        assert!(!same_secret(b"abc", b"ab"));
    }
}
