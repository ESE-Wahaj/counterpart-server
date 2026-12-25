//! Accounts, sessions, and connecting a computer without typing a password into a terminal.
use crate::{teams, base::*, one, rows, run};
use argon2::{Argon2, PasswordHash, PasswordHasher, PasswordVerifier, password_hash::{SaltString, rand_core::OsRng}};
use axum::{Json, extract::{Path, State}, http::{HeaderMap, HeaderValue, header::{SET_COOKIE, USER_AGENT}}, response::{IntoResponse, Response}};
use serde_json::{Value, json};

const SESSION_MS: i64 = 30 * 86_400_000;

pub async fn hash_password(p: String) -> Result<String, Fail> {
    if p.chars().count() < 10 { return fail(400, "Use at least 10 characters for the password."); }
    if p.len() > 500 { return fail(400, "That password is too long."); }
    tokio::task::spawn_blocking(move || Argon2::default().hash_password(p.as_bytes(), &SaltString::generate(&mut OsRng)).unwrap().to_string()).await.map_err(|_| Fail(500.try_into().unwrap(), "Could not save the password.".into()))
}
pub async fn right_password(p: String, stored: Option<String>) -> bool {
    // Unknown emails cost the same time as known ones, so they cannot be told apart.
    static NOBODY: std::sync::LazyLock<String> = std::sync::LazyLock::new(|| Argon2::default().hash_password(random(16).as_bytes(), &SaltString::generate(&mut OsRng)).unwrap().to_string());
    if p.len() > 500 { return false; }
    tokio::task::spawn_blocking(move || {
        let real = stored.is_some();
        let s = stored.unwrap_or_else(|| NOBODY.clone());
        PasswordHash::new(&s).is_ok_and(|h| Argon2::default().verify_password(p.as_bytes(), &h).is_ok()) && real
    }).await.unwrap_or(false)
}
async fn start_session(app: &App, user: &str, h: &HeaderMap) -> Result<Response, Fail> {
    let token = random(32);
    let agent: String = h.get(USER_AGENT).and_then(|v| v.to_str().ok()).unwrap_or("").chars().take(200).collect();
    run!(&app.db, "INSERT INTO sessions (id, hash, user_id, agent, expires) VALUES ($1, $2, $3, $4, $5)", new_id(), sha(&token), user, agent, now() + SESSION_MS);
    let mut res = Json(json!({ "ok": true })).into_response();
    let c = format!("{}={token}; Path=/; HttpOnly; SameSite=Lax; Max-Age={}{}", cookie_name(app.set.secure), SESSION_MS / 1000, if app.set.secure { "; Secure" } else { "" });
    res.headers_mut().insert(SET_COOKIE, HeaderValue::from_str(&c).unwrap());
    Ok(res)
}

