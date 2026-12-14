//! Keep provider selection in sync with frontend/cmake/feature-{twitch,restream}.cmake.

pub(crate) fn configure(
    header: &mut String,
    browser_panels: bool,
    read: impl Fn(&str) -> String,
) -> Vec<String> {
    let mut enabled = Vec::new();
    for provider in ["TWITCH", "RESTREAM"] {
        let id_key = format!("{provider}_CLIENTID");
        let hash_key = format!("{provider}_HASH");
        let id = read(&id_key);
        let hash = read(&hash_key);
        let valid = browser_panels
            && !id.is_empty()
            && !hash.is_empty()
            && hash.bytes().all(|byte| byte.is_ascii_hexdigit());
        let (id, hash) = if valid {
            enabled.push(provider.to_owned());
            (id.as_str(), hash.as_str())
        } else {
            ("", "0")
        };
        *header = header.replace(&format!("@{id_key}@"), id);
        *header = header.replace(&format!("@{hash_key}@"), hash);
    }
    enabled
}
