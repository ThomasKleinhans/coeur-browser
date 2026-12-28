//! An account of Bitwarden: its server, what is kept of it on this PC, and the
//! requests made for it. Everything here runs on the thread of a job.
use super::{
    alias,
    crypto::{self, Kdf, Key, Master, Private, Secret},
    items::{self, Entry, Keys},
    net::{self, Failure},
    quick::{Hello, Pin, Refusal},
};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json, value::RawValue};
use std::{
    collections::HashMap,
    fs,
    path::Path,
    time::{Duration, Instant},
};
use url::Url;
use zeroize::Zeroizing;

pub const FILE: &str = "passwords.dat";
/// The server knows these numbers. The device and the program name themselves
/// in `deviceName` and in the User-Agent.
const CLIENT: &str = "cli";
const DEVICE_TYPE: &str = "23";
/// Tells the server which formats this client reads.
const FORMATS: &str = "2025.12.0";

#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
pub enum Server {
    #[default]
    World,
    Europe,
    /// Bitwarden or Vaultwarden on a server of one's own.
    Own(String),
}

impl Server {
    /// Reads the address typed for a server of one's own.
    pub fn own(text: &str) -> Option<Self> {
        let text = text.trim().trim_end_matches('/');
        let url = if text.contains("://") {
            Url::parse(text)
        } else {
            Url::parse(&format!("https://{text}"))
        }
        .ok()?;
        let plain = url.query().is_none() && url.fragment().is_none();
        (net::allowed(&url) && plain)
            .then(|| Self::Own(url.as_str().trim_end_matches('/').to_owned()))
    }

    /// The web vault, where the account is managed.
    pub fn web(&self) -> String {
        match self {
            Self::World => "https://vault.bitwarden.com".to_owned(),
            Self::Europe => "https://vault.bitwarden.eu".to_owned(),
            Self::Own(url) => url.clone(),
        }
    }

    pub fn name(&self) -> String {
        match self {
            Self::World => "bitwarden.com".to_owned(),
            Self::Europe => "bitwarden.eu".to_owned(),
            Self::Own(url) => crate::controls::site(url),
        }
    }

    fn at(&self, identity: bool, path: &str) -> Option<Url> {
        let base = match (self, identity) {
            (Self::World, true) => "https://identity.bitwarden.com".to_owned(),
            (Self::World, false) => "https://api.bitwarden.com".to_owned(),
            (Self::Europe, true) => "https://identity.bitwarden.eu".to_owned(),
            (Self::Europe, false) => "https://api.bitwarden.eu".to_owned(),
            (Self::Own(url), true) => format!("{url}/identity"),
            (Self::Own(url), false) => format!("{url}/api"),
        };
        Url::parse(&format!("{base}{path}")).ok()
    }
}

/// How the server checks who signs in, besides the master password.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Proof {
    Authenticator,
    Email,
    /// The key types its code as a keyboard does.
    YubiKey,
    /// Sent by email the first time a device signs in.
    NewDevice,
}

impl Proof {
    fn number(self) -> Option<&'static str> {
        match self {
            Self::Authenticator => Some("0"),
            Self::Email => Some("1"),
            Self::YubiKey => Some("3"),
            Self::NewDevice => None,
        }
    }
}

