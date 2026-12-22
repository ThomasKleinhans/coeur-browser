//! Decides when the user has to be asked, from what a control says about itself
//! and from the requests of a page. A page can lie: it then only cheats its own
//! visitors. This protects a site from an assistant that was misled elsewhere.
use serde::Deserialize;

pub const SCRIPT: &str = include_str!("facts.js");

#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq)]
#[serde(default)]
pub struct Facts {
    pub tag: String,
    pub kind: String,
    pub name: String,
    /// Leads to a web address, without a script as far as one can tell.
    pub link: bool,
    pub editable: bool,
    /// Enter starts a line there, or sends a message.
    pub rich: bool,
    pub disabled: bool,
    pub secret: bool,
    pub card: bool,
    pub submits: bool,
    pub form: bool,
    pub post: bool,
    pub signs_in: bool,
    pub pays: bool,
    /// What is above the control and would get the click.
    pub covered: Option<String>,
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum Act {
    Password,
    Card,
    SignIn,
    Pay,
    Delete,
    Send,
    Download,
    /// Answers OK to a question that the page shows.
    Agree,
    /// Opens an address of this computer or of the local network.
    Nearby,
}

/// Starts of words, in the languages of most users. Longer texts are not names
/// of buttons. The requests of the page catch many of the others.
const PAY: &[&str] = &[
    "buy",
    "purchas",
    "pay",
    "checkout",
    "donat",
    "subscrib",
    "achet",
    "paiement",
    "régler",
    "abonner",
    "kaufen",
    "bezahl",
    "zahlungspflichtig",
    "comprar",
    "pagar",
    "acquista",
    "paga",
    "compra",
];
const DELETE: &[&str] = &[
    "delet",
    "remov",
    "eras",
    "discard",
    "deactivat",
    "unsubscrib",
    "supprim",
    "efface",
    "résilier",
    "désabonner",
    "lösch",
    "entfern",
    "kündig",
    "elimin",
    "borrar",
    "cancella",
    "excluir",
    "apagar",
];
const SEND: &[&str] = &[
    "send",
    "post",
    "tweet",
    "reply",
    "submit",
    "confirm",
    "order",
    "book",
    "shar",
    "envoy",
    "publi",
    "répond",
    "valider",
    "commander",
    "réserv",
    "partag",
    "absenden",
    "veröffentlich",
    "bestell",
    "buchen",
    "enviar",
    "reserv",
    "invia",
    "ordina",
    "prenota",
    "confirmar",
];

fn says(name: &str, starts: &[&str]) -> bool {
    let name = name.to_lowercase();
    name.chars().count() <= 60
        && name
            .split(|c: char| !c.is_alphanumeric())
            .any(|word| starts.iter().any(|start| word.starts_with(start)))
}

/// What a click on this control does, when it needs a question.
pub fn click(facts: &Facts) -> Option<Act> {
    if facts.submits && facts.signs_in {
        return Some(Act::SignIn);
    }
    // Following a link reads a page. Its request is checked like the others.
    let named = |starts| !facts.link && !facts.editable && says(&facts.name, starts);
    if (facts.submits && facts.pays) || named(PAY) {
        Some(Act::Pay)
    } else if named(DELETE) {
        Some(Act::Delete)
    } else if (facts.submits && facts.post) || (!facts.submits && named(SEND)) {
        Some(Act::Send)
    } else {
        None
    }
}

/// What writing in this field does.
pub fn write(facts: &Facts) -> Option<Act> {
    if facts.secret {
        Some(Act::Password)
    } else {
        facts.card.then_some(Act::Card)
    }
}

/// What the Enter key does while this has the focus.
pub fn enter(facts: &Facts) -> Option<Act> {
    if facts.rich {
        return Some(Act::Send);
    }
    if !facts.editable {
        return click(facts);
    }
    match facts {
        _ if !facts.form => None,
        Facts { signs_in: true, .. } => Some(Act::SignIn),
        Facts { pays: true, .. } => Some(Act::Pay),
        Facts { post: true, .. } => Some(Act::Send),
        _ => None,
    }
}

/// The recent past of a page, for its requests.
#[derive(Clone, Copy, Debug, Default)]
pub struct Recent {
    /// The assistant clicked or pressed a key a moment ago.
    pub acted: bool,
    /// The assistant wrote in this document since the last answer of the user.
    pub wrote: bool,
}

/// Whether a request changes something at the site because of the assistant.
/// `document` is true for a page and false for a request of a script.
pub fn request(method: &str, document: bool, same_site: bool, recent: Recent) -> Option<Act> {
    if !recent.acted {
        return None;
    }
    match method {
        "GET" | "HEAD" | "OPTIONS" => None,
        "DELETE" => Some(Act::Delete),
        "PUT" | "PATCH" => Some(Act::Send),
        // Many pages also read data with POST.
        _ => (document || (same_site && recent.wrote)).then_some(Act::Send),
    }
}

fn host(url: &str) -> Option<url::Host> {
    url::Url::parse(url).ok()?.host().map(|h| h.to_owned())
}

/// The last two names of both hosts match. It is wrong for a few suffixes such
/// as co.uk, where it asks once too often.
pub fn same_site(a: &str, b: &str) -> bool {
    let tail = |host: url::Host| match host {
        url::Host::Domain(name) => {
            let names: Vec<_> = name.rsplit('.').take(2).map(str::to_owned).collect();
            names.join(".")
        }
        address => address.to_string(),
    };
    match (host(a), host(b)) {
        (Some(a), Some(b)) => tail(a) == tail(b),
        _ => false,
    }
}

/// An address of this computer or of the local network, such as a router.
pub fn nearby(url: &str) -> bool {
    use std::net::{IpAddr, Ipv4Addr};
    let v4 = |ip: Ipv4Addr| {
        let [a, b, ..] = ip.octets();
        ip.is_loopback()
            || ip.is_private()
            || ip.is_link_local()
            || ip.is_unspecified()
            || (a == 100 && (64..128).contains(&b))
    };
    let ip = match host(url) {
        None => return false,
        Some(url::Host::Domain(name)) => {
            let name = name.trim_end_matches('.').to_lowercase();
            return !name.contains('.')
                || [
                    ".localhost",
                    ".local",
                    ".lan",
                    ".internal",
                    ".home",
                    ".home.arpa",
                ]
                .iter()
                .any(|end| name.ends_with(end));
        }
        Some(url::Host::Ipv4(ip)) => IpAddr::V4(ip),
        Some(url::Host::Ipv6(ip)) => ip.to_ipv4_mapped().map_or(IpAddr::V6(ip), IpAddr::V4),
    };
    match ip {
        IpAddr::V4(ip) => v4(ip),
        IpAddr::V6(ip) => {
            let first = ip.segments()[0];
            ip.is_loopback()
                || ip.is_unspecified()
                || first & 0xfe00 == 0xfc00
                || first & 0xffc0 == 0xfe80
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn button(name: &str) -> Facts {
        Facts {
            tag: "button".into(),
            name: name.into(),
            ..Facts::default()
        }
    }

    #[test]
    fn names_of_buttons_tell_what_they_do() {
        for (name, act) in [
            ("Buy now", Some(Act::Pay)),
            ("Payer 12 €", Some(Act::Pay)),
            ("Delete repository", Some(Act::Delete)),
            ("Supprimer", Some(Act::Delete)),
            ("Envoyer", Some(Act::Send)),
            ("Reply", Some(Act::Send)),
            ("Publier", Some(Act::Send)),
            ("Next page", None),
            ("Menu", None),
            ("Display options", None),
            ("Repay is a word in the middle", None),
        ] {
            assert_eq!(click(&button(name)), act, "{name}");
        }
        assert_eq!(click(&button(&"delete ".repeat(20))), None);
        let link = Facts {
            link: true,
            ..button("How to delete a file")
        };
        assert_eq!(click(&link), None);
    }

    #[test]
    fn forms_are_judged_by_their_fields_and_method() {
        let form = Facts {
            submits: true,
            form: true,
            ..button("Go")
        };
        assert_eq!(click(&form), None, "a search");
        let search = Facts {
            name: "Send".into(),
            ..form.clone()
        };
        assert_eq!(click(&search), None, "a form that only asks for a page");
        let post = Facts {
            post: true,
            ..form.clone()
        };
        assert_eq!(click(&post), Some(Act::Send));
        let login = Facts {
            signs_in: true,
            ..post.clone()
        };
        assert_eq!(click(&login), Some(Act::SignIn));
        let card = Facts { pays: true, ..post };
        assert_eq!(click(&card), Some(Act::Pay));
    }

    #[test]
    fn enter_and_writing_follow_the_field() {
        let field = Facts {
            editable: true,
            form: true,
            ..Facts::default()
        };
        assert_eq!(enter(&field), None);
        assert_eq!(write(&field), None);
        let secret = Facts {
            secret: true,
            signs_in: true,
            ..field.clone()
        };
        assert_eq!(write(&secret), Some(Act::Password));
        assert_eq!(enter(&secret), Some(Act::SignIn));
        let message = Facts {
            rich: true,
            ..field
        };
        assert_eq!(enter(&message), Some(Act::Send));
        assert_eq!(enter(&button("Delete")), Some(Act::Delete));
    }

    #[test]
    fn requests_count_only_after_the_assistant_acted() {
        let acted = Recent {
            acted: true,
            wrote: false,
        };
        let wrote = Recent {
            wrote: true,
            ..acted
        };
        assert_eq!(request("POST", true, true, Recent::default()), None);
        assert_eq!(request("POST", true, false, acted), Some(Act::Send));
        assert_eq!(request("POST", false, true, acted), None);
        assert_eq!(request("POST", false, true, wrote), Some(Act::Send));
        assert_eq!(request("POST", false, false, wrote), None);
        assert_eq!(request("DELETE", false, false, acted), Some(Act::Delete));
        assert_eq!(request("GET", true, true, wrote), None);
    }

    #[test]
    fn local_addresses_and_sites_are_recognized() {
        for url in [
            "http://localhost:3000/",
            "http://127.0.0.1/",
            "http://2130706433/",
            "http://192.168.1.1/admin",
            "http://10.0.0.4/",
            "http://169.254.169.254/",
            "http://100.100.1.1/",
            "http://[::1]/",
            "http://[::ffff:192.168.0.1]/",
            "http://[fd00::1]/",
            "http://router/",
            "http://nas.local./",
        ] {
            assert!(nearby(url), "{url}");
        }
        for url in [
            "https://example.com/",
            "https://8.8.8.8/",
            "https://[2606:4700::1111]/",
            "https://local.example.com/",
        ] {
            assert!(!nearby(url), "{url}");
        }
        assert!(same_site("https://a.site.com/x", "https://api.site.com/"));
        assert!(!same_site("https://a.site.com/", "https://site.org/"));
        assert!(!same_site("https://10.0.0.1/", "https://20.0.0.1/"));
        assert!(!same_site("about:blank", "https://site.org/"));
    }
}
