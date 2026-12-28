//! Addresses made for one site, that forward to the real one. A service makes
//! them, or the address of the user takes a tag, which needs no service.
use super::{
    account::Trouble,
    crypto::{Secret, random},
    net,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use url::Url;
use zeroize::Zeroizing;

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
pub enum Service {
    #[default]
    Tag,
    SimpleLogin,
    Addy,
    Relay,
    Fastmail,
}

impl Service {
    pub const ALL: [Self; 5] = [
        Self::Tag,
        Self::SimpleLogin,
        Self::Addy,
        Self::Relay,
        Self::Fastmail,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Tag => "Your address with a tag",
            Self::SimpleLogin => "SimpleLogin",
            Self::Addy => "addy.io",
            Self::Relay => "Firefox Relay",
            Self::Fastmail => "Fastmail",
        }
    }

    fn base(self) -> &'static str {
        match self {
            Self::Tag => "",
            Self::SimpleLogin => "https://app.simplelogin.io",
            Self::Addy => "https://app.addy.io",
            Self::Relay => "https://relay.firefox.com",
            Self::Fastmail => "https://api.fastmail.com",
        }
    }
}

/// How the user wants aliases. The key of the service is encrypted with the
/// vault.
#[derive(Clone, Default, Deserialize, Serialize)]
pub struct Choice {
    pub service: Service,
    /// Where addy.io makes the address.
    pub domain: String,
    pub(super) key: Option<String>,
}

/// `jo+shop4f2a@mail.example`, from the address and the site. Most mail services
/// deliver it to `jo@mail.example`.
fn tagged(email: &str, site: &str) -> Option<String> {
    let (name, domain) = email.trim().rsplit_once('@')?;
    let name = name.split('+').next().filter(|name| !name.is_empty())?;
    let host = Url::parse(site)
        .ok()
        .and_then(|url| url.host_str().map(str::to_owned));
    let host = host.unwrap_or_default();
    let label = host.strip_prefix("www.").unwrap_or(&host);
    let label: String = label
        .split('.')
        .next()
        .unwrap_or_default()
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .take(12)
        .collect();
    let [a, b] = random::<2>()?;
    Some(format!("{name}+{label}{a:02x}{b:02x}@{domain}"))
}

struct Ask {
    path: &'static str,
    header: Zeroizing<String>,
    body: Value,
}

/// The request that makes an address, by the documentation of each service.
fn ask(service: Service, key: &str, domain: &str, site: &str) -> Option<Ask> {
    let (path, header, body) = match service {
        Service::Tag | Service::Fastmail => return None,
        Service::SimpleLogin => (
            "/api/alias/random/new",
            format!("Authentication: {key}"),
            json!({ "note": site }),
        ),
        Service::Addy => (
            "/api/v1/aliases",
            format!("Authorization: Bearer {key}"),
            json!({ "domain": domain, "description": site }),
        ),
        Service::Relay => (
            "/api/v1/relayaddresses/",
            format!("Authorization: Token {key}"),
            json!({ "enabled": true, "description": site, "generated_for": site }),
        ),
    };
    Some(Ask {
        path,
        header: Zeroizing::new(header),
        body,
    })
}

fn given(service: Service, answer: &Value) -> Option<String> {
    let text = match service {
        Service::Tag => return None,
        Service::SimpleLogin => answer.get("alias").or_else(|| answer.get("email")),
        Service::Addy => answer.pointer("/data/email"),
        Service::Relay => answer.get("full_address"),
        Service::Fastmail => answer.pointer("/methodResponses/0/1/created/new/email"),
    }?
    .as_str()?;
    let good = text.len() <= 254
        && text
            .split_once('@')
            .is_some_and(|(a, b)| !a.is_empty() && b.contains('.'))
        && !text.contains(|c: char| c.is_whitespace() || c.is_control());
    good.then(|| text.to_owned())
}