/// Why a job stopped.
#[derive(Clone, Debug, PartialEq)]
pub enum Trouble {
    Offline,
    Insecure,
    /// The master password does not open the vault kept here.
    WrongPassword,
    /// The server no longer knows this device.
    SignInAgain,
    /// In the words of the server.
    Refused(String),
    /// The account uses something this version of Coeur does not know.
    Unsupported(&'static str),
    /// The file cannot be read or written.
    Disk,
    /// Changed elsewhere since the last synchronisation.
    Outdated,
    WrongPin,
    /// Windows Hello did not open the vault.
    Hello(&'static str),
    /// A service that makes email addresses, and what it answered.
    Alias(&'static str, String),
}

impl Trouble {
    pub fn words(&self) -> String {
        match self {
            Self::Offline => "The password server cannot be reached. Check the connection.",
            Self::Insecure => {
                "The connection to the password server is not secure, so nothing was sent."
            }
            Self::WrongPassword => "This is not the master password. Try again.",
            Self::SignInAgain => {
                "The server asks you to sign in again. Until then, your passwords still work here."
            }
            Self::Refused(text) => return format!("The server answered: {text}"),
            Self::Unsupported(what) => return format!("Coeur cannot open this account: {what}."),
            Self::Disk => "The passwords could not be kept on this PC. Check the free disk space.",
            Self::Outdated => "This item was changed on another device. Try again.",
            Self::WrongPin => "This is not your PIN. Try again.",
            Self::Hello(text) => text,
            Self::Alias(name, text) => {
                return format!(
                    "{name} made no address: {text}. Check it in Settings > Modules > Passwords."
                );
            }
        }
        .to_owned()
    }
}

impl From<Failure> for Trouble {
    fn from(failure: Failure) -> Self {
        match failure {
            Failure::Unreachable => Self::Offline,
            Failure::Insecure => Self::Insecure,
        }
    }
}

impl From<Refusal> for Trouble {
    fn from(refusal: Refusal) -> Self {
        Self::Hello(match refusal {
            Refusal::Missing => {
                "Windows Hello is not available. Set it up in the settings of Windows, under Accounts > Sign-in options."
            }
            Refusal::Cancelled => "Windows Hello was cancelled.",
            Refusal::Changed => {
                "Windows Hello changed on this PC. Use your master password, then turn Windows Hello off and on again."
            }
        })
    }
}

type Done<T> = Result<T, Trouble>;
const STRANGE: Trouble = Trouble::Unsupported("the server gave an unexpected answer");

#[derive(Clone, Deserialize, Serialize)]
pub struct Org {
    pub id: String,
    pub name: String,
    key: String,
}

/// A folder of the user. Its name is encrypted, except in `Vault::folders`.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct Folder {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Deserialize, Serialize)]
pub struct Collection {
    pub id: String,
    pub org: String,
    /// Encrypted, as are the keys.
    name: String,
    pub writable: bool,
}

/// What stays on this PC. All of it is encrypted with the master password,
/// except the address, the identifiers and the token of this device. Windows
/// protects the whole file for the user.
#[derive(Clone, Deserialize, Serialize)]
pub struct Account {
    pub server: Server,
    pub email: String,
    user: String,
    device: String,
    token: Option<Secret>,
    kdf: Kdf,
    key: String,
    private: Option<String>,
    pub orgs: Vec<Org>,
    pub collections: Vec<Collection>,
    #[serde(default)]
    folders: Vec<Folder>,
    pub items: Vec<Box<RawValue>>,
    revision: String,
    /// In seconds since 1970.
    pub synced: u64,
    /// The short code, encrypted with the key of the vault: it helps nobody who
    /// has not opened the vault.
    #[serde(default)]
    pin: Option<String>,
    #[serde(default)]
    hello: Option<Hello>,
    #[serde(default)]
    pub alias: alias::Choice,
}

#[derive(Clone)]
struct Access {
    token: Secret,
    until: Instant,
}

/// An open vault. Its keys go when it is dropped.
#[derive(Clone)]
pub struct Vault {
    pub account: Account,
    pub keys: Keys,
    pub entries: Vec<Entry>,
    /// Items that this version cannot open.
    pub skipped: usize,
    /// By name.
    pub folders: Vec<Folder>,
    /// Opens the vault again with a short code, until Coeur closes.
    pub pin: Option<Pin>,
    access: Option<Access>,
}

/// A place where an item can be shared.
#[derive(Clone, Debug, PartialEq)]
pub struct Place {
    pub org: String,
    pub collection: String,
    pub name: String,
}

/// A sign-in that waits for a code. The master password itself is gone.
#[derive(Clone)]
pub struct Waiting {
    server: Server,
    pub email: String,
    device: String,
    kdf: Kdf,
    hash: Secret,
    key: Key,
    pub proofs: Vec<Proof>,
}

pub enum SignIn {
    Open(Box<Vault>),
    Code(Waiting),
}

fn field<'a>(value: &'a Value, name: &str) -> Option<&'a Value> {
    // The token answers mix both spellings.
    value
        .as_object()?
        .iter()
        .find(|(key, _)| key.eq_ignore_ascii_case(name))
        .map(|(_, value)| value)
        .filter(|value| !value.is_null())
}

fn words(answer: &Value) -> Option<String> {
    let text = field(answer, "ErrorModel")
        .and_then(|model| field(model, "message"))
        .or_else(|| field(answer, "message"))
        .or_else(|| field(answer, "error_description"))?
        .as_str()?;
    // Only the first line helps. It is shown as plain text.
    Some(crate::core::clean_label(text, 160)).filter(|text| !text.is_empty())
}

fn refusal(status: u32, answer: &Value) -> Trouble {
    match words(answer) {
        Some(text) if text.contains("out of date") => Trouble::Outdated,
        Some(text) => Trouble::Refused(text),
        None if status >= 500 || status == 429 => Trouble::Offline,
        None => Trouble::Refused(format!("error {status}")),
    }
}

fn call(method: &str, url: Option<Url>, headers: &[&str], body: &[u8]) -> Done<(u32, Vec<u8>)> {
    let kind = format!("Device-Type: {DEVICE_TYPE}");
    let name = format!("Bitwarden-Client-Name: {CLIENT}");
    let formats = format!("Bitwarden-Client-Version: {FORMATS}");
    let mut all = vec!["Accept: application/json", &kind, &name, &formats];
    all.extend(headers);
    let reply = net::send(method, &url.ok_or(STRANGE)?, &all, body)?;
    Ok((reply.status, reply.body.to_vec()))
}

fn read(body: &[u8]) -> Value {
    serde_json::from_slice(body).unwrap_or(Value::Null)
}

fn derivation(server: &Server, email: &str) -> Done<Kdf> {
    let body = json!({ "email": email }).to_string();
    let ask = |path| {
        call(
            "POST",
            server.at(true, path),
            &["Content-Type: application/json"],
            body.as_bytes(),
        )
    };
    let (mut status, mut answer) = ask("/accounts/prelogin")?;
    if status == 404 {
        (status, answer) = ask("/accounts/prelogin/password")?;
    }
    let answer = read(&answer);
    if status != 200 {
        return Err(refusal(status, &answer));
    }
    let number = |name: &str| {
        let value = field(&answer, name).and_then(Value::as_u64);
        value.and_then(|value| u32::try_from(value).ok())
    };
    let turns = number("kdfIterations").ok_or(STRANGE)?;
    let kdf = match number("kdf") {
        Some(0) => Kdf::Pbkdf2 { turns },
        Some(1) => Kdf::Argon2 {
            turns,
            mebibytes: number("kdfMemory").ok_or(STRANGE)?,
            lanes: number("kdfParallelism").ok_or(STRANGE)?,
        },
        _ => return Err(STRANGE),
    };
    if kdf.acceptable() {
        Ok(kdf)
    } else {
        Err(Trouble::Unsupported(
            "its server asks for unsafe key settings",
        ))
    }
}

fn form(fields: &[(&str, &str)]) -> Zeroizing<String> {
    let mut form = url::form_urlencoded::Serializer::new(String::new());
    form.extend_pairs(fields);
    Zeroizing::new(form.finish())
}

fn unique() -> Option<String> {
    let mut b = crypto::random::<16>()?;
    b[6] = b[6] & 0x0f | 0x40;
    b[8] = b[8] & 0x3f | 0x80;
    let hex: String = b.iter().map(|b| format!("{b:02x}")).collect();
    Some(format!(
        "{}-{}-{}-{}-{}",
        &hex[..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..]
    ))
}

/// First step. The master password never leaves this PC, only its hash.
pub fn sign_in(server: Server, email: &str, password: &str) -> Done<SignIn> {
    let email = crypto::salt(email);
    let kdf = derivation(&server, &email)?;
    let failed = Trouble::Unsupported("Windows refused the encryption");
    let master = Master::new(password, &email, &kdf).ok_or(failed.clone())?;
    let waiting = Waiting {
        hash: master.hash(password).ok_or(failed.clone())?,
        key: master.stretched().ok_or(failed.clone())?,
        device: unique().ok_or(failed)?,
        proofs: Vec::new(),
        server,
        email,
        kdf,
    };
    prove(waiting, None)
}

/// Signs in, with the code that the server asked for.
pub fn prove(mut waiting: Waiting, code: Option<(Proof, &str)>) -> Done<SignIn> {
    let mut fields = vec![
        ("grant_type", "password"),
        ("username", waiting.email.as_str()),
        ("password", waiting.hash.as_str()),
        ("scope", "api offline_access"),
        ("client_id", CLIENT),
        ("deviceType", DEVICE_TYPE),
        ("deviceIdentifier", waiting.device.as_str()),
        ("deviceName", "Coeur Browser"),
    ];
    if let Some((proof, code)) = code {
        match proof.number() {
            Some(number) => fields.extend([
                ("twoFactorToken", code),
                ("twoFactorProvider", number),
                ("twoFactorRemember", "0"),
            ]),
            None => fields.push(("newDeviceOtp", code)),
        }
    }
    let who = format!("Auth-Email: {}", URL_SAFE_NO_PAD.encode(&waiting.email));
    let (status, body) = call(
        "POST",
        waiting.server.at(true, "/connect/token"),
        &["Content-Type: application/x-www-form-urlencoded", &who],
        form(&fields).as_bytes(),
    )?;
    let body = Zeroizing::new(body);
    let answer = read(&body);
    if status == 200 {
        let access = access(&answer)?;
        let token = field(&answer, "refresh_token").and_then(Value::as_str);
        let account = Account {
            server: waiting.server,
            email: waiting.email,
            user: String::new(),
            device: waiting.device,
            token: token.map(|token| Zeroizing::new(token.to_owned())),
            kdf: waiting.kdf,
            key: String::new(),
            private: None,
            orgs: Vec::new(),
            collections: Vec::new(),
            items: Vec::new(),
            revision: String::new(),
            synced: 0,
            folders: Vec::new(),
            pin: None,
            hello: None,
            alias: alias::Choice::default(),
        };
        let vault = download(account, access, |account| {
            waiting.key.open_key(&account.key)
        })?;
        return Ok(SignIn::Open(Box::new(vault)));
    }
    let providers = field(&answer, "TwoFactorProviders2")
        .and_then(Value::as_object)
        .map(|map| map.keys().cloned().collect::<Vec<_>>())
        .or_else(|| {
            let list = field(&answer, "TwoFactorProviders")?.as_array()?;
            Some(
                list.iter()
                    .map(|p| p.to_string().trim_matches('"').to_owned())
                    .collect(),
            )
        });
    if let Some(providers) = providers.filter(|p| !p.is_empty()) {
        waiting.proofs = [Proof::Authenticator, Proof::YubiKey, Proof::Email]
            .into_iter()
            .filter(|proof| providers.iter().any(|p| Some(p.as_str()) == proof.number()))
            .collect();
        return if waiting.proofs.is_empty() {
            Err(Trouble::Unsupported(
                "its two-step login needs Duo or a security key. Add an authenticator app or email in Bitwarden",
            ))
        } else {
            Ok(SignIn::Code(waiting))
        };
    }
    let error = field(&answer, "error").and_then(Value::as_str);
    if error == Some("device_error") && code.is_none() {
        waiting.proofs = vec![Proof::NewDevice];
        return Ok(SignIn::Code(waiting));
    }
    Err(refusal(status, &answer))
}

/// Asks for a code by email.
pub fn send_code(waiting: &Waiting) -> Done<()> {
    let body = Zeroizing::new(
        json!({
            "email": waiting.email,
            "masterPasswordHash": waiting.hash.as_str(),
            "deviceIdentifier": waiting.device,
        })
        .to_string(),
    );
    let (status, answer) = call(
        "POST",
        waiting.server.at(false, "/two-factor/send-email-login"),
        &["Content-Type: application/json"],
        body.as_bytes(),
    )?;
    if status == 200 {
        Ok(())
    } else {
        Err(refusal(status, &read(&answer)))
    }
}

fn access(answer: &Value) -> Done<Access> {
    let token = field(answer, "access_token").and_then(Value::as_str);
    let life = field(answer, "expires_in").and_then(Value::as_u64);
    // Renewed a minute early, so that it does not end during a request.
    let life = life.unwrap_or(3600).clamp(120, 86_400) - 60;
    Ok(Access {
        token: Zeroizing::new(token.ok_or(STRANGE)?.to_owned()),
        until: Instant::now() + Duration::from_secs(life),
    })
}

fn renew(account: &mut Account) -> Done<Access> {
    let token = account.token.as_ref().ok_or(Trouble::SignInAgain)?;
    let fields = [
        ("grant_type", "refresh_token"),
        ("client_id", CLIENT),
        ("refresh_token", token.as_str()),
    ];
    let (status, body) = call(
        "POST",
        account.server.at(true, "/connect/token"),
        &["Content-Type: application/x-www-form-urlencoded"],
        form(&fields).as_bytes(),
    )?;
    let body = Zeroizing::new(body);
    let answer = read(&body);
    match status {
        200 => {
            if let Some(token) = field(&answer, "refresh_token").and_then(Value::as_str) {
                account.token = Some(Zeroizing::new(token.to_owned()));
            }
            access(&answer)
        }
        400 | 401 => {
            account.token = None;
            Err(Trouble::SignInAgain)
        }
        _ => Err(refusal(status, &answer)),
    }
}

fn authorized(
    account: &Account,
    access: &Access,
    method: &str,
    path: &str,
    body: Option<&Value>,
) -> Done<Vec<u8>> {
    let bearer = Zeroizing::new(format!("Authorization: Bearer {}", access.token.as_str()));
    let text = body.map(Value::to_string).unwrap_or_default();
    let (status, answer) = call(
        method,
        account.server.at(false, path),
        &[bearer.as_str(), "Content-Type: application/json"],
        text.as_bytes(),
    )?;
    match status {
        200 | 204 => Ok(answer),
        401 => Err(Trouble::SignInAgain),
        _ => Err(refusal(status, &read(&answer))),
    }
}

#[derive(Deserialize)]
struct Sync {
    profile: Profile,
    #[serde(default)]
    collections: Option<Vec<SyncCollection>>,
    #[serde(default)]
    folders: Option<Vec<Folder>>,
    ciphers: Vec<Box<RawValue>>,
    #[serde(rename = "userDecryption")]
    decryption: Option<Decryption>,
}

#[derive(Deserialize)]
struct Decryption {
    #[serde(rename = "masterPasswordUnlock")]
    unlock: Option<Unlock>,
}

#[derive(Deserialize)]
struct Unlock {
    #[serde(rename = "masterKeyEncryptedUserKey")]
    key: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Profile {
    id: String,
    key: Option<String>,
    private_key: Option<String>,
    #[serde(default)]
    organizations: Option<Vec<SyncOrg>>,
}

#[derive(Deserialize)]
struct SyncOrg {
    id: String,
    name: Option<String>,
    key: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SyncCollection {
    id: String,
    organization_id: String,
    name: String,
    read_only: Option<bool>,
}

/// Fills the account with what the server has now.
fn fetch(account: &mut Account, access: &Access) -> Done<()> {
    let revision = authorized(account, access, "GET", "/accounts/revision-date", None)?;
    let sync = authorized(account, access, "GET", "/sync?excludeDomains=true", None)?;
    let sync: Sync = serde_json::from_slice(&sync).map_err(|_| STRANGE)?;
    account.user = sync.profile.id;
    let unlock = sync.decryption.and_then(|d| d.unlock).and_then(|u| u.key);
    account.key = sync.profile.key.or(unlock).ok_or(Trouble::Unsupported(
        "it has no master password. Set one in Bitwarden",
    ))?;
    account.private = sync.profile.private_key;
    account.orgs = sync
        .profile
        .organizations
        .into_iter()
        .flatten()
        .filter_map(|org| {
            Some(Org {
                id: org.id,
                name: crate::core::clean_label(&org.name?, 60),
                key: org.key?,
            })
        })
        .collect();
    account.collections = sync
        .collections
        .into_iter()
        .flatten()
        .map(|collection| Collection {
            id: collection.id,
            org: collection.organization_id,
            name: collection.name,
            writable: collection.read_only != Some(true),
        })
        .collect();
    account.folders = sync.folders.unwrap_or_default();
    account.items = sync.ciphers;
    account.revision = String::from_utf8(revision).unwrap_or_default();
    account.synced = crate::core::now();
    Ok(())
}

/// The keys of the organisations. One that cannot be read hides its items only.
fn keys(account: &Account, user: Key) -> Keys {
    let private = account
        .private
        .as_ref()
        .and_then(|sealed| Private::new(&user.decrypt(sealed)?));
    let orgs: HashMap<_, _> = private
        .iter()
        .flat_map(|private| {
            account
                .orgs
                .iter()
                .filter_map(|org| Some((org.id.clone(), private.open_key(&org.key)?)))
        })
        .collect();
    Keys { user, orgs }
}

fn folders(account: &Account, user: &Key) -> Vec<Folder> {
    let mut folders: Vec<Folder> = account
        .folders
        .iter()
        .filter_map(|folder| {
            Some(Folder {
                id: folder.id.clone(),
                name: crate::core::clean_label(&user.text(&folder.name)?, 60),
            })
        })
        .collect();
    folders.sort_by_cached_key(|folder| folder.name.to_lowercase());
    folders
}

fn opened(account: Account, user: Key, access: Option<Access>) -> Vault {
    let keys = keys(&account, user);
    let (entries, skipped) = items::index(&account.items, &keys);
    Vault {
        folders: folders(&account, &keys.user),
        pin: None,
        account,
        keys,
        entries,
        skipped,
        access,
    }
}

fn download(
    mut account: Account,
    access: Access,
    key: impl FnOnce(&Account) -> Option<Key>,
) -> Done<Vault> {
    fetch(&mut account, &access)?;
    let user = key(&account).ok_or(if account.key.starts_with("2.") {
        Trouble::SignInAgain
    } else {
        Trouble::Unsupported("it uses a newer kind of encryption")
    })?;
    Ok(opened(account, user, Some(access)))
}

/// Removes the key of Windows Hello of a file that is being erased.
pub(super) fn forget_hello(file: &[u8]) {
    if let Some(hello) = account_of(file).ok().and_then(|account| account.hello) {
        hello.forget();
    }
}

fn kept(profile: &Path) -> Done<Account> {
    account_of(&fs::read(profile.join(FILE)).map_err(|_| Trouble::Disk)?)
}

fn account_of(bytes: &[u8]) -> Done<Account> {
    let bytes = Zeroizing::new(crate::storage::unprotect(bytes).map_err(|_| Trouble::Disk)?);
    serde_json::from_slice(&bytes).map_err(|_| Trouble::Disk)
}

/// Opens what is kept on this PC. Works without a connection.
pub fn unlock(profile: &Path, password: &str) -> Done<Vault> {
    let account = kept(profile)?;
    let user = Master::new(password, &account.email, &account.kdf)
        .and_then(|master| master.stretched()?.open_key(&account.key))
        .ok_or(Trouble::WrongPassword)?;
    let mut vault = opened(account, user, None);
    vault.prepare_pin();
    Ok(vault)
}

pub fn unlock_with_pin(profile: &Path, pin: Pin, code: &str) -> Done<Vault> {
    let user = pin.open(code).ok_or(Trouble::WrongPin)?;
    let mut vault = opened(kept(profile)?, user, None);
    vault.pin = Some(pin);
    Ok(vault)
}

pub fn unlock_with_hello(profile: &Path) -> Done<Vault> {
    let account = kept(profile)?;
    let user = account.hello.as_ref().ok_or(Refusal::Missing)?.open()?;
    let mut vault = opened(account, user, None);
    vault.prepare_pin();
    Ok(vault)
}

impl Vault {
    fn access(&mut self) -> Done<Access> {
        if let Some(access) = &self.access
            && access.until > Instant::now()
        {
            return Ok(access.clone());
        }
        let access = renew(&mut self.account)?;
        self.access = Some(access.clone());
        Ok(access)
    }

