//! What the vault holds. An item stays encrypted, as the server gave it, and is
//! opened field by field.
use super::crypto::{Key, Secret, random, sha256};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde::Deserialize;
use serde_json::{Map, Value, json, value::RawValue};
use std::collections::HashMap;
use url::Url;
use zeroize::{Zeroize, Zeroizing};

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Kind {
    #[default]
    Login,
    Note,
    Card,
    Identity,
    Other,
}

impl Kind {
    fn from_number(number: u8) -> Self {
        match number {
            1 => Self::Login,
            2 => Self::Note,
            3 => Self::Card,
            4 => Self::Identity,
            _ => Self::Other,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Login => "Login",
            Self::Note => "Secure note",
            Self::Card => "Card",
            Self::Identity => "Identity",
            Self::Other => "Item",
        }
    }

    pub const EDITABLE: [Self; 4] = [Self::Login, Self::Card, Self::Identity, Self::Note];

    /// Whether Coeur can change it. The others are changed in Bitwarden.
    pub fn editable(self) -> bool {
        self != Self::Other
    }

    fn number(self) -> u8 {
        match self {
            Self::Login => 1,
            Self::Note => 2,
            Self::Card => 3,
            Self::Identity => 4,
            Self::Other => 0,
        }
    }

    /// The part of an item where its own fields are, and these fields.
    fn part(self) -> Option<(&'static str, &'static [Shown])> {
        match self {
            Self::Login => Some(("login", &LOGIN)),
            Self::Card => Some(("card", &CARD)),
            Self::Identity => Some(("identity", &IDENTITY)),
            Self::Note | Self::Other => None,
        }
    }

    /// The fields of a card or an identity in the editor, in the order of
    /// `Draft::parts`.
    pub fn parts(self) -> &'static [Shown] {
        match self {
            Self::Card => &CARD,
            Self::Identity => &IDENTITY,
            _ => &[],
        }
    }
}

/// Name of a field, its label, and whether it is hidden at first.
pub type Shown = (&'static str, &'static str, bool);

const CARD: [Shown; 6] = [
    ("cardholderName", "Name on the card", false),
    ("brand", "Brand", false),
    ("number", "Number", true),
    ("expMonth", "Expires, month", false),
    ("expYear", "Expires, year", false),
    ("code", "Security code", true),
];
const IDENTITY: [Shown; 17] = [
    ("title", "Title", false),
    ("firstName", "First name", false),
    ("middleName", "Middle name", false),
    ("lastName", "Last name", false),
    ("username", "Username", false),
    ("company", "Company", false),
    ("email", "Email", false),
    ("phone", "Phone", false),
    ("address1", "Address", false),
    ("address2", "Address, line 2", false),
    ("address3", "Address, line 3", false),
    ("postalCode", "Postal code", false),
    ("city", "City", false),
    ("state", "State", false),
    ("country", "Country", false),
    ("ssn", "Social security number", true),
    ("passportNumber", "Passport number", true),
];
const LOGIN: [Shown; 2] = [
    ("username", "Username", false),
    ("password", "Password", true),
];

/// An address of a login, and how it is compared with a page.
#[derive(Clone, Debug, PartialEq)]
pub struct Site {
    pub url: String,
    rule: Option<u8>,
}

/// How well a login goes with a page.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum Fit {
    No,
    /// The same owner, as far as the domain says.
    Domain,
    /// The very same host.
    Host,
}

/// What lists and pages need to know of an item. Never its password.
#[derive(Clone, Debug, Default)]
pub struct Entry {
    pub id: String,
    pub kind: Kind,
    pub name: String,
    /// Who a login is for, or what tells a card or an identity from the others.
    pub user: String,
    pub sites: Vec<Site>,
    /// Organisation it is shared with.
    pub org: Option<String>,
    pub edit: bool,
    /// The user may see the password, not only fill it in.
    pub reveal: bool,
    /// The master password is asked again before each use.
    pub ask: bool,
    pub password: bool,
    pub favourite: bool,
    pub folder: Option<String>,
}

impl Drop for Entry {
    fn drop(&mut self) {
        self.name.zeroize();
        self.user.zeroize();
        for site in &mut self.sites {
            site.url.zeroize();
        }
    }
}

#[derive(Clone)]
pub struct Keys {
    pub user: Key,
    pub orgs: HashMap<String, Key>,
}

