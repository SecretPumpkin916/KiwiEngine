// Copyright (C) 2026 SecretPumpkin
// SPDX-License-Identifier: LicenseRef-RSL-1.0
// Licensed under the Reciprocal Source License (RSL) v1.0.
// Full terms in the LICENSE file at the project root.
// This is a source-available license, not an OSI-approved open source license.

//! # `.KiwiCat` — a whole project in one file
//!
//! A game is not one file: it is scripts, assets, a name, and a target. Handing
//! someone a folder works until you mail it. So Kiwi packs a project into one
//! file with a real container format, not a renamed zip:
//!
//! ```text
//! offset 0    b"KIWICAT1"            magic, 8 bytes
//! offset 8    u32 version            currently 1
//! offset 12   u32 index_len          length of the JSON index
//! offset 16   u32 entry_count
//! offset 20   u32 reserved
//! offset 24   index (JSON)           one entry per file:
//!                                    { path, offset, size, packed, crc32 }
//! offset 24+index_len   payload      entries back to back
//! ```
//!
//! The index sits in front so a reader can list a project without touching the
//! payload, and every entry is deflate-compressed on its own so one corrupt file
//! does not poison the rest. A CRC per entry means we can say *which* file is
//! broken instead of "archive is bad".
//!
//! Everything here is deliberately boring: no tar tricks, no zip quirks, no
//! platform-specific permissions. A `.KiwiCat` written on FreeBSD opens on
//! Windows and the other way round.

use std::io::{Read, Write};

use flate2::read::DeflateDecoder;
use flate2::write::DeflateEncoder;
use flate2::Compression;
use serde::{Deserialize, Serialize};

pub const MAGIC: &[u8; 8] = b"KIWICAT1";
pub const VERSION: u32 = 1;
const HEADER: usize = 24;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Script,
    Asset,
    Manifest,
}

/// One file inside the container.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Entry {
    /// Slash-separated, relative, never absolute: `scripts/scene.kiwi`.
    pub path: String,
    /// Byte offset of the payload for this entry.
    pub offset: usize,
    /// Uncompressed size. Zero when the entry was stored verbatim and the
    /// writer did not bother to duplicate it.
    pub size: usize,
    /// `true` when the payload is deflate-compressed.
    pub packed: bool,
    /// Compressed length in the payload, i.e. how many bytes to slice out.
    #[serde(default)]
    pub stored: usize,
    pub crc32: u32,
}

/// A project, in memory. Building one is just putting files in a bag.
#[derive(Debug, Clone, Default)]
pub struct Cat {
    pub manifest: Manifest,
    pub entries: Vec<(String, Vec<u8>)>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Manifest {
    pub format: String,
    pub name: String,
    #[serde(default)]
    pub author: String,
    #[serde(default)]
    pub description: String,
    /// Kiwi version that wrote the file.
    #[serde(default)]
    pub kiwi: String,
    /// Unix time, seconds. Zero when unknown.
    #[serde(default)]
    pub created: u64,
    /// Front page inside the container, if any.
    #[serde(default)]
    pub entry: String,
}

impl Manifest {
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            format: "kiwi-cat/1".into(),
            name: name.into(),
            author: String::new(),
            description: String::new(),
            kiwi: env!("CARGO_PKG_VERSION").to_string(),
            created: std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_secs())
                .unwrap_or(0),
            entry: String::new(),
        }
    }
}