    /// Whether the master password is the one of this vault.
    pub fn accepts(&self, password: &str) -> bool {
        Master::new(password, &self.account.email, &self.account.kdf)
            .and_then(|master| master.stretched()?.open_key(&self.account.key))
            .is_some()
    }

    /// Takes the changes made on other devices, if there are any.
    pub fn sync(&mut self) -> Done<()> {
        let access = self.access()?;
        let now = authorized(
            &self.account,
            &access,
            "GET",
            "/accounts/revision-date",
            None,
        )?;
        if !self.account.revision.is_empty() && now == self.account.revision.as_bytes() {
            self.account.synced = crate::core::now();
            return Ok(());
        }
        let user = self.keys.user.clone();
        let before = self.account.key.clone();
        let mut account = self.account.clone();
        fetch(&mut account, &access)?;
        // After a change of master password the same key is wrapped again. Its
        // derivation may have changed too, which only a sign-in can tell.
        if account.key != before {
            self.account.token = None;
            self.access = None;
            return Err(Trouble::SignInAgain);
        }
        let pin = self.pin.take();
        *self = opened(account, user, Some(access));
        self.pin = pin;
        Ok(())
    }

    /// Makes the short code of the user work until Coeur closes.
    fn prepare_pin(&mut self) {
        let code = self.account.pin.as_ref();
        self.pin = code
            .and_then(|sealed| self.keys.user.text(sealed))
            .and_then(|code| {
                Pin::new(
                    &code,
                    &self.account.email,
                    &self.account.kdf,
                    &self.keys.user,
                )
            });
    }

