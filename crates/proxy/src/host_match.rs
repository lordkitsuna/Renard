//! The shared check for hosts equal to a domain or subdomains of it.

/// Whether `host` equals `domain` or is a subdomain of it.
pub(crate) fn is_host_under(host: &str, domain: &str) -> bool {
    host == domain || host.ends_with(&format!(".{domain}"))
}

#[cfg(test)]
mod tests {
    use super::is_host_under;

    #[test]
    fn equal_and_subdomain_hosts_match() {
        assert!(
            is_host_under("googlevideo.com", "googlevideo.com"),
            "equal hosts match"
        );
        assert!(
            is_host_under("rr1---sn-abc.googlevideo.com", "googlevideo.com"),
            "subdomains match"
        );
    }

    #[test]
    fn lookalike_hosts_do_not_match() {
        assert!(
            !is_host_under("evilgooglevideo.com", "googlevideo.com"),
            "no dot separator, no match"
        );
        assert!(
            !is_host_under("googlevideo.com.evil.com", "googlevideo.com"),
            "suffix after the domain, no match"
        );
    }
}