impl Cat {
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            manifest: Manifest::new(name),
            entries: Vec::new(),
        }
    }

    /// Add a file. Paths are normalised to forward slashes and stripped of any
    /// leading `/` so the same archive is readable everywhere.
    pub fn add(&mut self, path: impl Into<String>, bytes: impl Into<Vec<u8>>) {
        let mut path: String = path.into().replace('\\', "/");
        while path.starts_with('/') {
            path.remove(0);
        }
        if path.is_empty() || path.split('/').any(|p| p == ".." || p == ".") {
            return;
        }
        self.entries.push((path, bytes.into()));
    }

    pub fn add_text(&mut self, path: impl Into<String>, text: impl Into<String>) {
        self.add(path, text.into().into_bytes());
    }

    pub fn get(&self, path: &str) -> Option<&[u8]> {
        self.entries
            .iter()
            .find(|(p, _)| p == path)
            .map(|(_, b)| b.as_slice())
    }

    pub fn text(&self, path: &str) -> Option<String> {
        self.get(path)
            .and_then(|b| std::str::from_utf8(b).ok())
            .map(str::to_string)
    }

    pub fn kind(&self, path: &str) -> Kind {
        if path.ends_with(".kiwi") || path.ends_with(".kiwiwarp") || path.ends_with(".kiwistar") {
            Kind::Script
        } else if path == "kiwi.toml" || path == "manifest.json" {
            Kind::Manifest
        } else {
            Kind::Asset
        }
    }

    /// Serialise to the container bytes.
    pub fn write(&self) -> Vec<u8> {
        let mut manifest_json =
            serde_json::to_vec_pretty(&self.manifest).unwrap_or_else(|_| b"{}".to_vec());
        manifest_json.push(b'\n');

        // (path, payload, packed, crc, uncompressed_len)
        let mut blobs: Vec<(&str, Vec<u8>, bool, u32, usize)> = vec![(
            "manifest.json",
            manifest_json.clone(),
            false,
            crc32(&manifest_json),
            manifest_json.len(),
        )];

        for (path, bytes) in &self.entries {
            let crc = crc32(bytes);
            let packed = deflate(bytes);
            match packed {
                // Only keep the packed form when it actually saves bytes: a
                // 40-byte script is not worth a deflate header.
                Some(z) if z.len() + 8 < bytes.len() => {
                    blobs.push((path.as_str(), z, true, crc, bytes.len()))
                }
                _ => blobs.push((path.as_str(), bytes.clone(), false, crc, bytes.len())),
            }
        }

        let mut index = Vec::new();
        let mut payload = Vec::new();
        for (path, data, packed, crc, raw_len) in &blobs {
            index.push(Entry {
                path: (*path).to_string(),
                offset: payload.len(),
                size: *raw_len,
                stored: data.len(),
                packed: *packed,
                crc32: *crc,
            });
            let _ = raw_len;
            payload.extend_from_slice(data);
        }

        let index_json = serde_json::to_vec(&index).unwrap_or_else(|_| b"[]".to_vec());

        let mut out = Vec::with_capacity(HEADER + index_json.len() + payload.len());
        out.extend_from_slice(MAGIC);
        out.extend_from_slice(&VERSION.to_le_bytes());
        out.extend_from_slice(&(index_json.len() as u32).to_le_bytes());
        out.extend_from_slice(&(index.len() as u32).to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());
        out.extend_from_slice(&index_json);
        out.extend_from_slice(&payload);
        out
    }

    /// Read a container. Returns the project and, separately, any entries that
    /// failed their checksum: one bad file should not cost you the project.
    pub fn read(bytes: &[u8]) -> Result<(Cat, Vec<String>), Error> {
        if bytes.len() < HEADER {
            return Err(Error::NotACat);
        }
        if &bytes[0..8] != MAGIC {
            return Err(Error::NotACat);
        }
        let version = u32::from_le_bytes(bytes[8..12].try_into().unwrap());
        if version > VERSION {
            return Err(Error::Newer(version));
        }
        let index_len = u32::from_le_bytes(bytes[12..16].try_into().unwrap()) as usize;
        let count = u32::from_le_bytes(bytes[16..20].try_into().unwrap()) as usize;
        let payload_start = HEADER + index_len;
        if payload_start > bytes.len() {
            return Err(Error::Truncated);
        }

        let index: Vec<Entry> =
            serde_json::from_slice(&bytes[HEADER..payload_start]).map_err(|_| Error::BadIndex)?;
        if index.len() != count {
            return Err(Error::BadIndex);
        }

        let mut manifest = Manifest::default();
        let mut cat = Cat::default();
        let mut broken = Vec::new();

        for entry in index {
            let start = payload_start + entry.offset;
            let end = start
                + if entry.stored > 0 {
                    entry.stored
                } else {
                    entry.size
                };
            if end > bytes.len() {
                broken.push(entry.path);
                continue;
            }
            let raw = &bytes[start..end];
            let data = if entry.packed {
                let mut out = Vec::with_capacity(entry.size);
                match DeflateDecoder::new(raw).read_to_end(&mut out) {
                    Ok(_) => out,
                    Err(_) => {
                        broken.push(entry.path);
                        continue;
                    }
                }
            } else {
                raw.to_vec()
            };

            // An entry whose CRC disagrees is reported, not silently accepted:
            // a game that half-loads is worse than one that refuses.
            if crc32(&data) != entry.crc32 {
                broken.push(entry.path);
                continue;
            }

            if entry.path == "manifest.json" {
                manifest = serde_json::from_slice(&data).unwrap_or_default();
            } else {
                cat.add(entry.path, data);
            }
        }

        cat.manifest = manifest;
        Ok((cat, broken))
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    NotACat,
    Truncated,
    BadIndex,
    Newer(u32),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::NotACat => write!(f, "this is not a .KiwiCat file (bad magic)"),
            Error::Truncated => write!(f, "the file is truncated"),
            Error::BadIndex => write!(f, "the index is damaged"),
            Error::Newer(v) => write!(f, "this project needs a newer Kiwi (format {v})"),
        }
    }
}