    pub fn set_pin(&mut self, code: Option<&str>) -> Done<()> {
        self.account.pin = code.and_then(|code| self.keys.user.encrypt(code.as_bytes()));
        self.prepare_pin();
        if self.pin.is_some() == code.is_some() {
            Ok(())
        } else {
            Err(Trouble::Unsupported("Windows refused the encryption"))
        }
    }

    pub fn set_hello(&mut self, on: bool) -> Done<()> {
        let new = on.then(|| Hello::new(&self.keys.user)).transpose()?;
        if let Some(old) = std::mem::replace(&mut self.account.hello, new) {
            old.forget();
        }
        Ok(())
    }

    /// Which of the short code and Windows Hello are set.
    pub fn quick(&self) -> (bool, bool) {
        (self.account.pin.is_some(), self.account.hello.is_some())
    }

    /// Without a key, the one known for the same service stays.
    pub fn set_alias(&mut self, service: alias::Service, domain: String, key: &str) -> Done<()> {
        let old = &self.account.alias;
        let key = if key.is_empty() {
            old.key.clone().filter(|_| old.service == service)
        } else {
            self.keys.user.encrypt(key.as_bytes())
        };
        self.account.alias = alias::Choice {
            service,
            domain,
            key,
        };
        Ok(())
    }

