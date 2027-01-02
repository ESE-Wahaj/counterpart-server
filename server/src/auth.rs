//! Accounts, sessions, and connecting a computer without typing a password into a terminal.
use crate::{base::*, identity, mail, one, rows, run, second, teams};
use argon2::{Argon2, PasswordHash, PasswordHasher, PasswordVerifier, password_hash::{SaltString, rand_core::OsRng}};
use axum::{Json, extract::{Path, State}, http::{HeaderMap, HeaderValue, header::{SET_COOKIE, USER_AGENT}}, response::{IntoResponse, Response}};
use serde_json::{Value, json};

const SESSION_MS: i64 = 30 * 86_400_000;

async fn hash_password(p: String) -> Result<String, Fail> {
    if p.chars().count() < 10 { return fail(400, "Use at least 10 characters for the password."); }
    if p.len() > 500 { return fail(400, "That password is too long."); }
    tokio::task::spawn_blocking(move || Argon2::default().hash_password(p.as_bytes(), &SaltString::generate(&mut OsRng)).unwrap().to_string()).await.map_err(|_| Fail(500.try_into().unwrap(), "Could not save the password.".into()))
}
async fn right_password(p: String, stored: Option<String>) -> bool {
    // Unknown emails cost the same time as known ones, so they cannot be told apart.
    static NOBODY: std::sync::LazyLock<String> = std::sync::LazyLock::new(|| Argon2::default().hash_password(random(16).as_bytes(), &SaltString::generate(&mut OsRng)).unwrap().to_string());
    if p.len() > 500 { return false; }
    tokio::task::spawn_blocking(move || {
        let real = stored.is_some();
        let s = stored.unwrap_or_else(|| NOBODY.clone());
        PasswordHash::new(&s).is_ok_and(|h| Argon2::default().verify_password(p.as_bytes(), &h).is_ok()) && real
    }).await.unwrap_or(false)
}
/// Opens a session and returns the cookie for it.
pub async fn session_cookie(app: &App, user: &str, h: &HeaderMap) -> Result<String, Fail> {
    let token = random(32);
    let agent: String = h.get(USER_AGENT).and_then(|v| v.to_str().ok()).unwrap_or("").chars().take(200).collect();
    // So that the list of sign-ins tells the desktop app from a browser.
    let agent = if h.get("x-counterpart").is_some_and(|v| v == "app") { format!("CounterpartApp {agent}") } else { agent };
    run!(&app.db, "INSERT INTO sessions (id, hash, user_id, agent, expires) VALUES ($1, $2, $3, $4, $5)", new_id(), sha(&token), user, agent, now() + SESSION_MS);
    Ok(format!("{}={token}; Path=/; HttpOnly; SameSite=Lax; Max-Age={}{}", cookie_name(app.set.secure), SESSION_MS / 1000, if app.set.secure { "; Secure" } else { "" }))
}
/// After the first step. Whoever has two-step sign-in gets no session yet, only a cookie that lets them type the code. The bool says so.
pub async fn door(app: &App, user: &str, h: &HeaderMap) -> Result<(String, bool), Fail> {
    if second::on(app, user).await? { Ok((second::owes(app, user).await?, true)) } else { Ok((session_cookie(app, user, h).await?, false)) }
}
pub async fn start_session(app: &App, user: &str, h: &HeaderMap, mut say: Value) -> Result<Response, Fail> {
    let (c, owes) = door(app, user, h).await?; if owes { say["second"] = json!(true); }
    let mut res = Json(say).into_response(); res.headers_mut().insert(SET_COOKIE, HeaderValue::from_str(&c).unwrap());
    Ok(res)
}
/// Opens a session for somebody who has shown everything they have to.
pub async fn open(app: &App, user: &str, h: &HeaderMap, say: Value) -> Result<Response, Fail> {
    let c = session_cookie(app, user, h).await?; let mut res = Json(say).into_response();
    res.headers_mut().insert(SET_COOKIE, HeaderValue::from_str(&c).unwrap());
    Ok(res)
}
/// What a new person says about themselves.
pub struct New { pub name: String, pub username: String, pub invite: String }
/// New accounts can be closed. Then an invitation opens the door, and the very first person needs none. Whose address is proven does not even need the link.
pub async fn may_join(app: &App, email: &str, invite: &str, proven: bool) -> Result<(), Fail> {
    if app.dials.read().unwrap().open_signup || !sqlx::query_scalar::<_, bool>("SELECT EXISTS (SELECT 1 FROM users)").fetch_one(&app.db).await? { return Ok(()); }
    let ok: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM invites i WHERE invite_state(i) = 'open' AND (hash = $1 AND (email IS NULL OR mailbox(email) = mailbox($2)) OR $3 AND mailbox(email) = mailbox($2)))").bind(sha(invite)).bind(email).bind(proven).fetch_one(&app.db).await?;
    if ok { Ok(()) } else { fail(403, "New accounts need an invite here. Open the invite link you were sent.") }
}
/// Makes the account and the person's own space.
pub async fn make(app: &App, email: &str, n: &New, pass: String, auth_id: Option<&str>) -> Result<String, Fail> {
    let id = new_id();
    let mut tx = app.db.begin().await?;
    // The very first person runs the server. The lock makes sure two people signing up at once cannot both be first.
    run!(&mut *tx, "SELECT 1 FROM server_settings WHERE id = 1 FOR UPDATE");
    // The same inbox under another spelling is the same person.
    if sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM users WHERE NOT robot AND mailbox(email) = $1)").bind(identity::mailbox(email)).fetch_one(&mut *tx).await? { return fail(409, "There is already an account with this email. Sign in instead."); }
    match sqlx::query("INSERT INTO users (id, email, name, pass, auth_id, super) VALUES ($1, $2, $3, $4, $5, NOT EXISTS (SELECT 1 FROM users WHERE NOT robot))").bind(&id).bind(email).bind(&n.name).bind(pass).bind(auth_id).execute(&mut *tx).await {
        Err(e) if taken(&e) => return fail(409, "There is already an account with this email. Sign in instead."),
        r => r?,
    };
    // Everyone starts with a place of their own. What they are invited to comes beside it.
    let (space, got) = teams::new_org(&mut tx, &id, &n.name, &if n.username.is_empty() { slug(&n.name) } else { n.username.clone() }).await?;
    if !n.username.is_empty() && got != n.username { return fail(409, "This username is taken. Pick another."); }
    run!(&mut *tx, "UPDATE orgs SET person = $2 WHERE id = $1", &space, &id);
    tx.commit().await?;
    // Whoever runs the server hears about new people, at most ten emails a day. All of them are in the control room.
    if let Some(to) = mail::orders().filter(|_| app.limit("new accounts".into(), 10.0, 10.0 / 1440.0).is_ok()) { mail::send(app, mail::Letter { to, subject: format!("New account: {}", mail::named(&n.name)), title: "Somebody made an account".into(), lines: vec![format!("{} ({email}) has an account now.", mail::named(&n.name))], button: Some(("Open the control room".into(), format!("{}/control/people", app.set.public_url))), small: "Sent to whoever runs this server.".into() }); }
    Ok(id)
}
pub async fn signup(State(app): St, h: HeaderMap, Json(j): Json<Value>) -> Result<Response, Fail> {
    app.limit(format!("signup {}", app.ip(&h)), 20.0, 2.0)?;
    let (email, n) = (text(&j, "email", 200).to_lowercase(), New { name: text(&j, "name", 60), username: text(&j, "username", 60).to_lowercase(), invite: text(&j, "invite", 100) });
    if !crate::invites::full_address(&email) { return fail(400, "Enter a full email address."); }
    if n.name.is_empty() { return fail(400, "Enter your name."); }
    may_join(&app, &email, &n.invite, false).await?;
    // The username is the address of the person's own space. Without one, it comes from the name.
    if !n.username.is_empty() { teams::address(&n.username)?; if teams::used(&app.db, &n.username).await? { return fail(409, "This username is taken. Pick another."); } }
    let password = j["password"].as_str().unwrap_or("");
    if app.set.supabase.is_some() { return identity::signup(&app, &h, &email, n, password, &text(&j, "next", 500)).await; }
    let pass = hash_password(password.to_string()).await?;
    let id = make(&app, &email, &n, pass, None).await?;
    start_session(&app, &id, &h, json!({ "ok": true })).await
}
pub async fn login(State(app): St, h: HeaderMap, Json(j): Json<Value>) -> Result<Response, Fail> {
    let (email, password) = (text(&j, "email", 200).to_lowercase(), j["password"].as_str().unwrap_or(""));
    app.limit(format!("login {}", identity::mailbox(&email)), 8.0, 4.0)?;
    app.limit(format!("login-ip {}", app.ip(&h)), 60.0, 60.0)?;
    if app.set.supabase.is_some() { match identity::login(&app, &h, &email, password).await? {
        identity::Known::Person(id) => return start_session(&app, &id, &h, json!({ "ok": true })).await,
        identity::Known::OtherWay(ways) => return Ok(identity::other_way(403, ways)),
        identity::Known::Nobody => {}
    } }
    // Accounts that Supabase does not know: all of them on a server without it, and on one with it those from before.
    let row: Option<(String, String, bool)> = sqlx::query_as("SELECT id, pass, paused IS NOT NULL FROM users WHERE mailbox(email) = $1 AND auth_id IS NULL ORDER BY lower(email) = $2 DESC, created LIMIT 1").bind(identity::mailbox(&email)).bind(&email).fetch_optional(&app.db).await?;
    let paused = row.as_ref().is_some_and(|r| r.2);
    let (id, pass) = row.map(|r| (r.0, r.1)).unzip();
    if !right_password(password.to_string(), pass).await { return fail(403, "That email and password do not match."); }
    if paused { return fail(403, "This account is paused. Ask whoever runs this server."); }
    start_session(&app, &id.unwrap(), &h, json!({ "ok": true })).await
}
/// Asked again before big steps.
pub async fn knows_password(app: &App, user: &str, password: &str) -> Result<bool, Fail> {
    app.limit(format!("password {user}"), 8.0, 4.0)?;
    let (pass, auth_id, email): (String, Option<String>, String) = sqlx::query_as("SELECT pass, auth_id, email FROM users WHERE id = $1").bind(user).fetch_one(&app.db).await?;
    match auth_id { Some(a) if app.set.supabase.is_some() => identity::knows(app, &a, &email, password).await, _ => Ok(right_password(password.into(), Some(pass)).await) }
}
async fn set_password(app: &App, user: &str, new: &str) -> Result<(), Fail> {
    let auth_id: Option<String> = sqlx::query_scalar("SELECT auth_id FROM users WHERE id = $1").bind(user).fetch_one(&app.db).await?;
    if let (Some(a), true) = (auth_id, app.set.supabase.is_some()) { return identity::new_password(app, &a, new).await; }
    let pass = hash_password(new.into()).await?; run!(&app.db, "UPDATE users SET pass = $2 WHERE id = $1", user, pass); Ok(())
}
pub async fn logout(State(app): St, who: Caller) -> Out { run!(&app.db, "DELETE FROM sessions WHERE id = $1", who.session); Ok(Json(json!({ "ok": true }))) }

