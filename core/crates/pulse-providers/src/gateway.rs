//! GatewayAddress.swift: check the typed authority before URL parsing can
//! normalize it (notably abbreviated IPv4 addresses and backslashes).
use crate::profile_http::fingerprint;
use pulse_model::{UsageRoute, UsageScope};
use url::Url;

fn allows_plain_http(host: &str) -> bool {
    let name = host.trim_matches(['[', ']']).to_ascii_lowercase();
    if name == "localhost"
        || name.ends_with(".localhost")
        || name.ends_with(".local")
        || name == "::1"
    {
        return true;
    }
    if name.contains(':')
        && (name.starts_with("fc") || name.starts_with("fd") || name.starts_with("fe80:"))
    {
        return true;
    }
    let octets: Result<Vec<_>, _> = name.split('.').map(str::parse::<u8>).collect();
    matches!(
        octets.as_deref(),
        Ok([127 | 10, _, _, _] | [192, 168, _, _] | [169, 254, _, _] | [172, 16..=31, _, _])
    )
}

pub fn root(typed: &str, suffixes: &[&str]) -> Option<String> {
    let trimmed = typed.trim();
    let (scheme, rest) = trimmed.split_once("://").unwrap_or(("https", trimmed));
    let authority = rest.split('/').next()?;
    if authority.is_empty()
        || authority.contains(['@', '%'])
        || rest.contains(['?', '#', '\\'])
        || trimmed.chars().any(char::is_control)
    {
        return None;
    }
    let url = Url::parse(&format!("{scheme}://{rest}")).ok()?;
    let host = url.host_str()?;
    let typed_host = authority
        .strip_prefix('[')
        .and_then(|s| s.split_once(']'))
        .map(|(h, _)| h)
        .or_else(|| authority.split(':').next())?;
    match url.scheme() {
        "https" => (),
        "http" if allows_plain_http(typed_host) && allows_plain_http(host) => (),
        _ => return None,
    }
    let path = url.path().trim_end_matches('/');
    let prefix = suffixes
        .iter()
        .filter_map(|suffix| path.strip_suffix(suffix))
        .min_by_key(|p| p.len())
        .unwrap_or(path)
        .trim_end_matches('/');
    Some(format!("{}://{authority}{prefix}", url.scheme()))
}

pub fn scope(address: Option<&str>, key: Option<&str>) -> Option<UsageScope> {
    let root = root(address?, &["/v1"])?;
    let id = fingerprint(key.filter(|k| !k.is_empty())?);
    Some(UsageScope {
        route: UsageRoute::Endpoint,
        organization: Some(root.to_lowercase()),
        identity: Some(id),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    // GatewayAddressTests.bareHostBecomesHTTPS, typedSuffixesAreTrimmed, longestSuffixWins,
    // pathPrefixIsKept, unnamedSuffixesSurvive
    #[test]
    fn routing() {
        for typed in [
            "gateway.example.com",
            "https://gateway.example.com",
            "https://gateway.example.com/",
            "https://gateway.example.com/v1",
            "https://gateway.example.com/v1/",
            "https://gateway.example.com/v1/usage",
        ] {
            assert_eq!(
                root(typed, &["/v1", "/v1/usage"]).unwrap() + "/v1/usage",
                "https://gateway.example.com/v1/usage"
            );
        }
        assert_eq!(
            root("example.com/gateway/v1", &["/v1"]).unwrap() + "/v1/usage",
            "https://example.com/gateway/v1/usage"
        );
        assert_eq!(
            root("example.com/api/v2", &[]).unwrap() + "/status",
            "https://example.com/api/v2/status"
        );
    }
    // GatewayAddressTests.privateHTTPIsAllowed, neighboursOfPrivateRangesAreRefused,
    // ipv6PrefixesDoNotMatchNames, publicHTTPIsRefused, misleadingURLsAreRefused, nonHTTPSchemesAreRefused
    #[test]
    fn authority() {
        for host in [
            "localhost",
            "127.0.0.1",
            "10.0.0.5",
            "192.168.1.9",
            "172.16.0.1",
            "172.31.255.254",
            "169.254.1.1",
            "nas.local",
            "[fd00::1]",
            "[fe80::1]",
        ] {
            assert!(root(&format!("http://{host}:8080"), &[]).is_some());
        }
        for host in [
            "172.15.0.1",
            "172.32.0.1",
            "11.0.0.1",
            "192.169.0.1",
            "169.255.0.1",
            "fd00.example.com",
            "fcgateway.example.com",
        ] {
            assert!(!allows_plain_http(host));
        }
        for typed in [
            "http://gateway.example.com",
            "https://u:p@example.invalid/",
            "https://gateway.example.com/#@evil",
            "https://gateway.example.com/?x=y",
            "file:///etc/passwd",
            "ftp://example.com",
            "https://",
            "   ",
            "",
        ] {
            assert!(root(typed, &[]).is_none());
        }
    }
}
