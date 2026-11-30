// Eifel Mastering Central - feedback sent from inside Central (0.5.0, "Stage 2" of plan-Central-feedback.md).
//
// * Connecting: GitHub App "Eifel Feedback" (installed ONLY on ReckyReck/eifel-feedback) with the device flow:
//   Central shows a code, the tester confirms it on github.com. Only the app's Client ID is in Central - no client
//   secret, no private key, no fixed token. Reports appear under the TESTER's own GitHub name.
// * The token (8 h) and refresh token (6 months) live in the system keychain (macOS Keychain / Windows Credential
//   Manager, `keyring` crate), never in a file. Central renews the token with client_id + refresh_token (GitHub
//   allows that without a secret for device-flow tokens). If renewing fails: "not connected", connect again.
// * Sending is an exchangeable part (`FeedbackSender`): today `GitHubDirectSender` (tester's token). A relay for
//   users without GitHub ("Stage 3") can be added later without touching the form, checks, draft or success view.
// * `build_issue_body` is the ONE place that writes the issue text, with the headings of the live GitHub forms
//   (so auto-label.yml and triage work the same as for reports made on github.com).
// All network calls go through the small `Http` trait, so the tests run offline.

use base64::Engine as _;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::sync::Mutex;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

pub const CLIENT_ID: &str = "Iv23lib27UJpq7TwPU3H";
pub const REPO: &str = "ReckyReck/eifel-feedback";
const API: &str = "https://api.github.com";
const DEVICE_CODE_URL: &str = "https://github.com/login/device/code";
const TOKEN_URL: &str = "https://github.com/login/oauth/access_token";
pub const DEVICE_PAGE: &str = "https://github.com/login/device";
const KEYRING_SERVICE: &str = "com.mystudio.central.feedback";
const KEYRING_USER: &str = "github";

pub const MAX_FILES: usize = 3;
pub const MAX_FILE_BYTES: usize = 5 * 1024 * 1024;
const MAX_TITLE: usize = 256;
const MAX_TEXT: usize = 20_000;

// ---- network (replaceable in tests) ---------------------------------------------------------------------------------

/// status code + body; Err = no answer at all (offline, DNS, TLS, timeout).
pub type HttpResult = Result<(u16, String), String>;

pub trait Http {
    /// POST application/x-www-form-urlencoded, Accept: application/json (github.com/login/...)
    fn post_form(&self, url: &str, form: &[(&str, &str)]) -> HttpResult;
    /// GitHub REST API call with the user's token; `body` = JSON text
    fn api(&self, method: &str, url: &str, token: &str, body: Option<&str>) -> HttpResult;
}

pub struct UreqHttp;

fn agent() -> ureq::Agent {
    ureq::AgentBuilder::new()
        .https_only(true)
        .timeout_connect(Duration::from_secs(15))
        .timeout_read(Duration::from_secs(60))
        .timeout_write(Duration::from_secs(180))
        .user_agent(concat!("EifelMasteringCentral/", env!("CARGO_PKG_VERSION")))
        .build()
}

fn answer(r: Result<ureq::Response, ureq::Error>) -> HttpResult {
    match r {
        Ok(resp) => {
            let code = resp.status();
            Ok((code, resp.into_string().unwrap_or_default()))
        }
        Err(ureq::Error::Status(code, resp)) => Ok((code, resp.into_string().unwrap_or_default())),
        Err(e) => Err(e.to_string()),
    }
}

impl Http for UreqHttp {
    fn post_form(&self, url: &str, form: &[(&str, &str)]) -> HttpResult {
        answer(agent().post(url).set("Accept", "application/json").send_form(form))
    }
    fn api(&self, method: &str, url: &str, token: &str, body: Option<&str>) -> HttpResult {
        let req = agent()
            .request(method, url)
            .set("Accept", "application/vnd.github+json")
            .set("X-GitHub-Api-Version", "2022-11-28")
            .set("Authorization", &format!("Bearer {token}"));
        answer(match body {
            Some(b) => req.set("Content-Type", "application/json").send_string(b),
            None => req.call(),
        })
    }
}

// ---- token storage (system keychain) --------------------------------------------------------------------------------

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct StoredToken {
    pub access_token: String,
    #[serde(default)]
    pub refresh_token: Option<String>,
    /// unix seconds; None = does not expire
    #[serde(default)]
    pub expires_at: Option<u64>,
    #[serde(default)]
    pub refresh_expires_at: Option<u64>,
    pub login: String,
}

pub trait Secrets {
    fn load(&self) -> Option<StoredToken>;
    fn save(&self, t: &StoredToken) -> Result<(), String>;
    fn delete(&self);
}

pub struct Keychain;

fn entry() -> Result<keyring::Entry, String> {
    keyring::Entry::new(KEYRING_SERVICE, KEYRING_USER).map_err(|e| e.to_string())
}

impl Secrets for Keychain {
    /// Unreadable (e.g. the Mac asks for the keychain password after a Central update and the tester declines) =
    /// not connected; Central then offers the device code again.
    fn load(&self) -> Option<StoredToken> {
        let text = entry().ok()?.get_password().ok()?;
        serde_json::from_str(&text).ok()
    }
    fn save(&self, t: &StoredToken) -> Result<(), String> {
        let text = serde_json::to_string(t).map_err(|e| e.to_string())?;
        entry()?.set_password(&text).map_err(|e| format!("The keychain refused to store the connection ({e})."))
    }
    fn delete(&self) {
        if let Ok(e) = entry() {
            let _ = e.delete_credential();
        }
    }
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

// ---- connecting (device flow) ---------------------------------------------------------------------------------------

#[derive(Serialize, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct DeviceStart {
    pub user_code: String,
    pub verification_uri: String,
    pub expires_in: u64,
    pub interval: u64,
}

