use url::Url;

/// A host or subdomain matches only on a DNS label boundary.
pub fn matches(url: &str, sites: &[String]) -> bool {
    let Ok(url) = Url::parse(url) else {
        return false;
    };
    let Some(host) = url.host_str() else {
        return false;
    };
    let host = host.trim_end_matches('.').to_ascii_lowercase();
    sites.iter().any(|site| {
        host == *site
            || host
                .strip_suffix(site)
                .is_some_and(|prefix| prefix.ends_with('.'))
    })
}

pub fn normalize_site(input: &str) -> Result<String, &'static str> {
    let input = input.trim();
    if input.is_empty() {
        return Err("Enter a domain, such as example.com.");
    }
    let address = if input.contains("://") {
        input.to_owned()
    } else {
        format!("https://{input}")
    };
    let parsed = Url::parse(&address).map_err(|_| "Enter a valid domain, such as example.com.")?;
    if !matches!(parsed.scheme(), "http" | "https")
        || !parsed.username().is_empty()
        || parsed.password().is_some()
        || parsed.port().is_some()
        || parsed.path() != "/"
        || parsed.query().is_some()
        || parsed.fragment().is_some()
    {
        return Err("Enter a domain without a path, port, or credentials.");
    }
    let host = parsed
        .host_str()
        .ok_or("Enter a valid domain.")?
        .trim_end_matches('.')
        .to_ascii_lowercase();
    if !host.contains('.') || host.parse::<std::net::IpAddr>().is_ok() {
        return Err("Enter a domain, such as example.com.");
    }
    Ok(host)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn matches_domains_and_subdomains_without_false_suffixes() {
        let sites = vec![normalize_site("Example.COM").unwrap()];
        assert!(matches("https://example.com/a", &sites));
        assert!(matches("https://www.example.com/a", &sites));
        assert!(!matches("https://notexample.com/", &sites));
        assert!(!matches("https://example.com.attacker.test/", &sites));
        assert!(!matches("current://home/", &sites));
    }
    #[test]
    fn validates_inputs() {
        assert_eq!(
            normalize_site("https://www.example.com/"),
            Ok("www.example.com".into())
        );
        assert!(normalize_site("example.com/path").is_err());
        assert!(normalize_site("example.com:8080").is_err());
        assert!(normalize_site("bad domain").is_err());
    }
}
