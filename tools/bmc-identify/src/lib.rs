//! Board identification from AST SoC straps.
//!
//! The *key* depends only on stable hardware: the SoC silicon revision and the
//! hardware strap register. Live GPIO state and per-unit identifiers (the BMC
//! MAC) are recorded for diagnostics but never enter the key, and the MAC is
//! redacted from any blob we ask a user to submit.

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;

/// A board fingerprint. Only `silicon_rev` and `scu_strap` form the key.
#[derive(Debug, Clone, Serialize)]
pub struct Fingerprint {
    pub silicon_rev: u32,  // SCU 0x1E6E207C
    pub scu_strap: u32,    // SCU 0x1E6E2070
    pub gpio_data: u32,    // GPIO 0x1E780000 (live; diagnostic only)
    pub dt_model: String,
    pub dt_compatible: String,
    /// Per-unit identifier (BMC MAC). Never keyed, and never serialized to
    /// stdout: `skip_serializing` keeps it out of the JSON the CLI prints on the
    /// unknown-board path, so copy-pasting the whole output can't leak it.
    /// submit_blob also omits it.
    #[serde(skip_serializing)]
    pub unit_mac: Option<String>,
}

impl Fingerprint {
    /// Stable board key: SoC rev + hardware strap only.
    pub fn key(&self) -> String {
        let canon = format!("{:08x}:{:08x}", self.silicon_rev, self.scu_strap);
        hex::encode(&Sha256::digest(canon.as_bytes())[..4])
    }
}

#[derive(Debug, Deserialize)]
pub struct Board {
    pub model: String,
    #[serde(default)]
    pub notes: String,
}

#[derive(Debug, Deserialize)]
pub struct BoardTable {
    #[serde(default)]
    pub boards: BTreeMap<String, Board>,
}

impl BoardTable {
    pub fn parse(s: &str) -> Result<Self, toml::de::Error> {
        toml::from_str(s)
    }
}

/// Look the fingerprint up in the table by its key.
pub fn match_board<'a>(fp: &Fingerprint, table: &'a BoardTable) -> Option<&'a Board> {
    table.boards.get(&fp.key())
}

/// A blob to submit for an unknown board. Includes the stable fingerprint and
/// diagnostics, but NEVER the per-unit MAC.
pub fn submit_blob(fp: &Fingerprint) -> String {
    serde_json::json!({
        "key": fp.key(),
        "silicon_rev": format!("{:#010x}", fp.silicon_rev),
        "scu_strap": format!("{:#010x}", fp.scu_strap),
        "gpio_data": format!("{:#010x}", fp.gpio_data),
        "dt_model": fp.dt_model,
        "dt_compatible": fp.dt_compatible,
    })
    .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    // Real Z9PE-D16 straps read over P2A (silicon rev A1, hw strap).
    fn z9ped16() -> Fingerprint {
        Fingerprint {
            silicon_rev: 0x0101_0303,
            scu_strap: 0x0a19_c496,
            gpio_data: 0xffff_ffbd,
            dt_model: "TrickyBMC AST2300 (Z9PE-D16)".into(),
            dt_compatible: "trickybmc,z9ped16".into(),
            unit_mac: None,
        }
    }

    #[test]
    fn shipped_board_matches() {
        let table = BoardTable::parse(include_str!("../boards.toml")).unwrap();
        let b = match_board(&z9ped16(), &table).expect("Z9PE-D16 must match");
        assert!(b.model.contains("Z9PE-D16"), "got {}", b.model);
    }

    #[test]
    fn mutated_fingerprint_does_not_match() {
        let table = BoardTable::parse(include_str!("../boards.toml")).unwrap();
        let mut fp = z9ped16();
        fp.scu_strap ^= 0x1; // flip one strap bit
        assert!(match_board(&fp, &table).is_none());
    }

    #[test]
    fn submit_blob_redacts_unit_mac() {
        let mut fp = z9ped16();
        // A non-MAC sentinel (a literal MAC would trip the repo's secret scrub,
        // and the redaction logic is value-agnostic anyway).
        let secret = "UNIT-MAC-SENTINEL-DO-NOT-LEAK";
        fp.unit_mac = Some(secret.to_string());
        let blob = submit_blob(&fp);
        assert!(!blob.contains(secret), "submit blob leaked the unit MAC");
        assert!(blob.contains(&fp.key()), "submit blob should carry the key");
    }

    #[test]
    fn fingerprint_json_never_contains_unit_mac() {
        // The CLI prints the whole Fingerprint as JSON on the unknown-board path;
        // unit_mac must never appear there either.
        let mut fp = z9ped16();
        let secret = "UNIT-MAC-SENTINEL-DO-NOT-LEAK";
        fp.unit_mac = Some(secret.to_string());
        let json = serde_json::to_string_pretty(&fp).unwrap();
        assert!(!json.contains(secret), "fingerprint JSON leaked the unit MAC");
        assert!(!json.contains("unit_mac"), "unit_mac field must be skipped");
    }
}