pub async fn signup(State(app): St, h: HeaderMap, Json(j): Json<Value>) -> Result<Response, Fail> {
    app.limit(format!("signup {}", app.ip(&h)), 20.0, 2.0)?;
    let (email, name) = (text(&j, "email", 200).to_lowercase(), text(&j, "name", 60));
    if email.split_once('@').is_none_or(|(a, b)| a.is_empty() || !b.contains('.')) || email.contains(char::is_whitespace) { return fail(400, "Enter a full email address."); }
    if name.is_empty() { return fail(400, "Enter your name."); }
    let first: bool = !sqlx::query_scalar::<_, bool>("SELECT EXISTS (SELECT 1 FROM users)").fetch_one(&app.db).await?;
    if !app.dials.read().unwrap().open_signup && !first {
        let ok: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM invites WHERE hash = $1 AND expires > $2 AND uses > 0 AND (email IS NULL OR lower(email) = $3))").bind(sha(j["invite"].as_str().unwrap_or(""))).bind(now()).bind(&email).fetch_one(&app.db).await?;
        if !ok { return fail(403, "New accounts need an invite here. Open the invite link you were sent."); }
    }
    // The username is the address of the person's own space. Without one, it comes from the name.
    let wish = text(&j, "username", 60).to_lowercase();
    if !wish.is_empty() { teams::address(&wish)?; if teams::used(&app.db, &wish).await? { return fail(409, "This username is taken. Pick another."); } }
    let pass = hash_password(j["password"].as_str().unwrap_or("").to_string()).await?;
    let id = new_id();
    let mut tx = app.db.begin().await?;
    // The very first person runs the server. The lock makes sure two people signing up at once cannot both be first.
    run!(&mut *tx, "SELECT 1 FROM server_settings WHERE id = 1 FOR UPDATE");
    match sqlx::query("INSERT INTO users (id, email, name, pass, super) VALUES ($1, $2, $3, $4, NOT EXISTS (SELECT 1 FROM users WHERE NOT robot))").bind(&id).bind(&email).bind(&name).bind(pass).execute(&mut *tx).await {
        Err(e) if taken(&e) => return fail(409, "There is already an account with this email. Sign in instead."),
        r => r?,
    };
    // Everyone starts with a place of their own. What they are invited to comes beside it.
    let (space, got) = teams::new_org(&mut tx, &id, &name, &if wish.is_empty() { slug(&name) } else { wish.clone() }).await?;
    if !wish.is_empty() && got != wish { return fail(409, "This username is taken. Pick another."); }
    run!(&mut *tx, "UPDATE orgs SET person = $2 WHERE id = $1", &space, &id);
    tx.commit().await?;
    start_session(&app, &id, &h).await
}
pub async fn login(State(app): St, h: HeaderMap, Json(j): Json<Value>) -> Result<Response, Fail> {
    let email = text(&j, "email", 200).to_lowercase();
    app.limit(format!("login {email}"), 8.0, 4.0)?;
    app.limit(format!("login-ip {}", app.ip(&h)), 60.0, 60.0)?;
    let row: Option<(String, String, bool)> = sqlx::query_as("SELECT id, pass, paused IS NOT NULL FROM users WHERE lower(email) = $1").bind(&email).fetch_optional(&app.db).await?;
    let paused = row.as_ref().is_some_and(|r| r.2);
    let (id, pass) = row.map(|r| (r.0, r.1)).unzip();
    if !right_password(j["password"].as_str().unwrap_or("").to_string(), pass).await { return fail(403, "That email and password do not match."); }
    if paused { return fail(403, "This account is paused. Ask whoever runs this server."); }
    start_session(&app, &id.unwrap(), &h).await
}
pub async fn logout(State(app): St, who: Caller) -> Out { run!(&app.db, "DELETE FROM sessions WHERE id = $1", who.session); Ok(Json(json!({ "ok": true }))) }