fn call(
    service: Service,
    method: &str,
    path: &str,
    header: &str,
    body: &Value,
) -> Result<Value, Trouble> {
    let base = service.base().to_owned();
    // The integration build has a service of its own on this PC.
    #[cfg(feature = "tab-smoke")]
    let base = std::env::var("COEUR_BROWSER_ALIASES").unwrap_or(base);
    let refused = |text: &str| Trouble::Alias(service.name(), text.to_owned());
    let url = Url::parse(&format!("{base}{path}")).map_err(|_| refused("no address"))?;
    let body = if body.is_null() {
        String::new()
    } else {
        body.to_string()
    };
    let headers = [
        "Accept: application/json",
        "Content-Type: application/json",
        "X-Requested-With: XMLHttpRequest",
        header,
    ];
    let reply =
        net::send(method, &url, &headers, body.as_bytes()).map_err(|failure| match failure {
            net::Failure::Insecure => Trouble::Insecure,
            net::Failure::Unreachable => refused("no answer"),
        })?;
    let answer: Value = serde_json::from_slice(&reply.body).unwrap_or(Value::Null);
    match reply.status {
        200 | 201 => Ok(answer),
        401 | 403 => Err(refused("the key was refused")),
        429 => Err(refused("too many requests")),
        status => {
            let words = ["error", "message", "detail"]
                .iter()
                .find_map(|name| answer.get(name)?.as_str())
                .map(|text| crate::core::clean_label(text, 160));
            Err(refused(&words.unwrap_or_else(|| format!("error {status}"))))
        }
    }
}

/// Makes an address for this site.
pub(super) fn make(
    choice: &Choice,
    key: Option<Secret>,
    email: &str,
    site: &str,
) -> Result<String, Trouble> {
    let service = choice.service;
    let strange = || Trouble::Alias(service.name(), "an unexpected answer".to_owned());
    if service == Service::Tag {
        return tagged(email, site).ok_or(Trouble::Unsupported("its email address has no name"));
    }
    let key = key.ok_or_else(|| Trouble::Alias(service.name(), "the key is missing".to_owned()))?;
    let answer = if let Some(ask) = ask(service, &key, &choice.domain, site) {
        call(service, "POST", ask.path, &ask.header, &ask.body)?
    } else {
        const MASKED: &str = "https://www.fastmail.com/dev/maskedemail";
        let header = Zeroizing::new(format!("Authorization: Bearer {}", key.as_str()));
        let session = call(service, "GET", "/jmap/session", &header, &Value::Null)?;
        let account = session
            .get("primaryAccounts")
            .and_then(|accounts| accounts.get(MASKED)?.as_str())
            .ok_or_else(|| {
                Trouble::Alias(
                    service.name(),
                    "the key gives no access to masked email".to_owned(),
                )
            })?;
        let new = json!({"state": "enabled", "forDomain": site, "description": ""});
        let body = json!({
            "using": ["urn:ietf:params:jmap:core", MASKED],
            "methodCalls": [["MaskedEmail/set", {"accountId": account, "create": {"new": new}}, "0"]],
        });
        call(service, "POST", "/jmap/api/", &header, &body)?
    };
    given(service, &answer).ok_or_else(strange)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tag_names_the_site() {
        let alias = tagged("Jo+old@mail.example", "https://www.garden-shop.example").unwrap();
        assert!(alias.starts_with("Jo+gardenshop"), "{alias}");
        assert!(alias.ends_with("@mail.example"));
        assert_eq!(alias.len(), "Jo+gardenshop0000@mail.example".len());
        assert!(tagged("nobody", "").is_none() && tagged("+a@b.example", "").is_none());
        assert!(tagged("jo@b.example", "not a site").is_some());
    }

    #[test]
    fn only_an_address_is_taken_from_an_answer() {
        for (service, answer) in [
            (Service::SimpleLogin, json!({"alias": "a@b.example"})),
            (Service::Addy, json!({"data": {"email": "a@b.example"}})),
            (Service::Relay, json!({"full_address": "a@b.example"})),
            (
                Service::Fastmail,
                json!({"methodResponses": [["MaskedEmail/set", {"created": {"new": {"email": "a@b.example"}}}, "0"]]}),
            ),
        ] {
            assert_eq!(given(service, &answer).as_deref(), Some("a@b.example"));
            assert!(given(service, &json!({"error": "no"})).is_none());
        }
        for bad in [
            "",
            "a",
            "@b.example",
            "a@b",
            "a b@c.example",
            "a@b.example\n",
        ] {
            assert!(given(Service::Relay, &json!({ "full_address": bad })).is_none());
        }
    }
}
