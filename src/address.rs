use url::Url;

/// Interpret a location bar entry as an HTTP(S) URL or a DuckDuckGo search.
pub fn destination(input: &str) -> Result<Option<String>, &'static str> {
    let input = input.trim();
    if input.is_empty() {
        return Ok(None);
    }

    if input.contains("://") {
        let url = Url::parse(input).map_err(|_| "That address is not valid.")?;
        if !matches!(url.scheme(), "http" | "https") || url.host_str().is_none() {
            return Err("Only HTTP and HTTPS addresses are supported.");
        }
        if !url.username().is_empty() || url.password().is_some() {
            return Err("Addresses containing credentials are not supported.");
        }
        return Ok(Some(url.into()));
    }

    let host = input.split('/').next().unwrap_or(input);
    let looks_like_address = !input.chars().any(char::is_whitespace)
        && (host.contains('.')
            || host == "localhost"
            || host.starts_with("localhost:")
            || host.starts_with("[::1]"));
    if looks_like_address {
        let url =
            Url::parse(&format!("https://{input}")).map_err(|_| "That address is not valid.")?;
        if !url.username().is_empty() || url.password().is_some() {
            return Err("Addresses containing credentials are not supported.");
        }
        return Ok(Some(url.into()));
    }

    let mut url = Url::parse("https://duckduckgo.com/").expect("static URL");
    url.query_pairs_mut().append_pair("q", input);
    Ok(Some(url.into()))
}

#[cfg(test)]
mod tests {
    use super::destination;

    #[test]
    fn recognizes_addresses_and_searches() {
        assert_eq!(
            destination(" example.com/path "),
            Ok(Some("https://example.com/path".into()))
        );
        assert_eq!(
            destination("http://localhost:3000"),
            Ok(Some("http://localhost:3000/".into()))
        );
        assert_eq!(
            destination("rust browser"),
            Ok(Some("https://duckduckgo.com/?q=rust+browser".into()))
        );
        assert_eq!(destination(" "), Ok(None));
    }

    #[test]
    fn rejects_unsupported_schemes() {
        assert!(destination("file:///etc/passwd").is_err());
        assert!(destination("https://").is_err());
        assert!(destination("https://trusted.example@evil.example/").is_err());
        assert!(destination("trusted.example@evil.example").is_err());
    }
}
