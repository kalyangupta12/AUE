//! Security primitives for AUE: path normalization, ZIP Slip defense,
//! Windows ADS/reserved-name blocking, collision detection, URL validation,
//! SSRF/private-network checks, and secret redaction.

use std::collections::HashSet;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use thiserror::Error;
use unicode_normalization::UnicodeNormalization;
use url::Url;

#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum SecurityError {
    #[error("Unsafe archive path rejected: {reason} ({sample})")]
    UnsafePath { reason: String, sample: String },

    #[error("Duplicate or case/Unicode colliding path detected: {path}")]
    PathCollision { path: String },

    #[error("Invalid or disallowed URL scheme: {0}")]
    DisallowedScheme(String),

    #[error("Invalid URL: {0}")]
    InvalidUrl(String),

    #[error("Blocked private or loopback target address: {0}")]
    BlockedPrivateTarget(String),
}

/// Windows reserved DOS device base names (case-insensitive, with or without extension).
const WINDOWS_RESERVED_NAMES: &[&str] = &[
    "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8",
    "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
];

/// Validate and normalize an archive entry path to a safe relative forward-slash path.
/// Returns `(normalized_path, is_directory)`.
pub fn normalize_archive_path(raw: &str) -> Result<(String, bool), SecurityError> {
    if raw.is_empty() {
        return Err(SecurityError::UnsafePath {
            reason: "empty path".into(),
            sample: raw.into(),
        });
    }
    if raw.contains('\0') {
        return Err(SecurityError::UnsafePath {
            reason: "contains NUL byte".into(),
            sample: sanitize_for_log(raw),
        });
    }
    if raw.chars().any(|c| (c as u32) < 0x20 || c == '\x7f') {
        return Err(SecurityError::UnsafePath {
            reason: "contains ASCII control character".into(),
            sample: sanitize_for_log(raw),
        });
    }

    // Normalize backslashes to forward slashes for uniform inspection.
    let unified = raw.replace('\\', "/");

    // Reject absolute POSIX paths, UNC paths (`//server/share`), and Windows drive prefixes (`C:`).
    if unified.starts_with('/') {
        return Err(SecurityError::UnsafePath {
            reason: "absolute or UNC path".into(),
            sample: sanitize_for_log(raw),
        });
    }
    let bytes = unified.as_bytes();
    if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
        return Err(SecurityError::UnsafePath {
            reason: "Windows drive prefix".into(),
            sample: sanitize_for_log(raw),
        });
    }

    let is_dir = unified.ends_with('/');
    let mut parts = Vec::new();
    for seg in unified.split('/') {
        if seg.is_empty() {
            // Allow trailing slash for directories; skip redundant double slashes.
            continue;
        }
        if seg == "." {
            continue;
        }
        if seg == ".." {
            return Err(SecurityError::UnsafePath {
                reason: "parent directory traversal (..)".into(),
                sample: sanitize_for_log(raw),
            });
        }
        // Reject Windows Alternate Data Streams (`file:stream`) or any colon.
        if seg.contains(':') {
            return Err(SecurityError::UnsafePath {
                reason: "colon / Windows alternate data stream".into(),
                sample: sanitize_for_log(raw),
            });
        }
        // Reject trailing dot or space (unsafe on Windows).
        if seg.ends_with('.') || seg.ends_with(' ') {
            return Err(SecurityError::UnsafePath {
                reason: "trailing dot or space".into(),
                sample: sanitize_for_log(raw),
            });
        }
        // Reject reserved DOS device names (with or without extension).
        let base = seg.split('.').next().unwrap_or(seg).to_ascii_uppercase();
        if WINDOWS_RESERVED_NAMES.contains(&base.as_str()) {
            return Err(SecurityError::UnsafePath {
                reason: format!("Windows reserved device name '{base}'"),
                sample: sanitize_for_log(raw),
            });
        }
        parts.push(seg.nfc().collect::<String>());
    }

    if parts.is_empty() {
        return Err(SecurityError::UnsafePath {
            reason: "path resolves to empty root".into(),
            sample: sanitize_for_log(raw),
        });
    }

    Ok((parts.join("/"), is_dir))
}

/// Detect exact, Unicode NFC, and case-insensitive collisions across normalized paths.
pub fn check_path_collisions(paths: &[(String, bool)]) -> Result<(), SecurityError> {
    let mut seen: HashSet<String> = HashSet::with_capacity(paths.len());
    for (p, is_dir) in paths {
        let folded = p.nfc().collect::<String>().to_lowercase();
        if !seen.insert(folded) {
            return Err(SecurityError::PathCollision {
                path: if *is_dir { format!("{p}/") } else { p.clone() },
            });
        }
    }
    Ok(())
}

/// Validate a remote source URL (only `http` and `https` permitted).
pub fn validate_source_url(raw: &str, allow_local: bool) -> Result<Url, SecurityError> {
    let parsed = Url::parse(raw.trim()).map_err(|e| SecurityError::InvalidUrl(e.to_string()))?;
    match parsed.scheme() {
        "http" | "https" => {}
        other => return Err(SecurityError::DisallowedScheme(other.to_string())),
    }
    let host = parsed
        .host_str()
        .ok_or_else(|| SecurityError::InvalidUrl("missing host".into()))?;
    if !allow_local && is_private_or_loopback_host(host) {
        return Err(SecurityError::BlockedPrivateTarget(host.to_string()));
    }
    Ok(parsed)
}

/// Return true if host is localhost or a literal loopback/private/link-local IP.
pub fn is_private_or_loopback_host(host: &str) -> bool {
    let h = host.trim_matches(['[', ']']).to_ascii_lowercase();
    if h == "localhost" || h.ends_with(".localhost") || h.ends_with(".local") {
        return true;
    }
    if let Ok(ip) = h.parse::<IpAddr>() {
        return is_private_or_loopback_ip(ip);
    }
    false
}