type Flag = Option<bool>;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Raw {
    id: String,
    #[serde(rename = "type")]
    kind: u8,
    organization_id: Option<String>,
    key: Option<String>,
    name: Option<String>,
    login: Option<RawLogin>,
    card: Option<RawCard>,
    identity: Option<RawIdentity>,
    favorite: Flag,
    folder_id: Option<String>,
    reprompt: Option<u8>,
    edit: Flag,
    view_password: Flag,
    deleted_date: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawLogin {
    username: Option<String>,
    password: Option<String>,
    uris: Option<Vec<RawSite>>,
}

#[derive(Deserialize)]
struct RawCard {
    brand: Option<String>,
    number: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawIdentity {
    first_name: Option<String>,
    last_name: Option<String>,
}

#[derive(Deserialize)]
struct RawSite {
    uri: Option<String>,
    #[serde(rename = "match")]
    rule: Option<u8>,
}

fn key_of(org: Option<&str>, own: Option<&str>, keys: &Keys) -> Option<Key> {
    let owner = match org {
        Some(org) => keys.orgs.get(org)?,
        None => &keys.user,
    };
    match own {
        Some(own) => owner.open_key(own),
        None => Some(owner.clone()),
    }
}

/// The identifier of an item, without opening it.
pub fn id(raw: &RawValue) -> Option<String> {
    #[derive(Deserialize)]
    struct Only {
        id: String,
    }
    serde_json::from_str::<Only>(raw.get()).ok().map(|o| o.id)
}

/// Err when this version of Coeur cannot open the item. Ok(None) in the bin.
fn entry(raw: &RawValue, keys: &Keys) -> Result<Option<Entry>, ()> {
    let raw: Raw = serde_json::from_str(raw.get()).map_err(|_| ())?;
    if raw.deleted_date.is_some() {
        return Ok(None);
    }
    let key = key_of(raw.organization_id.as_deref(), raw.key.as_deref(), keys).ok_or(())?;
    let text = |sealed: Option<&String>| {
        sealed
            .and_then(|sealed| key.text(sealed))
            .map(|text| text.as_str().to_owned())
    };
    let name = text(raw.name.as_ref()).ok_or(())?;
    let login = raw.login.as_ref();
    let sites = login
        .and_then(|login| login.uris.as_ref())
        .into_iter()
        .flatten()
        .filter_map(|site| {
            Some(Site {
                url: text(site.uri.as_ref())?,
                rule: site.rule,
            })
        })
        .collect();
    let user = if let Some(card) = &raw.card {
        let brand = text(card.brand.as_ref()).unwrap_or_default();
        let number = Zeroizing::new(text(card.number.as_ref()).unwrap_or_default());
        let last: String = number.chars().rev().take(4).collect();
        let last: String = last.chars().rev().collect();
        // A number this short is not a card, and would show in full.
        if number.chars().count() > 8 {
            format!("{brand} •••• {last}").trim().to_owned()
        } else {
            brand
        }
    } else if let Some(person) = &raw.identity {
        let part = |sealed: &Option<String>| text(sealed.as_ref()).unwrap_or_default();
        format!("{} {}", part(&person.first_name), part(&person.last_name))
            .trim()
            .to_owned()
    } else {
        text(login.and_then(|login| login.username.as_ref())).unwrap_or_default()
    };
    Ok(Some(Entry {
        id: raw.id,
        kind: Kind::from_number(raw.kind),
        name,
        user,
        sites,
        org: raw.organization_id,
        edit: raw.edit.unwrap_or(true),
        reveal: raw.view_password.unwrap_or(true),
        ask: raw.reprompt == Some(1),
        password: login.is_some_and(|login| login.password.is_some()),
        favourite: raw.favorite == Some(true),
        folder: raw.folder_id,
    }))
}

/// Everything outside the bin by name, and how many items could not be opened.
pub fn index(items: &[Box<RawValue>], keys: &Keys) -> (Vec<Entry>, usize) {
    let mut skipped = 0;
    let mut entries: Vec<Entry> = items
        .iter()
        .filter_map(|raw| {
            entry(raw, keys).unwrap_or_else(|()| {
                skipped += 1;
                None
            })
        })
        .collect();
    entries.sort_by_cached_key(|entry| entry.name.to_lowercase());
    (entries, skipped)
}

/// One line of an open item.
pub struct Row {
    pub label: String,
    pub value: Secret,
    pub hidden: bool,
}

#[derive(Default)]
pub struct Detail {
    pub rows: Vec<Row>,
    pub notes: Secret,
    pub attachments: bool,
}

fn open(raw: &RawValue, keys: &Keys) -> Option<(Map<String, Value>, Key)> {
    let Value::Object(item) = serde_json::from_str(raw.get()).ok()? else {
        return None;
    };
    let text = |name: &str| item.get(name).and_then(Value::as_str);
    let key = key_of(text("organizationId"), text("key"), keys)?;
    Some((item, key))
}

fn attached(item: &Map<String, Value>) -> bool {
    match item.get("attachments") {
        Some(Value::Array(list)) => !list.is_empty(),
        Some(Value::Object(list)) => !list.is_empty(),
        _ => false,
    }
}

/// The password alone, for a page or the clipboard.
pub fn password(raw: &RawValue, keys: &Keys) -> Option<Secret> {
    let (item, key) = open(raw, keys)?;
    key.text(item.get("login")?.get("password")?.as_str()?)
}

pub fn detail(raw: &RawValue, keys: &Keys) -> Option<Detail> {
    let (item, key) = open(raw, keys)?;
    let text = |value: Option<&Value>| value.and_then(Value::as_str).and_then(|v| key.text(v));
    let mut rows = Vec::new();
    let kinds = [Kind::Login, Kind::Card, Kind::Identity];
    for (part, fields) in kinds.into_iter().filter_map(Kind::part) {
        let Some(part) = item.get(part).filter(|part| part.is_object()) else {
            continue;
        };
        for &(name, label, hidden) in fields {
            if let Some(value) = text(part.get(name)).filter(|value| !value.is_empty()) {
                rows.push(Row {
                    label: label.to_owned(),
                    value,
                    hidden,
                });
            }
        }
    }
    for field in item
        .get("fields")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        // Text, hidden, yes or no. The last kind points at another field.
        let kind = field.get("type").and_then(Value::as_u64).unwrap_or(0);
        if let Some(value) = text(field.get("value")).filter(|_| kind < 3) {
            let label = text(field.get("name")).map_or_else(String::new, |l| l.to_string());
            rows.push(Row {
                label: if label.is_empty() {
                    "Field".to_owned()
                } else {
                    label
                },
                value,
                hidden: kind == 1,
            });
        }
    }
    Some(Detail {
        rows,
        notes: text(item.get("notes")).unwrap_or_default(),
        attachments: attached(&item),
    })
}

/// What goes in the fields of a page, by the names that HTML gives them. Never
/// the numbers of official documents.
pub fn form(raw: &RawValue, keys: &Keys) -> Option<Vec<(&'static str, Secret)>> {
    const NAMES: [(&str, &str); 19] = [
        ("cardholderName", "cc-name"),
        ("brand", "cc-type"),
        ("number", "cc-number"),
        ("expMonth", "cc-exp-month"),
        ("expYear", "cc-exp-year"),
        ("code", "cc-csc"),
        ("title", "honorific-prefix"),
        ("firstName", "given-name"),
        ("middleName", "additional-name"),
        ("lastName", "family-name"),
        ("company", "organization"),
        ("email", "email"),
        ("phone", "tel"),
        ("address1", "address-line1"),
        ("address2", "address-line2"),
        ("address3", "address-line3"),
        ("postalCode", "postal-code"),
        ("city", "address-level2"),
        ("state", "address-level1"),
    ];
    let (item, key) = open(raw, keys)?;
    let part = item
        .get("card")
        .filter(|part| part.is_object())
        .or_else(|| item.get("identity").filter(|part| part.is_object()))?;
    let found = NAMES.iter().chain(&[("country", "country")]);
    let found = found.filter_map(|(own, html)| {
        let text = key.text(part.get(own)?.as_str()?)?;
        (!text.is_empty()).then_some((*html, text))
    });
    Some(found.collect())
}

/// A field added by the user.
#[derive(Clone, Default)]
pub struct Custom {
    pub name: Secret,
    pub value: Secret,
    pub kind: u8,
    /// Its place in the item before the change.
    old: Option<usize>,
}

impl Custom {
    pub const TEXT: u8 = 0;
    pub const HIDDEN: u8 = 1;
    pub const BOOLEAN: u8 = 2;
    /// Points at another field of the item. Kept as it is.
    const LINKED: u8 = 3;

    pub fn new(kind: u8) -> Self {
        Self {
            kind,
            ..Self::default()
        }
    }

    pub fn linked(&self) -> bool {
        self.kind >= Self::LINKED
    }

    pub fn on(&self) -> bool {
        self.value.as_str() == "true"
    }
}

/// What the editor holds.
#[derive(Clone, Default)]
pub struct Draft {
    pub kind: Kind,
    pub name: Secret,
    pub user: Secret,
    pub password: Secret,
    pub site: Secret,
    /// Fields of a card or an identity, in the order of `Kind::parts`.
    pub parts: Vec<Secret>,
    pub fields: Vec<Custom>,
    /// The notes, line by line. None when they are too long for the editor,
    /// which then leaves them alone.
    pub notes: Option<Vec<Secret>>,
    pub folder: Option<String>,
}

/// Line breaks are written in one way, and none is left at the end.
fn flat<'a>(lines: impl Iterator<Item = &'a str>) -> Secret {
    let mut text = Zeroizing::new(String::new());
    for line in lines {
        text.push_str(line);
        text.push('\n');
    }
    let end = text.trim_end().len();
    text.truncate(end);
    text
}

