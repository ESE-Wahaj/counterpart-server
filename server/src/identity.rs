//! Signing in through Supabase: confirmed email addresses, Google and GitHub. Optional: without SUPABASE_URL the server keeps accounts itself.
//! Supabase only says who somebody is. The session, the person's teams and every project stay in this server's own database.
use crate::{auth::{self, New}, base::*, run};
use axum::{Json, extract::{Path, Query, State}, http::{HeaderMap, HeaderValue, header::{LOCATION, SET_COOKIE}}, response::{IntoResponse, Response}};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use serde_json::{Value, json};
use std::{collections::HashMap, sync::{RwLock, atomic::{AtomicBool, Ordering}}, time::Duration};

pub struct Supabase { pub url: String, key: String, secret: String, google: AtomicBool, github: AtomicBool, last: RwLock<(String, i64)> }
impl Supabase {
    pub fn from_env() -> Result<Option<Self>, String> {
        let get = |n: &str| std::env::var(n).unwrap_or_default().trim().trim_end_matches('/').to_string();
        let (url, key, secret) = (get("SUPABASE_URL"), get("SUPABASE_KEY"), get("SUPABASE_SECRET"));
        if url.is_empty() { return Ok(None); }
        if key.is_empty() || secret.is_empty() { return Err("SUPABASE_URL also needs SUPABASE_KEY (the publishable key) and SUPABASE_SECRET (the secret key).".into()); }
        Ok(Some(Self { url, key, secret, google: false.into(), github: false.into(), last: Default::default() }))
    }
    pub fn ways(&self) -> Value { json!({ "google": self.google.load(Ordering::Relaxed), "github": self.github.load(Ordering::Relaxed) }) }
}
/// Which key a call carries. The secret one never leaves this server.
enum As<'a> { Anyone, Person(&'a str), Us }

async fn ask(app: &App, method: reqwest::Method, path: &str, body: Option<Value>, who: As<'_>, ip: Option<&str>) -> Result<(u16, Value), Fail> {
    let Some(s) = &app.set.supabase else { return fail(404, "This server does not use Supabase.") };
    let key = if matches!(who, As::Us) || ip.is_some() { &s.secret } else { &s.key };
    let mut r = app.http.request(method, format!("{}{path}", s.url)).timeout(Duration::from_secs(20)).header("apikey", key);
    if let As::Person(t) = who { r = r.bearer_auth(t); } else if key.starts_with("ey") { r = r.bearer_auth(key); } // the older kind of key
    if let Some(ip) = ip { r = r.header("sb-forwarded-for", ip); }
    if path.starts_with("/rest/") { r = r.header("prefer", "resolution=merge-duplicates,return=minimal"); }
    if let Some(b) = body { r = r.json(&b); }
    let away = |e: reqwest::Error| { tracing::error!(error = %e.without_url(), "supabase"); Fail(503.try_into().unwrap(), "Signing in does not work at the moment. Try again in a minute.".into()) };
    let r = r.send().await.map_err(away)?; let code = r.status().as_u16(); let text = r.text().await.map_err(away)?;
    if code >= 500 { tracing::error!(code, path, "supabase"); return fail(503, "Signing in does not work at the moment. Try again in a minute."); }
    Ok((code, serde_json::from_str(&text).unwrap_or(Value::Null)))
}
/// What Supabase refused, in our words.
fn why(code: u16, v: &Value) -> Fail {
    let kind = v["error_code"].as_str().or(v["code"].as_str()).or(v["error"].as_str()).unwrap_or("");
    let (c, m) = match kind {
        "weak_password" => (400, "This password is too easy to guess, or was found in a leak. Pick another."),
        "same_password" => (400, "That is your old password. Pick a new one."),
        "email_address_invalid" | "validation_failed" => (400, "Enter a full email address that can receive mail."),
        "over_email_send_rate_limit" | "over_request_rate_limit" => (429, "Too many emails were sent just now. Try again in a few minutes."),
        "otp_expired" | "flow_state_expired" | "flow_state_not_found" | "bad_code_verifier" => (403, "This link was already used or has expired. Ask for a new one."),
        "signup_disabled" => (403, "New accounts are closed at the moment."),
        _ => { tracing::warn!(code, kind, "supabase refused"); if code == 429 { (429, "Too many tries. Wait a minute.") } else { (400, "That did not work. Try again.") } }
    };
    Fail(c.try_into().unwrap(), m.into())
}
fn inside(to: &str) -> &str { if to.starts_with('/') && !to.starts_with("//") && !to.contains(['\\', '\r', '\n']) && to.len() < 500 { to } else { "/home" } }
fn invite_in(to: &str) -> String { to.strip_prefix("/invite/").map(|c| c.split(['?', '#', '/']).next().unwrap_or("").to_string()).unwrap_or_default() }

