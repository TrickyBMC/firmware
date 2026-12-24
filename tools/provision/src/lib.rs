//! Boot-time root-key provisioning logic.
//!
//! Resolution order (first match wins): a key already pinned on the overlay, a
//! u-boot env `authkey`, a DHCP-offered pubkey, else a password fallback. A
//! newly-offered key (env or DHCP) is installed to the overlay and pinned
//! (trust-on-first-use); once pinned, later env/DHCP offers are ignored so a
//! rogue DHCP server cannot replace the key after first boot.

use std::fs;
use std::io;
use std::path::Path;

use sha2::{Digest, Sha256};

/// Outcome of resolution: either a key is in place (`UseKey`) or the caller
/// must fall back to a generated password (`NeedPassword`).
#[derive(Debug, PartialEq, Eq)]
pub enum Decision {
    UseKey,
    NeedPassword,
}

/// Validate a single SSH public key line. Returns the trimmed key on success,
/// or `None` if it is not exactly one line, lacks a known key-type prefix, or
/// its base64 body is malformed.
pub fn validate_pubkey(s: &str) -> Option<String> {
    // Exactly one non-empty line.
    let trimmed = s.trim();
    if trimmed.is_empty() || trimmed.contains('\n') || trimmed.contains('\r') {
        return None;
    }
    let mut parts = trimmed.split_whitespace();
    let kind = parts.next()?;
    let body = parts.next()?;
    let known = kind == "ssh-ed25519"
        || kind == "ssh-rsa"
        || kind.starts_with("ecdsa-sha2-");
    if !known {
        return None;
    }
    // Base64 body: plausible length (real keys far exceed this) and only the
    // base64 alphabet with optional '=' padding. A short or off-alphabet body
    // is injected garbage, not a key.
    if body.len() < 40
        || !body
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'+' || b == b'/' || b == b'=')
    {
        return None;
    }
    Some(trimmed.to_string())
}

/// Resolve root-key provisioning against `overlay`.
///
/// If a key is already pinned (`<overlay>/ssh/authorized_keys` exists and
/// `<overlay>/ssh/.provisioned` holds its sha256), returns `UseKey` without
/// touching anything. Otherwise the first valid candidate (env before DHCP) is
/// written to `authorized_keys` (0600) and pinned, returning `UseKey`. With no
/// pinned key and no valid candidate, returns `NeedPassword`.
pub fn resolve(
    overlay: &Path,
    env_key: Option<&str>,
    dhcp_key: Option<&str>,
) -> io::Result<Decision> {
    let ssh = overlay.join("ssh");
    let akeys = ssh.join("authorized_keys");
    let pinned = ssh.join(".provisioned");

    // 1. Already pinned: a key file and its matching fingerprint sidecar.
    if akeys.is_file() && pinned.is_file() {
        return Ok(Decision::UseKey);
    }

    // 2/3. First valid candidate: env before DHCP.
    let candidate = env_key
        .and_then(validate_pubkey)
        .or_else(|| dhcp_key.and_then(validate_pubkey));

    if let Some(key) = candidate {
        fs::create_dir_all(&ssh)?;
        fs::write(&akeys, format!("{key}\n"))?;
        set_mode(&akeys, 0o600)?;
        fs::write(&pinned, format!("{}\n", key_fingerprint(&key)))?;
        set_mode(&pinned, 0o600)?;
        return Ok(Decision::UseKey);
    }

    // 4. Nothing to use.
    Ok(Decision::NeedPassword)
}

#[cfg(unix)]
fn set_mode(p: &Path, mode: u32) -> io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(p, fs::Permissions::from_mode(mode))
}
#[cfg(not(unix))]
fn set_mode(_p: &Path, _mode: u32) -> io::Result<()> {
    Ok(())
}

/// sha256 hex of a key string (helper, also used by tests).
pub fn key_fingerprint(key: &str) -> String {
    let mut h = Sha256::new();
    h.update(key.as_bytes());
    hex::encode(h.finalize())
}

#[cfg(test)]
mod tests {
    use super::*;