impl Draft {
    /// More would make a page that nobody can use.
    pub const LINES: usize = 60;
    pub const FIELDS: usize = 40;

    pub fn new(kind: Kind) -> Self {
        Self {
            kind,
            parts: vec![Secret::default(); kind.parts().len()],
            notes: Some(vec![Secret::default()]),
            ..Self::default()
        }
    }

    pub fn login(name: &str, user: &str, password: Secret, site: &str) -> Self {
        let own = |text: &str| Zeroizing::new(text.to_owned());
        Self {
            name: own(name),
            user: own(user),
            password,
            site: own(site),
            ..Self::new(Kind::Login)
        }
    }

    #[cfg(any(test, feature = "tab-smoke"))]
    pub fn write_notes(&mut self, text: &str) {
        let lines = text.lines().map(|line| Zeroizing::new(line.to_owned()));
        self.notes = Some(lines.collect());
    }

    pub fn of(entry: &Entry, raw: &RawValue, keys: &Keys) -> Option<Self> {
        let own = |text: &str| Zeroizing::new(text.to_owned());
        entry.kind.editable().then_some(())?;
        let (item, key) = open(raw, keys)?;
        let text = |value: Option<&Value>| {
            value
                .and_then(Value::as_str)
                .and_then(|sealed| key.text(sealed))
                .unwrap_or_default()
        };
        let part = entry.kind.part().and_then(|(name, _)| item.get(name));
        let fields = item.get("fields").and_then(Value::as_array);
        let fields = fields.into_iter().flatten().enumerate();
        let notes = text(item.get("notes"));
        let mut lines: Vec<Secret> = notes.lines().map(own).collect();
        if lines.is_empty() {
            lines.push(Secret::default());
        }
        let login = entry.kind == Kind::Login;
        Some(Self {
            kind: entry.kind,
            name: own(&entry.name),
            user: own(if login { &entry.user } else { "" }),
            password: password(raw, keys).unwrap_or_default(),
            site: own(entry.sites.first().map_or("", |site| &site.url)),
            parts: entry
                .kind
                .parts()
                .iter()
                .map(|(name, ..)| text(part.and_then(|part| part.get(name))))
                .collect(),
            fields: fields
                .map(|(index, field)| Custom {
                    name: text(field.get("name")),
                    value: text(field.get("value")),
                    kind: field
                        .get("type")
                        .and_then(Value::as_u64)
                        .and_then(|kind| u8::try_from(kind).ok())
                        .unwrap_or(Custom::LINKED),
                    old: Some(index),
                })
                .collect(),
            notes: (lines.len() <= Self::LINES).then_some(lines),
            folder: entry.folder.clone(),
        })
    }
}

