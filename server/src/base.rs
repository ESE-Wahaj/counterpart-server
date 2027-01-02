//! Shared pieces: settings, errors, who is calling, and what they may do.
use axum::{Json, extract::{FromRequestParts, State}, http::{HeaderMap, StatusCode, header, request::Parts}, response::{IntoResponse, Response}};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use rand::RngCore;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::PgPool;
use std::{collections::HashMap, sync::{Arc, Mutex, RwLock}, time::Instant};
use tokio::sync::broadcast;

pub struct Settings { pub public_url: String, pub share_url: String, pub share_mark: String, pub open_signup: bool, pub website_first: bool, pub trust_proxy: bool, pub project_bytes: i64, pub server_bytes: i64, pub projects_each: i64, pub secure: bool, pub sells: bool, pub key: Option<[u8; 32]>, pub github_api: String, pub github_web: String, pub origins: Vec<String>, pub client_documents: bool, pub supabase: Option<crate::identity::Supabase>, pub desktop: bool, /* May call its own network, for a staging server beside it. */ pub call_private: bool, pub join_page: String }

/// Settings an admin can turn while the server runs. Every server behind one address follows within moments.
#[derive(Clone)]
pub struct Dials { pub open_signup: bool, pub project_bytes: i64, pub projects_each: i64, pub building: bool, pub message: String }

pub struct Inner {
    pub db: PgPool,
    pub set: Settings,
    pub dials: RwLock<Dials>,
    /// One channel per project with someone listening, so a busy project never slows a quiet one.
    pub live: RwLock<HashMap<String, broadcast::Sender<String>>>,
    pub buckets: Mutex<HashMap<String, (f64, Instant)>>,
    pub http: reqwest::Client,
    /// How big the whole database is, looked up now and then.
    pub stored: std::sync::atomic::AtomicI64,
}
pub type App = Arc<Inner>;
pub type Out = Result<Json<Value>, Fail>;

#[derive(Debug)]
pub struct Fail(pub StatusCode, pub String);
pub fn fail<T>(code: u16, message: impl Into<String>) -> Result<T, Fail> { Err(Fail(StatusCode::from_u16(code).unwrap(), message.into())) }
impl From<sqlx::Error> for Fail {
    fn from(e: sqlx::Error) -> Self {
        if matches!(e, sqlx::Error::PoolTimedOut) { return Fail(StatusCode::SERVICE_UNAVAILABLE, "The server is busy. Try again in a moment.".into()); }
        tracing::error!(error = %e, "database");
        Fail(StatusCode::INTERNAL_SERVER_ERROR, "The server hit an unexpected error.".into())
    }
}
impl IntoResponse for Fail { fn into_response(self) -> Response { (self.0, Json(json!({ "error": self.1 }))).into_response() } }
pub fn taken(e: &sqlx::Error) -> bool { e.as_database_error().is_some_and(|d| d.is_unique_violation()) }

/// Runs SQL that returns one JSON value per row. Postgres builds the JSON, so nothing is copied twice.
#[macro_export]
macro_rules! rows { ($db:expr, $sql:expr $(, $b:expr)* $(,)?) => { sqlx::query_scalar::<_, serde_json::Value>($sql)$(.bind($b))*.fetch_all($db).await? } }
#[macro_export]
macro_rules! one { ($db:expr, $sql:expr $(, $b:expr)* $(,)?) => { sqlx::query_scalar::<_, serde_json::Value>($sql)$(.bind($b))*.fetch_optional($db).await? } }
#[macro_export]
macro_rules! run { ($db:expr, $sql:expr $(, $b:expr)* $(,)?) => { sqlx::query($sql)$(.bind($b))*.execute($db).await?.rows_affected() } }

pub fn sha(data: impl AsRef<[u8]>) -> String { Sha256::digest(data.as_ref()).iter().map(|b| format!("{b:02x}")).collect() }
pub fn random(bytes: usize) -> String { let mut b = vec![0u8; bytes]; rand::rng().fill_bytes(&mut b); URL_SAFE_NO_PAD.encode(b) }
pub fn new_id() -> String { let mut b = [0u8; 10]; rand::rng().fill_bytes(&mut b); b.iter().map(|x| format!("{x:02x}")).collect() }
pub fn hex(b: &[u8]) -> String { b.iter().map(|b| format!("{b:02x}")).collect() }
pub fn now() -> i64 { std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as i64 }
pub fn text(v: &Value, key: &str, max: usize) -> String { v[key].as_str().unwrap_or("").trim().chars().filter(|c| *c != '\0').take(max).collect() }
pub fn slug(name: &str) -> String {
    let s: String = name.to_lowercase().chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect();
    let s = s.split('-').filter(|p| !p.is_empty()).collect::<Vec<_>>().join("-").chars().take(40).collect::<String>();
    if s.is_empty() { format!("team-{}", &new_id()[..6]) } else { s }
}