pub async fn signup(app: &App, h: &HeaderMap, email: &str, n: New, password: &str, next: &str) -> Result<Response, Fail> {
    if password.chars().count() < 10 { return fail(400, "Use at least 10 characters for the password."); }
    if password.len() > 72 { return fail(400, "That password is too long. 72 characters are the most."); }
    if sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM users WHERE lower(email) = $1)").bind(email).fetch_one(&app.db).await? { return fail(409, "There is already an account with this email. Sign in instead."); }
    let (code, v) = ask(app, reqwest::Method::POST, "/auth/v1/signup", Some(json!({ "email": email, "password": password, "data": { "name": n.name, "username": n.username, "invite": n.invite, "next": inside(next) } })), As::Anyone, Some(&app.ip(h))).await?;
    if code >= 400 { return Err(why(code, &v)); }
    // With "Confirm email" switched off anybody could take any address. Then nobody gets in this way.
    if v["access_token"].is_string() { tracing::error!("Switch on \"Confirm email\" in Supabase. Until then nobody can sign up."); return fail(503, "New accounts do not work at the moment. Whoever runs this server has to finish its settings."); }
    Ok(Json(json!({ "check": email })).into_response())
}
/// Supabase knows the person and has seen that the address is theirs. Finds their account here, or makes it.
async fn enter(app: &App, v: &Value, next: &str) -> Result<String, Fail> {
    let u = &v["user"]; let (id, email) = (u["id"].as_str().unwrap_or(""), u["email"].as_str().unwrap_or("").to_lowercase());
    if id.is_empty() || email.is_empty() || !u["email_confirmed_at"].is_string() { return fail(403, "Your email address is not confirmed yet. Open the link in the email we sent you."); }
    if let Some(t) = v["access_token"].as_str() { // we only wanted to know who it is
        let (app, t) = (app.clone(), t.to_string()); tokio::spawn(async move { let _ = ask(&app, reqwest::Method::POST, "/auth/v1/logout?scope=local", None, As::Person(&t), None).await; });
    }
    let row: Option<(String, bool, bool)> = sqlx::query_as("SELECT id, paused IS NOT NULL, auth_id IS NOT DISTINCT FROM $1 FROM users WHERE NOT robot AND (auth_id = $1 OR lower(email) = $2) ORDER BY 3 DESC LIMIT 1").bind(id).bind(&email).fetch_optional(&app.db).await?;
    match row {
        Some((_, true, _)) => fail(403, "This account is paused. Ask whoever runs this server."),
        Some((user, _, true)) => Ok(user),
        Some((user, ..)) => {
            // Until now nobody had checked who owns this address. The real owner keeps the account, and everybody who was in it before goes.
            let mut tx = app.db.begin().await?;
            run!(&mut *tx, "UPDATE users SET auth_id = $2, pass = '!' WHERE id = $1", &user, id);
            for sql in ["DELETE FROM sessions WHERE user_id = $1", "DELETE FROM tokens WHERE user_id = $1", "DELETE FROM reset_links WHERE user_id = $1"] { run!(&mut *tx, sql, &user); }
            tx.commit().await?; Ok(user)
        }
        None => {
            // The person can change these fields themselves, so they are read like any other input.
            let m = &u["user_metadata"]; let first = |keys: &[&str], n| keys.iter().map(|k| text(m, k, n)).find(|t| !t.is_empty()).unwrap_or_default();
            let mut name = first(&["name", "full_name", "user_name"], 60); if name.is_empty() { name = email.split('@').next().unwrap_or("Someone").chars().take(60).collect(); }
            let invite = match invite_in(next) { i if i.is_empty() => first(&["invite"], 100), i => i };
            auth::may_join(app, &email, &invite).await?;
            let mut username = first(&["username", "user_name"], 60).to_lowercase();
            if crate::teams::address(&username).is_err() || crate::teams::used(&app.db, &username).await? { username = String::new(); }
            auth::make(app, &email, &New { name, username, invite }, "!".into(), Some(id)).await
        }
    }
}
pub async fn login(app: &App, h: &HeaderMap, email: &str, password: &str) -> Result<Option<String>, Fail> {
    let (code, v) = ask(app, reqwest::Method::POST, "/auth/v1/token?grant_type=password", Some(json!({ "email": email, "password": password })), As::Anyone, Some(&app.ip(h))).await?;
    if code < 400 { return enter(app, &v, "").await.map(Some); }
    match v["error_code"].as_str() {
        Some("email_not_confirmed") => { let _ = ask(app, reqwest::Method::POST, "/auth/v1/resend", Some(json!({ "type": "signup", "email": email })), As::Anyone, Some(&app.ip(h))).await; fail(403, "Your email address is not confirmed yet. Open the link in the email we just sent you.") }
        Some("invalid_credentials") => Ok(None),
        _ => Err(why(code, &v)),
    }
}
/// Is this really the person at the keyboard? Asked again before big steps.
pub async fn knows(app: &App, auth_id: &str, email: &str, password: &str) -> Result<bool, Fail> {
    let (code, v) = ask(app, reqwest::Method::POST, "/auth/v1/token?grant_type=password", Some(json!({ "email": email, "password": password })), As::Anyone, None).await?;
    if code == 429 { return Err(why(code, &v)); }
    Ok(code < 400 && v["user"]["id"].as_str() == Some(auth_id))
}
pub async fn new_password(app: &App, auth_id: &str, password: &str) -> Result<(), Fail> {
    if password.chars().count() < 10 { return fail(400, "Use at least 10 characters for the password."); }
    if password.len() > 72 { return fail(400, "That password is too long. 72 characters are the most."); }
    if auth_id.len() > 60 || !auth_id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') { return fail(400, "That did not work. Try again."); }
    let (code, v) = ask(app, reqwest::Method::PUT, &format!("/auth/v1/admin/users/{auth_id}"), Some(json!({ "password": password })), As::Us, None).await?;
    if code >= 400 { Err(why(code, &v)) } else { Ok(()) }
}
/// Sends a link for a new password. The answer is always the same, so nobody learns who has an account.
pub async fn forgot(State(app): St, h: HeaderMap, Json(j): Json<Value>) -> Out {
    if app.set.supabase.is_none() { return fail(404, "This server sends no email. Ask whoever runs it for a link."); }
    let (email, ip) = (text(&j, "email", 200).to_lowercase(), app.ip(&h));
    app.limit(format!("forgot {email}"), 3.0, 0.2)?; app.limit(format!("forgot-ip {ip}"), 10.0, 1.0)?;
    let a = app.clone();
    tokio::spawn(async move {
        // Someone from before Supabase: they get an account there now. It has no password, and the link in the email proves that the address is theirs.
        let old: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM users WHERE lower(email) = $1 AND auth_id IS NULL AND NOT robot)").bind(&email).fetch_one(&a.db).await.unwrap_or(false);
        if old { let _ = ask(&a, reqwest::Method::POST, "/auth/v1/admin/users", Some(json!({ "email": email, "email_confirm": false })), As::Us, None).await; }
        match ask(&a, reqwest::Method::POST, "/auth/v1/recover", Some(json!({ "email": email })), As::Anyone, Some(&ip)).await { Ok((c, v)) if c >= 400 => { why(c, &v); } _ => {} }
    });
    Ok(Json(json!({ "ok": true })))
}
/// The link in an email leads to a page, and its button calls this. Mail programs that open links to look at them cannot use it up.
pub async fn confirm(State(app): St, h: HeaderMap, Json(j): Json<Value>) -> Result<Response, Fail> {
    app.limit(format!("confirm {}", app.ip(&h)), 20.0, 10.0)?;
    let (kind, password) = (text(&j, "type", 20), j["password"].as_str().unwrap_or(""));
    if !["signup", "email", "recovery"].contains(&kind.as_str()) { return fail(400, "This link is not complete. Copy all of it from the email."); }
    if kind == "recovery" && !(10..=72).contains(&password.len()) { return fail(400, "Use 10 to 72 characters for the password."); }
    let (code, v) = ask(&app, reqwest::Method::POST, "/auth/v1/verify", Some(json!({ "type": kind, "token_hash": text(&j, "hash", 200) })), As::Anyone, Some(&app.ip(&h))).await?;
    if code >= 400 { return Err(why(code, &v)); }
    let next = inside(v["user"]["user_metadata"]["next"].as_str().unwrap_or("/home")).to_string();
    if kind == "recovery" {
        new_password(&app, v["user"]["id"].as_str().unwrap_or(""), password).await?;
        let user = enter(&app, &v, "").await?;
        run!(&app.db, "DELETE FROM sessions WHERE user_id = $1", &user); run!(&app.db, "DELETE FROM tokens WHERE user_id = $1", &user);
        return auth::start_session(&app, &user, &h, json!({ "next": "/home" })).await;
    }
    let user = enter(&app, &v, &next).await?;
    auth::start_session(&app, &user, &h, json!({ "next": next })).await
}

