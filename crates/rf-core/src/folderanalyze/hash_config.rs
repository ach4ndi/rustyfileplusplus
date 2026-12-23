//! Portable configuration, algorithm definitions, and path-list parsing
//! for the Batch Hash tab (`ToolKind::BatchHash`).
//! Saved under `<exe_dir>\config\batch_hash.json`.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum HashAlgo {
    // Checksums
    Crc32,
    Crc32c,
    Crc64Xz,
    Adler32,
    Fnv1a64,
    Xxh32,
    Xxh64,
    Xxh3_64,
    Xxh3_128,
    // Legacy crypto
    Md5,
    Sha1,
    // SHA-2
    Sha224,
    Sha256,
    Sha384,
    Sha512,
    Sha512_256,
    // SHA-3 / Keccak / SHAKE
    Sha3_224,
    Sha3_256,
    Sha3_384,
    Sha3_512,
    Keccak256,
    Shake128,
    Shake256,
    // BLAKE
    Blake2s256,
    Blake2b512,
    Blake3,
}

impl HashAlgo {
    pub const ALL: [Self; 26] = [
        Self::Crc32,
        Self::Crc32c,
        Self::Crc64Xz,
        Self::Adler32,
        Self::Fnv1a64,
        Self::Xxh32,
        Self::Xxh64,
        Self::Xxh3_64,
        Self::Xxh3_128,
        Self::Md5,
        Self::Sha1,
        Self::Sha224,
        Self::Sha256,
        Self::Sha384,
        Self::Sha512,
        Self::Sha512_256,
        Self::Sha3_224,
        Self::Sha3_256,
        Self::Sha3_384,
        Self::Sha3_512,
        Self::Keccak256,
        Self::Shake128,
        Self::Shake256,
        Self::Blake2s256,
        Self::Blake2b512,
        Self::Blake3,
    ];

    pub const CATEGORIES: [&'static str; 5] = ["Checksums", "Legacy", "SHA-2", "SHA-3", "BLAKE"];

    pub fn category(self) -> &'static str {
        match self {
            Self::Crc32 | Self::Crc32c | Self::Crc64Xz | Self::Adler32 | Self::Fnv1a64
            | Self::Xxh32 | Self::Xxh64 | Self::Xxh3_64 | Self::Xxh3_128 => "Checksums",
            Self::Md5 | Self::Sha1 => "Legacy",
            Self::Sha224 | Self::Sha256 | Self::Sha384 | Self::Sha512 | Self::Sha512_256 => "SHA-2",
            Self::Sha3_224 | Self::Sha3_256 | Self::Sha3_384 | Self::Sha3_512
            | Self::Keccak256 | Self::Shake128 | Self::Shake256 => "SHA-3",
            Self::Blake2s256 | Self::Blake2b512 | Self::Blake3 => "BLAKE",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Crc32 => "CRC32",
            Self::Crc32c => "CRC-32C",
            Self::Crc64Xz => "CRC-64/XZ",
            Self::Adler32 => "Adler-32",
            Self::Fnv1a64 => "FNV-1a-64",
            Self::Xxh32 => "XXH32",
            Self::Xxh64 => "XXH64",
            Self::Xxh3_64 => "XXH3-64",
            Self::Xxh3_128 => "XXH3-128",
            Self::Md5 => "MD5",
            Self::Sha1 => "SHA-1",
            Self::Sha224 => "SHA-224",
            Self::Sha256 => "SHA-256",
            Self::Sha384 => "SHA-384",
            Self::Sha512 => "SHA-512",
            Self::Sha512_256 => "SHA-512/256",
            Self::Sha3_224 => "SHA3-224",
            Self::Sha3_256 => "SHA3-256",
            Self::Sha3_384 => "SHA3-384",
            Self::Sha3_512 => "SHA3-512",
            Self::Keccak256 => "Keccak-256",
            Self::Shake128 => "SHAKE128",
            Self::Shake256 => "SHAKE256",
            Self::Blake2s256 => "BLAKE2s-256",
            Self::Blake2b512 => "BLAKE2b-512",
            Self::Blake3 => "BLAKE3",
        }
    }

    pub fn col_width(self) -> f32 {
        match self {
            Self::Crc32 | Self::Crc32c | Self::Adler32 | Self::Xxh32 => 88.0,
            Self::Crc64Xz | Self::Fnv1a64 | Self::Xxh64 | Self::Xxh3_64 => 136.0,
            Self::Xxh3_128 | Self::Md5 => 160.0,
            Self::Sha1 => 176.0,
            Self::Sha224 | Self::Sha3_224 => 190.0,
            Self::Sha256 | Self::Sha512_256 | Self::Sha3_256 | Self::Keccak256 | Self::Shake128 | Self::Blake2s256 | Self::Blake3 => 205.0,
            Self::Sha384 | Self::Sha3_384 => 225.0,
            Self::Sha512 | Self::Sha3_512 | Self::Shake256 | Self::Blake2b512 => 250.0,
        }
    }

    pub fn preset_common() -> Vec<Self> {
        vec![Self::Crc32, Self::Md5, Self::Sha1, Self::Sha256]
    }

    pub fn preset_sha2() -> Vec<Self> {
        vec![Self::Sha224, Self::Sha256, Self::Sha384, Self::Sha512, Self::Sha512_256]
    }

