//! Jira Cloud: connecting with an email and an API token.
//!
//! The token is kept only in the system's credential store, one entry per
//! site and email (`jira/<host>/<email>`); the settings keep the site and
//! the email. Rumbo calls Jira only when the person connects or uses the
//! tasks they connected it for.

use serde_json::Value;

use crate::account::{AccountError, Store, SystemStore, agent};

/// Where to create an API token for Jira Cloud.
pub const TOKEN_URL: &str = "https://id.atlassian.com/manage-profile/security/api-tokens";

/// Who the token belongs to, as Jira says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JiraUser {
    pub name: String,
    pub account_id: String,
}

/// A site as the person typed it (`acme`, `acme.atlassian.net` or an
/// address copied from the browser) as its base address
/// (`https://acme.atlassian.net`). Only Jira Cloud sites.
pub fn normalize_site(input: &str) -> Option<String> {
    let s = input.trim().to_ascii_lowercase();
    let s = s
        .strip_prefix("https://")
        .or_else(|| s.strip_prefix("http://"))
        .unwrap_or(&s);
    let host = s.split(['/', '?', '#']).next().unwrap_or_default();
    let host = if host.contains('.') {
        host.to_string()
    } else {
        format!("{host}.atlassian.net")
    };
    let cloud = host.ends_with(".atlassian.net") || host.ends_with(".jira.com");
    let name = host.split('.').next().unwrap_or_default();
    let valid_name =
        !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-');
    (cloud && valid_name).then(|| format!("https://{host}"))
}

/// The credential store entry of a site's token for one email.
fn token_key(site: &str, email: &str) -> String {
    let host = site.trim_start_matches("https://");
    format!("jira/{host}/{}", email.trim().to_lowercase())
}

/// `Basic` authorization for an email and a token.
fn basic(email: &str, token: &str) -> String {
    format!("Basic {}", base64(format!("{email}:{token}").as_bytes()))
}

fn base64(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b = [
            chunk[0],
            chunk.get(1).copied().unwrap_or(0),
            chunk.get(2).copied().unwrap_or(0),
        ];
        let n = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(TABLE[(n >> (18 - 6 * i) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

/// GETs a Jira address with the email and token.
fn get(site: &str, email: &str, token: &str, path: &str) -> Result<Value, AccountError> {
    let mut response = agent()
        .get(&format!("{site}{path}"))
        .header("Accept", "application/json")
        .header("Authorization", &basic(email, token))
        .call()
        .map_err(|e| AccountError::Network(e.to_string()))?;
    let status = response.status().as_u16();
    let text = response
        .body_mut()
        .read_to_string()
        .map_err(|e| AccountError::Network(e.to_string()))?;
    match status {
        200..=299 => serde_json::from_str(&text).map_err(|e| AccountError::Other(e.to_string())),
        401 | 403 => Err(AccountError::Unauthorized),
        404 => Err(AccountError::Other("site not found".into())),
        _ => Err(AccountError::Other(format!("Jira answered {status}"))),
    }
}

fn user_from(v: &Value) -> Option<JiraUser> {
    Some(JiraUser {
        name: v.get("displayName")?.as_str()?.to_string(),
        account_id: v.get("accountId")?.as_str()?.to_string(),
    })
}

/// Checks the email and token with the site, then keeps the token in the
/// credential store. `site` is a base address from [`normalize_site`].
pub fn connect(site: &str, email: &str, token: &str) -> Result<JiraUser, AccountError> {
    let (email, token) = (email.trim(), token.trim());
    if email.is_empty() || token.is_empty() {
        return Err(AccountError::Unauthorized);
    }
    let me = get(site, email, token, "/rest/api/3/myself")?;
    let user =
        user_from(&me).ok_or_else(|| AccountError::Other("Jira did not say who you are".into()))?;
    SystemStore.set(&token_key(site, email), token)?;
    Ok(user)
}

/// The kept token of a site and email, if there is one.
pub fn token(site: &str, email: &str) -> Option<String> {
    token_in(&SystemStore, site, email)
}

fn token_in(store: &dyn Store, site: &str, email: &str) -> Option<String> {
    store.get(&token_key(site, email))
}

/// Forgets the token of a site and email. The caller drops them from the
/// settings.
pub fn disconnect(site: &str, email: &str) -> Result<(), AccountError> {
    SystemStore.delete(&token_key(site, email))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::collections::HashMap;

    #[test]
    fn normalizes_sites() {
        let acme = Some("https://acme.atlassian.net".to_string());
        assert_eq!(normalize_site("acme"), acme);
        assert_eq!(normalize_site(" Acme.atlassian.net "), acme);
        assert_eq!(
            normalize_site("https://acme.atlassian.net/jira/software/projects/WEB/boards/1"),
            acme
        );
        assert_eq!(normalize_site("http://acme.atlassian.net"), acme);
        assert_eq!(
            normalize_site("old.jira.com").as_deref(),
            Some("https://old.jira.com")
        );
    }

    #[test]
    fn refuses_sites_that_are_not_jira_cloud() {
        for s in [
            "",
            "jira.example.com",
            "https://evil.com/acme.atlassian.net",
            "a b",
        ] {
            assert_eq!(normalize_site(s), None, "{s}");
        }
    }

    #[test]
    fn encodes_basic_authorization() {
        assert_eq!(base64(b""), "");
        assert_eq!(base64(b"f"), "Zg==");
        assert_eq!(base64(b"fo"), "Zm8=");
        assert_eq!(base64(b"foo"), "Zm9v");
        assert_eq!(base64(b"foobar"), "Zm9vYmFy");
        assert_eq!(basic("a@b.c", "tok"), "Basic YUBiLmM6dG9r");
    }

    #[test]
    fn reads_who_the_token_belongs_to() {
        let v: Value =
            serde_json::from_str(r#"{"accountId":"5b10","displayName":"Ana Pérez","active":true}"#)
                .unwrap();
        assert_eq!(
            user_from(&v),
            Some(JiraUser {
                name: "Ana Pérez".into(),
                account_id: "5b10".into()
            })
        );
        assert_eq!(user_from(&Value::Null), None);
    }

    #[derive(Default)]
    struct Memory(RefCell<HashMap<String, String>>);

    impl Store for Memory {
        fn get(&self, key: &str) -> Option<String> {
            self.0.borrow().get(key).cloned()
        }
        fn set(&self, key: &str, value: &str) -> Result<(), AccountError> {
            self.0.borrow_mut().insert(key.into(), value.into());
            Ok(())
        }
        fn delete(&self, key: &str) -> Result<(), AccountError> {
            self.0.borrow_mut().remove(key);
            Ok(())
        }
    }

    #[test]
    fn one_token_per_site_and_email() {
        let store = Memory::default();
        let site = "https://acme.atlassian.net";
        store.set(&token_key(site, "Ana@Acme.com"), "t1").unwrap();
        assert_eq!(
            token_in(&store, site, "ana@acme.com").as_deref(),
            Some("t1")
        );
        assert_eq!(token_in(&store, site, "otra@acme.com"), None);
        assert_eq!(
            token_key(site, "ana@acme.com"),
            "jira/acme.atlassian.net/ana@acme.com"
        );
    }
}
