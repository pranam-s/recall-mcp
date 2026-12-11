//! API-key authentication middleware for the HTTP transports.
//!
//! The 2026 MCP ecosystem has an auth gap (only a small minority of servers
//! implement any auth); Recall-MCP closes it for local deployments: set
//! `RECALL_MCP_API_KEY` and every `/v1/*` + `/mcp` request must present the key
//! as `Authorization: Bearer <key>` or `X-API-Key: <key>`.

use axum::extract::State;
use axum::http::Request;
use axum::middleware::Next;
use axum::response::Response;
use subtle::ConstantTimeEq;

use crate::error::unauthorized;
use crate::state::AppState;

/// Every key presented on the request, from `X-API-Key` and/or
/// `Authorization: Bearer`. Both headers are collected so a bogus value in
/// one can never shadow a valid key in the other: authentication accepts
/// the request when ANY presented candidate matches.
pub fn presented_keys(headers: &axum::http::HeaderMap) -> Vec<String> {
    let mut keys = Vec::new();
    if let Some(value) = headers.get("x-api-key").and_then(|v| v.to_str().ok()) {
        let trimmed = value.trim();
        if !trimmed.is_empty() {
            keys.push(trimmed.to_string());
        }
    }
    if let Some(auth) = headers.get("authorization").and_then(|v| v.to_str().ok())
        && let Some((scheme, key)) = auth.split_once(' ')
        && scheme.eq_ignore_ascii_case("bearer")
    {
        let trimmed = key.trim();
        if !trimmed.is_empty() {
            keys.push(trimmed.to_string());
        }
    }
    keys
}

/// The first presented key (`X-API-Key` wins), for callers that only need
/// one candidate for bucketing/logging.
pub fn presented_key(headers: &axum::http::HeaderMap) -> Option<String> {
    presented_keys(headers).into_iter().next()
}

/// Constant-time byte comparison (subtle `ConstantTimeEq`), so a forged key
/// cannot be probed byte-by-byte through timing. Differing lengths fail —
/// the leak of "wrong length" is negligible next to the local threat model.
pub(crate) fn keys_match(presented: &str, expected: &str) -> bool {
    presented.as_bytes().ct_eq(expected.as_bytes()).into()
}

pub async fn require_api_key(
    State(state): State<AppState>,
    request: Request<axum::body::Body>,
    next: Next,
) -> Response {
    let Some(expected) = &state.api_key else {
        return next.run(request).await;
    };
    let keys = presented_keys(request.headers());
    // Any presented candidate may authenticate; each comparison is
    // constant-time (see `keys_match`).
    if keys.iter().any(|presented| keys_match(presented, expected)) {
        next.run(request).await
    } else if keys.is_empty() {
        unauthorized("missing API key")
    } else {
        unauthorized("invalid API key")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_bearer_and_x_api_key() {
        let mut h = axum::http::HeaderMap::new();
        assert_eq!(presented_key(&h), None);
        h.insert("authorization", "Bearer abc".parse().unwrap());
        assert_eq!(presented_key(&h).as_deref(), Some("abc"));
        h.remove("authorization");
        h.insert("x-api-key", " xyz ".parse().unwrap());
        assert_eq!(presented_key(&h).as_deref(), Some("xyz"));
        h.insert("authorization", "Basic abc".parse().unwrap());
        assert_eq!(
            presented_key(&h).as_deref(),
            Some("xyz"),
            "x-api-key wins over non-bearer"
        );
        h.remove("x-api-key");
        assert_eq!(presented_key(&h), None, "non-bearer scheme is ignored");
        h.insert("authorization", "Bearer  ".parse().unwrap());
        assert_eq!(presented_key(&h), None, "blank bearer is ignored");
    }

    #[test]
    fn either_header_may_match_even_when_the_other_is_bogus() {
        let mut h = axum::http::HeaderMap::new();
        h.insert("x-api-key", "bogus".parse().unwrap());
        h.insert("authorization", "Bearer secret".parse().unwrap());
        let keys = presented_keys(&h);
        assert_eq!(keys, vec!["bogus".to_string(), "secret".to_string()]);
        assert!(
            keys.iter().any(|k| keys_match(k, "secret")),
            "valid Bearer must not be shadowed by a bogus X-API-Key"
        );
        // Mirror image: bogus Bearer, valid X-API-Key.
        h.insert("x-api-key", "secret".parse().unwrap());
        h.insert("authorization", "Bearer bogus".parse().unwrap());
        let keys = presented_keys(&h);
        assert!(keys.iter().any(|k| keys_match(k, "secret")));
        // Neither matches.
        h.insert("x-api-key", "nope".parse().unwrap());
        h.insert("authorization", "Bearer nope2".parse().unwrap());
        let keys = presented_keys(&h);
        assert!(!keys.iter().any(|k| keys_match(k, "secret")));
    }

    #[test]
    fn keys_match_is_exact_and_length_sensitive() {
        assert!(keys_match("secret", "secret"));
        assert!(!keys_match("secreT", "secret"), "case must matter");
        assert!(
            !keys_match("secret ", "secret"),
            "no trimming after extraction"
        );
        assert!(!keys_match("secr", "secret"), "shorter must fail");
        assert!(!keys_match("secret-longer", "secret"), "longer must fail");
        assert!(!keys_match("", "secret"), "empty must fail");
    }
}