/// Seconds since 1970 as the server writes them.
pub fn stamp(seconds: u64) -> String {
    let days = (seconds / 86_400) as i64;
    let time = seconds % 86_400;
    // Civil date from the days since 1970, in the Gregorian calendar.
    let shifted = days + 719_468;
    let era = shifted.div_euclid(146_097);
    let day_of_era = shifted.rem_euclid(146_097);
    let year_of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let part = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * part + 2) / 5 + 1;
    let month = if part < 10 { part + 3 } else { part - 9 };
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}.000Z",
        time / 3600,
        time / 60 % 60,
        time % 60
    )
}

/// What only the server decides, and what must not come back to it. With `data`
/// it would take that copy instead of the fields.
const NOT_SENT: [&str; 13] = [
    "id",
    "object",
    "data",
    "attachments",
    "collectionIds",
    "edit",
    "viewPassword",
    "permissions",
    "organizationUseTotp",
    "creationDate",
    "revisionDate",
    "deletedDate",
    "organizationName",
];

fn request(mut item: Map<String, Value>, user: &str) -> Map<String, Value> {
    if let Some(date) = item.get("revisionDate").cloned() {
        // The server refuses the change when the item was changed elsewhere.
        item.insert("lastKnownRevisionDate".into(), date);
    }
    for name in NOT_SENT {
        item.remove(name);
    }
    if let Some(Value::Object(login)) = item.get_mut("login") {
        // A copy of the first address, for old programs.
        login.remove("uri");
    }
    if !user.is_empty() {
        item.insert("encryptedFor".into(), user.into());
    }
    item
}

