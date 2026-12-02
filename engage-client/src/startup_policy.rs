/// Horizon provides the application's NUL-terminated display version in a fixed buffer.
pub fn supported_version(raw: &[u8]) -> bool {
    raw.starts_with(b"2.0.0\0")
}

/// Use game asset names (including their case) for the synchronous bundle read.
/// Some routes have no script edits; only embedded recipes need verification.
pub fn required_scripts(cid: Option<&str>) -> Vec<String> {
    match cid {
        None => ["Hub_Solanel", "Hub_SolanelCommon_P0", "Hub_SolanelCommon_P3"]
            .iter().map(|name| name.to_string()).collect(),
        Some(cid) => {
            let stem = cid.strip_prefix("CID_").unwrap_or(cid);
            vec![stem.to_owned(), format!("{stem}_Kizuna")]
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_supported_game_passes_before_native_initialization() {
        assert!(supported_version(b"2.0.0\0"));
        for version in [b"1.0.0\0".as_slice(), b"2.0.1\0", b"2.0.0", b"2.0.0a\0", b"\0", b"\xff\0"] {
            assert!(!supported_version(version));
        }
    }

    #[test]
    fn hub_and_chapter_checks_include_secondary_scripts() {
        assert_eq!(required_scripts(None), ["Hub_Solanel", "Hub_SolanelCommon_P0", "Hub_SolanelCommon_P3"]);
        assert_eq!(required_scripts(Some("CID_M002")), ["M002", "M002_Kizuna"]);
        assert_eq!(required_scripts(Some("CID_G002"))[0], "G002");
    }
}
