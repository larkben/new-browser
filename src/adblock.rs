// A small built-in list of dedicated advertising and tracking hosts. This is
// deliberately conservative and is not a substitute for maintained filter lists.
pub const HOSTS: &[&str] = &[
    "doubleclick.net", "googlesyndication.com", "googleadservices.com",
    "adnxs.com", "adsrvr.org", "criteo.com", "criteo.net", "taboola.com",
    "outbrain.com", "advertising.com", "amazon-adsystem.com", "scorecardresearch.com",
];

pub fn rules_json() -> String {
    let escaped = HOSTS.iter().map(|host| host.replace('.', "\\.")).collect::<Vec<_>>().join("|");
    serde_json::json!([{
        "trigger": {
            "url-filter": format!("^https?://([^/]*\\.)?({escaped})([:/]|$)"),
            "resource-type": ["image", "style-sheet", "script", "font", "media", "raw", "svg-document", "popup"]
        },
        "action": { "type": "block" }
    }]).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn produces_valid_webkit_rules() {
        let rules: serde_json::Value = serde_json::from_str(&rules_json()).unwrap();
        let pattern = rules[0]["trigger"]["url-filter"].as_str().unwrap();
        assert!(pattern.contains("doubleclick\\.net"));
        assert!(!rules[0]["trigger"]["resource-type"].as_array().unwrap().iter().any(|kind| kind == "document"));
    }
}