#[derive(Serialize, Debug, PartialEq)]
#[serde(tag = "state", rename_all = "camelCase")]
pub enum PollResult {
    /// not confirmed yet; ask again after `interval` seconds
    Pending { interval: u64 },
    Connected { login: String },
    /// the code ran out (15 minutes) - start again
    Expired,
    /// the tester clicked "Cancel" on github.com
    Denied,
    Failed { message: String },
}

#[derive(Serialize, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    pub connected: bool,
    pub login: Option<String>,
}

struct Pending {
    device_code: String,
    interval: u64,
}

static PENDING: Mutex<Option<Pending>> = Mutex::new(None);

fn json(text: &str) -> serde_json::Value {
    serde_json::from_str(text).unwrap_or(serde_json::Value::Null)
}

fn s(v: &serde_json::Value, key: &str) -> Option<String> {
    v.get(key).and_then(|x| x.as_str()).map(str::to_string)
}

fn n(v: &serde_json::Value, key: &str) -> Option<u64> {
    v.get(key).and_then(|x| x.as_u64())
}

const OFFLINE: &str = "No connection to GitHub. Please check the internet connection and try again.";

pub fn device_start(http: &dyn Http) -> Result<DeviceStart, String> {
    let (code, body) = http.post_form(DEVICE_CODE_URL, &[("client_id", CLIENT_ID)]).map_err(|_| OFFLINE.to_string())?;
    let v = json(&body);
    match (code, s(&v, "device_code"), s(&v, "user_code")) {
        (200, Some(device_code), Some(user_code)) => {
            let interval = n(&v, "interval").unwrap_or(5).max(1);
            let verification_uri = s(&v, "verification_uri").filter(|u| u.starts_with("https://github.com/")).unwrap_or_else(|| DEVICE_PAGE.into());
            *PENDING.lock().unwrap_or_else(|e| e.into_inner()) = Some(Pending { device_code, interval });
            Ok(DeviceStart { user_code, verification_uri, expires_in: n(&v, "expires_in").unwrap_or(900), interval })
        }
        _ => Err(format!(
            "GitHub did not hand out a code ({}). If this keeps happening, tell Recky.",
            s(&v, "error_description").or_else(|| s(&v, "error")).unwrap_or_else(|| format!("answer {code}"))
        )),
    }
}

/// The token answer (device flow and refresh) -> what goes into the keychain (login filled in by the caller).
fn token_from(v: &serde_json::Value, login: &str, at: u64) -> Option<StoredToken> {
    let access_token = s(v, "access_token")?;
    Some(StoredToken {
        access_token,
        refresh_token: s(v, "refresh_token"),
        expires_at: n(v, "expires_in").map(|x| at + x),
        refresh_expires_at: n(v, "refresh_token_expires_in").map(|x| at + x),
        login: login.to_string(),
    })
}

fn user_login(http: &dyn Http, token: &str) -> Result<String, String> {
    let (code, body) = http.api("GET", &format!("{API}/user"), token, None).map_err(|_| OFFLINE.to_string())?;
    match (code, s(&json(&body), "login")) {
        (200, Some(login)) => Ok(login),
        _ => Err(format!("GitHub did not tell who you are (answer {code}). Please connect again.")),
    }
}

/// One question to GitHub: has the tester confirmed the code yet?
pub fn device_poll(http: &dyn Http, secrets: &dyn Secrets) -> PollResult {
    let (device_code, interval) = match PENDING.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
        Some(p) => (p.device_code.clone(), p.interval),
        None => return PollResult::Expired,
    };
    let form = [("client_id", CLIENT_ID), ("device_code", device_code.as_str()), ("grant_type", "urn:ietf:params:oauth:grant-type:device_code")];
    let (_, body) = match http.post_form(TOKEN_URL, &form) {
        Ok(r) => r,
        // offline for a moment: just ask again later
        Err(_) => return PollResult::Pending { interval },
    };
    let v = json(&body);
    let clear = || *PENDING.lock().unwrap_or_else(|e| e.into_inner()) = None;
    if let Some(mut token) = token_from(&v, "", now()) {
        clear();
        return match user_login(http, &token.access_token) {
            Ok(login) => {
                token.login = login.clone();
                match secrets.save(&token) {
                    Ok(()) => PollResult::Connected { login },
                    Err(message) => PollResult::Failed { message },
                }
            }
            Err(message) => PollResult::Failed { message },
        };
    }
    match s(&v, "error").as_deref() {
        Some("authorization_pending") => PollResult::Pending { interval },
        Some("slow_down") => {
            let slower = n(&v, "interval").unwrap_or(interval + 5).max(interval + 1);
            if let Some(p) = PENDING.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
                p.interval = slower;
            }
            PollResult::Pending { interval: slower }
        }
        Some("expired_token") | Some("token_expired") => {
            clear();
            PollResult::Expired
        }
        Some("access_denied") => {
            clear();
            PollResult::Denied
        }
        other => {
            clear();
            PollResult::Failed {
                message: format!(
                    "Connecting did not work ({}). Please try again.",
                    s(&v, "error_description").or(other.map(str::to_string)).unwrap_or_else(|| "no details".into())
                ),
            }
        }
    }
}

