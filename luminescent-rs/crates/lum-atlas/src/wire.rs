//! Atlas's wire format (its `sync/SyncWire.kt`): one TCP connection per request, each way one frame,
//! `b"ATLS" | 1 byte type | 4 byte big endian length | body`. Type 0 is JSON sealed with AES-GCM (12 byte nonce
//! first, tag last) under PBKDF2-SHA256(code, "atlas-sync-1", 120 000 rounds); type 1 is a plain error message.
//! A wrong code can not open the frame.

use std::io::{Read, Write};

use aes_gcm::aead::{Aead, KeyInit};
use aes_gcm::{Aes256Gcm, Nonce};
use sha2::Sha256;
use zeroize::Zeroizing;

use crate::SyncError;

pub const PORT: u16 = 47830;
pub const MAGIC: &[u8; 4] = b"ATLS";
pub const SEALED: u8 = 0;
pub const ERROR: u8 = 1;
pub const SALT: &[u8] = b"atlas-sync-1";
pub const ROUNDS: u32 = 120_000;
pub const MAX_FRAME: usize = 512 * 1024 * 1024;

/// The key a code opens, wiped from memory when dropped.
pub type Key = Zeroizing<[u8; 32]>;

/// Six random digits, as `secrets.randbelow(1_000_000)`.
pub fn new_code() -> String {
    // rejection sampling keeps every code equally likely
    let limit = u32::MAX - u32::MAX % 1_000_000;
    loop {
        let mut bytes = [0u8; 4];
        getrandom::fill(&mut bytes).expect("the system's random number source works");
        let n = u32::from_le_bytes(bytes);
        if n < limit {
            return format!("{:06}", n % 1_000_000);
        }
    }
}

pub fn derive_key(code: &str) -> Key {
    let mut key = Zeroizing::new([0u8; 32]);
    pbkdf2::pbkdf2_hmac::<Sha256>(code.as_bytes(), SALT, ROUNDS, key.as_mut());
    key
}

pub fn seal(key: &[u8; 32], plain: &[u8]) -> Vec<u8> {
    let mut nonce = [0u8; 12];
    getrandom::fill(&mut nonce).expect("the system's random number source works");
    seal_with_nonce(key, &nonce, plain)
}

/// Sealing with a given nonce, for tests that compare bytes with the Python app's. Never reuse a nonce with a key.
pub fn seal_with_nonce(key: &[u8; 32], nonce: &[u8; 12], plain: &[u8]) -> Vec<u8> {
    let sealed = Aes256Gcm::new(key.into())
        .encrypt(Nonce::from_slice(nonce), plain)
        .expect("AES-GCM only fails to seal inputs over 64 GiB");
    let mut out = Vec::with_capacity(12 + sealed.len());
    out.extend_from_slice(nonce);
    out.extend_from_slice(&sealed);
    out
}

/// `None` when the data is too short or the key does not open it (a wrong code).
pub fn unseal(key: &[u8; 32], data: &[u8]) -> Option<Vec<u8>> {
    if data.len() <= 12 {
        return None;
    }
    Aes256Gcm::new(key.into()).decrypt(Nonce::from_slice(&data[..12]), &data[12..]).ok()
}

fn read_exact(from: &mut impl Read, buf: &mut [u8]) -> Result<(), SyncError> {
    from.read_exact(buf).map_err(|e| match e.kind() {
        std::io::ErrorKind::UnexpectedEof => SyncError::new("The other device hung up"),
        _ => SyncError::Io(e),
    })
}

pub fn read_frame(from: &mut impl Read) -> Result<(u8, Vec<u8>), SyncError> {
    read_frame_within(from, MAX_FRAME)
}

/// [`read_frame`] with a limit of its own.
pub fn read_frame_within(from: &mut impl Read, most: usize) -> Result<(u8, Vec<u8>), SyncError> {
    let mut head = [0u8; 9];
    read_exact(from, &mut head)?;
    if &head[..4] != MAGIC {
        return Err(SyncError::new("That is not an Atlas device"));
    }
    let length = i32::from_be_bytes([head[5], head[6], head[7], head[8]]);
    let length = usize::try_from(length).map_err(|_| SyncError::new("Too big"))?;
    if length > most {
        return Err(SyncError::new("Too big"));
    }
    // grown as it arrives, so a made-up length can not make us reserve half a gigabyte up front
    let mut body = Vec::new();
    let mut chunk = vec![0u8; 65536];
    while body.len() < length {
        let want = (length - body.len()).min(chunk.len());
        read_exact(from, &mut chunk[..want])?;
        body.extend_from_slice(&chunk[..want]);
    }
    Ok((head[4], body))
}

pub fn frame(kind: u8, body: &[u8]) -> Vec<u8> {
    let length = i32::try_from(body.len()).unwrap_or(i32::MAX);
    let mut out = Vec::with_capacity(9 + body.len());
    out.extend_from_slice(MAGIC);
    out.push(kind);
    out.extend_from_slice(&length.to_be_bytes());
    out.extend_from_slice(body);
    out
}

pub fn write_frame(to: &mut impl Write, kind: u8, body: &[u8]) -> Result<(), SyncError> {
    to.write_all(&frame(kind, body))?;
    to.flush()?;
    Ok(())
}
