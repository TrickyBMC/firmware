//! Minimal package installer.
//!
//! `install(src, store)` fetches a tarball (`file://` or `http://`), verifies
//! its sha256 against a `<src>.sha256` sidecar when present, extracts it into
//! `store` (the overlay upper dir on the BMC), and appends a line to
//! `<store>/packages.manifest`. No dependency resolution.

use sha2::{Digest, Sha256};
use std::io::{BufRead, Read, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

pub const MANIFEST: &str = "packages.manifest";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ManifestEntry {
    pub name: String,
    pub sha256: String,
    pub files: usize,
}

#[derive(Debug, Default)]
pub struct Manifest {
    pub entries: Vec<ManifestEntry>,
}

type R<T> = Result<T, String>;

/// Fetch bytes for a source URL. Supports file:// (and bare paths) and http://.
fn fetch(src: &str) -> R<Vec<u8>> {
    if let Some(p) = src.strip_prefix("file://") {
        std::fs::read(p).map_err(|e| format!("read {p}: {e}"))
    } else if let Some(rest) = src.strip_prefix("http://") {
        http_get(rest)
    } else if src.starts_with("https://") {
        Err("https not supported in base image (use http:// or file://)".into())
    } else if src.starts_with("nfs://") {
        Err("nfs not yet supported (mount it and use file://)".into())
    } else {
        // treat as a bare filesystem path
        std::fs::read(src).map_err(|e| format!("read {src}: {e}"))
    }
}

/// Dead-simple HTTP/1.0 GET, no TLS — enough to pull a tarball off a plain
/// server on the LAN. Not a general HTTP client.
fn http_get(host_path: &str) -> R<Vec<u8>> {
    use std::net::TcpStream;
    let (authority, path) = match host_path.find('/') {
        Some(i) => (&host_path[..i], &host_path[i..]),
        None => (host_path, "/"),
    };
    let addr = if authority.contains(':') {
        authority.to_string()
    } else {
        format!("{authority}:80")
    };
    let mut s = TcpStream::connect(&addr).map_err(|e| format!("connect {addr}: {e}"))?;
    write!(
        s,
        "GET {path} HTTP/1.0\r\nHost: {authority}\r\nConnection: close\r\n\r\n"
    )
    .map_err(|e| e.to_string())?;
    let mut raw = Vec::new();
    s.read_to_end(&mut raw).map_err(|e| e.to_string())?;
    let sep = raw
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .ok_or("malformed HTTP response")?;
    let status = String::from_utf8_lossy(&raw[..raw.iter().position(|&b| b == b'\r').unwrap_or(0)]);
    if !status.contains(" 200") {
        return Err(format!("HTTP: {}", status.trim()));
    }
    Ok(raw[sep + 4..].to_vec())
}

fn sha256_hex(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}

/// Read the current manifest from `store`, if any.
pub fn read_manifest(store: &Path) -> Manifest {
    let mut m = Manifest::default();
    if let Ok(f) = std::fs::File::open(store.join(MANIFEST)) {
        for line in std::io::BufReader::new(f).lines().map_while(Result::ok) {
            let mut it = line.split('\t');
            if let (Some(name), Some(sha), Some(files)) = (it.next(), it.next(), it.next()) {
                m.entries.push(ManifestEntry {
                    name: name.to_string(),
                    sha256: sha.to_string(),
                    files: files.parse().unwrap_or(0),
                });
            }
        }
    }
    m
}

/// Install a tarball from `src` into `store`; returns the full manifest.
pub fn install(src: &str, store: &Path) -> R<Manifest> {
    let bytes = fetch(src)?;
    let sha = sha256_hex(&bytes);

    // Verify against a <src>.sha256 sidecar. FAIL CLOSED: a missing, empty, or
    // whitespace-only sidecar is refused (no silent unverified install), unless
    // PKG_ALLOW_UNVERIFIED=1 is set explicitly. A mismatch is always refused.
    let allow_unverified = std::env::var("PKG_ALLOW_UNVERIFIED").as_deref() == Ok("1");
    match fetch(&format!("{src}.sha256")) {
        Ok(side) => {
            let text = String::from_utf8_lossy(&side);
            let want = text.split_whitespace().next().unwrap_or("").to_lowercase();
            if want.is_empty() {
                if !allow_unverified {
                    return Err(format!(
                        "empty {src}.sha256 sidecar; refusing unverified install \
                         (set PKG_ALLOW_UNVERIFIED=1 to override)"
                    ));
                }
            } else if want != sha {
                return Err(format!("sha256 mismatch: want {want}, got {sha}"));
            }
        }
        Err(_) => {
            if !allow_unverified {
                return Err(format!(
                    "no {src}.sha256 sidecar; refusing unverified install \
                     (set PKG_ALLOW_UNVERIFIED=1 to override)"
                ));
            }
        }
    }
    // signature stub: a real build will verify a <src>.sig here.

    std::fs::create_dir_all(store).map_err(|e| format!("mkdir {}: {e}", store.display()))?;

    // Decompress if gzip, then extract tar.
    let tar_bytes: Vec<u8> = if bytes.starts_with(&[0x1f, 0x8b]) {
        let mut out = Vec::new();
        flate2::read::GzDecoder::new(&bytes[..])
            .read_to_end(&mut out)
            .map_err(|e| format!("gunzip: {e}"))?;
        out
    } else {
        bytes.clone()
    };

    let mut files = 0usize;
    let mut ar = tar::Archive::new(&tar_bytes[..]);
    for entry in ar.entries().map_err(|e| format!("tar: {e}"))? {
        let mut entry = entry.map_err(|e| format!("tar entry: {e}"))?;
        if entry.unpack_in(store).map_err(|e| format!("unpack: {e}"))? {
            if entry.header().entry_type().is_file() {
                files += 1;
            }
        }
    }

    let name = src
        .rsplit('/')
        .next()
        .unwrap_or(src)
        .trim_start_matches("file:")
        .to_string();
    let ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let line = format!("{name}\t{sha}\t{files}\t{ts}\n");
    let mpath: PathBuf = store.join(MANIFEST);
    let mut f = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&mpath)
        .map_err(|e| format!("manifest {}: {e}", mpath.display()))?;
    f.write_all(line.as_bytes()).map_err(|e| e.to_string())?;

    Ok(read_manifest(store))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_tar(name: &str, body: &[u8]) -> Vec<u8> {
        let mut b = tar::Builder::new(Vec::new());
        let mut h = tar::Header::new_gnu();
        h.set_size(body.len() as u64);
        h.set_mode(0o644);
        h.set_cksum();
        b.append_data(&mut h, name, body).unwrap();
        b.into_inner().unwrap()
    }

    #[test]
    fn install_extracts_and_appends_manifest() {
        let tmp = tempfile::tempdir().unwrap();
        let tar = make_tar("hello.txt", b"hi");
        let tar_path = tmp.path().join("hello.tar");
        std::fs::write(&tar_path, &tar).unwrap();
        std::fs::write(
            format!("{}.sha256", tar_path.display()),
            format!("{}  hello.tar\n", sha256_hex(&tar)),
        )
        .unwrap();

        let store = tmp.path().join("upper");
        let src = format!("file://{}", tar_path.display());
        let m = install(&src, &store).expect("install should succeed");

        assert_eq!(std::fs::read(store.join("hello.txt")).unwrap(), b"hi");
        assert!(m.entries.iter().any(|e| e.name == "hello.tar" && e.files == 1));
        assert!(store.join(MANIFEST).exists());
    }

    #[test]
    fn install_rejects_missing_sidecar() {
        let tmp = tempfile::tempdir().unwrap();
        let tar = make_tar("hello.txt", b"hi");
        let tar_path = tmp.path().join("hello.tar");
        std::fs::write(&tar_path, &tar).unwrap();
        // deliberately NO .sha256 sidecar
        let store = tmp.path().join("upper");
        let src = format!("file://{}", tar_path.display());
        let err = install(&src, &store).unwrap_err();
        assert!(err.contains("refusing unverified install"), "got: {err}");
        assert!(!store.join("hello.txt").exists(), "must not extract unverified");
    }

    #[test]
    fn install_rejects_bad_sha() {
        let tmp = tempfile::tempdir().unwrap();
        let tar = make_tar("hello.txt", b"hi");
        let tar_path = tmp.path().join("hello.tar");
        std::fs::write(&tar_path, &tar).unwrap();
        std::fs::write(
            format!("{}.sha256", tar_path.display()),
            "0000000000000000000000000000000000000000000000000000000000000000  hello.tar\n",
        )
        .unwrap();

        let store = tmp.path().join("upper");
        let src = format!("file://{}", tar_path.display());
        let err = install(&src, &store).unwrap_err();
        assert!(err.contains("sha256 mismatch"), "got: {err}");
        assert!(!store.join("hello.txt").exists(), "must not extract on bad sha");
    }
}
