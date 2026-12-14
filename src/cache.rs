//! Response caching headers for the JSON APIs.
//!
//! Every successful response gets a strong `ETag`, a short `Cache-Control` and
//! a `Vary: Accept-Language` (the same resource is rendered per locale), so
//! repeat requests can be answered with `304 Not Modified` by clients and
//! proxies instead of touching the database again.

use std::{future::Future, pin::Pin};

use axum::{
    body::{Body, to_bytes},
    extract::Request,
    http::{HeaderValue, Method, StatusCode, header},
    middleware::Next,
    response::Response,
};

/// How long a response may be reused. Imports change results at runtime, so
/// this stays deliberately short.
const MAX_AGE_SECS: u32 = 60;

/// Bodies larger than this are passed through untouched (the APIs only serve
/// small JSON documents).
const MAX_BODY_BYTES: usize = 8 * 1024 * 1024;

/// Which paths the cache middleware may touch.
#[derive(Debug, Clone, Copy)]
pub struct CacheConfig {
    /// Only these path prefixes are cacheable; empty means every path.
    pub only_prefixes: &'static [&'static str],
    /// Paths that are never cacheable (health, docs, schema).
    pub skip_prefixes: &'static [&'static str],
}

impl CacheConfig {
    pub const fn all() -> Self {
        Self {
            only_prefixes: &[],
            skip_prefixes: &[],
        }
    }

    pub const fn only(prefixes: &'static [&'static str]) -> Self {
        Self {
            only_prefixes: prefixes,
            skip_prefixes: &[],
        }
    }

    pub const fn skip(mut self, prefixes: &'static [&'static str]) -> Self {
        self.skip_prefixes = prefixes;
        self
    }

    fn allows(self, path: &str) -> bool {
        !self
            .skip_prefixes
            .iter()
            .any(|prefix| path.starts_with(prefix))
            && (self.only_prefixes.is_empty()
                || self
                    .only_prefixes
                    .iter()
                    .any(|prefix| path.starts_with(prefix)))
    }
}

pub fn cache_headers(
    config: CacheConfig,
) -> impl Fn(Request, Next) -> Pin<Box<dyn Future<Output = Response> + Send>> + Clone + Send + 'static
{
    move |req, next| {
        Box::pin(async move {
            // Only successful reads are cacheable; a mutation response must
            // never be stored.
            if !matches!(*req.method(), Method::GET | Method::HEAD)
                || !config.allows(req.uri().path())
            {
                return next.run(req).await;
            }

            let if_none_match = req.headers().get(header::IF_NONE_MATCH).cloned();
            let response = next.run(req).await;

            // Only complete answers are cacheable; errors stay uncached.
            if response.status() != StatusCode::OK {
                return response;
            }

            let (mut parts, body) = response.into_parts();

            // A body that is already known to be too large is passed through
            // untouched instead of being buffered and replaced with an error.
            if parts
                .headers
                .get(header::CONTENT_LENGTH)
                .and_then(|value| value.to_str().ok())
                .and_then(|value| value.parse::<usize>().ok())
                .is_some_and(|length| length > MAX_BODY_BYTES)
            {
                return Response::from_parts(parts, body);
            }

            let Ok(bytes) = to_bytes(body, MAX_BODY_BYTES).await else {
                parts.status = StatusCode::INTERNAL_SERVER_ERROR;
                return Response::from_parts(parts, Body::from("response too large to cache"));
            };

            let etag = format!("\"{:016x}\"", hash(&bytes));

            let Ok(etag_value) = HeaderValue::from_str(&etag) else {
                return Response::from_parts(parts, Body::from(bytes));
            };

            parts.headers.insert(header::ETAG, etag_value);

            if let Ok(cache_control) =
                HeaderValue::from_str(&format!("public, max-age={MAX_AGE_SECS}"))
            {
                parts.headers.insert(header::CACHE_CONTROL, cache_control);
            }
            let varies_on_language = parts
                .headers
                .get_all(header::VARY)
                .iter()
                .filter_map(|value| value.to_str().ok())
                .any(|value| {
                    value
                        .split(',')
                        .any(|field| field.trim().eq_ignore_ascii_case("accept-language"))
                });
            if !varies_on_language {
                parts
                    .headers
                    .append(header::VARY, HeaderValue::from_static("Accept-Language"));
            }

            if is_fresh(if_none_match.as_ref(), &etag) {
                parts.status = StatusCode::NOT_MODIFIED;
                parts.headers.remove(header::CONTENT_TYPE);
                parts.headers.remove(header::CONTENT_LENGTH);

                return Response::from_parts(parts, Body::empty());
            }

            if let Ok(length) = HeaderValue::from_str(&bytes.len().to_string()) {
                parts.headers.insert(header::CONTENT_LENGTH, length);
            }

            Response::from_parts(parts, Body::from(bytes))
        })
    }
}

/// `If-None-Match` matching, including weak validators.
fn is_fresh(if_none_match: Option<&HeaderValue>, etag: &str) -> bool {
    let Some(value) = if_none_match.and_then(|value| value.to_str().ok()) else {
        return false;
    };

    value.split(',').any(|candidate| {
        let candidate = candidate.trim();

        candidate == etag || candidate.strip_prefix("W/") == Some(etag)
    })
}

/// FNV-1a: fast and, unlike `DefaultHasher`, guaranteed to produce the same
/// ETag across processes and Rust versions, so validators stay stable across
/// deploys and toolchain upgrades.
fn hash(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for &byte in bytes {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prefix_rules() {
        let only = CacheConfig::only(&["/ingredients"]);
        assert!(only.allows("/ingredients/5"));
        assert!(!only.allows("/health"));

        let all = CacheConfig::all().skip(&["/health", "/docs"]);
        assert!(all.allows("/compounds"));
        assert!(!all.allows("/health"));
        assert!(!all.allows("/docs"));
    }
}