pub fn device_cancel() {
    *PENDING.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

pub fn status(secrets: &dyn Secrets) -> Status {
    match secrets.load() {
        Some(t) if !refresh_expired(&t, now()) => Status { connected: true, login: Some(t.login) },
        _ => Status { connected: false, login: None },
    }
}

fn refresh_expired(t: &StoredToken, at: u64) -> bool {
    let token_dead = t.expires_at.is_some_and(|e| e <= at);
    let refresh_dead = t.refresh_token.is_none() || t.refresh_expires_at.is_some_and(|e| e <= at);
    token_dead && refresh_dead
}

pub fn disconnect(secrets: &dyn Secrets) {
    device_cancel();
    secrets.delete();
}

// ---- errors when sending --------------------------------------------------------------------------------------------

#[derive(Serialize, Debug, PartialEq)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum SendError {
    /// no answer from GitHub - the draft is kept, send later
    Offline { message: String },
    /// not connected (any more): connect again, the draft is kept
    Auth { message: String },
    /// not invited / app not installed on the repo
    NoAccess { message: String },
    /// something in the form is missing or too big
    Invalid { message: String },
    Failed { message: String },
}

fn offline() -> SendError {
    SendError::Offline { message: "No connection to GitHub. Your report is kept as a draft - send it again later.".into() }
}
fn auth() -> SendError {
    SendError::Auth { message: "Your GitHub connection has run out. Please connect again - your report is kept.".into() }
}
fn no_access() -> SendError {
    SendError::NoAccess {
        message: "No access to the feedback repo. Please ask Recky for an invitation (and accept it on github.com).".into(),
    }
}

fn by_status(code: u16, body: &str, what: &str) -> SendError {
    match code {
        401 => auth(),
        403 | 404 => no_access(),
        _ => SendError::Failed {
            message: format!(
                "{what} did not work (GitHub answered {code}{}). Your report is kept as a draft.",
                s(&json(body), "message").map(|m| format!(": {m}")).unwrap_or_default()
            ),
        },
    }
}

/// A token that works for the next few minutes: renews it with the refresh token when it is (nearly) out.
/// Renewing that GitHub refuses = not connected any more (the keychain entry is removed).
pub fn valid_token(http: &dyn Http, secrets: &dyn Secrets, at: u64) -> Result<String, SendError> {
    let t = secrets.load().ok_or_else(auth)?;
    if t.expires_at.map_or(true, |e| e > at + 300) {
        return Ok(t.access_token);
    }
    let Some(refresh) = t.refresh_token.clone().filter(|_| !t.refresh_expires_at.is_some_and(|e| e <= at)) else {
        secrets.delete();
        return Err(auth());
    };
    let form = [("client_id", CLIENT_ID), ("grant_type", "refresh_token"), ("refresh_token", refresh.as_str())];
    let (_, body) = http.post_form(TOKEN_URL, &form).map_err(|_| offline())?;
    match token_from(&json(&body), &t.login, at) {
        Some(mut fresh) => {
            // GitHub hands out a NEW refresh token each time; keep the old one only if it did not
            if fresh.refresh_token.is_none() {
                fresh.refresh_token = t.refresh_token.clone();
                fresh.refresh_expires_at = t.refresh_expires_at;
            }
            secrets.save(&fresh).map_err(|message| SendError::Failed { message })?;
            Ok(fresh.access_token)
        }
        None => {
            secrets.delete();
            Err(auth())
        }
    }
}

// ---- the report -----------------------------------------------------------------------------------------------------

#[derive(Deserialize, Serialize, Debug, Clone, Copy, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Bug,
    Feature,
    Idea,
}

impl Kind {
    fn word(self) -> &'static str {
        match self {
            Kind::Bug => "bug",
            Kind::Feature => "feature",
            Kind::Idea => "idea",
        }
    }
}

#[derive(Deserialize, Serialize, Debug, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Attachment {
    pub name: String,
    /// base64 of the file
    pub data: String,
}

/// What the form sends (all text as typed; Central's window checks the required fields first, Rust checks again).
#[derive(Deserialize, Serialize, Debug, Clone)]
#[serde(rename_all = "camelCase")]
pub struct FeedbackEntry {
    pub kind: Kind,
    /// as in the GitHub form's dropdown: "Recky's Rider", "Eifel Mastering Central", "Other / several", "New plug-in"...
    pub about: String,
    /// "plugin: reckys-rider", "app: central", "plugin: new" or none
    #[serde(default)]
    pub about_label: Option<String>,
    pub title: String,
    #[serde(default)]
    pub version: String,
    /// bug: "DAW and version"
    #[serde(default)]
    pub daw: String,
    /// bug: "AU", "VST3", "not relevant (Central)" or empty
    #[serde(default)]
    pub plugin_format: String,
    /// bug: what happened, feature: what would you like, idea: the idea
    pub text: String,
    /// feature: what do you need it for
    #[serde(default)]
    pub why: String,
    /// bug: Always / Sometimes / Once
    #[serde(default)]
    pub frequency: String,
    /// feature: Nice to have / Would really help / Badly missing
    #[serde(default)]
    pub importance: String,
    /// "Systeminfo" block (installed plug-ins), only if the tester left the tick on
    #[serde(default)]
    pub system_info: Option<String>,
    #[serde(default)]
    pub attachments: Vec<Attachment>,
    /// Stage 3 only (relay, users without GitHub): optional name / e-mail. Hidden in 0.5.0, never sent directly.
    #[serde(default)]
    pub contact_name: Option<String>,
    #[serde(default)]
    pub contact_email: Option<String>,
}

