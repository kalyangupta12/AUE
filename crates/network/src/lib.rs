//! Bounded HTTP Range transport client for AUE:
//! - Strict `206 Partial Content` probe with immediate abort on `200 OK` (Regression I)
//! - Exact `Content-Range` parsing and `identity` Content-Encoding verification
//! - Transparent HTTP decompression disabled
//! - Cross-origin redirect credential stripping & SSRF loopback check
//! - Chunk-level byte accounting callback on all read paths (Regression C)
//! - `Retry-After` parsing, jittered backoff, expired-URL detection (`401`/`403`/`404`)

use aue_security::{is_cross_origin, is_private_or_loopback_host, SecurityError};
use futures_util::StreamExt;
use reqwest::header::{
    ACCEPT_ENCODING, AUTHORIZATION, CONTENT_ENCODING, CONTENT_RANGE, COOKIE, ETAG, IF_RANGE,
    LAST_MODIFIED, RANGE, RETRY_AFTER,
};
use reqwest::{redirect, Client, Response, StatusCode};
use serde::{Deserialize, Serialize};
use std::time::Duration;
use thiserror::Error;
use url::Url;

#[derive(Debug, Error)]
pub enum NetworkError {
    #[error(transparent)]
    Security(#[from] SecurityError),

    #[error("Range requests are not supported by the origin server (received HTTP {status})")]
    RangeNotSupported { status: u16 },

    #[error("Invalid or mismatched Content-Range response: {0}")]
    WrongRangeResponse(String),

    #[error("Unsupported Content-Encoding '{0}' (expected identity for byte-exact ranges)")]
    NonIdentityEncoding(String),

    #[error("Authorization required or signed URL may have expired (HTTP {status})")]
    AuthRequiredOrExpired { status: u16 },

    #[error("Server rate-limited or temporarily unavailable (HTTP {status}, retry after {retry_after_secs:?}s)")]
    ServerThrottled {
        status: u16,
        retry_after_secs: Option<u64>,
    },

    #[error("Remote resource changed (ETag/length mismatch): {0}")]
    ResourceChanged(String),

    #[error("HTTP request failed (status {status:?}): {detail}")]
    Http { status: Option<u16>, detail: String },

    #[error("Connection or read timed out: {0}")]
    Timeout(String),

    #[error("Response body ended early: received {received} of {expected} bytes")]
    ShortRead { received: u64, expected: u64 },
}

impl NetworkError {
    pub fn is_retryable(&self) -> bool {
        match self {
            NetworkError::ServerThrottled { .. }
            | NetworkError::Timeout(_)
            | NetworkError::ShortRead { .. } => true,
            NetworkError::Http {
                status: Some(s), ..
            } => *s >= 500 || *s == 408 || *s == 429,
            NetworkError::Http { status: None, .. } => true,
            _ => false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ContentRangeInfo {
    pub start: u64,
    pub end: u64,
    pub total_length: Option<u64>,
}

/// Parse `Content-Range: bytes <start>-<end>/<total|*>`.
pub fn parse_content_range(header_val: &str) -> Result<ContentRangeInfo, NetworkError> {
    let trimmed = header_val.trim();
    let rest = trimmed.strip_prefix("bytes ").ok_or_else(|| {
        NetworkError::WrongRangeResponse(format!("missing 'bytes ' prefix: {trimmed}"))
    })?;
    let (range_part, total_part) = rest
        .split_once('/')
        .ok_or_else(|| NetworkError::WrongRangeResponse(format!("missing '/': {trimmed}")))?;
    let (start_s, end_s) = range_part
        .split_once('-')
        .ok_or_else(|| NetworkError::WrongRangeResponse(format!("missing '-': {trimmed}")))?;
    let start: u64 = start_s
        .trim()
        .parse()
        .map_err(|_| NetworkError::WrongRangeResponse(format!("invalid start: {trimmed}")))?;
    let end: u64 = end_s
        .trim()
        .parse()
        .map_err(|_| NetworkError::WrongRangeResponse(format!("invalid end: {trimmed}")))?;
    if end < start {
        return Err(NetworkError::WrongRangeResponse(format!(
            "end < start: {trimmed}"
        )));
    }
    let total_length =
        if total_part.trim() == "*" {
            None
        } else {
            Some(total_part.trim().parse::<u64>().map_err(|_| {
                NetworkError::WrongRangeResponse(format!("invalid total: {trimmed}"))
            })?)
        };
    if let Some(total) = total_length {
        if end >= total {
            return Err(NetworkError::WrongRangeResponse(format!(
                "end {end} >= total {total}"
            )));
        }
    }
    Ok(ContentRangeInfo {
        start,
        end,
        total_length,
    })
}

/// Parse `Retry-After` integer seconds (HTTP-date falls back to None).
pub fn parse_retry_after(header_val: &str) -> Option<u64> {
    header_val.trim().parse::<u64>().ok().map(|s| s.min(3600))
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProbeResult {
    pub final_url: String,
    pub total_length: u64,
    pub etag: Option<String>,
    pub etag_is_strong: bool,
    pub last_modified: Option<String>,
    pub supports_range: bool,
}

#[derive(Debug, Clone)]
pub struct NetworkConfig {
    pub connect_timeout: Duration,
    pub read_timeout: Duration,
    pub allow_local: bool,
    pub user_agent: String,
    pub max_redirects: usize,
}

impl Default for NetworkConfig {
    fn default() -> Self {
        Self {
            connect_timeout: Duration::from_secs(15),
            read_timeout: Duration::from_secs(30),
            allow_local: false,
            user_agent: format!(
                "AUE/{} (Airborne Unpacking Engine)",
                env!("CARGO_PKG_VERSION")
            ),
            max_redirects: 8,
        }
    }
}

#[derive(Clone)]
pub struct HttpClient {
    client: Client,
    cfg: NetworkConfig,
}

impl HttpClient {
    pub fn new(cfg: NetworkConfig) -> Result<Self, NetworkError> {
        let allow_local = cfg.allow_local;
        let max_redirects = cfg.max_redirects;

        let policy = redirect::Policy::custom(move |attempt| {
            if attempt.previous().len() >= max_redirects {
                return attempt.error("too many redirects");
            }
            let next = attempt.url();
            if !matches!(next.scheme(), "http" | "https") {
                return attempt.error("redirect to disallowed URL scheme");
            }
            if !allow_local {
                if let Some(host) = next.host_str() {
                    if is_private_or_loopback_host(host) {
                        return attempt.error("redirect to private or loopback address blocked");
                    }
                }
            }
            // `reqwest` 0.12 automatically strips Authorization, Proxy-Authorization,
            // Cookie, and Cookie2 headers on cross-host redirects (`remove_sensitive_headers`).
            // Keep explicit scheme/origin checks here; re-verify scheme/host on cross-origin hops.
            if let Some(prev) = attempt.previous().last() {
                if is_cross_origin(prev, next)
                    && prev.scheme() == "https"
                    && next.scheme() == "http"
                {
                    return attempt.error("refusing downgrade redirect from https to http");
                }
            }
            attempt.follow()
        });

        // Disable automatic HTTP decompression so Range offsets map 1:1 to wire bytes.
        let client = Client::builder()
            .connect_timeout(cfg.connect_timeout)
            .read_timeout(cfg.read_timeout)
            .pool_max_idle_per_host(8)
            .user_agent(&cfg.user_agent)
            .redirect(policy)
            .no_gzip()
            .no_brotli()
            .no_deflate()
            .no_zstd()
            .build()
            .map_err(|e| NetworkError::Http {
                status: None,
                detail: e.to_string(),
            })?;

        Ok(Self { client, cfg })
    }

    pub fn allow_local(&self) -> bool {
        self.cfg.allow_local
    }

    /// Perform a strict bounded `GET Range: bytes=0-0` probe.
    /// Aborts immediately without reading body if server responds `200 OK` or non-206.
    pub async fn probe_range<F>(
        &self,
        url: &Url,
        auth_header: Option<&str>,
        cookie_header: Option<&str>,
        mut on_bytes: F,
    ) -> Result<ProbeResult, NetworkError>
    where
        F: FnMut(u64),
    {
        let mut req = self
            .client
            .get(url.clone())
            .header(RANGE, "bytes=0-0")
            .header(ACCEPT_ENCODING, "identity");
        if let Some(a) = auth_header {
            req = req.header(AUTHORIZATION, a);
        }
        if let Some(c) = cookie_header {
            req = req.header(COOKIE, c);
        }

        let resp = req.send().await.map_err(map_reqwest_error)?;
        let status = resp.status();

        if status == StatusCode::UNAUTHORIZED
            || status == StatusCode::FORBIDDEN
            || status == StatusCode::NOT_FOUND
        {
            return Err(NetworkError::AuthRequiredOrExpired {
                status: status.as_u16(),
            });
        }
        if status == StatusCode::TOO_MANY_REQUESTS || status == StatusCode::SERVICE_UNAVAILABLE {
            let retry_after_secs = resp
                .headers()
                .get(RETRY_AFTER)
                .and_then(|v| v.to_str().ok())
                .and_then(parse_retry_after);
            return Err(NetworkError::ServerThrottled {
                status: status.as_u16(),
                retry_after_secs,
            });
        }
        if status == StatusCode::OK {
            // Regression I: drop response immediately — NEVER buffer full body!
            drop(resp);
            return Err(NetworkError::RangeNotSupported {
                status: status.as_u16(),
            });
        }
        if status != StatusCode::PARTIAL_CONTENT {
            let code = status.as_u16();
            drop(resp);
            return Err(NetworkError::Http {
                status: Some(code),
                detail: "expected 206 Partial Content during range probe".into(),
            });
        }

        verify_identity_encoding(&resp)?;

        let cr_val = resp
            .headers()
            .get(CONTENT_RANGE)
            .and_then(|v| v.to_str().ok())
            .ok_or_else(|| {
                NetworkError::WrongRangeResponse("missing Content-Range header".into())
            })?;
        let cr = parse_content_range(cr_val)?;
        if cr.start != 0 || cr.end != 0 {
            return Err(NetworkError::WrongRangeResponse(format!(
                "expected bytes 0-0, got {}-{}",
                cr.start, cr.end
            )));
        }
        let total_length = cr.total_length.ok_or_else(|| {
            NetworkError::WrongRangeResponse("Content-Range total length is '*'".into())
        })?;

        let final_url = resp.url().to_string();
        let etag = resp
            .headers()
            .get(ETAG)
            .and_then(|v| v.to_str().ok())
            .map(|s| s.to_string());
        let etag_is_strong = etag
            .as_deref()
            .map(|e| !e.trim_start().starts_with("W/"))
            .unwrap_or(false);
        let last_modified = resp
            .headers()
            .get(LAST_MODIFIED)
            .and_then(|v| v.to_str().ok())
            .map(|s| s.to_string());

        // Read exactly 1 byte (abort if server sends oversized body).
        let mut bytes_read: u64 = 0;
        let mut stream = resp.bytes_stream();
        while let Some(chunk_res) = stream.next().await {
            let chunk = chunk_res.map_err(map_reqwest_error)?;
            bytes_read = bytes_read.saturating_add(chunk.len() as u64);
            on_bytes(chunk.len() as u64);
            if bytes_read > 1 {
                return Err(NetworkError::WrongRangeResponse(
                    "probe response body exceeded 1 byte".into(),
                ));
            }
        }
        if bytes_read != 1 {
            return Err(NetworkError::ShortRead {
                received: bytes_read,
                expected: 1,
            });
        }

        Ok(ProbeResult {
            final_url,
            total_length,
            etag,
            etag_is_strong,
            last_modified,
            supports_range: true,
        })
    }

    /// Fetch an exact inclusive byte range `[start, end]` into a `Vec<u8>` (intended for
    /// bounded metadata reads such as EOCD, ZIP64 record, Central Directory, and Local Headers).
    pub async fn fetch_range_bytes<F>(
        &self,
        url: &Url,
        start: u64,
        end: u64,
        if_range_etag: Option<&str>,
        auth_header: Option<&str>,
        cookie_header: Option<&str>,
        mut on_bytes: F,
    ) -> Result<Vec<u8>, NetworkError>
    where
        F: FnMut(u64),
    {
        let expected_len = end
            .checked_sub(start)
            .and_then(|d| d.checked_add(1))
            .ok_or_else(|| NetworkError::WrongRangeResponse("invalid range bounds".into()))?;
        let mut out = Vec::with_capacity(expected_len.min(16 * 1024 * 1024) as usize);
        let mut stream = self
            .open_range_bytes_stream(url, start, end, if_range_etag, auth_header, cookie_header)
            .await?;

        while let Some(chunk_res) = stream.next().await {
            let chunk = chunk_res.map_err(map_reqwest_error)?;
            let new_len = (out.len() as u64).saturating_add(chunk.len() as u64);
            on_bytes(chunk.len() as u64);
            if new_len > expected_len {
                return Err(NetworkError::WrongRangeResponse(format!(
                    "range response exceeded expected {expected_len} bytes"
                )));
            }
            out.extend_from_slice(&chunk);
        }
        if out.len() as u64 != expected_len {
            return Err(NetworkError::ShortRead {
                received: out.len() as u64,
                expected: expected_len,
            });
        }
        Ok(out)
    }

    /// Open a validated `206 Partial Content` byte stream for `[start, end]`.
    pub async fn open_range_bytes_stream(
        &self,
        url: &Url,
        start: u64,
        end: u64,
        if_range_etag: Option<&str>,
        auth_header: Option<&str>,
        cookie_header: Option<&str>,
    ) -> Result<impl futures_util::Stream<Item = reqwest::Result<bytes::Bytes>>, NetworkError> {
        if end < start {
            return Err(NetworkError::WrongRangeResponse(format!(
                "range end {end} < start {start}"
            )));
        }
        let mut req = self
            .client
            .get(url.clone())
            .header(RANGE, format!("bytes={start}-{end}"))
            .header(ACCEPT_ENCODING, "identity");
        if let Some(etag) = if_range_etag {
            req = req.header(IF_RANGE, etag);
        }
        if let Some(a) = auth_header {
            req = req.header(AUTHORIZATION, a);
        }
        if let Some(c) = cookie_header {
            req = req.header(COOKIE, c);
        }

        let resp = req.send().await.map_err(map_reqwest_error)?;
        let status = resp.status();
        if status == StatusCode::UNAUTHORIZED
            || status == StatusCode::FORBIDDEN
            || status == StatusCode::NOT_FOUND
        {
            return Err(NetworkError::AuthRequiredOrExpired {
                status: status.as_u16(),
            });
        }
        if status == StatusCode::TOO_MANY_REQUESTS || status == StatusCode::SERVICE_UNAVAILABLE {
            let retry_after_secs = resp
                .headers()
                .get(RETRY_AFTER)
                .and_then(|v| v.to_str().ok())
                .and_then(parse_retry_after);
            return Err(NetworkError::ServerThrottled {
                status: status.as_u16(),
                retry_after_secs,
            });
        }
        if status == StatusCode::OK && if_range_etag.is_some() {
            drop(resp);
            return Err(NetworkError::ResourceChanged(
                "origin returned 200 OK instead of 206 for If-Range request".into(),
            ));
        }
        if status == StatusCode::OK {
            drop(resp);
            return Err(NetworkError::RangeNotSupported {
                status: status.as_u16(),
            });
        }
        if status != StatusCode::PARTIAL_CONTENT {
            let code = status.as_u16();
            drop(resp);
            return Err(NetworkError::Http {
                status: Some(code),
                detail: format!("expected 206 Partial Content for range {start}-{end}"),
            });
        }

        verify_identity_encoding(&resp)?;

        let cr_val = resp
            .headers()
            .get(CONTENT_RANGE)
            .and_then(|v| v.to_str().ok())
            .ok_or_else(|| {
                NetworkError::WrongRangeResponse("missing Content-Range header".into())
            })?;
        let cr = parse_content_range(cr_val)?;
        if cr.start != start || cr.end != end {
            return Err(NetworkError::WrongRangeResponse(format!(
                "requested {start}-{end}, server returned {}-{}",
                cr.start, cr.end
            )));
        }

        Ok(resp.bytes_stream())
    }
}

fn verify_identity_encoding(resp: &Response) -> Result<(), NetworkError> {
    if let Some(enc) = resp
        .headers()
        .get(CONTENT_ENCODING)
        .and_then(|v| v.to_str().ok())
    {
        let lower = enc.trim().to_ascii_lowercase();
        if !lower.is_empty() && lower != "identity" {
            return Err(NetworkError::NonIdentityEncoding(enc.to_string()));
        }
    }
    Ok(())
}

fn map_reqwest_error(err: reqwest::Error) -> NetworkError {
    if err.is_timeout() {
        NetworkError::Timeout(err.to_string())
    } else {
        NetworkError::Http {
            status: err.status().map(|s| s.as_u16()),
            detail: err.to_string(),
        }
    }
}

/// Coalesce adjacent sorted ranges `(start, end_inclusive)` when gap <= `max_gap`
/// and merged length <= `max_batch`.
pub fn coalesce_ranges(ranges: &[(u64, u64)], max_gap: u64, max_batch: u64) -> Vec<(u64, u64)> {
    if ranges.is_empty() {
        return Vec::new();
    }
    let mut sorted = ranges.to_vec();
    sorted.sort_unstable_by_key(|r| r.0);
    let mut merged = vec![sorted[0]];
    for &(s, e) in &sorted[1..] {
        let last = merged.last_mut().unwrap();
        let gap = s.saturating_sub(last.1.saturating_add(1));
        let combined_len = e.max(last.1).saturating_sub(last.0).saturating_add(1);
        if gap <= max_gap && combined_len <= max_batch {
            last.1 = last.1.max(e);
        } else {
            merged.push((s, e));
        }
    }
    merged
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_valid_content_range() {
        let cr = parse_content_range("bytes 0-1023/4096").unwrap();
        assert_eq!(cr.start, 0);
        assert_eq!(cr.end, 1023);
        assert_eq!(cr.total_length, Some(4096));

        let cr_star = parse_content_range("bytes 5-9/*").unwrap();
        assert_eq!(cr_star.total_length, None);
    }

    #[test]
    fn rejects_invalid_content_range() {
        assert!(parse_content_range("items 0-1/2").is_err());
        assert!(parse_content_range("bytes 10-5/20").is_err());
        assert!(parse_content_range("bytes 0-10/10").is_err());
    }

    #[test]
    fn coalesces_nearby_ranges_within_limits() {
        let input = vec![(0, 100), (120, 200), (5000, 5100)];
        let out = coalesce_ranges(&input, 64, 1024);
        assert_eq!(out, vec![(0, 200), (5000, 5100)]);
    }
}