    pub fn alias_ready(&self) -> bool {
        self.account.alias.service == alias::Service::Tag || self.account.alias.key.is_some()
    }

    pub fn alias(&self, site: &str) -> Done<String> {
        let choice = &self.account.alias;
        let key = choice.key.as_ref().and_then(|key| self.keys.user.text(key));
        alias::make(choice, key, &self.account.email, site)
    }

    /// Changes what belongs to the user alone, even for an item of somebody else.
    pub fn mark(&mut self, id: &str, folder: Option<&str>, favourite: bool) -> Done<()> {
        let body = json!({ "folderId": folder, "favorite": favourite });
        let access = self.access()?;
        let path = format!("/ciphers/{id}/partial");
        authorized(&self.account, &access, "PUT", &path, Some(&body))?;
        let raw = self.raw(id).ok_or(Trouble::Outdated)?;
        let mut item = read(raw.get().as_bytes());
        item["folderId"] = folder.into();
        item["favorite"] = favourite.into();
        self.take(Some(id), item.to_string().as_bytes())?;
        Ok(())
    }

    /// Creates a folder, or gives it another name.
    pub fn save_folder(&mut self, id: Option<&str>, name: &str) -> Done<()> {
        let sealed = self.keys.user.encrypt(name.as_bytes()).ok_or(STRANGE)?;
        let body = json!({ "name": sealed });
        let access = self.access()?;
        let (method, path) = match id {
            Some(id) => ("PUT", format!("/folders/{id}")),
            None => ("POST", "/folders".to_owned()),
        };
        let answer = authorized(&self.account, &access, method, &path, Some(&body))?;
        let new = serde_json::from_slice::<Folder>(&answer).map_err(|_| STRANGE)?;
        self.account.folders.retain(|folder| folder.id != new.id);
        self.account.folders.push(new);
        self.folders = folders(&self.account, &self.keys.user);
        Ok(())
    }