/// The item to send for a draft. Only what the draft changes is encrypted again.
pub fn save(
    raw: Option<&RawValue>,
    draft: &Draft,
    keys: &Keys,
    user: &str,
    now: u64,
) -> Option<Value> {
    let (mut item, key) = match raw {
        Some(raw) => open(raw, keys)?,
        None => {
            let mut new = Map::new();
            new.insert("type".into(), draft.kind.number().into());
            new.insert("favorite".into(), false.into());
            new.insert("reprompt".into(), 0.into());
            (new, keys.user.clone())
        }
    };
    let current = |value: Option<&Value>| {
        value
            .and_then(Value::as_str)
            .and_then(|sealed| key.text(sealed))
            .unwrap_or_default()
    };
    // None when the text did not change, so that its field stays as it is.
    let sealed = |value: Option<&Value>, text: &str| -> Option<Option<Value>> {
        if current(value).as_str() == text {
            return Some(None);
        }
        if text.is_empty() {
            return Some(Some(Value::Null));
        }
        key.encrypt(text.as_bytes()).map(|v| Some(v.into()))
    };
    if let Some(value) = sealed(item.get("name"), &draft.name)? {
        item.insert("name".into(), value);
    }
    if let Some(lines) = &draft.notes {
        let new = flat(lines.iter().map(|line| line.as_str()));
        if flat(current(item.get("notes")).lines()) != new
            && let Some(value) = sealed(item.get("notes"), &new)?
        {
            item.insert("notes".into(), value);
        }
    }
    item.insert(
        "folderId".into(),
        draft.folder.clone().map_or(Value::Null, Value::String),
    );
    let old = match item.remove("fields") {
        Some(Value::Array(fields)) => fields,
        _ => Vec::new(),
    };
    let mut fields = Vec::new();
    for field in &draft.fields {
        let mut new = match field.old {
            Some(index) => old.get(index)?.clone(),
            None => json!({"type": field.kind, "name": null, "value": null, "linkedId": null}),
        };
        if !field.linked() {
            for (name, text) in [("name", &field.name), ("value", &field.value)] {
                if let Some(value) = sealed(new.get(name), text)? {
                    new[name] = value;
                }
            }
        }
        fields.push(new);
    }
    item.insert("fields".into(), fields.into());
    match draft.kind {
        Kind::Login => {}
        Kind::Note => {
            if !item.get("secureNote").is_some_and(Value::is_object) {
                item.insert("secureNote".into(), json!({"type": 0}));
            }
        }
        kind => {
            let (name, shown) = kind.part()?;
            let mut part = match item.remove(name) {
                Some(Value::Object(part)) => part,
                _ => Map::new(),
            };
            for ((field, ..), text) in shown.iter().zip(&draft.parts) {
                if let Some(value) = sealed(part.get(*field), text)? {
                    part.insert((*field).into(), value);
                }
            }
            item.insert(name.into(), part.into());
        }
    }
    if draft.kind != Kind::Login {
        return Some(request(item, user).into());
    }
    let mut login = match item.remove("login") {
        Some(Value::Object(login)) => login,
        _ => Map::new(),
    };
    if let Some(value) = sealed(login.get("username"), &draft.user)? {
        login.insert("username".into(), value);
    }
    if let Some(value) = sealed(login.get("password"), &draft.password)? {
        let old = login.insert("password".into(), value);
        if let Some(old) = old.filter(Value::is_string) {
            let date = stamp(now);
            login.insert("passwordRevisionDate".into(), date.clone().into());
            let mut history = match item.remove("passwordHistory") {
                Some(Value::Array(history)) => history,
                _ => Vec::new(),
            };
            history.insert(0, json!({"password": old, "lastUsedDate": date}));
            history.truncate(5);
            item.insert("passwordHistory".into(), history.into());
        }
    }
    let mut sites = match login.remove("uris") {
        Some(Value::Array(sites)) => sites,
        _ => Vec::new(),
    };
    let first = sites.first().and_then(|site| site.get("uri"));
    if let Some(value) = sealed(first, &draft.site)? {
        let rule = sites.first().and_then(|s| s.get("match")).cloned();
        if !sites.is_empty() {
            sites.remove(0);
        }
        if value.is_string() {
            let check = STANDARD.encode(sha256(draft.site.as_bytes())?);
            sites.insert(
                0,
                json!({
                    "uri": value,
                    "match": rule,
                    "uriChecksum": key.encrypt(check.as_bytes())?,
                }),
            );
        }
    }
    login.insert("uris".into(), sites.into());
    item.insert("login".into(), login.into());
    Some(request(item, user).into())
}

/// Encrypts again every text of an item with another key.
fn rekey(value: &mut Value, from: &Key, to: &Key) -> Option<()> {
    match value {
        Value::String(text) if text.starts_with("2.") => {
            *text = to.encrypt(&from.decrypt(text)?)?;
        }
        Value::Array(list) => {
            for value in list {
                rekey(value, from, to)?;
            }
        }
        Value::Object(map) => {
            for value in map.values_mut() {
                rekey(value, from, to)?;
            }
        }
        _ => {}
    }
    Some(())
}

/// The same item for an organisation. None for one with files, which Coeur
/// cannot encrypt again.
pub fn share(raw: &RawValue, org: &str, keys: &Keys, user: &str) -> Option<Value> {
    let (item, key) = open(raw, keys)?;
    if attached(&item) || item.get("organizationId").is_some_and(Value::is_string) {
        return None;
    }
    let target = keys.orgs.get(org)?;
    let mut item = request(item, user);
    if item.get("key").is_some_and(Value::is_string) {
        item.insert("key".into(), target.seal_key(&key)?.into());
    } else {
        let mut value = Value::Object(item);
        rekey(&mut value, &key, target)?;
        let Value::Object(again) = value else {
            return None;
        };
        item = again;
    }
    item.insert("organizationId".into(), org.into());
    // Folders are personal.
    item.insert("folderId".into(), Value::Null);
    Some(item.into())
}

fn root(host: &str) -> Option<String> {
    if host.parse::<std::net::IpAddr>().is_ok() || host.starts_with('[') {
        return None;
    }
    let name = addr::parse_domain_name(host).ok()?;
    name.root().map(str::to_owned)
}

fn bare(host: &str) -> &str {
    host.strip_prefix("www.").unwrap_or(host)
}

impl Site {
    fn parsed(&self) -> Option<Url> {
        let text = self.url.trim();
        let url = if text.contains("://") {
            Url::parse(text)
        } else {
            Url::parse(&format!("https://{text}"))
        }
        .ok()?;
        (matches!(url.scheme(), "https" | "http") && url.has_host()).then_some(url)
    }