/// Set by this server from the real connection, replacing anything a caller sent under the same name.
pub const PEER: &str = "x-counterpart-peer";

impl Inner {
    /// Allows `burst` calls at once, then `per_minute`. Kept per server.
    pub fn limit(&self, key: String, burst: f64, per_minute: f64) -> Result<(), Fail> {
        let mut map = self.buckets.lock().unwrap();
        if map.len() > 200_000 { map.retain(|_, (_, at)| at.elapsed().as_secs() < 600); }
        let (left, at) = map.entry(key).or_insert((burst, Instant::now()));
        *left = (*left + at.elapsed().as_secs_f64() * per_minute / 60.0).min(burst);
        *at = Instant::now();
        if *left < 1.0 { return fail(429, "Too many tries. Wait a minute."); }
        *left -= 1.0;
        Ok(())
    }
    /// Refuses new content when the project, or the whole server, has no room left.
    pub fn room_for(&self, used: i64, more: i64) -> Result<(), Fail> {
        if used + more > self.dials.read().unwrap().project_bytes { return fail(413, "This project has used all of its storage."); }
        if self.set.server_bytes > 0 && self.stored.load(std::sync::atomic::Ordering::Relaxed) + more > self.set.server_bytes { return fail(507, "This server is full. Ask whoever runs it."); }
        Ok(())
    }
    pub fn ip(&self, h: &HeaderMap) -> String {
        if !self.set.trust_proxy { return h.get(PEER).and_then(|v| v.to_str().ok()).unwrap_or("unknown").to_string(); }
        h.get("x-forwarded-for").and_then(|v| v.to_str().ok()).and_then(|v| v.rsplit(',').next()).unwrap_or("unknown").trim().to_string()
    }
}
/// Tells every server, through Postgres, that something in a project changed.
pub async fn announce<'e>(db: impl sqlx::PgExecutor<'e>, project: &str, what: &str) -> Result<(), sqlx::Error> {
    sqlx::query("SELECT pg_notify('counterpart', $1)").bind(format!("{project} {what}")).execute(db).await.map(|_| ())
}
pub async fn audit<'e>(db: impl sqlx::PgExecutor<'e>, org: &str, project: Option<&str>, actor: &str, action: &str, detail: &str) -> Result<(), sqlx::Error> {
    sqlx::query("INSERT INTO audit (org_id, project_id, actor, action, detail) VALUES ($1, $2, $3, $4, $5)").bind(org).bind(project).bind(actor).bind(action).bind(detail).execute(db).await.map(|_| ())
}

/// Encrypts with SERVER_KEY. `what` ties the value to its place, so a copied row cannot be used elsewhere.
pub fn seal(key: &Option<[u8; 32]>, what: &str, data: &[u8]) -> Result<Vec<u8>, Fail> {
    use ring::aead::*;
    let Some(key) = key else { return fail(409, "This server has no SERVER_KEY yet, so it cannot keep keys safe. Whoever runs the server sets it (see docs/deploy.md).") };
    let (mut nonce, mut data) = ([0u8; 12], data.to_vec());
    rand::rng().fill_bytes(&mut nonce);
    LessSafeKey::new(UnboundKey::new(&CHACHA20_POLY1305, key).unwrap()).seal_in_place_append_tag(Nonce::assume_unique_for_key(nonce), Aad::from(what), &mut data).map_err(|_| Fail(StatusCode::INTERNAL_SERVER_ERROR, "Could not encrypt this.".into()))?;
    Ok([&nonce[..], &data].concat())
}
pub fn unseal(key: &Option<[u8; 32]>, what: &str, data: &[u8]) -> Result<Vec<u8>, Fail> {
    use ring::aead::*;
    let lost = || Fail(StatusCode::CONFLICT, "A saved key cannot be opened, because SERVER_KEY changed or is missing. Enter it again, or connect GitHub again.".into());
    let (Some(key), true) = (key, data.len() > 12) else { return Err(lost()) };
    let mut body = data[12..].to_vec();
    let open = LessSafeKey::new(UnboundKey::new(&CHACHA20_POLY1305, key).unwrap()).open_in_place(Nonce::try_assume_unique_for_key(&data[..12]).unwrap(), Aad::from(what), &mut body).map_err(|_| lost())?;
    Ok(open.to_vec())
}