pub async fn me(State(app): St, who: Caller) -> Out {
    let scope = who.token.as_ref().and_then(|t| t.project.clone());
    let orgs = rows!(&app.db, "SELECT to_jsonb(x) FROM (SELECT o.id, o.slug, o.name, m.role, o.person = $1 IS TRUE own, (SELECT count(*) FROM org_members WHERE org_id = o.id) people FROM orgs o JOIN org_members m ON m.org_id = o.id WHERE m.user_id = $1 AND $2::text IS NULL ORDER BY o.name) x", &who.user, &scope);
    let projects = rows!(&app.db, "SELECT to_jsonb(x) FROM (SELECT p.id, p.slug, p.name, p.about, p.head, p.paused, o.slug org, CASE WHEN o2.role IN ('owner','admin') THEN 'admin' ELSE m.role END role, (SELECT at FROM versions v WHERE v.project_id = p.id AND v.number = p.head) \"updatedAt\", (SELECT count(*) FROM requests r WHERE r.project_id = p.id AND r.state = 'pending' AND (r.assignee = $1 OR (r.assignee IS NULL AND r.requester <> $1))) waiting, (SELECT count(*) FROM project_members WHERE project_id = p.id) people
        FROM projects p JOIN orgs o ON o.id = p.org_id JOIN users u ON u.id = $1 LEFT JOIN org_members o2 ON o2.org_id = o.id AND o2.user_id = u.id LEFT JOIN project_members m ON m.project_id = p.id AND m.user_id = u.id WHERE (o2.user_id IS NOT NULL OR u.robot) AND (m.role IS NOT NULL OR o2.role IN ('owner','admin')) AND ($2::text IS NULL OR p.id = $2) ORDER BY 9 DESC NULLS LAST, p.name) x", &who.user, &scope);
    let (email, boss): (String, bool) = sqlx::query_as("SELECT email, super FROM users WHERE id = $1").bind(&who.user).fetch_one(&app.db).await?;
    let username: Option<String> = sqlx::query_scalar("SELECT slug FROM orgs WHERE person = $1").bind(&who.user).fetch_optional(&app.db).await?;
    let d = app.dials.read().unwrap().clone();
    Ok(Json(json!({ "super": boss && who.person, "server": { "message": d.message, "building": d.building }, "username": username, "id": who.user, "name": who.name, "email": if who.person { Some(email) } else { None }, "person": who.person, "device": who.token.as_ref().map(|t| &t.id), "orgs": orgs, "projects": projects })))
}
pub async fn update_me(State(app): St, who: Caller, Json(j): Json<Value>) -> Out {
    who.person()?;
    if let Some(new) = j["newPassword"].as_str() {
        app.limit(format!("password {}", who.user), 8.0, 4.0)?;
        let old: String = sqlx::query_scalar("SELECT pass FROM users WHERE id = $1").bind(&who.user).fetch_one(&app.db).await?;
        if !right_password(j["password"].as_str().unwrap_or("").into(), Some(old)).await { return fail(403, "Your current password is not right."); }
        let pass = hash_password(new.into()).await?;
        run!(&app.db, "UPDATE users SET pass = $2 WHERE id = $1", &who.user, pass);
        run!(&app.db, "DELETE FROM sessions WHERE user_id = $1 AND id <> $2", &who.user, &who.session);
    }
    let name = text(&j, "name", 60);
    if !name.is_empty() { run!(&app.db, "UPDATE users SET name = $2 WHERE id = $1", &who.user, &name); run!(&app.db, "UPDATE orgs SET name = $2 WHERE person = $1", &who.user, &name); }
    Ok(Json(json!({ "ok": true })))
}
pub async fn my_access(State(app): St, who: Caller) -> Out {
    who.person()?;
    let sessions = rows!(&app.db, "SELECT to_jsonb(x) FROM (SELECT id, agent, created, seen, id = $2 current FROM sessions WHERE user_id = $1 AND expires > now_ms() ORDER BY seen DESC) x", &who.user, &who.session);
    let tokens = rows!(&app.db, "SELECT to_jsonb(x) FROM (SELECT t.id, t.kind, t.name, t.scopes, t.created, t.used, coalesce(t.refresh_until, t.expires) expires, p.name project FROM tokens t LEFT JOIN projects p ON p.id = t.project_id WHERE t.user_id = $1 ORDER BY t.used DESC NULLS LAST) x", &who.user);
    Ok(Json(json!({ "sessions": sessions, "tokens": tokens })))
}
pub async fn end_access(State(app): St, who: Caller, Path((kind, id)): Path<(String, String)>) -> Out {
    who.person()?;
    let sql = if kind == "sessions" { "DELETE FROM sessions WHERE id = $1 AND user_id = $2" } else { "DELETE FROM tokens WHERE id = $1 AND user_id = $2" };
    run!(&app.db, sql, id, &who.user);
    Ok(Json(json!({ "ok": true })))
}
pub async fn reset(State(app): St, h: HeaderMap, Json(j): Json<Value>) -> Result<Response, Fail> {
    app.limit(format!("reset {}", app.ip(&h)), 20.0, 10.0)?;
    let pass = hash_password(j["password"].as_str().unwrap_or("").into()).await?;
    let user: Option<String> = sqlx::query_scalar("DELETE FROM reset_links WHERE hash = $1 AND expires > $2 RETURNING user_id").bind(sha(j["code"].as_str().unwrap_or(""))).bind(now()).fetch_optional(&app.db).await?;
    let Some(user) = user else { return fail(403, "This link was already used or has expired. Ask for a new one.") };
    run!(&app.db, "UPDATE users SET pass = $2 WHERE id = $1", &user, pass);
    // Whoever had the old password loses every sign-in and token.
    run!(&app.db, "DELETE FROM sessions WHERE user_id = $1", &user);
    run!(&app.db, "DELETE FROM tokens WHERE user_id = $1", &user);
    start_session(&app, &user, &h).await
}