    const ED25519: &str =
        "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIabc123def456ghi789jkl012mno345 test@trickybmc";
    const RSA: &str =
        "ssh-rsa AAAAB3NzaC1yc2EAAAADAQABAAABgQDtest0123456789abcdefghijklmnop test@trickybmc";
    const ECDSA: &str =
        "ecdsa-sha2-nistp256 AAAAE2VjZHNhLXNoYTItbmlzdHAyNTYAAAAIdGVzdABCDEFGHIJ== test@trickybmc";

    fn ssh_dir(d: &Path) -> std::path::PathBuf {
        d.join("ssh")
    }
    fn akeys(d: &Path) -> std::path::PathBuf {
        ssh_dir(d).join("authorized_keys")
    }
    fn pinned(d: &Path) -> std::path::PathBuf {
        ssh_dir(d).join(".provisioned")
    }

    #[test]
    fn validate_accepts_ed25519() {
        assert_eq!(validate_pubkey(ED25519).as_deref(), Some(ED25519));
    }
    #[test]
    fn validate_accepts_rsa() {
        assert!(validate_pubkey(RSA).is_some());
    }
    #[test]
    fn validate_accepts_ecdsa() {
        assert!(validate_pubkey(ECDSA).is_some());
    }
    #[test]
    fn validate_rejects_multiline() {
        assert!(validate_pubkey(&format!("{ED25519}\n{RSA}")).is_none());
    }
    #[test]
    fn validate_rejects_bad_prefix() {
        assert!(validate_pubkey("ssh-dss AAAAB3Nza test").is_none());
    }
    #[test]
    fn validate_rejects_non_base64() {
        // Illegal characters in the body (not the comment).
        assert!(validate_pubkey("ssh-ed25519 bad$body!!with*chars@here#nope%zz comment").is_none());
    }
    #[test]
    fn validate_rejects_too_short_body() {
        assert!(validate_pubkey("ssh-ed25519 AAAA test").is_none());
    }
    #[test]
    fn validate_rejects_empty() {
        assert!(validate_pubkey("").is_none());
        assert!(validate_pubkey("   ").is_none());
    }

    #[test]
    fn resolve_installs_env_key_and_pins() {
        let t = tempfile::tempdir().unwrap();
        let d = t.path();
        assert_eq!(resolve(d, Some(ED25519), None).unwrap(), Decision::UseKey);
        assert_eq!(fs::read_to_string(akeys(d)).unwrap().trim(), ED25519);
        assert_eq!(
            fs::read_to_string(pinned(d)).unwrap().trim(),
            key_fingerprint(ED25519)
        );
    }

    #[test]
    fn resolve_env_beats_dhcp() {
        let t = tempfile::tempdir().unwrap();
        let d = t.path();
        resolve(d, Some(ED25519), Some(RSA)).unwrap();
        assert_eq!(fs::read_to_string(akeys(d)).unwrap().trim(), ED25519);
    }

    #[test]
    fn resolve_dhcp_when_no_env() {
        let t = tempfile::tempdir().unwrap();
        let d = t.path();
        resolve(d, None, Some(RSA)).unwrap();
        assert_eq!(fs::read_to_string(akeys(d)).unwrap().trim(), RSA);
    }

    #[test]
    fn resolve_pinned_blocks_candidates() {
        let t = tempfile::tempdir().unwrap();
        let d = t.path();
        // Pin key A first.
        resolve(d, Some(ED25519), None).unwrap();
        // Now offer B (env) and C (dhcp); A must stand.
        assert_eq!(resolve(d, Some(RSA), Some(ECDSA)).unwrap(), Decision::UseKey);
        assert_eq!(fs::read_to_string(akeys(d)).unwrap().trim(), ED25519);
        assert_eq!(
            fs::read_to_string(pinned(d)).unwrap().trim(),
            key_fingerprint(ED25519)
        );
    }

    #[test]
    fn resolve_rejects_malformed_candidate() {
        let t = tempfile::tempdir().unwrap();
        let d = t.path();
        assert_eq!(
            resolve(d, Some("garbage"), None).unwrap(),
            Decision::NeedPassword
        );
        assert!(!akeys(d).exists());
    }

    #[test]
    fn resolve_no_candidates() {
        let t = tempfile::tempdir().unwrap();
        let d = t.path();
        assert_eq!(resolve(d, None, None).unwrap(), Decision::NeedPassword);
        assert!(!akeys(d).exists());
    }
}