// ---- Google and GitHub ----
const TRIP: &str = "cp_trip";
fn away(to: &str, cookies: &[String]) -> Response {
    let mut r = axum::http::StatusCode::SEE_OTHER.into_response();
    r.headers_mut().insert(LOCATION, HeaderValue::from_str(to).unwrap_or(HeaderValue::from_static("/login")));
    for c in cookies { if let Ok(v) = HeaderValue::from_str(c) { r.headers_mut().append(SET_COOKIE, v); } } r
}
fn trip(app: &App, value: &str, seconds: i32) -> String { format!("{TRIP}={value}; Path=/api/auth; HttpOnly; SameSite=Lax; Max-Age={seconds}{}", if app.set.secure { "; Secure" } else { "" }) }
fn escape(s: &str) -> String { s.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect() }
pub async fn go(State(app): St, h: HeaderMap, Path(way): Path<String>, Query(q): Query<HashMap<String, String>>) -> Result<Response, Fail> {
    let Some(s) = &app.set.supabase else { return fail(404, "Not found.") };
    if s.ways()[&way] != json!(true) { return fail(404, "Not found."); }
    app.limit(format!("go {}", app.ip(&h)), 30.0, 20.0)?;
    // The answer only counts together with this secret, which stays in the person's own browser.
    let verifier = random(48); let next = URL_SAFE_NO_PAD.encode(inside(q.get("next").map_or("/home", String::as_str)));
    let challenge = { use sha2::Digest; URL_SAFE_NO_PAD.encode(sha2::Sha256::digest(verifier.as_bytes())) };
    let to = format!("{}/auth/v1/authorize?provider={way}&redirect_to={}&code_challenge={challenge}&code_challenge_method=s256", s.url, escape(&format!("{}/api/auth/back", app.set.public_url)));
    Ok(away(&to, &[trip(&app, &format!("{verifier}.{next}"), 600)]))
}
pub async fn back(State(app): St, h: HeaderMap, Query(q): Query<HashMap<String, String>>) -> Response {
    let over = trip(&app, "", 0); let lost = |what: &str| away(&format!("/login?problem={}", escape(what)), std::slice::from_ref(&over));
    let kept = cookie(&h, TRIP).unwrap_or_default(); let Some((verifier, next)) = kept.split_once('.') else { return lost("late") };
    let next = URL_SAFE_NO_PAD.decode(next).ok().and_then(|b| String::from_utf8(b).ok()).unwrap_or_default(); let next = inside(&next);
    let Some(code) = q.get("code") else { return lost(if q.get("error").is_some_and(|e| e == "access_denied") { "refused" } else { "failed" }) };
    if app.limit(format!("back {}", app.ip(&h)), 30.0, 20.0).is_err() { return lost("busy"); }
    let done = async {
        let (c, v) = ask(&app, reqwest::Method::POST, "/auth/v1/token?grant_type=pkce", Some(json!({ "auth_code": code, "code_verifier": verifier })), As::Anyone, Some(&app.ip(&h))).await?;
        if c >= 400 { return Err(why(c, &v)); }
        let user = enter(&app, &v, next).await?; auth::session_cookie(&app, &user, &h).await
    }.await;
    match done { Ok(c) => away(next, &[c, over.clone()]), Err(e) => lost(match e.0.as_u16() { 403 if e.1.contains("paused") => "paused", 403 if e.1.contains("invite") => "closed", 403 if e.1.contains("confirmed") => "email", 503 => "away", _ => "failed" }) }
}