    /// Follows the choice made in Bitwarden for this address. Regular
    /// expressions never match here.
    pub fn fit(&self, page: &Url) -> Fit {
        let Some(own) = self.parsed() else {
            return Fit::No;
        };
        let (Some(a), Some(b)) = (own.host_str(), page.host_str()) else {
            return Fit::No;
        };
        let host = bare(a) == bare(b)
            && (own.port_or_known_default() == page.port_or_known_default()
                || (own.port().is_none() && page.port().is_none()));
        let yes = match self.rule {
            None | Some(0) => host || root(a).is_some_and(|root_a| root(b) == Some(root_a)),
            Some(1) => a == b && host,
            Some(2) => page.as_str().starts_with(self.url.trim()),
            Some(3) => page.as_str() == self.url.trim(),
            _ => false,
        };
        // A password saved for HTTPS never goes to a page anyone can change.
        let safe = secure(page) || own.scheme() == "http";
        match (yes && safe, host) {
            (false, _) => Fit::No,
            (true, true) => Fit::Host,
            (true, false) => Fit::Domain,
        }
    }
}

/// The address cannot be read or changed on the way: HTTPS, or this PC.
pub fn secure(page: &Url) -> bool {
    page.scheme() == "https" || super::net::allowed(page)
}

/// Logins for a page, the closest first.
pub fn matches<'a>(entries: &'a [Entry], page: &str) -> Vec<(&'a Entry, Fit)> {
    let Ok(page) = Url::parse(page) else {
        return Vec::new();
    };
    let mut found: Vec<_> = entries
        .iter()
        .filter(|entry| entry.kind == Kind::Login)
        .filter_map(|entry| {
            let fit = entry.sites.iter().map(|site| site.fit(&page)).max()?;
            (fit > Fit::No).then_some((entry, fit))
        })
        .collect();
    found.sort_by_key(|(_, fit)| std::cmp::Reverse(*fit));
    found
}