// ---- connecting a computer: the terminal shows a code, the person confirms it in their browser ----
pub async fn device_start(State(app): St, h: HeaderMap, Json(j): Json<Value>) -> Out {
    app.limit(format!("device {}", app.ip(&h)), 30.0, 30.0)?;
    let secret = random(32);
    let letters = b"BCDFGHJKLMNPQRSTVWXZ";
    let code: String = random(16).bytes().take(8).map(|b| letters[b as usize % 20] as char).collect();
    let code = format!("{}-{}", &code[..4], &code[4..]);
    run!(&app.db, "DELETE FROM device_logins WHERE expires < $1", now());
    run!(&app.db, "INSERT INTO device_logins (device_hash, user_code, name, expires) VALUES ($1, $2, $3, $4)", sha(&secret), &code, text(&j, "name", 80), now() + 600_000);
    Ok(Json(json!({ "deviceCode": secret, "userCode": code, "url": format!("{}/connect?code={code}", app.set.public_url) })))
}
pub async fn device_show(State(app): St, who: Caller, Path(code): Path<String>) -> Out {
    who.person()?;
    app.limit(format!("code {}", who.user), 20.0, 10.0)?;
    match one!(&app.db, "SELECT jsonb_build_object('name', name) FROM device_logins WHERE user_code = $1 AND user_id IS NULL AND NOT denied AND expires > $2", code.to_uppercase(), now()) { Some(v) => Ok(Json(v)), None => fail(404, "That code is wrong or has expired. Run counterpart login again.") }
}
pub async fn device_answer(State(app): St, who: Caller, Path(code): Path<String>, Json(j): Json<Value>) -> Out {
    who.person()?;
    app.limit(format!("code {}", who.user), 20.0, 10.0)?;
    let allow = j["allow"] == true;
    let n = run!(&app.db, "UPDATE device_logins SET user_id = CASE WHEN $3 THEN $2 END, denied = NOT $3 WHERE user_code = $1 AND user_id IS NULL AND NOT denied AND expires > $4", code.to_uppercase(), &who.user, allow, now());
    if n == 0 { return fail(404, "That code is wrong or has expired. Run counterpart login again."); }
    Ok(Json(json!({ "ok": true })))
}
pub async fn device_finish(State(app): St, Json(j): Json<Value>) -> Out {
    let hash = sha(j["deviceCode"].as_str().unwrap_or(""));
    let row: Option<(Option<String>, bool, String)> = sqlx::query_as("SELECT user_id, denied, name FROM device_logins WHERE device_hash = $1 AND expires > $2").bind(&hash).bind(now()).fetch_optional(&app.db).await?;
    match row {
        None => fail(410, "This sign-in expired. Run counterpart login again."),
        Some((_, true, _)) => fail(403, "The sign-in was refused in the browser."),
        Some((None, ..)) => Ok(Json(json!({ "waiting": true }))),
        Some((Some(user), _, name)) => {
            if run!(&app.db, "DELETE FROM device_logins WHERE device_hash = $1", &hash) == 0 { return fail(410, "This sign-in was already used."); }
            let token = format!("cpc_{}", random(32));
            run!(&app.db, "INSERT INTO tokens (id, hash, kind, user_id, name, scopes, expires) VALUES ($1, $2, 'cli', $3, $4, '{}', $5)", new_id(), sha(&token), user, name, now() + 90 * 86_400_000);
            Ok(Json(json!({ "token": token })))
        }
    }
}