    /// The items of the folder stay, without a folder.
    pub fn drop_folder(&mut self, id: &str) -> Done<()> {
        let access = self.access()?;
        let path = format!("/folders/{id}");
        authorized(&self.account, &access, "DELETE", &path, None)?;
        self.account.folders.retain(|folder| folder.id != id);
        self.folders.retain(|folder| folder.id != id);
        for raw in &mut self.account.items {
            let mut item = read(raw.get().as_bytes());
            if item.get("folderId").and_then(Value::as_str) == Some(id) {
                item["folderId"] = Value::Null;
                *raw = serde_json::value::to_raw_value(&item).map_err(|_| STRANGE)?;
            }
        }
        (self.entries, self.skipped) = items::index(&self.account.items, &self.keys);
        Ok(())
    }

    pub fn keys(&self) -> &Keys {
        &self.keys
    }

    pub fn raw(&self, id: &str) -> Option<&RawValue> {
        self.account
            .items
            .iter()
            .find(|raw| items::id(raw).as_deref() == Some(id))
            .map(AsRef::as_ref)
    }

    pub fn entry(&self, id: &str) -> Option<&Entry> {
        self.entries.iter().find(|entry| entry.id == id)
    }

    /// Puts an answer of the server in place of the item it is about.
    fn take(&mut self, id: Option<&str>, answer: &[u8]) -> Done<String> {
        let mut new: Value = serde_json::from_slice(answer).map_err(|_| STRANGE)?;
        let old = id
            .and_then(|id| self.raw(id))
            .map(|raw| read(raw.get().as_bytes()));
        // Some answers leave out what did not change.
        if let (Some(new), Some(Value::Object(old))) = (new.as_object_mut(), old) {
            for (name, value) in old {
                if !new.contains_key(&name) && name != "data" {
                    new.insert(name, value);
                }
            }
        }
        let raw = serde_json::value::to_raw_value(&new).map_err(|_| STRANGE)?;
        let known = items::id(&raw).ok_or(STRANGE)?;
        self.account
            .items
            .retain(|raw| items::id(raw).as_deref() != Some(&known));
        self.account.items.push(raw);
        (self.entries, self.skipped) = items::index(&self.account.items, &self.keys);
        Ok(known)
    }