/// Twenty characters, with at least one of each kind. Those that look alike are
/// left out.
pub fn generate() -> Option<Secret> {
    const KINDS: [&[u8]; 4] = [
        b"abcdefghijkmnopqrstuvwxyz",
        b"ABCDEFGHJKLMNPQRSTUVWXYZ",
        b"23456789",
        b"!#$%&*+-=?@^_",
    ];
    let all = KINDS.concat();
    loop {
        let bytes = Zeroizing::new(random::<64>()?);
        // Leaves out the values that would make some characters more likely.
        let limit = 256 / all.len() * all.len();
        let text: String = bytes
            .iter()
            .filter(|&&byte| usize::from(byte) < limit)
            .take(20)
            .map(|&byte| char::from(all[usize::from(byte) % all.len()]))
            .collect();
        let text = Zeroizing::new(text);
        let complete = KINDS
            .iter()
            .all(|kind| text.bytes().any(|byte| kind.contains(&byte)));
        if text.len() == 20 && complete {
            return Some(text);
        }
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;

    pub fn keys() -> Keys {
        Keys {
            user: Key::fresh().unwrap(),
            orgs: HashMap::from([("org-1".to_owned(), Key::fresh().unwrap())]),
        }
    }

    fn raw(value: &Value) -> Box<RawValue> {
        serde_json::value::to_raw_value(value).unwrap()
    }

    fn draft() -> Draft {
        let mut draft = Draft::login(
            "Garden shop",
            "jo@example.com",
            Zeroizing::new("made-up-1".to_owned()),
            "https://shop.example/login",
        );
        draft.write_notes("Ask for Ana");
        draft
    }

    /// What the server gives back for a new item.
    fn stored(sent: Value) -> Value {
        let mut item = sent;
        let extra = json!({"id": "item-1", "object": "cipherDetails", "edit": true,
            "viewPassword": true, "revisionDate": "2026-12-01T10:00:00.000Z",
            "collectionIds": [], "attachments": null, "data": {"old": "copy"}});
        for (name, value) in extra.as_object().unwrap() {
            item[name] = value.clone();
        }
        item
    }

    #[test]
    fn a_new_login_comes_back_whole_and_never_in_clear() {
        let keys = keys();
        let sent = save(None, &draft(), &keys, "user-1", 0).unwrap();
        let text = sent.to_string();
        for secret in [
            "Garden",
            "jo@example.com",
            "made-up-1",
            "shop.example",
            "Ana",
        ] {
            assert!(!text.contains(secret), "{secret} left in clear");
        }
        assert_eq!(sent["encryptedFor"], "user-1");
        let item = raw(&stored(sent));
        let (entries, skipped) = index(std::slice::from_ref(&item), &keys);
        assert_eq!((entries.len(), skipped), (1, 0));
        assert_eq!(entries[0].name, "Garden shop");
        assert_eq!(entries[0].user, "jo@example.com");
        assert!(entries[0].password && entries[0].edit && !entries[0].ask);
        assert_eq!(password(&item, &keys).unwrap().as_str(), "made-up-1");
        let detail = detail(&item, &keys).unwrap();
        assert_eq!(detail.notes.as_str(), "Ask for Ana");
        assert_eq!(detail.rows.len(), 2);
        assert!(detail.rows[1].hidden);
        // Another account opens nothing.
        assert_eq!(index(&[item], &self::keys()).1, 1);
    }

    #[test]
    fn an_edit_changes_only_what_was_edited() {
        let keys = keys();
        let mut item = stored(save(None, &draft(), &keys, "", 0).unwrap());
        item["login"]["fido2Credentials"] = json!([{"credentialId": "2.kept"}]);
        item["login"]["totp"] = json!("2.kept-too");
        item["login"]["uris"]
            .as_array_mut()
            .unwrap()
            .push(json!({"uri": "2.second", "match": 3}));
        item["futureField"] = json!(7);
        let mut change = draft();
        change.password = Zeroizing::new("made-up-2".to_owned());
        let sent = save(Some(&raw(&item)), &change, &keys, "", 1_767_225_600).unwrap();
        for same in ["name", "notes", "futureField"] {
            assert_eq!(sent[same], item[same], "{same}");
        }
        for same in ["username", "uris", "fido2Credentials", "totp"] {
            assert_eq!(sent["login"][same], item["login"][same], "{same}");
        }
        assert_ne!(sent["login"]["password"], item["login"]["password"]);
        assert_eq!(
            sent["passwordHistory"][0]["password"],
            item["login"]["password"]
        );
        assert_eq!(
            sent["login"]["passwordRevisionDate"],
            "2026-01-01T00:00:00.000Z"
        );
        assert_eq!(sent["lastKnownRevisionDate"], item["revisionDate"]);
        for gone in ["data", "attachments", "id", "edit", "collectionIds"] {
            assert!(sent.get(gone).is_none(), "{gone}");
        }
        change = draft();
        change.site = Zeroizing::default();
        let sent = save(Some(&raw(&item)), &change, &keys, "", 0).unwrap();
        assert_eq!(
            sent["login"]["uris"],
            json!([{"uri": "2.second", "match": 3}])
        );
        assert!(sent.get("passwordHistory").is_none());
    }

    #[test]
    fn every_kind_is_saved_and_read_again() {
        let keys = keys();
        let own = |text: &str| Zeroizing::new(text.to_owned());
        for kind in Kind::EDITABLE {
            let mut draft = Draft::new(kind);
            draft.name = own("Made up");
            for (index, part) in draft.parts.iter_mut().enumerate() {
                *part = own(&format!("value {index}"));
            }
            for (kind, value) in [(0, "seen"), (1, "covered"), (2, "true")] {
                let mut field = Custom::new(kind);
                (field.name, field.value) = (own("Mine"), own(value));
                draft.fields.push(field);
            }
            draft.write_notes("one\n\nthree");
            draft.folder = Some("folder-1".to_owned());
            let sent = save(None, &draft, &keys, "", 0).unwrap();
            for secret in ["Made up", "value 0", "seen", "covered", "Mine", "three"] {
                assert!(!sent.to_string().contains(secret), "{kind:?}: {secret}");
            }
            let item = raw(&stored(sent));
            let entry = index(std::slice::from_ref(&item), &keys).0.remove(0);
            assert_eq!(
                (entry.kind, entry.folder.as_deref()),
                (kind, Some("folder-1"))
            );
            let again = Draft::of(&entry, &item, &keys).unwrap();
            assert!(again.parts == draft.parts && again.notes == draft.notes);
            assert_eq!(again.fields.len(), 3);
            // Nothing is encrypted again when nothing changed.
            let same = save(Some(&item), &again, &keys, "", 0).unwrap();
            let before = read(item.get());
            for part in ["name", "notes", "fields", "card", "identity", "secureNote"] {
                assert_eq!(same[part], before[part], "{kind:?}: {part}");
            }
        }
    }

    fn read(text: &str) -> Value {
        serde_json::from_str(text).unwrap()
    }

    #[test]
    fn fields_are_removed_and_linked_ones_are_kept() {
        let keys = keys();
        let mut new = draft();
        for name in ["first", "second"] {
            let mut field = Custom::new(Custom::TEXT);
            field.name = Zeroizing::new(name.to_owned());
            new.fields.push(field);
        }
        let mut item = stored(save(None, &new, &keys, "", 0).unwrap());
        let linked = json!({"type": 3, "name": null, "value": null, "linkedId": 101});
        item["fields"].as_array_mut().unwrap().push(linked.clone());
        let item = raw(&item);
        let entry = index(std::slice::from_ref(&item), &keys).0.remove(0);
        let mut change = Draft::of(&entry, &item, &keys).unwrap();
        assert!(change.fields[2].linked());
        change.fields.remove(0);
        let sent = save(Some(&item), &change, &keys, "", 0).unwrap();
        let before = read(item.get());
        assert_eq!(sent["fields"], json!([before["fields"][1], linked]));
    }

    #[test]
    fn long_notes_are_left_alone() {
        let keys = keys();
        let mut item = stored(save(None, &draft(), &keys, "", 0).unwrap());
        let long = "line\n".repeat(Draft::LINES + 1);
        item["notes"] = keys.user.encrypt(long.as_bytes()).unwrap().into();
        let item = raw(&item);
        let entry = index(std::slice::from_ref(&item), &keys).0.remove(0);
        let change = Draft::of(&entry, &item, &keys).unwrap();
        assert!(change.notes.is_none());
        let sent = save(Some(&item), &change, &keys, "", 0).unwrap();
        assert_eq!(sent["notes"], read(item.get())["notes"]);
    }

    #[test]
    fn a_page_gets_no_document_number() {
        let vault = crate::vault::samples::some().unwrap();
        let names = |id| {
            let details = form(vault.raw(id).unwrap(), vault.keys()).unwrap();
            details.iter().map(|(name, _)| *name).collect::<Vec<_>>()
        };
        assert!(names("item-6").contains(&"cc-number"));
        assert_eq!(
            names("item-7"),
            [
                "given-name",
                "family-name",
                "email",
                "tel",
                "address-line1",
                "postal-code",
                "address-level2",
                "country"
            ]
        );
        assert!(form(vault.raw("item-0").unwrap(), vault.keys()).is_none());
        let card = vault.entry("item-6").unwrap();
        assert_eq!(card.user, "Visa •••• 1111");
    }

    #[test]
    fn sharing_moves_an_item_to_the_key_of_the_organisation() {
        let keys = keys();
        let mut item = stored(save(None, &draft(), &keys, "", 0).unwrap());
        let shared = |item: &Value| {
            let mut back = stored(share(&raw(item), "org-1", &keys, "").unwrap());
            assert_eq!(back["organizationId"], "org-1");
            back["id"] = json!("item-1");
            let only = Keys {
                user: Key::fresh().unwrap(),
                orgs: keys.orgs.clone(),
            };
            password(&raw(&back), &only).unwrap()
        };
        assert_eq!(shared(&item).as_str(), "made-up-1");
        // With a key of its own, only that key is encrypted again.
        let own = Key::fresh().unwrap();
        let mut value = item.clone();
        rekey(&mut value, &keys.user, &own).unwrap();
        value["key"] = keys.user.seal_key(&own).unwrap().into();
        assert_eq!(password(&raw(&value), &keys).unwrap().as_str(), "made-up-1");
        assert_eq!(shared(&value).as_str(), "made-up-1");
        let sent = share(&raw(&value), "org-1", &keys, "").unwrap();
        assert_eq!(sent["login"]["password"], value["login"]["password"]);
        item["attachments"] = json!([{"id": "file"}]);
        assert!(share(&raw(&item), "org-1", &keys, "").is_none());
        item["attachments"] = Value::Null;
        assert!(share(&raw(&item), "unknown", &keys, "").is_none());
    }

    #[test]
    fn a_login_is_offered_only_where_it_belongs() {
        let fit = |site: &str, rule, page: &str| {
            let site = Site {
                url: site.to_owned(),
                rule,
            };
            site.fit(&Url::parse(page).unwrap())
        };
        for (site, rule, page, expected) in [
            (
                "https://shop.example/login",
                None,
                "https://shop.example/",
                Fit::Host,
            ),
            (
                "shop.example",
                None,
                "https://www.shop.example/a",
                Fit::Host,
            ),
            (
                "https://a.shop.co.uk",
                None,
                "https://b.shop.co.uk/",
                Fit::Domain,
            ),
            ("https://shop.co.uk", None, "https://evil.co.uk/", Fit::No),
            (
                "https://jo.github.io",
                None,
                "https://eve.github.io/",
                Fit::No,
            ),
            (
                "https://shop.example",
                None,
                "https://shop.example.evil.test/",
                Fit::No,
            ),
            (
                "https://shop.example",
                None,
                "https://evilshop.example/",
                Fit::No,
            ),
            (
                "https://shop.example",
                None,
                "http://shop.example/",
                Fit::No,
            ),
            (
                "http://shop.example",
                None,
                "http://shop.example/",
                Fit::Host,
            ),
            (
                "http://shop.example",
                None,
                "https://shop.example/",
                Fit::Host,
            ),
            (
                "https://shop.example:8443",
                None,
                "https://shop.example/",
                Fit::Domain,
            ),
            (
                "https://a.shop.example",
                Some(1),
                "https://b.shop.example/",
                Fit::No,
            ),
            (
                "https://shop.example/in",
                Some(2),
                "https://shop.example/inside",
                Fit::Host,
            ),
            (
                "https://shop.example/in",
                Some(3),
                "https://shop.example/inside",
                Fit::No,
            ),
            (
                "https://shop.example",
                Some(4),
                "https://shop.example/",
                Fit::No,
            ),
            (
                "https://shop.example",
                Some(5),
                "https://shop.example/",
                Fit::No,
            ),
            (
                "http://127.0.0.1:81/",
                None,
                "http://127.0.0.1:81/x",
                Fit::Host,
            ),
            (
                "http://127.0.0.1:81/",
                None,
                "http://127.0.0.1:82/",
                Fit::No,
            ),
            ("androidapp://com.shop", None, "https://com.shop/", Fit::No),
            ("", None, "https://shop.example/", Fit::No),
        ] {
            assert_eq!(fit(site, rule, page), expected, "{site} {rule:?} on {page}");
        }
    }

    #[test]
    fn dates_and_generated_passwords() {
        assert_eq!(stamp(0), "1970-01-01T00:00:00.000Z");
        assert_eq!(stamp(951_782_400), "2000-02-29T00:00:00.000Z");
        assert_eq!(stamp(1_798_419_661), "2026-12-28T01:01:01.000Z");
        let (a, b) = (generate().unwrap(), generate().unwrap());
        assert!(a.len() == 20 && *a != *b);
    }
}