/// `person` is true only for a signed-in browser. Programs and AI agents hold tokens, which can never approve.
#[derive(Clone)]
pub struct Caller { pub user: String, pub name: String, pub person: bool, pub session: String, pub token: Option<Token> }
#[derive(Clone)]
pub struct Token { pub id: String, pub kind: String, pub project: Option<String>, pub scopes: Vec<String> }

pub fn cookie(h: &HeaderMap, name: &str) -> Option<String> {
    h.get_all(header::COOKIE).iter().filter_map(|v| v.to_str().ok()).flat_map(|v| v.split(';')).find_map(|p| p.trim().strip_prefix(name)?.strip_prefix('=').map(str::to_string))
}
pub fn cookie_name(secure: bool) -> &'static str { if secure { "__Host-counterpart" } else { "counterpart" } }

impl FromRequestParts<App> for Caller {
    type Rejection = Fail;
    async fn from_request_parts(p: &mut Parts, app: &App) -> Result<Self, Fail> {
        let bearer = p.headers.get(header::AUTHORIZATION).and_then(|v| v.to_str().ok()).and_then(|v| v.strip_prefix("Bearer "));
        if let Some(t) = bearer {
            // One write a minute at most, so checking a token stays a read.
            let row: Option<(String, String, Option<String>, Vec<String>, String, String, Option<i64>, bool)> = sqlx::query_as("SELECT t.id, t.kind, t.project_id, t.scopes, u.id, u.name, t.used, u.paused IS NOT NULL FROM tokens t JOIN users u ON u.id = t.user_id WHERE (t.hash = $1 AND (t.expires IS NULL OR t.expires > $2)) OR t.id = (SELECT w.token FROM token_twins w JOIN tokens o ON o.id = w.token WHERE w.hash = $1 AND w.expires > $2 AND (o.ends IS NULL OR o.ends > $2))").bind(sha(t)).bind(now()).fetch_optional(&app.db).await?;
            let Some((id, kind, project, scopes, user, name, used, paused)) = row else { return fail(401, "This token is wrong, expired or was removed. Sign in again: counterpart login") };
            // Not 401: the computer stays connected and goes on by itself once the account is back.
            if paused { return fail(403, "This account is paused. Ask whoever runs this server."); }
            if used.is_none_or(|u| u < now() - 60_000) { run!(&app.db, "UPDATE tokens SET used = $2 WHERE id = $1", &id, now()); }
            return Ok(Caller { user, name, person: false, session: String::new(), token: Some(Token { id, kind, project, scopes }) });
        }
        let Some(c) = cookie(&p.headers, cookie_name(app.set.secure)) else { return fail(401, "Sign in first.") };
        // Other websites cannot add this header, so they cannot act through someone's browser.
        if p.method != "GET" && p.headers.get("x-counterpart").is_none() { return fail(403, "This call must come from the Counterpart app."); }
        let row: Option<(String, String, String, i64)> = sqlx::query_as("SELECT s.id, u.id, u.name, s.seen FROM sessions s JOIN users u ON u.id = s.user_id WHERE s.hash = $1 AND u.paused IS NULL AND s.expires > $2").bind(sha(&c)).bind(now()).fetch_optional(&app.db).await?;
        let Some((session, user, name, seen)) = row else { return fail(401, "Your sign-in has ended. Sign in again.") };
        if seen < now() - 300_000 { run!(&app.db, "UPDATE sessions SET seen = $2 WHERE id = $1", &session, now()); }
        Ok(Caller { user, name, person: true, session, token: None })
    }
}
impl Caller {
    /// For answers that mix several kinds of data: a limited token gets only the parts it may read.
    /// What a search needs: any one of the permissions to read. Each kind of result still needs its own.
    pub fn reads(&self) -> &'static str { ["requests", "notes", "code:read"].into_iter().find(|s| self.may(s)).unwrap_or("requests") }
    pub fn may(&self, scope: &str) -> bool { self.token.as_ref().is_none_or(|t| t.scopes.iter().any(|s| s == scope)) }
    pub fn person(&self) -> Result<(), Fail> { if self.person { Ok(()) } else { fail(403, "Only a person can do this, signed in to the web app.") } }
    /// For account-wide actions a project token must never reach.
    pub fn account(&self) -> Result<(), Fail> { if self.token.as_ref().is_some_and(|t| t.kind != "cli") { fail(403, "This token only works inside its own project.") } else { Ok(()) } }
    /// Whose private things this caller may see. A team's own agent sees none, because the whole team reads what it writes.
    pub fn own(&self) -> &str { if self.token.as_ref().is_some_and(|t| t.kind == "crew") { "" } else { &self.user } }
    /// A test computer: its key belongs to no person, and opens only the memory and the test results.
    pub fn machine(&self) -> bool { self.token.as_ref().is_some_and(|t| t.kind == "machine") }
    pub fn device(&self) -> Result<&str, Fail> { match &self.token { Some(t) if t.kind == "device" => Ok(&t.id), _ => fail(403, "Only a connected computer can do this.") } }
}

