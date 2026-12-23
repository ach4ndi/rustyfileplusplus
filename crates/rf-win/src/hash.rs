//! File hashes for the properties dialog ("Hashes" tab): MD5, SHA-1, SHA-256, SHA-384, SHA-512,
//! CRC32. One streaming pass over the file computes all six, the algorithms side by side on the
//! thread pool for each chunk. Blocking: call off the UI thread.

use std::fs::File;
use std::io::Read;
use std::path::Path;

use md5::Md5;
use sha1::Sha1;
use sha2::{Digest, Sha256, Sha384, Sha512};

const BUF: usize = 1 << 20;

/// Lowercase hex digests.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hashes {
    pub md5: String,
    pub sha1: String,
    pub sha256: String,
    pub sha384: String,
    pub sha512: String,
    pub crc32: String,
    pub size: u64,
}

/// Returned (inside `anyhow::Error`) when `cancelled` fired; use `err.downcast_ref::<Cancelled>()`.
#[derive(Debug, thiserror::Error)]
#[error("İptal edildi")]
pub struct Cancelled;

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

/// Hashes `path`. `progress(bytes_done, bytes_total)` is called after every 1 MiB chunk;
/// `cancelled` is polled at the same points.
pub fn compute(
    path: &Path,
    progress: &mut dyn FnMut(u64, u64),
    cancelled: &dyn Fn() -> bool,
) -> anyhow::Result<Hashes> {
    let mut f = File::open(path)?;
    let total = f.metadata()?.len();
    compute_reader(&mut f, total, progress, cancelled)
}

/// Same as [`compute`] for any reader (`total` is only used for progress reporting).
pub fn compute_reader(
    r: &mut dyn Read,
    total: u64,
    progress: &mut dyn FnMut(u64, u64),
    cancelled: &dyn Fn() -> bool,
) -> anyhow::Result<Hashes> {
    let (mut md5, mut sha1, mut sha256, mut sha384, mut sha512) = (Md5::new(), Sha1::new(), Sha256::new(), Sha384::new(), Sha512::new());
    let mut crc = crc32fast::Hasher::new();
    let mut buf = vec![0u8; BUF];
    let mut done = 0u64;
    loop {
        if cancelled() {
            return Err(Cancelled.into());
        }
        // Fill the whole buffer where possible so chunk size is a stable 1 MiB.
        let mut n = 0;
        while n < BUF {
            let k = r.read(&mut buf[n..])?;
            if k == 0 {
                break;
            }
            n += k;
        }
        if n == 0 {
            break;
        }
        let c = &buf[..n];
        // the slow ones (the SHA-512 family, MD5) each on their own thread
        rayon::join(
            || rayon::join(|| sha512.update(c), || sha384.update(c)),
            || {
                rayon::join(
                    || md5.update(c),
                    || {
                        sha1.update(c);
                        sha256.update(c);
                        crc.update(c);
                    },
                )
            },
        );
        done += n as u64;
        progress(done, total.max(done));
        if n < BUF {
            break;
        }
    }
    Ok(Hashes {
        md5: hex(&md5.finalize()),
        sha1: hex(&sha1.finalize()),
        sha256: hex(&sha256.finalize()),
        sha384: hex(&sha384.finalize()),
        sha512: hex(&sha512.finalize()),
        crc32: format!("{:08x}", crc.finalize()),
        size: done,
    })
}

/// Result of [`compute_selected`]; maps each requested [`rf_core::folderanalyze::hash_config::HashAlgo`] to lowercase hex.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SelectedHashes {
    pub digests: std::collections::BTreeMap<rf_core::folderanalyze::hash_config::HashAlgo, String>,
    pub size: u64,
}

impl SelectedHashes {
    pub fn get(&self, algo: rf_core::folderanalyze::hash_config::HashAlgo) -> Option<&str> {
        self.digests.get(&algo).map(|s| s.as_str())
    }
}

const FNV_OFFSET_64: u64 = 0xcbf2_9ce4_8422_2325;
const FNV_PRIME_64: u64 = 0x0000_0100_0000_01b3;

fn fnv1a_update(mut h: u64, data: &[u8]) -> u64 {
    for &b in data {
        h ^= b as u64;
        h = h.wrapping_mul(FNV_PRIME_64);
    }
    h
}

