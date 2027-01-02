//! Signing in through Supabase: confirmed email addresses, Google and GitHub. Optional: without SUPABASE_URL the server keeps accounts itself.
//! Supabase only says who somebody is. The session, the person's teams and every project stay in this server's own database.
use crate::{auth::{self, New}, base::*, mail::{self, Letter}, run};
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
/// Removes a person there too, when their account here goes.
pub async fn forget(app: &App, auth_id: &str) -> Result<(), Fail> {
    if app.set.supabase.is_none() { return Ok(()); }
    match ask(app, reqwest::Method::DELETE, &format!("/auth/v1/admin/users/{auth_id}"), None, As::Us, None).await? { (200 | 204 | 404, _) => Ok(()), (code, v) => { tracing::error!(code, answer = %v, "supabase kept a removed person"); fail(502, "The sign-in service did not remove this person, so nothing was changed. Try again.") } }
}
/// Whoever gave an address and has not opened the link in our email. Supabase knows them, and we do not yet.
pub async fn unfinished(app: &App) -> Result<Vec<Value>, Fail> {
    if app.set.supabase.is_none() { return Ok(vec![]); }
    let (code, v) = ask(app, reqwest::Method::GET, "/auth/v1/admin/users?page=1&per_page=200", None, As::Us, None).await?;
    if code != 200 { return fail(502, "The sign-in service did not answer."); }
    let mut l: Vec<Value> = v["users"].as_array().into_iter().flatten().filter(|u| !u["email_confirmed_at"].is_string()).map(|u| json!({ "email": u["email"], "created": text(u, "created_at", 40), "name": text(&u["user_metadata"], "name", 60) })).collect();
    l.sort_by_key(|u| std::cmp::Reverse(text(u, "created", 40))); l.truncate(50); Ok(l)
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

/// An address as its mail service sees it. The database has the same rule in mailbox().
pub fn mailbox(email: &str) -> String {
    let e = email.to_lowercase();
    match e.split_once('@') { Some((a, "gmail.com" | "googlemail.com")) => format!("{}@gmail.com", a.replace('.', "")), _ => e }
}
/// The account that belongs to an address, under whichever spelling it was made.
struct Kept { id: String, email: String, auth_id: Option<String>, ways: Option<Vec<String>> }
async fn kept(app: &App, email: &str) -> Result<Option<Kept>, Fail> {
    let row: Option<(String, String, Option<String>, Option<Vec<String>>)> = sqlx::query_as("SELECT id, email, auth_id, ways FROM users WHERE NOT robot AND mailbox(email) = $1 ORDER BY lower(email) = $2 DESC, created LIMIT 1").bind(mailbox(email)).bind(email.to_lowercase()).fetch_optional(&app.db).await?;
    Ok(row.map(|(id, email, auth_id, ways)| Kept { id, email, auth_id, ways }))
}
/// What Supabase knows about how somebody signs in, in our words.
fn ways_in(u: &Value) -> Vec<String> { u["app_metadata"]["providers"].as_array().into_iter().flatten().filter_map(Value::as_str).filter_map(|p| match p { "email" => Some("password"), "google" | "github" => Some(p), _ => None }).map(String::from).collect() }
async fn ways_of(app: &App, k: &Kept) -> Vec<String> {
    if let Some(w) = &k.ways { return w.clone(); }
    let Some(a) = &k.auth_id else { return vec!["password".into()] };
    let Ok((200, v)) = ask(app, reqwest::Method::GET, &format!("/auth/v1/admin/users/{a}"), None, As::Us, None).await else { return vec![] };
    let w = ways_in(&v); if !w.is_empty() { let _ = sqlx::query("UPDATE users SET ways = $2 WHERE id = $1 AND ways IS NULL").bind(&k.id).bind(&w).execute(&app.db).await; } w
}
pub async fn ways_for(app: &App, user: &str) -> Result<Vec<String>, Fail> {
    let (id, email, auth_id, ways) = sqlx::query_as("SELECT id, email, auth_id, ways FROM users WHERE id = $1").bind(user).fetch_one(&app.db).await?;
    Ok(ways_of(app, &Kept { id, email, auth_id, ways }).await)
}
fn called(way: &str) -> &str { match way { "google" => "Google", "github" => "GitHub", _ => "a password" } }
/// Tells the owner that something about signing in changed. If it was somebody else, this is how they notice.
pub fn tell(app: &App, to: &str, title: &str, line: String) {
    mail::send(app, Letter { to: to.into(), subject: title.into(), title: title.into(), lines: vec![line, "If this was you, there is nothing to do.".into()], button: Some(("This was not me".into(), format!("{}/forgot", app.set.public_url))), small: "The button leads to a page where you choose a new password. That signs out everybody else.".into() });
}
/// Remembers a new way in. The owner hears about it, unless the account is new or the letter about a new password says it already.
async fn learn(app: &App, user: &str, add: &[String], quiet: bool) -> Result<(), Fail> {
    let (email, old): (String, Option<Vec<String>>) = sqlx::query_as("SELECT email, ways FROM users WHERE id = $1").bind(user).fetch_one(&app.db).await?;
    let known = old.clone().unwrap_or_default(); let new: Vec<&String> = add.iter().filter(|w| !known.contains(w)).collect(); if new.is_empty() { return Ok(()); }
    run!(&app.db, "UPDATE users SET ways = ARRAY(SELECT DISTINCT unnest(coalesce(ways, '{}') || $2)) WHERE id = $1", user, add);
    if !quiet && old.is_some() { for w in new { tell(app, &email, &format!("You can now sign in with {}", called(w)), format!("{} was added to your Counterpart account {email}. It is still one account, with the same projects.", if w == "password" { "A password" } else { called(w) })); } }
    Ok(())
}
/// The answer when an address has an account that is opened another way. It comes with the ways, so the page can offer the right button.
pub fn other_way(code: u16, ways: Vec<String>) -> Response {
    let by = ways.iter().filter(|w| *w != "password").map(|w| called(w)).collect::<Vec<_>>().join(" or ");
    let say = if ways.iter().any(|w| w == "password") || by.is_empty() { "There is already an account with this email. Sign in instead.".to_string() } else { format!("There is already an account with this email. It signs in with {by}.") };
    (axum::http::StatusCode::from_u16(code).unwrap(), Json(json!({ "error": say, "ways": ways }))).into_response()
}
pub enum Known { Person(String), Nobody, OtherWay(Vec<String>) }

pub async fn signup(app: &App, h: &HeaderMap, email: &str, n: New, password: &str, next: &str) -> Result<Response, Fail> {
    if password.chars().count() < 10 { return fail(400, "Use at least 10 characters for the password."); }
    if password.len() > 72 { return fail(400, "That password is too long. 72 characters are the most."); }
    if let Some(k) = kept(app, email).await? { return Ok(other_way(409, ways_of(app, &k).await)); }
    let (code, v) = ask(app, reqwest::Method::POST, "/auth/v1/signup", Some(json!({ "email": email, "password": password, "data": { "name": n.name, "username": n.username, "invite": n.invite, "next": inside(next) } })), As::Anyone, Some(&app.ip(h))).await?;
    if code >= 400 { return Err(why(code, &v)); }
    // With "Confirm email" switched off anybody could take any address. Then nobody gets in this way.
    if v["access_token"].is_string() { tracing::error!("Switch on \"Confirm email\" in Supabase. Until then nobody can sign up."); return fail(503, "New accounts do not work at the moment. Whoever runs this server has to finish its settings."); }
    // Supabase knows the address, but it has no account here, for example because new accounts were closed that day. Supabase then sends nothing, so we send the link that always works.
    if v["identities"].as_array().is_some_and(Vec::is_empty) { recover(app, email, &app.ip(h)).await; }
    Ok(Json(json!({ "check": email })).into_response())
}
/// Finds the account of somebody whose address is proven: first by who they are, which never changes, then by their address.
async fn find(app: &App, id: &str, email: &str, ways: &[String], quiet: bool) -> Result<Option<String>, Fail> {
    let row: Option<(String, String, bool, bool, bool)> = sqlx::query_as("SELECT u.id, u.email, u.paused IS NOT NULL, u.auth_id IS NOT DISTINCT FROM $1, u.auth_id = $1 IS TRUE OR o.auth_id IS NOT NULL FROM users u LEFT JOIN other_logins o ON o.user_id = u.id AND o.auth_id = $1 WHERE NOT u.robot AND (u.auth_id = $1 OR o.auth_id IS NOT NULL OR mailbox(u.email) = $2) ORDER BY 4 DESC, 5 DESC, lower(u.email) = $3 DESC, u.created LIMIT 1").bind(id).bind(mailbox(email)).bind(email).fetch_optional(&app.db).await?;
    let Some((user, have, paused, main, linked)) = row else { return Ok(None) };
    if paused { return fail(403, "This account is paused. Ask whoever runs this server."); }
    // A password that Supabase keeps under another spelling does not open this account, so it does not count as a way in.
    let beside: Vec<String> = ways.iter().filter(|w| *w != "password").cloned().collect();
    if main || linked { learn(app, &user, if main { ways } else { &beside }, quiet).await?; return Ok(Some(user)); }
    let proven: bool = sqlx::query_scalar("SELECT auth_id IS NOT NULL FROM users WHERE id = $1").bind(&user).fetch_one(&app.db).await?;
    if proven && have.to_lowercase() != email {
        run!(&app.db, "INSERT INTO other_logins (auth_id, user_id) VALUES ($1, $2) ON CONFLICT DO NOTHING", id, &user);
        learn(app, &user, &beside, quiet).await?; return Ok(Some(user));
    }
    // Until now nobody had checked who owns this address. The real owner keeps the account, and everybody who was in it before goes.
    let mut tx = app.db.begin().await?;
    run!(&mut *tx, "UPDATE users SET auth_id = $2, email = $3, ways = $4, pass = '!' WHERE id = $1", &user, id, email, ways);
    for sql in ["DELETE FROM sessions WHERE user_id = $1", "DELETE FROM tokens WHERE user_id = $1", "DELETE FROM reset_links WHERE user_id = $1"] { run!(&mut *tx, sql, &user); }
    tx.commit().await?; Ok(Some(user))
}
/// Supabase knows the person and has seen that the address is theirs. Finds their account here, or makes it.
async fn enter(app: &App, v: &Value, next: &str, with_password: bool) -> Result<String, Fail> {
    let u = &v["user"]; let (id, email) = (u["id"].as_str().unwrap_or(""), u["email"].as_str().unwrap_or("").to_lowercase());
    if id.is_empty() || email.is_empty() || !u["email_confirmed_at"].is_string() { return fail(403, "Your email address is not confirmed yet. Open the link in the email we sent you."); }
    if let Some(t) = v["access_token"].as_str() { // we only wanted to know who it is
        let (app, t) = (app.clone(), t.to_string()); tokio::spawn(async move { let _ = ask(&app, reqwest::Method::POST, "/auth/v1/logout?scope=local", None, As::Person(&t), None).await; });
    }
    let mut ways = ways_in(u); if with_password && !ways.iter().any(|w| w == "password") { ways.push("password".into()); }
    if let Some(user) = find(app, id, &email, &ways, with_password).await? { return Ok(user); }
    // The person can change these fields themselves, so they are read like any other input.
    let m = &u["user_metadata"]; let first = |keys: &[&str], n| keys.iter().map(|k| text(m, k, n)).find(|t| !t.is_empty()).unwrap_or_default();
    let mut name = first(&["name", "full_name", "user_name"], 60); if name.is_empty() { name = email.split('@').next().unwrap_or("Someone").chars().take(60).collect(); }
    let invite = match invite_in(next) { i if i.is_empty() => first(&["invite"], 100), i => i };
    auth::may_join(app, &email, &invite, true).await?;
    let mut username = first(&["username", "user_name"], 60).to_lowercase();
    if crate::teams::address(&username).is_err() || crate::teams::used(&app.db, &username).await? { username = String::new(); }
    match auth::make(app, &email, &New { name, username, invite }, "!".into(), Some(id)).await {
        Ok(user) => { learn(app, &user, &ways, true).await?; Ok(user) }
        // Two tabs at once: the other one was a moment faster, and made the account.
        Err(e) if e.0 == 409 => find(app, id, &email, &ways, true).await?.ok_or(e),
        Err(e) => Err(e),
    }
}
pub async fn login(app: &App, h: &HeaderMap, email: &str, password: &str) -> Result<Known, Fail> {
    // Supabase knows the account under the spelling it was made with.
    let k = kept(app, email).await?; let email = k.as_ref().map_or(email, |k| k.email.as_str());
    let (code, v) = ask(app, reqwest::Method::POST, "/auth/v1/token?grant_type=password", Some(json!({ "email": email, "password": password })), As::Anyone, Some(&app.ip(h))).await?;
    if code < 400 { return enter(app, &v, "", true).await.map(Known::Person); }
    match v["error_code"].as_str() {
        Some("email_not_confirmed") => { let _ = ask(app, reqwest::Method::POST, "/auth/v1/resend", Some(json!({ "type": "signup", "email": email })), As::Anyone, Some(&app.ip(h))).await; fail(403, "Your email address is not confirmed yet. Open the link in the email we just sent you.") }
        Some("invalid_credentials") => {
            // There is no password to get right. Say so, instead of letting somebody try all the ones they know.
            let Some(k) = k.filter(|k| k.auth_id.is_some()) else { return Ok(Known::Nobody) }; let ways = ways_of(app, &k).await;
            Ok(if ways.is_empty() || ways.iter().any(|w| w == "password") { Known::Nobody } else { Known::OtherWay(ways) })
        }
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
pub fn password_changed(app: &App, email: &str) { tell(app, email, "Your password was changed", format!("The password of your Counterpart account {email} was changed just now, and other browsers were signed out.")); }
async fn recover(app: &App, email: &str, ip: &str) {
    if let Ok((c, v)) = ask(app, reqwest::Method::POST, "/auth/v1/recover", Some(json!({ "email": email })), As::Anyone, Some(ip)).await && c >= 400 { why(c, &v); }
}
/// Sends a link for a new password. The answer is always the same, so nobody learns who has an account.
pub async fn forgot(State(app): St, h: HeaderMap, Json(j): Json<Value>) -> Out {
    if app.set.supabase.is_none() { return fail(404, "This server sends no email. Ask whoever runs it for a link."); }
    let (email, ip) = (text(&j, "email", 200).to_lowercase(), app.ip(&h));
    app.limit(format!("forgot {}", mailbox(&email)), 3.0, 0.2)?; app.limit(format!("forgot-ip {ip}"), 10.0, 1.0)?;
    let a = app.clone();
    tokio::spawn(async move {
        // Someone from before Supabase: they get an account there now. It has no password, and the link in the email proves that the address is theirs.
        let k = kept(&a, &email).await.ok().flatten(); let email = k.as_ref().map_or(email, |k| k.email.to_lowercase());
        if k.is_some_and(|k| k.auth_id.is_none()) { let _ = ask(&a, reqwest::Method::POST, "/auth/v1/admin/users", Some(json!({ "email": email, "email_confirm": false })), As::Us, None).await; }
        recover(&a, &email, &ip).await;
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
        let user = enter(&app, &v, "", true).await?;
        for sql in ["DELETE FROM sessions WHERE user_id = $1", "DELETE FROM tokens WHERE user_id = $1", "DELETE FROM reset_links WHERE user_id = $1"] { run!(&app.db, sql, &user); }
        password_changed(&app, v["user"]["email"].as_str().unwrap_or(""));
        return auth::start_session(&app, &user, &h, json!({ "next": "/home" })).await;
    }
    let user = enter(&app, &v, &next, false).await?;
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
pub fn escape(s: &str) -> String { s.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect() }
/// Somebody who is signed in adds Google or GitHub to their account, also when it has another address there.
async fn connect(app: &App, v: &Value, user: &str) -> Result<(), Fail> {
    let u = &v["user"]; let id = u["id"].as_str().unwrap_or(""); if id.is_empty() || !u["email_confirmed_at"].is_string() { return fail(403, "That account has no confirmed email address."); }
    if let Some(t) = v["access_token"].as_str() { let _ = ask(app, reqwest::Method::POST, "/auth/v1/logout?scope=local", None, As::Person(t), None).await; }
    let owner: Option<String> = sqlx::query_scalar("SELECT id FROM users WHERE auth_id = $1 UNION SELECT user_id FROM other_logins WHERE auth_id = $1 LIMIT 1").bind(id).fetch_optional(&app.db).await?;
    if owner.as_deref().is_some_and(|o| o != user) { return fail(409, "taken"); }
    // Its address may belong to somebody's account here, who then has the first right to it.
    if kept(app, u["email"].as_str().unwrap_or("")).await?.is_some_and(|k| k.id != user) { return fail(409, "taken"); }
    if owner.is_none() { run!(&app.db, "INSERT INTO other_logins (auth_id, user_id) VALUES ($1, $2) ON CONFLICT DO NOTHING", id, user); }
    learn(app, user, &ways_in(u).into_iter().filter(|w| w != "password").collect::<Vec<_>>(), false).await
}
pub async fn go(State(app): St, h: HeaderMap, who: Result<Caller, Fail>, Path(way): Path<String>, Query(q): Query<HashMap<String, String>>) -> Result<Response, Fail> {
    let Some(s) = &app.set.supabase else { return fail(404, "Not found.") };
    if s.ways()[&way] != json!(true) { return fail(404, "Not found."); }
    app.limit(format!("go {}", app.ip(&h)), 30.0, 20.0)?;
    // The answer only counts together with this secret, which stays in the person's own browser.
    let verifier = random(48); let next = URL_SAFE_NO_PAD.encode(inside(q.get("next").map_or("/home", String::as_str)));
    let user = if q.contains_key("connect") { let Some(w) = who.ok().filter(|w| w.person) else { return Ok(away("/login", &[])) }; w.user } else { String::new() };
    let challenge = { use sha2::Digest; URL_SAFE_NO_PAD.encode(sha2::Sha256::digest(verifier.as_bytes())) };
    let to = format!("{}/auth/v1/authorize?provider={way}&redirect_to={}&code_challenge={challenge}&code_challenge_method=s256", s.url, escape(&format!("{}/api/auth/back", app.set.public_url)));
    Ok(away(&to, &[trip(&app, &format!("{verifier}.{next}.{user}"), 600)]))
}
pub async fn back(State(app): St, h: HeaderMap, who: Result<Caller, Fail>, Query(q): Query<HashMap<String, String>>) -> Response {
    let over = trip(&app, "", 0); let trip = cookie(&h, TRIP).unwrap_or_default(); let mut parts = trip.split('.');
    let (verifier, next, adds) = (parts.next().unwrap_or(""), parts.next().unwrap_or(""), parts.next().unwrap_or(""));
    let lost = |what: &str| away(&format!("{}?problem={}", if adds.is_empty() { "/login" } else { "/account" }, escape(what)), std::slice::from_ref(&over));
    if verifier.is_empty() || next.is_empty() { return lost("late"); }
    let next = URL_SAFE_NO_PAD.decode(next).ok().and_then(|b| String::from_utf8(b).ok()).unwrap_or_default(); let next = inside(&next);
    let Some(code) = q.get("code") else { return lost(if q.get("error").is_some_and(|e| e == "access_denied") { "refused" } else { "failed" }) };
    if app.limit(format!("back {}", app.ip(&h)), 30.0, 20.0).is_err() { return lost("busy"); }
    let done = async {
        let (c, v) = ask(&app, reqwest::Method::POST, "/auth/v1/token?grant_type=pkce", Some(json!({ "auth_code": code, "code_verifier": verifier })), As::Anyone, Some(&app.ip(&h))).await?;
        if c >= 400 { return Err(why(c, &v)); }
        if !adds.is_empty() {
            // Only for the person who pressed the button, and only while they are still signed in here.
            if !who.is_ok_and(|w| w.person && w.user == adds) { return fail(401, "Sign in first."); }
            connect(&app, &v, adds).await?; return Ok(None);
        }
        let user = enter(&app, &v, next, false).await?; auth::door(&app, &user, &h).await.map(Some)
    }.await;
    match done { Ok(Some((c, true))) => away(&format!("/login/second?next={}", escape(next)), &[c, over.clone()]), Ok(Some((c, false))) => away(next, &[c, over.clone()]), Ok(None) => away("/account?connected=1", std::slice::from_ref(&over)), Err(e) => lost(match e.0.as_u16() { 403 if e.1.contains("paused") => "paused", 403 if e.1.contains("invite") => "closed", 403 if e.1.contains("confirmed") => "email", 503 => "away", 409 => "taken", _ => "failed" }) }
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
    fn one_gmail_inbox_is_one_address() { for same in ["Ali.Khan@gmail.com", "alikhan@googlemail.com", "a.l.i.khan@GMAIL.com"] { assert_eq!(super::mailbox(same), "alikhan@gmail.com"); } assert_eq!(super::mailbox("ali.khan@Work.example"), "ali.khan@work.example"); assert_ne!(super::mailbox("ali+shop@gmail.com"), super::mailbox("ali@gmail.com")); }
    #[test]
    fn nobody_is_sent_to_another_site() { for bad in ["//evil.example", "https://evil.example", "/\\evil.example", "javascript:x", "", "/a\r\nSet-Cookie: x"] { assert_eq!(super::inside(bad), "/home"); } assert_eq!(super::inside("/invite/abc?x=1"), "/invite/abc?x=1"); assert_eq!(super::invite_in("/invite/abc?x=1"), "abc"); }
}