    /// Creates or changes an item. Returns its identifier.
    pub fn save(&mut self, id: Option<&str>, draft: &items::Draft) -> Done<String> {
        let raw = match id {
            Some(id) => Some(self.raw(id).ok_or(Trouble::Outdated)?),
            None => None,
        };
        let now = crate::core::now();
        let body = items::save(raw, draft, &self.keys, &self.account.user, now).ok_or(STRANGE)?;
        let access = self.access()?;
        let (method, path) = match id {
            Some(id) => ("PUT", format!("/ciphers/{id}")),
            None => ("POST", "/ciphers".to_owned()),
        };
        let answer = authorized(&self.account, &access, method, &path, Some(&body))?;
        self.take(id, &answer)
    }

    /// Moves an item to the bin, or back.
    pub fn bin(&mut self, id: &str, back: bool) -> Done<()> {
        let access = self.access()?;
        let act = if back { "restore" } else { "delete" };
        let path = format!("/ciphers/{id}/{act}");
        authorized(&self.account, &access, "PUT", &path, None)?;
        let raw = self.raw(id).ok_or(Trouble::Outdated)?;
        let mut item = read(raw.get().as_bytes());
        let date = items::stamp(crate::core::now());
        item["deletedDate"] = if back { Value::Null } else { date.into() };
        self.take(Some(id), item.to_string().as_bytes())?;
        Ok(())
    }

    /// Collections that can receive an item, with the name of their owner.
    pub fn places(&self) -> Vec<Place> {
        let orgs = |id: &str| self.account.orgs.iter().find(|org| org.id == id);
        self.account
            .collections
            .iter()
            .filter(|collection| collection.writable)
            .filter_map(|collection| {
                let org = orgs(&collection.org)?;
                let name = self.keys.orgs.get(&org.id)?.text(&collection.name)?;
                Some(Place {
                    org: org.id.clone(),
                    collection: collection.id.clone(),
                    name: format!("{}, {}", org.name, crate::core::clean_label(&name, 60)),
                })
            })
            .collect()
    }

    pub fn org(&self, id: &str) -> Option<&str> {
        let org = self.account.orgs.iter().find(|org| org.id == id);
        org.map(|org| org.name.as_str())
    }

    pub fn share(&mut self, id: &str, place: &Place) -> Done<()> {
        let raw = self.raw(id).ok_or(Trouble::Outdated)?;
        let item = items::share(raw, &place.org, &self.keys, &self.account.user).ok_or(
            Trouble::Refused("an item with files is shared from Bitwarden".to_owned()),
        )?;
        let body = json!({ "cipher": item, "collectionIds": [place.collection] });
        let access = self.access()?;
        let path = format!("/ciphers/{id}/share");
        let answer = authorized(&self.account, &access, "PUT", &path, Some(&body))?;
        self.take(Some(id), &answer)?;
        Ok(())
    }

    /// Bytes for the file of this account.
    pub fn stored(&self) -> Done<Vec<u8>> {
        let text = Zeroizing::new(serde_json::to_vec(&self.account).map_err(|_| Trouble::Disk)?);
        crate::storage::protect(&text).map_err(|_| Trouble::Disk)
    }
}

/// Made-up vaults, for the tests and the pictures of the interface.
#[cfg(any(test, feature = "tab-smoke"))]
pub mod samples {
    use super::*;

    pub fn vault(items: Vec<Value>, keys: Keys) -> Vault {
        let items = items
            .iter()
            .filter_map(|item| serde_json::value::to_raw_value(item).ok())
            .collect();
        let shared = |text: &str| keys.orgs.get("org-1")?.encrypt(text.as_bytes());
        let account = Account {
            server: Server::World,
            email: "jo@example.com".into(),
            user: "user-1".into(),
            device: String::new(),
            token: None,
            kdf: Kdf::Pbkdf2 { turns: 600_000 },
            key: String::new(),
            private: None,
            orgs: vec![Org {
                id: "org-1".into(),
                name: "Home".into(),
                key: String::new(),
            }],
            collections: vec![Collection {
                id: "col-1".into(),
                org: "org-1".into(),
                name: shared("Us two").unwrap_or_default(),
                writable: true,
            }],
            folders: ["Garden", "Travel"]
                .iter()
                .enumerate()
                .filter_map(|(index, name)| {
                    Some(Folder {
                        id: format!("folder-{index}"),
                        name: keys.user.encrypt(name.as_bytes())?,
                    })
                })
                .collect(),
            pin: None,
            hello: None,
            alias: alias::Choice::default(),
            items,
            revision: String::new(),
            synced: crate::core::now(),
        };
        let (entries, skipped) = items::index(&account.items, &keys);
        Vault {
            folders: folders(&account, &keys.user),
            pin: None,
            account,
            keys,
            entries,
            skipped,
            access: None,
        }
    }

