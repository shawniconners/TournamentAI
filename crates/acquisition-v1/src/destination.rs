use crate::{Definition, Grant, Result};
use std::net::IpAddr;
pub fn url(text: &str) -> Result<url::Url> {
    if text.len() > 8192 || text.contains(['\\', '\r', '\n', '\t']) {
        return Err("acquisition_url");
    }
    let u = url::Url::parse(text).map_err(|_| "acquisition_url")?;
    if u.scheme() != "https"
        || u.port_or_known_default() != Some(443)
        || !u.username().is_empty()
        || u.password().is_some()
        || u.fragment().is_some()
        || u.query().is_some()
        || u.path().contains('%')
        || !matches!(u.host(), Some(url::Host::Domain(_)))
    {
        return Err("acquisition_public_https_required");
    }
    Ok(u)
}
pub fn public(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(a) => {
            let [a, b, c, _] = a.octets();
            !(a == 0
                || a == 10
                || a == 127
                || a >= 224
                || a == 100 && (64..=127).contains(&b)
                || a == 169 && b == 254
                || a == 172 && (16..=31).contains(&b)
                || a == 192 && (b == 168 || b == 0 || b == 2 || b == 88 && c == 99)
                || a == 198 && (b == 18 || b == 19 || b == 51 && c == 100)
                || a == 203 && b == 0 && c == 113)
        }
        IpAddr::V6(a) => {
            if let Some(v) = a.to_ipv4_mapped() {
                return public(IpAddr::V4(v));
            }
            let s = a.segments();
            (s[0] & 0xe000) == 0x2000
                && !(s[0] == 0x2001 && (s[1] <= 0x1ff || s[1] == 0xdb8))
                && !(s[0] == 0x2002)
                && !(s[0] == 0x3fff && (s[1] & 0xf000) == 0)
        }
    }
}
pub fn authorized(u: &url::Url, g: &Grant) -> Result<()> {
    let mut base = u.clone();
    base.set_query(None);
    url(base.as_str())?;
    let route = g
        .routes
        .iter()
        .find(|r| {
            u.origin().ascii_serialization() == r.origin
                && (u.path() == r.path_prefix
                    || u.path()
                        .starts_with(&format!("{}/", r.path_prefix.trim_end_matches('/'))))
        })
        .ok_or("acquisition_destination_not_authorized")?;
    for (k, v) in u.query_pairs() {
        if !route.query_parameters.iter().any(|p| p == k.as_ref()) {
            return Err("acquisition_parameter_not_authorized");
        }
        if let Some(values) = g.query_constraints.get(k.as_ref()) {
            if !values.iter().any(|s| s == v.as_ref()) {
                return Err("acquisition_parameter_value_not_authorized");
            }
        }
    }
    for k in g.query_constraints.keys() {
        if !u.query_pairs().any(|(p, _)| p.as_ref() == k) {
            return Err("acquisition_required_parameter_missing");
        }
    }
    Ok(())
}
pub fn initial(d: &Definition, g: &Grant) -> Result<url::Url> {
    d.validate()?;
    g.validate()?;
    g.authorize_response(d)?;
    if d.source_id != g.source_id || d.credential_binding != g.credential_binding {
        return Err("acquisition_source_authority");
    }
    if let Some(crate::Authentication::Query { parameter }) = &g.authentication {
        if d.query.contains_key(parameter) {
            return Err("acquisition_credential_parameter_reserved");
        }
    }
    if let crate::Pagination::Cursor { parameter, .. } = &d.pagination {
        if d.query.contains_key(parameter) {
            return Err("acquisition_cursor_literal_forbidden");
        }
    }
    let mut u = url(&d.url)?;
    for (k, v) in &d.query {
        u.query_pairs_mut().append_pair(k, v);
    }
    authorized(&u, g)?;
    Ok(u)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn no_private_or_ambiguous_destinations() {
        for s in [
            "127.0.0.1",
            "10.0.0.1",
            "169.254.169.254",
            "100.64.0.1",
            "172.16.0.1",
            "192.168.1.1",
            "::1",
            "fc00::1",
            "fe80::1",
            "::ffff:127.0.0.1",
            "64:ff9b::7f00:1",
            "2002:7f00:1::1",
            "2001:db8::1",
        ] {
            assert!(!public(s.parse().unwrap()), "{s}");
        }
        assert!(public("8.8.8.8".parse().unwrap()));
        for s in [
            "http://example.com/",
            "https://127.0.0.1/",
            "https://[::1]/",
            "https://example.com:8443/",
            "https://user:pass@example.com/",
            "https://example.com/#x",
            "file:///x",
            "https://example.com/?token=secret",
        ] {
            assert!(url(s).is_err(), "{s}");
        }
    }
}