#[derive(Clone, Copy, PartialEq, PartialOrd)]
pub enum Role { Read = 1, Write = 2, Admin = 3 }
pub struct Room { pub org: String, pub role: Role, paused: Option<String>, pub notes_only: bool }
impl Room {
    /// For calls that readers may make too, but that change something.
    pub fn open(&self) -> Result<(), Fail> { match &self.paused { Some(why) => fail(403, format!("The admin of this server paused this project: {why}")), None => Ok(()) } }
    /// For work that ends in code. A project that keeps notes only has none.
    pub fn builds(&self) -> Result<(), Fail> { if self.notes_only { fail(409, "This project keeps notes only, so nothing is built in it. An admin can change that under Settings.") } else { Ok(()) } }
}

/// Every project call passes through here: membership, role, token project and token scope, in one query.
pub async fn enter(app: &App, who: &Caller, project: &str, need: Role, scope: &str) -> Result<Room, Fail> {
    if let Some(t) = who.token.as_ref().filter(|t| !(t.kind == "cli" && scope == "link")) {
        if t.project.as_deref() != Some(project) { return fail(403, "This token does not belong to this project."); }
        if !t.scopes.iter().any(|s| s == scope) { return fail(403, format!("This token is not allowed to use \"{scope}\".")); }
    }
    let row: Option<(String, Option<String>, Option<String>, Option<String>, bool, bool)> = sqlx::query_as("SELECT p.org_id, coalesce(o.role, (SELECT 'member' FROM users WHERE id = $2 AND robot)), m.role, p.paused, p.mcp->>'mode' IS NOT DISTINCT FROM 'notes', held_out(p.org_id, $2) FROM projects p LEFT JOIN org_members o ON o.org_id = p.org_id AND o.user_id = $2 LEFT JOIN project_members m ON m.project_id = p.id AND m.user_id = $2 WHERE p.id = $1").bind(project).bind(&who.user).fetch_optional(&app.db).await?;
    let role = row.as_ref().and_then(|(_, org, own, ..)| match (org.as_deref()?, own.as_deref()) {
        ("owner" | "admin", _) | (_, Some("admin")) => Some(Role::Admin),
        (_, Some("write")) => Some(Role::Write),
        (_, Some("read")) => Some(Role::Read),
        _ => None,
    });
    // The same answer for "missing" and "not yours", so project ids cannot be probed.
    let (Some((org, _, _, paused, notes_only, held)), Some(role)) = (row, role) else { return fail(404, "No such project, or you do not have access to it.") };
    // The keys of test computers and of the team's own agents are no person's.
    if held && !who.token.as_ref().is_some_and(|t| ["machine", "crew"].contains(&t.kind.as_str())) { return fail(403, HELD); }
    // A test computer only reads, apart from the two things it is there to write.
    let role = if who.machine() && ["notes", "tests"].contains(&scope) { Role::Write } else { role };
    if role < need { return fail(403, "Your role in this project does not allow this."); }
    let room = Room { org, role, paused, notes_only };
    if scope == "code:write" || scope == "link" { room.builds()?; }
    if need > Role::Read { room.open()?; }
    Ok(room)
}
pub const HELD: &str = "This team asks everyone for two-step sign-in. Turn it on under Account in the web app, and this opens again.";
pub async fn org_role(app: &App, who: &Caller, slug: &str, admin: bool) -> Result<(String, String), Fail> {
    let (id, role, held) = org_place(app, who, slug).await?;
    if held { return fail(403, HELD); }
    if admin && role == "member" { return fail(403, "Only an owner or admin can do this."); }
    Ok((id, role))
}
/// Also for someone the team keeps out until they use two steps. They can still leave it.
pub async fn org_place(app: &App, who: &Caller, slug: &str) -> Result<(String, String, bool), Fail> {
    who.account()?;
    let row: Option<(String, String, bool)> = sqlx::query_as("SELECT o.id, m.role, held_out(o.id, $2) FROM orgs o JOIN org_members m ON m.org_id = o.id AND m.user_id = $2 WHERE o.slug = $1 OR o.id = (SELECT org_id FROM org_names WHERE slug = $1)").bind(slug).bind(&who.user).fetch_optional(&app.db).await?;
    match row { Some(r) => Ok(r), None => fail(404, "No such team, or you are not in it.") }
}
pub type St = State<App>;