/// What Central adds by itself.
pub struct Meta<'a> {
    pub central_version: &'a str,
    /// "macOS 26.1 (Apple Silicon)"
    pub os: &'a str,
}

/// The dropdown value of the bug form's "System" for an OS text from system::system_text.
pub fn system_choice(os: &str) -> &'static str {
    if os.starts_with("macOS") {
        if os.contains("Intel") { "macOS (Intel)" } else { "macOS (Apple Silicon)" }
    } else if os.starts_with("Windows 10") {
        "Windows 10"
    } else if os.contains("(ARM)") {
        "Windows 11 (ARM)"
    } else if os.starts_with("Windows") {
        "Windows 11 (x64 / AMD / Intel)"
    } else {
        ""
    }
}

fn field(out: &mut String, heading: &str, value: &str) {
    let v = value.trim();
    out.push_str(&format!("### {heading}\n\n{}\n\n", if v.is_empty() { "_No response_" } else { v }));
}

/// THE issue text (both senders use it). Headings exactly as GitHub renders the live forms.
pub fn build_issue_body(e: &FeedbackEntry, meta: &Meta, images: &[(String, String)]) -> String {
    let mut b = String::new();
    let pictures = images.iter().map(|(name, url)| format!("![{}]({url})", name.replace(['[', ']'], ""))).collect::<Vec<_>>().join("\n\n");
    match e.kind {
        Kind::Bug => {
            field(&mut b, "Plug-in / App", &e.about);
            field(&mut b, "Version", &e.version);
            field(&mut b, "System", system_choice(meta.os));
            field(&mut b, "Operating system version", meta.os);
            field(&mut b, "DAW and version", &e.daw);
            field(&mut b, "Plug-in format", &e.plugin_format);
            field(&mut b, "What happened?", &e.text);
            field(&mut b, "How often?", &e.frequency);
            field(&mut b, "Screenshots, audio, project", &pictures);
        }
        Kind::Feature => {
            field(&mut b, "Plug-in / App", &e.about);
            field(&mut b, "Version (if known)", &e.version);
            field(&mut b, "What would you like?", &e.text);
            field(&mut b, "What do you need it for?", &e.why);
            field(&mut b, "How important is it to you?", &e.importance);
            if !images.is_empty() {
                field(&mut b, "Screenshots", &pictures);
            }
        }
        Kind::Idea => {
            field(&mut b, "About", &e.about);
            field(&mut b, "The idea", &e.text);
            if !images.is_empty() {
                field(&mut b, "Screenshots", &pictures);
            }
        }
    }
    if let Some(info) = e.system_info.as_deref().map(str::trim).filter(|i| !i.is_empty()) {
        b.push_str(&format!("<details><summary>System info</summary>\n\n{info}\n</details>\n\n"));
    }
    b.push_str(&format!("_Sent from Eifel Mastering Central {}_\n", meta.central_version));
    b
}

/// type + status + plug-in/app + source (the API takes them as given).
pub fn labels_for(e: &FeedbackEntry, source: &str) -> Vec<String> {
    let mut l = vec![format!("type: {}", e.kind.word()), "status: new".into()];
    if let Some(a) = e.about_label.as_deref().filter(|a| is_about_label(a)) {
        l.push(a.to_string());
    }
    l.push(source.to_string());
    l
}

fn is_about_label(a: &str) -> bool {
    a == "app: central"
        || a.strip_prefix("plugin: ").is_some_and(|id| !id.is_empty() && id.len() <= 64 && id.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-'))
}

/// PNG or JPEG by its first bytes; returns the extension.
fn image_kind(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]) {
        Some("png")
    } else if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Some("jpg")
    } else {
        None
    }
}

/// "My Screen shot (1).PNG" -> "my-screen-shot-1.png": letters, digits, "-" and "_" only, max 60 characters.
pub fn safe_file_name(name: &str, ext: &str) -> String {
    let base = name.rsplit(['/', '\\']).next().unwrap_or(name);
    let stem = base.rsplit_once('.').map(|(s, _)| s).unwrap_or(base);
    let mut out = String::new();
    for c in stem.chars() {
        let c = c.to_ascii_lowercase();
        if c.is_ascii_alphanumeric() || c == '_' {
            out.push(c);
        } else if !out.ends_with('-') {
            out.push('-');
        }
    }
    let out: String = out.trim_matches('-').chars().take(60).collect();
    format!("{}.{ext}", if out.is_empty() { "screenshot" } else { out.trim_end_matches('-') })
}