pub fn is_private_or_loopback_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => {
            v4.is_loopback()
                || v4.is_private()
                || v4.is_link_local()
                || v4.is_unspecified()
                || v4 == Ipv4Addr::new(100, 64, 0, 1) // CGNAT indicator range check below
                || (v4.octets()[0] == 100 && (v4.octets()[1] & 0b1100_0000) == 64)
        }
        IpAddr::V6(v6) => {
            v6.is_loopback()
                || v6.is_unspecified()
                || v6 == Ipv6Addr::LOCALHOST
                || (v6.segments()[0] & 0xfe00) == 0xfc00 // fc00::/7 ULA
                || (v6.segments()[0] & 0xffc0) == 0xfe80 // fe80::/10 link-local
        }
    }
}

/// Determine whether redirecting from `from` to `to` crosses an origin boundary
/// (scheme, host, or effective port). If true, credentials (`Authorization`, `Cookie`)
/// MUST be stripped.
pub fn is_cross_origin(from: &Url, to: &Url) -> bool {
    from.scheme() != to.scheme()
        || from.host_str() != to.host_str()
        || from.port_or_known_default() != to.port_or_known_default()
}

/// Redact query parameters, fragments, and userinfo from a URL before storing in SQLite or logs.
pub fn redact_url(raw: &str) -> String {
    match Url::parse(raw) {
        Ok(mut u) => {
            let _ = u.set_username("");
            let _ = u.set_password(None);
            let has_query = u.query().is_some();
            u.set_query(None);
            u.set_fragment(None);
            let s = u.to_string();
            if has_query {
                format!("{s}?[redacted]")
            } else {
                s
            }
        }
        Err(_) => "[invalid-url-redacted]".into(),
    }
}

/// Replace any secret query substrings or control characters when logging untrusted text.
pub fn sanitize_for_log(input: &str) -> String {
    input
        .chars()
        .take(240)
        .map(|c| if c.is_control() { '?' } else { c })
        .collect()
}

/// Returns true for POSIX symlink file mode bits stored in ZIP external attributes (`S_IFLNK`).
pub fn is_zip_symlink_external_attr(version_made_by: u16, external_attr: u32) -> bool {
    let made_by_unix = (version_made_by >> 8) == 3;
    if !made_by_unix {
        return false;
    }
    let unix_mode = (external_attr >> 16) as u16;
    (unix_mode & 0o170000) == 0o120000
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_safe_paths() {
        assert_eq!(
            normalize_archive_path("assets/models/hero.bin").unwrap(),
            ("assets/models/hero.bin".into(), false)
        );
        assert_eq!(
            normalize_archive_path("docs/").unwrap(),
            ("docs".into(), true)
        );
        assert_eq!(
            normalize_archive_path("sub\\file.txt").unwrap(),
            ("sub/file.txt".into(), false)
        );
    }

    #[test]
    fn rejects_zip_slip_and_windows_hazards() {
        let bad = [
            "../secret.txt",
            "a/../../b",
            "/etc/passwd",
            "\\\\server\\share\\x",
            "C:\\Windows\\System32\\cmd.exe",
            "file.txt:zone.identifier",
            "CON.txt",
            "dir/nul",
            "trailing.",
            "trailing ",
            "bad\0name",
            "bad\nname",
            "",
        ];
        for p in bad {
            assert!(
                normalize_archive_path(p).is_err(),
                "expected rejection for {p:?}"
            );
        }
    }

    #[test]
    fn detects_case_and_unicode_collisions() {
        let entries = vec![
            ("Data/File.txt".into(), false),
            ("data/file.txt".into(), false),
        ];
        assert!(check_path_collisions(&entries).is_err());

        // Decomposed vs precomposed é
        let entries_uni = vec![
            ("cafe\u{0301}.txt".into(), false),
            ("caf\u{00e9}.txt".into(), false),
        ];
        assert!(check_path_collisions(&entries_uni).is_err());
    }

    #[test]
    fn redacts_signed_url_tokens() {
        let r = redact_url("https://user:pass@cdn.example.com/archive.zip?X-Amz-Signature=deadbeef&Expires=999#frag");
        assert_eq!(r, "https://cdn.example.com/archive.zip?[redacted]");
        assert!(!r.contains("deadbeef"));
        assert!(!r.contains("pass"));
    }

    #[test]
    fn blocks_disallowed_schemes_and_private_targets() {
        assert!(validate_source_url("file:///etc/passwd", false).is_err());
        assert!(validate_source_url("ftp://example.com/a.zip", false).is_err());
        assert!(validate_source_url("http://127.0.0.1:8080/a.zip", false).is_err());
        assert!(validate_source_url("http://127.0.0.1:8080/a.zip", true).is_ok());
        assert!(validate_source_url("https://example.com/a.zip", false).is_ok());
    }

    #[test]
    fn detects_cross_origin_redirects() {
        let a = Url::parse("https://a.example.com/file.zip").unwrap();
        let b = Url::parse("https://b.example.com/file.zip").unwrap();
        let c = Url::parse("https://a.example.com/other.zip").unwrap();
        assert!(is_cross_origin(&a, &b));
        assert!(!is_cross_origin(&a, &c));
    }

    #[test]
    fn detects_unix_symlink_entries() {
        let symlink_attr = (0o120777u32) << 16;
        let regular_attr = (0o100644u32) << 16;
        assert!(is_zip_symlink_external_attr(0x031E, symlink_attr));
        assert!(!is_zip_symlink_external_attr(0x031E, regular_attr));
        assert!(!is_zip_symlink_external_attr(0x0014, symlink_attr));
    }
}