    /// Logins, one of them shared and one that asks for the master password,
    /// then a note.
    pub fn some() -> Option<Vault> {
        let keys = Keys {
            user: Key::fresh()?,
            orgs: HashMap::from([("org-1".to_owned(), Key::fresh()?)]),
        };
        let mut list = Vec::new();
        for (index, (name, site)) in [
            ("Garden shop", "https://shop.example/login"),
            ("Town library", "https://library.example"),
            ("Train tickets", "https://trains.example/account"),
            ("Weather station", "http://127.0.0.1:8080"),
        ]
        .into_iter()
        .enumerate()
        {
            let password = Zeroizing::new("made-up-password".to_owned());
            let mut draft = items::Draft::login(name, "jo@example.com", password, site);
            if index == 0 {
                draft.write_notes("First line\nSecond line");
                draft.folder = Some("folder-0".to_owned());
                for (kind, name, value) in [
                    (0, "Customer number", "20417"),
                    (1, "Safe", "made-up-field"),
                    (2, "Newsletter", "true"),
                ] {
                    let mut field = items::Custom::new(kind);
                    field.name = Zeroizing::new(name.to_owned());
                    field.value = Zeroizing::new(value.to_owned());
                    draft.fields.push(field);
                }
            }
            let mut item = items::save(None, &draft, &keys, "", 0)?;
            item["id"] = format!("item-{index}").into();
            item["favorite"] = (index == 3).into();
            if index == 1 {
                item["reprompt"] = 1.into();
            }
            if index == 2 {
                let raw = serde_json::value::to_raw_value(&item).ok()?;
                item = items::share(&raw, "org-1", &keys, "")?;
                item["id"] = "item-2".into();
                item["viewPassword"] = false.into();
            }
            list.push(item);
        }
        list.push(
            json!({"id": "item-4", "type": 2, "name": keys.user.encrypt(b"Wi-Fi")?,
            "notes": keys.user.encrypt(b"Ask Ana")?}),
        );
        list.push(json!({"id": "item-5", "type": 9, "name": "7.unknown"}));
        for (id, kind, name, parts) in [
            (
                "item-6",
                items::Kind::Card,
                "Everyday card",
                vec!["Jo Martin", "Visa", "4111111111111111", "4", "2030", "123"],
            ),
            (
                "item-7",
                items::Kind::Identity,
                "Home address",
                vec![
                    "",
                    "Jo",
                    "",
                    "Martin",
                    "",
                    "",
                    "jo@example.com",
                    "0100000000",
                    "1 Garden Street",
                    "",
                    "",
                    "75000",
                    "Paris",
                    "",
                    "FR",
                    "",
                    "",
                ],
            ),
        ] {
            let mut draft = items::Draft::new(kind);
            draft.name = Zeroizing::new(name.to_owned());
            for (place, text) in draft.parts.iter_mut().zip(parts) {
                *place = Zeroizing::new(text.to_owned());
            }
            let mut item = items::save(None, &draft, &keys, "", 0)?;
            item["id"] = id.into();
            list.push(item);
        }
        Some(vault(list, keys))
    }

    pub fn waiting(proofs: Vec<Proof>) -> Option<Waiting> {
        Some(Waiting {
            server: Server::World,
            email: "jo@example.com".into(),
            device: String::new(),
            kdf: Kdf::Pbkdf2 { turns: 600_000 },
            hash: Secret::default(),
            key: Key::fresh()?,
            proofs,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_secure_address_can_be_a_server() {
        let own = |text| match Server::own(text) {
            Some(Server::Own(url)) => url,
            _ => String::new(),
        };
        assert_eq!(own(" vault.example/ "), "https://vault.example");
        assert_eq!(own("https://a.example/vault"), "https://a.example/vault");
        assert_eq!(own("http://127.0.0.1:8000"), "http://127.0.0.1:8000");
        for bad in [
            "",
            "http://vault.example",
            "ftp://a.example",
            "https://a.example/?q",
        ] {
            assert_eq!(own(bad), "", "{bad}");
        }
        let url = |server: Server| server.at(false, "/sync").unwrap().to_string();
        assert_eq!(url(Server::World), "https://api.bitwarden.com/sync");
        assert_eq!(
            url(Server::own("a.example/v").unwrap()),
            "https://a.example/v/api/sync"
        );
    }

    #[test]
    fn a_stored_account_opens_again_and_stays_secret() {
        let vault = samples::some().unwrap();
        let text = serde_json::to_string(&vault.account).unwrap();
        for secret in ["Garden", "made-up", "library"] {
            assert!(!text.contains(secret));
        }
        let bytes = vault.stored().unwrap();
        assert!(!bytes.windows(4).any(|part| part == b"item"));
        let again: Account =
            serde_json::from_slice(&crate::storage::unprotect(&bytes).unwrap()).unwrap();
        assert_eq!(again.items.len(), vault.account.items.len());
        assert_eq!((vault.entries.len(), vault.skipped), (7, 1));
        assert_eq!(vault.places()[0].name, "Home, Us two");
    }

    #[test]
    fn a_message_of_the_server_is_told_apart() {
        let model = |text: &str| json!({"ErrorModel": {"Message": text}});
        let refused = refusal(400, &model("Username or password is incorrect.\u{202e}"));
        assert_eq!(
            refused,
            Trouble::Refused("Username or password is incorrect.".into())
        );
        let old = json!({"message": "The cipher you are updating is out of date."});
        assert_eq!(refusal(400, &old), Trouble::Outdated);
        assert_eq!(refusal(502, &Value::Null), Trouble::Offline);
    }

    #[test]
    fn device_identifiers_are_random_uuids() {
        let (a, b) = (unique().unwrap(), unique().unwrap());
        assert!(a != b && a.len() == 36 && a.as_bytes()[14] == b'4');
    }
}