pub async fn me(State(app): St, who: Caller) -> Out {
    let scope = who.token.as_ref().and_then(|t| t.project.clone());
    let orgs = rows!(&app.db, "SELECT to_jsonb(x) FROM (SELECT o.id, o.slug, o.name, m.role, o.person = $1 IS TRUE own, held_out(o.id, $1) held, (SELECT count(*) FROM org_members WHERE org_id = o.id) people FROM orgs o JOIN org_members m ON m.org_id = o.id WHERE m.user_id = $1 AND $2::text IS NULL ORDER BY o.name) x", &who.user, &scope);
    let projects = rows!(&app.db, "SELECT to_jsonb(x) FROM (SELECT p.id, p.slug, p.name, p.about, p.head, p.paused, coalesce(p.mcp->>'mode', 'all') \"mode\", p.freezes, o.slug org, CASE WHEN o2.role IN ('owner','admin') THEN 'admin' ELSE m.role END role, (SELECT at FROM versions v WHERE v.project_id = p.id AND v.number = p.head) \"updatedAt\", (SELECT count(*) FROM requests r WHERE r.project_id = p.id AND r.state = 'pending' AND (r.assignee = $1 OR (r.assignee IS NULL AND r.requester <> $1))) waiting, (SELECT count(*) FROM project_members WHERE project_id = p.id) people
        FROM projects p JOIN orgs o ON o.id = p.org_id JOIN users u ON u.id = $1 LEFT JOIN org_members o2 ON o2.org_id = o.id AND o2.user_id = u.id LEFT JOIN project_members m ON m.project_id = p.id AND m.user_id = u.id WHERE (o2.user_id IS NOT NULL OR u.robot) AND (m.role IS NOT NULL OR o2.role IN ('owner','admin')) AND ($2::text IS NULL OR p.id = $2) ORDER BY 10 DESC NULLS LAST, p.name) x", &who.user, &scope);
    let (email, boss, confirmed): (String, bool, bool) = sqlx::query_as("SELECT email, super, auth_id IS NOT NULL FROM users WHERE id = $1").bind(&who.user).fetch_one(&app.db).await?;
    let username: Option<String> = sqlx::query_scalar("SELECT slug FROM orgs WHERE person = $1").bind(&who.user).fetch_optional(&app.db).await?;
    let ways = if who.person && app.set.supabase.is_some() { Some(identity::ways_for(&app, &who.user).await?) } else { None };
    let invitations = if who.person { crate::invites::mine(&app, &who.user).await? } else { vec![] };
    let d = app.dials.read().unwrap().clone();
    Ok(Json(json!({ "invitations": invitations, "confirmed": confirmed, "ways": ways, "super": boss && who.person, "server": { "message": d.message, "building": d.building, "address": app.set.public_url, "share": if app.set.desktop && !app.set.share_mark.is_empty() { json!({ "url": app.set.share_url, "print": app.set.share_mark.trim_start_matches("#cert=") }) } else { Value::Null } }, "username": username, "id": who.user, "name": who.name, "email": if who.person { Some(email) } else { None }, "person": who.person, "device": who.token.as_ref().map(|t| &t.id), "orgs": orgs, "projects": projects })))
}
pub async fn update_me(State(app): St, who: Caller, Json(j): Json<Value>) -> Out {
    who.person()?;
    if let Some(new) = j["newPassword"].as_str() {
        if !knows_password(&app, &who.user, j["password"].as_str().unwrap_or("")).await? { return fail(403, "Your current password is not right."); }
        set_password(&app, &who.user, new).await?;
        run!(&app.db, "DELETE FROM sessions WHERE user_id = $1 AND id <> $2", &who.user, &who.session);
        let email: String = sqlx::query_scalar("SELECT email FROM users WHERE id = $1").bind(&who.user).fetch_one(&app.db).await?; identity::password_changed(&app, &email);
    }
    let name = text(&j, "name", 60);
    if !name.is_empty() { run!(&app.db, "UPDATE users SET name = $2 WHERE id = $1", &who.user, &name); run!(&app.db, "UPDATE orgs SET name = $2 WHERE person = $1", &who.user, &name); }
    Ok(Json(json!({ "ok": true })))
}
pub async fn my_access(State(app): St, who: Caller) -> Out {
    who.person()?;
    let sessions = rows!(&app.db, "SELECT to_jsonb(x) FROM (SELECT id, agent, created, seen, id = $2 current FROM sessions WHERE user_id = $1 AND expires > now_ms() ORDER BY seen DESC) x", &who.user, &who.session);
    let tokens = rows!(&app.db, "SELECT to_jsonb(x) FROM (SELECT t.id, t.kind, t.name, t.scopes, t.created, t.used, coalesce(t.refresh_until, t.expires) expires, p.name project, t.every, CASE WHEN t.kind = 'account' THEN ARRAY(SELECT q.id FROM org_members m JOIN projects q ON q.org_id = m.org_id WHERE m.user_id = t.user_id AND token_reaches(t, q.id)) END reaches FROM tokens t LEFT JOIN projects p ON p.id = t.project_id WHERE t.user_id = $1 AND t.kind <> 'crew' ORDER BY t.used DESC NULLS LAST) x", &who.user);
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
    let new = j["password"].as_str().unwrap_or("");
    if !(10..=500).contains(&new.chars().count()) { return fail(400, "Use at least 10 characters for the password."); }
    let user: Option<String> = sqlx::query_scalar("DELETE FROM reset_links WHERE hash = $1 AND expires > $2 RETURNING user_id").bind(sha(j["code"].as_str().unwrap_or(""))).bind(now()).fetch_optional(&app.db).await?;
    let Some(user) = user else { return fail(403, "This link was already used or has expired. Ask for a new one.") };
    set_password(&app, &user, new).await?;
    run!(&app.db, "UPDATE users SET ways = array_append(ways, 'password') WHERE id = $1 AND NOT 'password' = ANY(ways)", &user);
    // Whoever had the old password loses every sign-in and token.
    run!(&app.db, "DELETE FROM sessions WHERE user_id = $1", &user);
    run!(&app.db, "DELETE FROM tokens WHERE user_id = $1", &user);
    start_session(&app, &user, &h, json!({ "ok": true })).await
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

// ---- the desktop app: the person signs in with their own browser, because Google does not allow it inside another program ----
/// The browser asks for this after the person said yes. The app gave the challenge, and only who knows its secret can use the pass.
pub async fn pass_make(State(app): St, who: Caller, Json(j): Json<Value>) -> Out {
    who.person()?;
    app.limit(format!("pass {}", who.user), 10.0, 5.0)?;
    let challenge = text(&j, "challenge", 100);
    if challenge.len() != 64 || !challenge.chars().all(|c| c.is_ascii_hexdigit()) { return fail(400, "Start this in the Counterpart app."); }
    let pass = random(24);
    run!(&app.db, "DELETE FROM app_passes WHERE expires < now_ms()");
    run!(&app.db, "INSERT INTO app_passes (hash, challenge, user_id, expires) VALUES ($1, $2, $3, $4)", sha(&pass), challenge.to_lowercase(), &who.user, now() + 120_000);
    Ok(Json(json!({ "pass": pass })))
}
/// The app turns the pass into a sign-in of its own. A wrong try uses it up too.
pub async fn pass_use(State(app): St, h: HeaderMap, Json(j): Json<Value>) -> Result<Response, Fail> {
    app.limit(format!("pass-use {}", app.ip(&h)), 20.0, 10.0)?;
    if h.get("x-counterpart").is_none() { return fail(403, "This call must come from the Counterpart app."); }
    let user: Option<(String, bool)> = sqlx::query_as("WITH used AS (DELETE FROM app_passes WHERE hash = $1 RETURNING challenge, user_id, expires) SELECT u.id, used.challenge = $2 FROM used JOIN users u ON u.id = used.user_id WHERE used.expires > now_ms() AND u.paused IS NULL").bind(sha(j["pass"].as_str().unwrap_or(""))).bind(sha(j["secret"].as_str().unwrap_or(""))).fetch_optional(&app.db).await?;
    let Some((user, true)) = user else { return fail(403, "This sign-in was already used, or took too long. Start it again in the app.") };
    // The browser that gave the pass is signed in already, with both steps.
    open(&app, &user, &h, json!({ "ok": true })).await
}