/// Checks everything before anything is sent. Returns the decoded files (bytes, extension).
pub fn check_entry(e: &FeedbackEntry) -> Result<Vec<(Vec<u8>, &'static str)>, SendError> {
    let bad = |m: &str| Err(SendError::Invalid { message: m.to_string() });
    let title = e.title.trim();
    // the title must say more than its prefix ("[Bug] Recky's Rider 0.1.0:")
    if title.is_empty() || title.ends_with(':') || title.len() > MAX_TITLE {
        return bad("Please give the report a short title (after the \":\").");
    }
    if e.text.trim().is_empty() {
        return bad("Please describe it in the big text field.");
    }
    if e.kind == Kind::Bug && e.version.trim().is_empty() {
        return bad("Please fill in the version.");
    }
    if e.about.trim().is_empty() {
        return bad("Please choose what the report is about.");
    }
    if [&e.text, &e.why, &e.daw, &e.version].iter().any(|t| t.len() > MAX_TEXT) || e.system_info.as_ref().is_some_and(|t| t.len() > MAX_TEXT) {
        return bad("The text is too long.");
    }
    if e.attachments.len() > MAX_FILES {
        return bad("At most 3 screenshots, please.");
    }
    let mut files = Vec::new();
    for a in &e.attachments {
        let bytes = base64::engine::general_purpose::STANDARD.decode(a.data.trim()).map_err(|_| SendError::Invalid { message: format!("\"{}\" could not be read.", a.name) })?;
        if bytes.len() > MAX_FILE_BYTES {
            return bad(&format!("\"{}\" is bigger than 5 MB.", a.name));
        }
        let Some(ext) = image_kind(&bytes) else {
            return bad(&format!("\"{}\" is not a PNG or JPG picture.", a.name));
        };
        files.push((bytes, ext));
    }
    Ok(files)
}

#[derive(Serialize, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Sent {
    pub number: u64,
    pub url: String,
}

/// How a report reaches GitHub. Today: directly with the tester's token. Later (Stage 3): a relay.
pub trait FeedbackSender {
    fn send(&self, entry: &FeedbackEntry, meta: &Meta) -> Result<Sent, SendError>;
}

pub struct GitHubDirectSender<'a> {
    pub http: &'a dyn Http,
    pub secrets: &'a dyn Secrets,
}

/// Short random-looking id for attachment names (no extra crate).
fn short_id(salt: usize) -> String {
    let nanos = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
    let h = Sha256::digest(format!("{nanos}-{}-{salt}", std::process::id()).as_bytes());
    h.iter().take(4).map(|b| format!("{b:02x}")).collect()
}

fn month() -> String {
    // civil date from unix days (no extra crate)
    let days = (now() / 86_400) as i64;
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + if m <= 2 { 1 } else { 0 };
    format!("{y:04}-{m:02}")
}