impl std::error::Error for Error {}

/// Deflate one blob, or `None` if the codec refuses (it should not).
fn deflate(bytes: &[u8]) -> Option<Vec<u8>> {
    let mut encoder = DeflateEncoder::new(Vec::new(), Compression::default());
    if encoder.write_all(bytes).is_err() {
        return None;
    }
    encoder.finish().ok()
}

/// CRC-32 (IEEE), the same polynomial zip uses, so `crc32` means one thing
/// across the ecosystem.
fn crc32(bytes: &[u8]) -> u32 {
    let mut table = [0u32; 256];
    for (i, slot) in table.iter_mut().enumerate() {
        let mut c = i as u32;
        for _ in 0..8 {
            c = if c & 1 != 0 {
                0xEDB8_8320 ^ (c >> 1)
            } else {
                c >> 1
            };
        }
        *slot = c;
    }
    let mut crc = 0xFFFF_FFFFu32;
    for b in bytes {
        crc = table[((crc ^ *b as u32) & 0xFF) as usize] ^ (crc >> 8);
    }
    crc ^ 0xFFFF_FFFF
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Cat {
        let mut cat = Cat::new("demo");
        cat.manifest.author = "someone".into();
        cat.add_text(
            "scripts/scene.kiwi",
            "scene \"Demo\"\n  thing Player at (1, 2)\n",
        );
        cat.add_text(
            "scripts/rules.kiwi",
            "rule \"a\"\n  when always -> score += 1\n",
        );
        cat.add("assets/logo.txt", vec![7u8; 4096]);
        cat
    }

    #[test]
    fn round_trips_every_file() {
        let cat = sample();
        let bytes = cat.write();
        let (back, broken) = Cat::read(&bytes).unwrap();
        assert!(broken.is_empty(), "{broken:?}");
        assert_eq!(back.manifest.name, "demo");
        assert_eq!(back.manifest.author, "someone");
        assert_eq!(back.entries.len(), cat.entries.len());
        for (path, data) in &cat.entries {
            assert_eq!(back.get(path), Some(data.as_slice()), "{path} changed");
        }
    }

    #[test]
    fn the_manifest_is_inside_the_file() {
        let bytes = sample().write();
        let (cat, _) = Cat::read(&bytes).unwrap();
        assert_eq!(cat.manifest.format, "kiwi-cat/1");
        assert!(!cat.manifest.kiwi.is_empty());
    }

    #[test]
    fn a_broken_entry_is_named_not_fatal() {
        let mut bytes = sample().write();
        let len = bytes.len();
        // scribble on the tail: one asset loses, scripts survive
        for b in &mut bytes[len - 20..] {
            *b ^= 0xFF;
        }
        let (cat, broken) = Cat::read(&bytes).unwrap();
        assert!(!broken.is_empty());
        assert!(cat.get("scripts/scene.kiwi").is_some());
    }

    #[test]
    fn junk_is_rejected_loudly() {
        assert!(matches!(Cat::read(b"not a cat"), Err(Error::NotACat)));
        assert!(matches!(Cat::read(&[]), Err(Error::NotACat)));
    }

    #[test]
    fn paths_cannot_escape() {
        let mut cat = Cat::new("x");
        cat.add_text("../../etc/passwd", "nope");
        cat.add_text("a/../../b", "nope");
        cat.add_text("", "nope");
        assert!(cat.entries.is_empty(), "traversal must be dropped");

        // A leading slash is not traversal, it is just sloppiness: normalise it.
        cat.add_text("/scripts/scene.kiwi", "hello");
        assert_eq!(cat.entries[0].0, "scripts/scene.kiwi");
    }

    #[test]
    fn big_text_actually_compresses() {
        let mut cat = Cat::new("x");
        cat.add_text(
            "scripts/big.kiwi",
            "rule \"r\"\n  when always -> score += 1\n".repeat(200),
        );
        let bytes = cat.write();
        let raw: usize = cat.entries.iter().map(|(_, b)| b.len()).sum();
        assert!(
            bytes.len() < raw / 4,
            "expected compression, got {} vs {}",
            bytes.len(),
            raw
        );
    }
}