// ---- in the background ----
/// Learns which buttons to show, and keeps the basic record of licences in Supabase up to date. The licences here stay the ones that count.
pub async fn keep(app: App) {
    let Some(s) = &app.set.supabase else { return };
    loop {
        if let Ok((200, v)) = ask(&app, reqwest::Method::GET, "/auth/v1/settings", None, As::Anyone, None).await {
            s.google.store(v["external"]["google"] == true, Ordering::Relaxed); s.github.store(v["external"]["github"] == true, Ordering::Relaxed);
            if v["mailer_autoconfirm"] == true { tracing::error!("Supabase does not confirm email addresses. Switch on \"Confirm email\", or nobody can sign up."); }
        }
        if app.set.sells && let Err(e) = record(&app, s).await { tracing::error!(error = e.1, "the record of licences in Supabase"); }
        tokio::time::sleep(Duration::from_secs(120)).await;
    }
}
async fn record(app: &App, s: &Supabase) -> Result<(), Fail> {
    let list = crate::rows!(&app.db, "SELECT jsonb_build_object('id', l.id, 'holder', l.holder, 'team', o.slug, 'seats', l.seats, 'price', l.price::float8, 'issued', to_timestamp(l.issued / 1000.0), 'expires', CASE WHEN l.expires IS NOT NULL THEN to_timestamp(l.expires / 1000.0) END, 'ended', CASE WHEN l.ended IS NOT NULL THEN to_timestamp(l.ended / 1000.0) END) FROM licences l LEFT JOIN orgs o ON o.id = l.org_id ORDER BY l.id");
    let list = json!(list); let mark = sha(list.to_string()); let (old, at) = s.last.read().unwrap().clone();
    // Also twice a day without news: Supabase puts a free project to sleep when nobody uses it for a week.
    if mark == old && now() - at < 12 * 3_600_000 { return Ok(()); }
    let (code, v) = if list.as_array().is_some_and(|a| !a.is_empty()) { ask(app, reqwest::Method::POST, "/rest/v1/licences?on_conflict=id", Some(list), As::Us, None).await? } else { ask(app, reqwest::Method::GET, "/rest/v1/licences?select=id&limit=1", None, As::Us, None).await? };
    if code >= 400 { return fail(502, format!("{code} {}", v["message"].as_str().unwrap_or(""))); }
    *s.last.write().unwrap() = (mark, now()); Ok(())
}
#[cfg(test)]
mod tests {
    #[test]
    fn nobody_is_sent_to_another_site() { for bad in ["//evil.example", "https://evil.example", "/\\evil.example", "javascript:x", "", "/a\r\nSet-Cookie: x"] { assert_eq!(super::inside(bad), "/home"); } assert_eq!(super::inside("/invite/abc?x=1"), "/invite/abc?x=1"); assert_eq!(super::invite_in("/invite/abc?x=1"), "abc"); }
}