/// Computes only the algorithms listed in `algos` in a single streaming pass over `path`.
pub fn compute_selected(
    path: &Path,
    algos: &[rf_core::folderanalyze::hash_config::HashAlgo],
    progress: &mut dyn FnMut(u64, u64),
    cancelled: &dyn Fn() -> bool,
) -> anyhow::Result<SelectedHashes> {
    let mut f = File::open(path)?;
    let total = f.metadata()?.len();
    compute_selected_reader(&mut f, total, algos, progress, cancelled)
}

/// Same as [`compute_selected`] for any reader (used by unit tests too).
pub fn compute_selected_reader(
    r: &mut dyn Read,
    total: u64,
    algos: &[rf_core::folderanalyze::hash_config::HashAlgo],
    progress: &mut dyn FnMut(u64, u64),
    cancelled: &dyn Fn() -> bool,
) -> anyhow::Result<SelectedHashes> {
    use rf_core::folderanalyze::hash_config::HashAlgo as A;
    use sha3::digest::{Digest as Digest11, ExtendableOutput, Update as Update11, XofReader};

    let has = |a: A| algos.contains(&a);
    let mut crc32 = has(A::Crc32).then(crc32fast::Hasher::new);
    let crc32c_alg = crc::Crc::<u32>::new(&crc::CRC_32_ISCSI);
    let mut crc32c = has(A::Crc32c).then(|| crc32c_alg.digest());
    let crc64_alg = crc::Crc::<u64>::new(&crc::CRC_64_XZ);
    let mut crc64xz = has(A::Crc64Xz).then(|| crc64_alg.digest());
    let mut adler32 = has(A::Adler32).then(adler2::Adler32::new);
    let mut fnv1a = has(A::Fnv1a64).then_some(FNV_OFFSET_64);
    let mut xxh32 = has(A::Xxh32).then(|| xxhash_rust::xxh32::Xxh32::new(0));
    let mut xxh64 = has(A::Xxh64).then(|| xxhash_rust::xxh64::Xxh64::new(0));
    let mut xxh3_64 = has(A::Xxh3_64).then(xxhash_rust::xxh3::Xxh3::new);
    let mut xxh3_128 = has(A::Xxh3_128).then(xxhash_rust::xxh3::Xxh3::new);

    let mut md5 = has(A::Md5).then(Md5::new);
    let mut sha1 = has(A::Sha1).then(Sha1::new);
    let mut sha224 = has(A::Sha224).then(sha2::Sha224::new);
    let mut sha256 = has(A::Sha256).then(Sha256::new);
    let mut sha384 = has(A::Sha384).then(Sha384::new);
    let mut sha512 = has(A::Sha512).then(Sha512::new);
    let mut sha512_256 = has(A::Sha512_256).then(sha2::Sha512_256::new);

    let mut sha3_224 = has(A::Sha3_224).then(sha3::Sha3_224::new);
    let mut sha3_256 = has(A::Sha3_256).then(sha3::Sha3_256::new);
    let mut sha3_384 = has(A::Sha3_384).then(sha3::Sha3_384::new);
    let mut sha3_512 = has(A::Sha3_512).then(sha3::Sha3_512::new);
    let mut keccak256 = has(A::Keccak256).then(sha3::Keccak256::new);
    let mut shake128 = has(A::Shake128).then(shake::Shake128::default);
    let mut shake256 = has(A::Shake256).then(shake::Shake256::default);

    let mut blake2s = has(A::Blake2s256).then(blake2::Blake2s256::new);
    let mut blake2b = has(A::Blake2b512).then(blake2::Blake2b512::new);
    let mut blake3 = has(A::Blake3).then(blake3::Hasher::new);

    let mut buf = vec![0u8; BUF];
    let mut done = 0u64;
    loop {
        if cancelled() {
            return Err(Cancelled.into());
        }
        let mut n = 0;
        while n < BUF {
            let k = r.read(&mut buf[n..])?;
            if k == 0 {
                break;
            }
            n += k;
        }
        if n == 0 {
            break;
        }
        let c = &buf[..n];
        if let Some(h) = crc32.as_mut() { h.update(c); }
        if let Some(h) = crc32c.as_mut() { h.update(c); }
        if let Some(h) = crc64xz.as_mut() { h.update(c); }
        if let Some(h) = adler32.as_mut() { h.write_slice(c); }
        if let Some(h) = fnv1a.as_mut() { *h = fnv1a_update(*h, c); }
        if let Some(h) = xxh32.as_mut() { h.update(c); }
        if let Some(h) = xxh64.as_mut() { h.update(c); }
        if let Some(h) = xxh3_64.as_mut() { h.update(c); }
        if let Some(h) = xxh3_128.as_mut() { h.update(c); }

        if let Some(h) = md5.as_mut() { h.update(c); }
        if let Some(h) = sha1.as_mut() { h.update(c); }
        if let Some(h) = sha224.as_mut() { h.update(c); }
        if let Some(h) = sha256.as_mut() { h.update(c); }
        if let Some(h) = sha384.as_mut() { h.update(c); }
        if let Some(h) = sha512.as_mut() { h.update(c); }
        if let Some(h) = sha512_256.as_mut() { h.update(c); }

        if let Some(h) = sha3_224.as_mut() { Digest11::update(h, c); }
        if let Some(h) = sha3_256.as_mut() { Digest11::update(h, c); }
        if let Some(h) = sha3_384.as_mut() { Digest11::update(h, c); }
        if let Some(h) = sha3_512.as_mut() { Digest11::update(h, c); }
        if let Some(h) = keccak256.as_mut() { Digest11::update(h, c); }
        if let Some(h) = shake128.as_mut() { Update11::update(h, c); }
        if let Some(h) = shake256.as_mut() { Update11::update(h, c); }

        if let Some(h) = blake2s.as_mut() { Digest11::update(h, c); }
        if let Some(h) = blake2b.as_mut() { Digest11::update(h, c); }
        if let Some(h) = blake3.as_mut() { h.update(c); }

        done += n as u64;
        progress(done, total.max(done));
        if n < BUF {
            break;
        }
    }

    let mut digests = std::collections::BTreeMap::new();
    if let Some(h) = crc32 { digests.insert(A::Crc32, format!("{:08x}", h.finalize())); }
    if let Some(h) = crc32c { digests.insert(A::Crc32c, format!("{:08x}", h.finalize())); }
    if let Some(h) = crc64xz { digests.insert(A::Crc64Xz, format!("{:016x}", h.finalize())); }
    if let Some(h) = adler32 { digests.insert(A::Adler32, format!("{:08x}", h.checksum())); }
    if let Some(h) = fnv1a { digests.insert(A::Fnv1a64, format!("{h:016x}")); }
    if let Some(h) = xxh32 { digests.insert(A::Xxh32, format!("{:08x}", h.digest())); }
    if let Some(h) = xxh64 { digests.insert(A::Xxh64, format!("{:016x}", h.digest())); }
    if let Some(h) = xxh3_64 { digests.insert(A::Xxh3_64, format!("{:016x}", h.digest())); }
    if let Some(h) = xxh3_128 { digests.insert(A::Xxh3_128, format!("{:032x}", h.digest128())); }

    if let Some(h) = md5 { digests.insert(A::Md5, hex(&h.finalize())); }
    if let Some(h) = sha1 { digests.insert(A::Sha1, hex(&h.finalize())); }
    if let Some(h) = sha224 { digests.insert(A::Sha224, hex(&h.finalize())); }
    if let Some(h) = sha256 { digests.insert(A::Sha256, hex(&h.finalize())); }
    if let Some(h) = sha384 { digests.insert(A::Sha384, hex(&h.finalize())); }
    if let Some(h) = sha512 { digests.insert(A::Sha512, hex(&h.finalize())); }
    if let Some(h) = sha512_256 { digests.insert(A::Sha512_256, hex(&h.finalize())); }

    if let Some(h) = sha3_224 { digests.insert(A::Sha3_224, hex(&Digest11::finalize(h))); }
    if let Some(h) = sha3_256 { digests.insert(A::Sha3_256, hex(&Digest11::finalize(h))); }
    if let Some(h) = sha3_384 { digests.insert(A::Sha3_384, hex(&Digest11::finalize(h))); }
    if let Some(h) = sha3_512 { digests.insert(A::Sha3_512, hex(&Digest11::finalize(h))); }
    if let Some(h) = keccak256 { digests.insert(A::Keccak256, hex(&Digest11::finalize(h))); }
    if let Some(h) = shake128 {
        let mut out = [0u8; 32];
        h.finalize_xof().read(&mut out);
        digests.insert(A::Shake128, hex(&out));
    }
    if let Some(h) = shake256 {
        let mut out = [0u8; 64];
        h.finalize_xof().read(&mut out);
        digests.insert(A::Shake256, hex(&out));
    }

    if let Some(h) = blake2s { digests.insert(A::Blake2s256, hex(&Digest11::finalize(h))); }
    if let Some(h) = blake2b { digests.insert(A::Blake2b512, hex(&Digest11::finalize(h))); }
    if let Some(h) = blake3 { digests.insert(A::Blake3, h.finalize().to_hex().to_string()); }

    Ok(SelectedHashes { digests, size: done })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_vectors() {
        let mut data: &[u8] = b"abc";
        let h = compute_reader(&mut data, 3, &mut |_, _| {}, &|| false).unwrap();
        assert_eq!(h.md5, "900150983cd24fb0d6963f7d28e17f72");
        assert_eq!(h.sha1, "a9993e364706816aba3e25717850c26c9cd0d89d");
        assert_eq!(h.sha256, "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
        assert_eq!(h.sha384, "cb00753f45a35e8bb5a03d699ac65007272c32ab0eded1631a8b605a43ff5bed8086072ba1e7cc2358baeca134c825a7");
        assert!(h.sha512.starts_with("ddaf35a193617abacc417349ae20413112e6fa4e89a97ea20a9eeee64b55d39a"));
        assert_eq!(h.crc32, "352441c2");
        assert_eq!(h.size, 3);
    }

    #[test]
    fn empty_file_and_progress_and_cancel() {
        let p = std::env::temp_dir().join(format!("rf-hash-{}.bin", std::process::id()));
        std::fs::write(&p, b"").unwrap();
        let h = compute(&p, &mut |_, _| {}, &|| false).unwrap();
        assert_eq!(h.md5, "d41d8cd98f00b204e9800998ecf8427e");
        assert_eq!(h.crc32, "00000000");
        // 2.5 MiB -> 3 chunks
        std::fs::write(&p, vec![7u8; BUF * 2 + BUF / 2]).unwrap();
        let mut calls = Vec::new();
        compute(&p, &mut |d, t| calls.push((d, t)), &|| false).unwrap();
        assert_eq!(calls.len(), 3);
        assert_eq!(calls.last().unwrap().0, (BUF * 2 + BUF / 2) as u64);
        let e = compute(&p, &mut |_, _| {}, &|| true).unwrap_err();
        assert!(e.downcast_ref::<Cancelled>().is_some());
        std::fs::remove_file(&p).unwrap();
    }

    #[test]
    fn tier1_selected_vectors() {
        use rf_core::folderanalyze::hash_config::HashAlgo as A;
        let mut data: &[u8] = b"abc";
        let h = compute_selected_reader(&mut data, 3, &A::ALL, &mut |_, _| {}, &|| false).unwrap();
        assert_eq!(h.get(A::Crc32), Some("352441c2"));
        assert_eq!(h.get(A::Crc32c), Some("364b3fb7"));
        assert_eq!(h.get(A::Adler32), Some("024d0127"));
        assert_eq!(h.get(A::Fnv1a64), Some("e71fa2190541574b"));
        assert_eq!(h.get(A::Sha224), Some("23097d223405d8228642a477bda255b32aadbce4bda0b3f7e36c9da7"));
        assert_eq!(h.get(A::Sha3_256), Some("3a985da74fe225b2045c172d6bd390bd855f086e3e9d525b46bfe24511431532"));
        assert_eq!(h.get(A::Keccak256), Some("4e03657aea45a94fc7d47ba826c8d667c0d1e6e33a64a036ec44f58fa12d6c45"));
        assert_eq!(h.get(A::Blake3), Some("6437b3ac38465133ffb63b75273a8db548c558465d79db03fd359c6cd5bd9d85"));
        assert_eq!(h.digests.len(), A::ALL.len());
    }
}