    pub fn preset_sha3() -> Vec<Self> {
        vec![Self::Sha3_224, Self::Sha3_256, Self::Sha3_384, Self::Sha3_512, Self::Keccak256]
    }

    pub fn preset_fast() -> Vec<Self> {
        vec![Self::Crc32, Self::Crc32c, Self::Xxh64, Self::Xxh3_64, Self::Xxh3_128, Self::Blake3]
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct BatchHashConfig {
    pub algos: Vec<HashAlgo>,
    pub recursive_folders: bool,
    pub include_hidden: bool,
    pub follow_symlinks: bool,
    pub uppercase: bool,
    pub skip_empty_files: bool,
    pub max_file_size_mb: u64, // 0 = unlimited
    pub show_relative_paths: bool,
    pub auto_start_on_open: bool,
}

impl Default for BatchHashConfig {
    fn default() -> Self {
        Self {
            algos: HashAlgo::preset_common(),
            recursive_folders: true,
            include_hidden: false,
            follow_symlinks: false,
            uppercase: false,
            skip_empty_files: false,
            max_file_size_mb: 0,
            show_relative_paths: true,
            auto_start_on_open: true,
        }
    }
}

impl BatchHashConfig {
    pub fn file_path(config_dir: &Path) -> PathBuf {
        config_dir.join("batch_hash.json")
    }

    pub fn load(config_dir: &Path) -> Self {
        let p = Self::file_path(config_dir);
        let Ok(raw) = std::fs::read_to_string(p) else {
            return Self::default();
        };
        let mut cfg: Self = serde_json::from_str(&raw).unwrap_or_default();
        if cfg.algos.is_empty() {
            cfg.algos = vec![HashAlgo::Sha256];
        }
        cfg
    }

    pub fn save(&self, config_dir: &Path) {
        let _ = std::fs::create_dir_all(config_dir);
        if let Ok(json) = serde_json::to_string_pretty(self) {
            let _ = std::fs::write(Self::file_path(config_dir), json);
        }
    }

    pub fn is_enabled(&self, algo: HashAlgo) -> bool {
        self.algos.contains(&algo)
    }

    pub fn toggle_algo(&mut self, algo: HashAlgo) {
        if let Some(pos) = self.algos.iter().position(|a| *a == algo) {
            // Always keep at least one algorithm enabled.
            if self.algos.len() > 1 {
                self.algos.remove(pos);
            }
        } else {
            self.algos.push(algo);
            self.algos.sort_by_key(|a| HashAlgo::ALL.iter().position(|x| x == a).unwrap_or(99));
        }
    }

    pub fn format_digest(&self, hex: &str) -> String {
        if self.uppercase {
            hex.to_ascii_uppercase()
        } else {
            hex.to_ascii_lowercase()
        }
    }
}

/// Parses newline-separated paths from clipboard or a `.txt` list.
/// Trims whitespace and surrounding quotes, ignores blanks and `#`/`;` comments,
/// resolves relative paths against `base_dir`, and deduplicates against `existing`.
pub fn parse_path_list(text: &str, base_dir: &Path, existing: &[PathBuf]) -> (Vec<PathBuf>, usize, usize) {
    let mut added = Vec::new();
    let mut dupes = 0usize;
    let mut missing = 0usize;
    for raw in text.lines() {
        let mut line = raw.trim();
        if line.is_empty() || line.starts_with('#') || line.starts_with(';') {
            continue;
        }
        if line.len() >= 2 && line.starts_with('"') && line.ends_with('"') {
            line = &line[1..line.len() - 1];
        }
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let candidate = {
            let p = PathBuf::from(line);
            if p.is_absolute() { p } else { base_dir.join(p) }
        };
        if existing.contains(&candidate) || added.contains(&candidate) {
            dupes += 1;
            continue;
        }
        if !candidate.exists() {
            missing += 1;
            continue;
        }
        added.push(candidate);
    }
    (added, dupes, missing)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn toggle_keeps_at_least_one_algo() {
        let mut cfg = BatchHashConfig { algos: vec![HashAlgo::Sha256], ..Default::default() };
        cfg.toggle_algo(HashAlgo::Sha256);
        assert_eq!(cfg.algos, vec![HashAlgo::Sha256]);
        cfg.toggle_algo(HashAlgo::Blake3);
        assert_eq!(cfg.algos, vec![HashAlgo::Sha256, HashAlgo::Blake3]);
        cfg.toggle_algo(HashAlgo::Sha256);
        assert_eq!(cfg.algos, vec![HashAlgo::Blake3]);
    }

    #[test]
    fn parses_text_path_list() {
        let base = std::env::temp_dir().join(format!("rf-bh-list-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&base);
        let f1 = base.join("a.txt");
        let f2 = base.join("b.txt");
        std::fs::write(&f1, b"1").unwrap();
        std::fs::write(&f2, b"2").unwrap();
        let text = format!(
            "\n# comment\n; comment 2\n\"{}\"\n{}\n{}\nnonexistent_file_xyz.bin\n",
            f1.display(),
            f1.display(),
            "b.txt"
        );
        let (added, dupes, missing) = parse_path_list(&text, &base, &[]);
        assert_eq!(added, vec![f1, f2]);
        assert_eq!(dupes, 1);
        assert_eq!(missing, 1);
        let _ = std::fs::remove_dir_all(&base);
    }
}