impl FeedbackSender for GitHubDirectSender<'_> {
    fn send(&self, e: &FeedbackEntry, meta: &Meta) -> Result<Sent, SendError> {
        let files = check_entry(e)?;
        let token = valid_token(self.http, self.secrets, now())?;

        // 1. screenshots into the feedback repo (the Issues API cannot take files)
        let mut images = Vec::new();
        for (i, ((bytes, ext), a)) in files.iter().zip(&e.attachments).enumerate() {
            let path = format!("attachments/{}/{}-{}", month(), short_id(i), safe_file_name(&a.name, ext));
            let body = serde_json::json!({
                "message": "Screenshot for feedback",
                "content": base64::engine::general_purpose::STANDARD.encode(bytes),
            })
            .to_string();
            let (code, answer) = self.http.api("PUT", &format!("{API}/repos/{REPO}/contents/{path}"), &token, Some(&body)).map_err(|_| offline())?;
            if code != 201 && code != 200 {
                if code == 401 {
                    self.secrets.delete();
                }
                return Err(by_status(code, &answer, "Uploading the screenshot"));
            }
            // a relative path does not show in an issue: link to the file in the repo
            images.push((a.name.clone(), format!("https://github.com/{REPO}/blob/main/{path}?raw=true")));
        }

        // 2. the issue
        let body = serde_json::json!({
            "title": e.title.trim(),
            "body": build_issue_body(e, meta, &images),
            "labels": labels_for(e, "source: tester"),
        })
        .to_string();
        let (code, answer) = self.http.api("POST", &format!("{API}/repos/{REPO}/issues"), &token, Some(&body)).map_err(|_| offline())?;
        if code != 201 {
            if code == 401 {
                self.secrets.delete();
            }
            return Err(by_status(code, &answer, "Creating the report"));
        }
        let v = json(&answer);
        Ok(Sent {
            number: n(&v, "number").unwrap_or(0),
            url: s(&v, "html_url").unwrap_or_else(|| format!("https://github.com/{REPO}/issues")),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    /// Scripted answers, in order; records every call.
    struct FakeHttp {
        answers: RefCell<Vec<HttpResult>>,
        calls: RefCell<Vec<(String, String, String)>>,
    }

    impl FakeHttp {
        fn new(answers: Vec<HttpResult>) -> Self {
            FakeHttp { answers: RefCell::new(answers.into_iter().rev().collect()), calls: RefCell::new(Vec::new()) }
        }
        fn next(&self) -> HttpResult {
            self.answers.borrow_mut().pop().unwrap_or(Err("no more answers".into()))
        }
    }

    impl Http for FakeHttp {
        fn post_form(&self, url: &str, form: &[(&str, &str)]) -> HttpResult {
            let f = form.iter().map(|(k, v)| format!("{k}={v}")).collect::<Vec<_>>().join("&");
            self.calls.borrow_mut().push(("FORM".into(), url.into(), f));
            self.next()
        }
        fn api(&self, method: &str, url: &str, token: &str, body: Option<&str>) -> HttpResult {
            self.calls.borrow_mut().push((method.into(), url.into(), format!("{token}|{}", body.unwrap_or(""))));
            self.next()
        }
    }

    #[derive(Default)]
    struct MemSecrets(RefCell<Option<StoredToken>>);
    impl Secrets for MemSecrets {
        fn load(&self) -> Option<StoredToken> {
            self.0.borrow().clone()
        }
        fn save(&self, t: &StoredToken) -> Result<(), String> {
            *self.0.borrow_mut() = Some(t.clone());
            Ok(())
        }
        fn delete(&self) {
            *self.0.borrow_mut() = None;
        }
    }

    fn ok(code: u16, body: &str) -> HttpResult {
        Ok((code, body.to_string()))
    }

    const PNG: &[u8] = &[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 0, 0, 0, 0];

    fn entry(kind: Kind) -> FeedbackEntry {
        FeedbackEntry {
            kind,
            about: "Recky's Rider".into(),
            about_label: Some("plugin: reckys-rider".into()),
            title: "[Bug] Recky's Rider 0.1.0: fader jumps".into(),
            version: "0.1.0".into(),
            daw: "Logic Pro 13".into(),
            plugin_format: "AU".into(),
            text: "1. Loaded it\n2. RIDE on\nExpected: slow".into(),
            why: String::new(),
            frequency: "Always".into(),
            importance: String::new(),
            system_info: Some("Eifel Mastering Central 0.5.0\nRecky's Rider 0.1.0 (AU, VST3)".into()),
            attachments: vec![],
            contact_name: None,
            contact_email: None,
        }
    }

    const META: Meta = Meta { central_version: "0.5.0", os: "macOS 26.1 (Apple Silicon)" };

    /// device code, waiting, slowing down, confirmed -> token in the keychain, "connected as"
    #[test]
    fn device_flow() {
        let _turn = LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let http = FakeHttp::new(vec![
            ok(200, r#"{"device_code":"dc1","user_code":"K4TR-9QPM","verification_uri":"https://github.com/login/device","expires_in":899,"interval":5}"#),
            ok(200, r#"{"error":"authorization_pending"}"#),
            ok(200, r#"{"error":"slow_down","interval":10}"#),
            Err("offline".into()),
            ok(200, r#"{"access_token":"ghu_A","expires_in":28800,"refresh_token":"ghr_R","refresh_token_expires_in":15897600,"token_type":"bearer","scope":""}"#),
            ok(200, r#"{"login":"alien2000a"}"#),
        ]);
        let secrets = MemSecrets::default();
        let start = device_start(&http).unwrap();
        assert_eq!(start.user_code, "K4TR-9QPM");
        assert_eq!(start.interval, 5);
        assert_eq!(device_poll(&http, &secrets), PollResult::Pending { interval: 5 });
        assert_eq!(device_poll(&http, &secrets), PollResult::Pending { interval: 10 });
        assert_eq!(device_poll(&http, &secrets), PollResult::Pending { interval: 10 }, "offline for a moment: keep waiting");
        assert_eq!(device_poll(&http, &secrets), PollResult::Connected { login: "alien2000a".into() });
        let t = secrets.load().unwrap();
        assert_eq!((t.access_token.as_str(), t.refresh_token.as_deref(), t.login.as_str()), ("ghu_A", Some("ghr_R"), "alien2000a"));
        assert!(t.expires_at.unwrap() > now() + 28000);
        assert_eq!(status(&secrets), Status { connected: true, login: Some("alien2000a".into()) });
        // only the Client ID goes out, never a secret
        let calls = http.calls.borrow();
        assert!(calls[0].2 == format!("client_id={CLIENT_ID}"));
        assert!(calls[1].2.contains("grant_type=urn:ietf:params:oauth:grant-type:device_code") && calls[1].2.contains("device_code=dc1"));
        assert!(calls.iter().all(|c| !c.2.contains("secret")));
        assert_eq!(calls[5].0, "GET");
        disconnect(&secrets);
        assert_eq!(status(&secrets), Status { connected: false, login: None });
    }

    #[test]
    fn device_flow_ends() {
        let _turn = LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let secrets = MemSecrets::default();
        for (answer, want) in [
            (r#"{"error":"expired_token"}"#, PollResult::Expired),
            (r#"{"error":"access_denied"}"#, PollResult::Denied),
        ] {
            let http = FakeHttp::new(vec![ok(200, r#"{"device_code":"d","user_code":"U","interval":5}"#), ok(200, answer)]);
            device_start(&http).unwrap();
            assert_eq!(device_poll(&http, &secrets), want);
            assert_eq!(device_poll(&http, &secrets), PollResult::Expired, "nothing pending any more");
        }
        let http = FakeHttp::new(vec![ok(200, r#"{"device_code":"d","user_code":"U"}"#), ok(200, r#"{"error":"incorrect_client_credentials","error_description":"bad id"}"#)]);
        device_start(&http).unwrap();
        assert!(matches!(device_poll(&http, &secrets), PollResult::Failed { message } if message.contains("bad id")));
        assert!(device_start(&FakeHttp::new(vec![Err("x".into())])).is_err());
        assert!(device_start(&FakeHttp::new(vec![ok(404, r#"{"error":"Not Found"}"#)])).unwrap_err().contains("Not Found"));
        assert!(secrets.load().is_none());
    }

    static LOCK: Mutex<()> = Mutex::new(());

    #[test]
    fn token_renewal() {
        let at = 1_000_000;
        let secrets = MemSecrets::default();
        let old = StoredToken { access_token: "ghu_old".into(), refresh_token: Some("ghr_old".into()), expires_at: Some(at + 100), refresh_expires_at: Some(at + 99_999), login: "t".into() };

        // still fresh: no network
        secrets.save(&StoredToken { expires_at: Some(at + 3600), ..old.clone() }).unwrap();
        assert_eq!(valid_token(&FakeHttp::new(vec![]), &secrets, at).unwrap(), "ghu_old");
        // nearly out: renewed with client_id + refresh_token only, both new tokens stored
        secrets.save(&old).unwrap();
        let http = FakeHttp::new(vec![ok(200, r#"{"access_token":"ghu_new","expires_in":28800,"refresh_token":"ghr_new","refresh_token_expires_in":15897600}"#)]);
        assert_eq!(valid_token(&http, &secrets, at).unwrap(), "ghu_new");
        assert_eq!(http.calls.borrow()[0].2, format!("client_id={CLIENT_ID}&grant_type=refresh_token&refresh_token=ghr_old"));
        let t = secrets.load().unwrap();
        assert_eq!((t.refresh_token.as_deref(), t.login.as_str(), t.expires_at), (Some("ghr_new"), "t", Some(at + 28800)));
        // GitHub refuses the refresh token: not connected any more
        secrets.save(&old).unwrap();
        let http = FakeHttp::new(vec![ok(200, r#"{"error":"bad_refresh_token"}"#)]);
        assert!(matches!(valid_token(&http, &secrets, at), Err(SendError::Auth { .. })));
        assert!(secrets.load().is_none());
        // offline: keep the connection, report offline
        secrets.save(&old).unwrap();
        assert!(matches!(valid_token(&FakeHttp::new(vec![Err("x".into())]), &secrets, at), Err(SendError::Offline { .. })));
        assert!(secrets.load().is_some());
        // refresh token itself ran out
        secrets.save(&StoredToken { expires_at: Some(at - 1), refresh_expires_at: Some(at - 1), ..old.clone() }).unwrap();
        assert!(matches!(valid_token(&FakeHttp::new(vec![]), &secrets, at), Err(SendError::Auth { .. })));
        // a token that does not expire
        secrets.save(&StoredToken { expires_at: None, refresh_token: None, refresh_expires_at: None, ..old }).unwrap();
        assert_eq!(valid_token(&FakeHttp::new(vec![]), &secrets, at).unwrap(), "ghu_old");
        assert!(valid_token(&FakeHttp::new(vec![]), &MemSecrets::default(), at).is_err());
    }

    #[test]
    fn issue_body_matches_the_forms() {
        let e = entry(Kind::Bug);
        let body = build_issue_body(&e, &META, &[("shot.png".into(), "https://github.com/ReckyReck/eifel-feedback/blob/main/attachments/2026-11/ab12-shot.png?raw=true".into())]);
        let headings: Vec<&str> = body.lines().filter(|l| l.starts_with("### ")).collect();
        assert_eq!(
            headings,
            vec![
                "### Plug-in / App",
                "### Version",
                "### System",
                "### Operating system version",
                "### DAW and version",
                "### Plug-in format",
                "### What happened?",
                "### How often?",
                "### Screenshots, audio, project"
            ]
        );
        assert!(body.starts_with("### Plug-in / App\n\nRecky's Rider\n\n### Version\n\n0.1.0\n\n### System\n\nmacOS (Apple Silicon)\n\n"));
        assert!(body.contains("![shot.png](https://github.com/ReckyReck/eifel-feedback/blob/main/attachments/2026-11/ab12-shot.png?raw=true)"));
        assert!(body.contains("<details><summary>System info</summary>"));
        assert!(body.ends_with("_Sent from Eifel Mastering Central 0.5.0_\n"));

        let mut f = entry(Kind::Feature);
        f.text = "A TAIL knob".into();
        f.why = String::new();
        f.system_info = None;
        let body = build_issue_body(&f, &META, &[]);
        assert_eq!(
            body.lines().filter(|l| l.starts_with("### ")).collect::<Vec<_>>(),
            vec!["### Plug-in / App", "### Version (if known)", "### What would you like?", "### What do you need it for?", "### How important is it to you?"]
        );
        assert!(body.contains("### What do you need it for?\n\n_No response_"));
        assert!(!body.contains("details"));

        let mut i = entry(Kind::Idea);
        i.about = "New plug-in".into();
        let body = build_issue_body(&i, &META, &[]);
        assert!(body.starts_with("### About\n\nNew plug-in\n\n### The idea\n\n"));

        assert_eq!(system_choice("macOS 15.7 (Intel)"), "macOS (Intel)");
        assert_eq!(system_choice("Windows 11 26100.2314 (ARM)"), "Windows 11 (ARM)");
        assert_eq!(system_choice("Windows 11 26100.2314 (x64)"), "Windows 11 (x64 / AMD / Intel)");
        assert_eq!(system_choice("Windows 10 19045.5131 (x64)"), "Windows 10");
    }

    #[test]
    fn labels_and_checks() {
        let mut e = entry(Kind::Bug);
        assert_eq!(labels_for(&e, "source: tester"), vec!["type: bug", "status: new", "plugin: reckys-rider", "source: tester"]);
        e.about_label = Some("app: central".into());
        assert_eq!(labels_for(&e, "source: tester")[2], "app: central");
        e.about_label = Some("prio: high".into()); // only plug-in / app labels from the window
        assert_eq!(labels_for(&e, "source: tester"), vec!["type: bug", "status: new", "source: tester"]);

        let invalid = |e: &FeedbackEntry| matches!(check_entry(e), Err(SendError::Invalid { .. }));
        let mut e = entry(Kind::Bug);
        assert!(check_entry(&e).unwrap().is_empty());
        e.title = "[Bug] Recky's Rider 0.1.0:".into();
        assert!(invalid(&e), "only the prefix");
        e = entry(Kind::Bug);
        e.text = "  ".into();
        assert!(invalid(&e));
        e = entry(Kind::Bug);
        e.version = String::new();
        assert!(invalid(&e));
        let mut f = entry(Kind::Feature);
        f.version = String::new();
        assert!(check_entry(&f).is_ok(), "version is optional for features");

        let b64 = |b: &[u8]| base64::engine::general_purpose::STANDARD.encode(b);
        e = entry(Kind::Bug);
        e.attachments = vec![Attachment { name: "a.png".into(), data: b64(PNG) }, Attachment { name: "b.jpg".into(), data: b64(&[0xFF, 0xD8, 0xFF, 0xE0]) }];
        assert_eq!(check_entry(&e).unwrap().iter().map(|f| f.1).collect::<Vec<_>>(), vec!["png", "jpg"]);
        e.attachments.push(Attachment { name: "x.gif".into(), data: b64(b"GIF89a") });
        assert!(invalid(&e), "not a picture");
        e.attachments = vec![Attachment { name: "big.png".into(), data: b64(&[PNG, &vec![0u8; MAX_FILE_BYTES]].concat()) }];
        assert!(invalid(&e), "too big");
        e.attachments = (0..4).map(|i| Attachment { name: format!("{i}.png"), data: b64(PNG) }).collect();
        assert!(invalid(&e), "too many");

        assert_eq!(safe_file_name("My Screen shot (1).PNG", "png"), "my-screen-shot-1.png");
        assert_eq!(safe_file_name("../../etc/passwd", "png"), "passwd.png");
        assert_eq!(safe_file_name("C:\\Users\\x\\shot.png", "png"), "shot.png");
        assert_eq!(safe_file_name("äöü.jpeg", "jpg"), "screenshot.jpg");
        assert!(month().len() == 7 && month().starts_with("20"));
    }

    /// screenshots first (contents API), then the issue with body + labels; errors keep the draft
    #[test]
    fn sending() {
        let secrets = MemSecrets::default();
        secrets.save(&StoredToken { access_token: "ghu_T".into(), refresh_token: None, expires_at: None, refresh_expires_at: None, login: "t".into() }).unwrap();
        let mut e = entry(Kind::Bug);
        e.attachments = vec![Attachment { name: "Shot 1.png".into(), data: base64::engine::general_purpose::STANDARD.encode(PNG) }];
        let http = FakeHttp::new(vec![
            ok(201, r#"{"content":{"path":"x"}}"#),
            ok(201, r#"{"number":42,"html_url":"https://github.com/ReckyReck/eifel-feedback/issues/42"}"#),
        ]);
        let sent = GitHubDirectSender { http: &http, secrets: &secrets }.send(&e, &META).unwrap();
        assert_eq!(sent, Sent { number: 42, url: "https://github.com/ReckyReck/eifel-feedback/issues/42".into() });
        let calls = http.calls.borrow();
        assert_eq!(calls[0].0, "PUT");
        assert!(calls[0].1.starts_with("https://api.github.com/repos/ReckyReck/eifel-feedback/contents/attachments/20") && calls[0].1.ends_with("-shot-1.png"));
        assert!(calls[0].2.starts_with("ghu_T|"));
        assert_eq!((calls[1].0.as_str(), calls[1].1.as_str()), ("POST", "https://api.github.com/repos/ReckyReck/eifel-feedback/issues"));
        let issue: serde_json::Value = serde_json::from_str(calls[1].2.split_once('|').unwrap().1).unwrap();
        assert_eq!(issue["title"], "[Bug] Recky's Rider 0.1.0: fader jumps");
        assert_eq!(issue["labels"], serde_json::json!(["type: bug", "status: new", "plugin: reckys-rider", "source: tester"]));
        assert!(issue["body"].as_str().unwrap().contains("blob/main/attachments/"));
        drop(calls);

        let send = |answers: Vec<HttpResult>| GitHubDirectSender { http: &FakeHttp::new(answers), secrets: &secrets }.send(&entry(Kind::Bug), &META);
        assert!(matches!(send(vec![Err("x".into())]), Err(SendError::Offline { .. })));
        assert!(matches!(send(vec![ok(404, r#"{"message":"Not Found"}"#)]), Err(SendError::NoAccess { .. })));
        assert!(matches!(send(vec![ok(403, r#"{"message":"Resource not accessible by integration"}"#)]), Err(SendError::NoAccess { .. })));
        assert!(matches!(send(vec![ok(422, r#"{"message":"Validation Failed"}"#)]), Err(SendError::Failed { message }) if message.contains("Validation Failed")));
        assert!(secrets.load().is_some());
        assert!(matches!(send(vec![ok(401, r#"{"message":"Bad credentials"}"#)]), Err(SendError::Auth { .. })));
        assert!(secrets.load().is_none(), "401: connection forgotten");
        assert!(matches!(send(vec![]), Err(SendError::Auth { .. })), "not connected");
        // nothing goes out for an incomplete form
        let http = FakeHttp::new(vec![]);
        let mut bad = entry(Kind::Bug);
        bad.text.clear();
        assert!(matches!(GitHubDirectSender { http: &http, secrets: &secrets }.send(&bad, &META), Err(SendError::Invalid { .. })));
        assert!(http.calls.borrow().is_empty());
    }
}
