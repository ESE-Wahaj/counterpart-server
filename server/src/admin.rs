//! The control room. One person, or a few, run this server and answer for it.
//! It shows who, how much and whether it works. It never shows code, notes or secrets: for that an admin has to join, and the team sees it.
use crate::{auth, base::*, one, rows, run};
use axum::{Json, extract::{FromRequestParts, Path, Query, State}, http::request::Parts, response::{Sse, sse::{Event, KeepAlive}}};
use futures_util::{Stream, StreamExt};
use serde_json::{Value, json};
use std::{collections::HashMap, convert::Infallible, sync::LazyLock, time::{Duration, Instant}};
use tokio::sync::broadcast;

pub static STARTED: LazyLock<i64> = LazyLock::new(now);
/// The size of the database. PostgreSQL adds up every file on the disk for it, which can take seconds, so nobody waits for it.
static SIZE: std::sync::atomic::AtomicI64 = std::sync::atomic::AtomicI64::new(0);
pub async fn measure(db: sqlx::PgPool) {
    loop {
        if let Ok(n) = sqlx::query_scalar("SELECT pg_database_size(current_database())").fetch_one(&db).await { SIZE.store(n, std::sync::atomic::Ordering::Relaxed); }
        tokio::time::sleep(std::time::Duration::from_secs(900)).await;
    }
}

/// A server admin in a signed-in browser. A token can never be one, so no AI agent can reach this.
pub struct Boss(pub Caller);
/// The makers' own admin portal, a program next to this one. It has checked its person itself, with a password and a code, and says who it is.
const PORTAL: &str = "The server's admin";
fn portal(h: &axum::http::HeaderMap) -> Option<Result<Boss, Fail>> {
    use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
    let given = h.get("x-portal-key")?;
    static KEY: LazyLock<Option<String>> = LazyLock::new(|| std::env::var("PORTAL_KEY").ok().map(|k| k.trim().to_string()).filter(|k| k.len() >= 32));
    // Whatever came through the proxy came from outside, and this door is only for the program next to this one.
    let good = !h.contains_key("x-forwarded-for") && KEY.as_ref().is_some_and(|k| sha(k) == sha(given.to_str().unwrap_or("")));
    let name = h.get("x-portal-who").and_then(|v| URL_SAFE_NO_PAD.decode(v.as_bytes()).ok()).and_then(|b| String::from_utf8(b).ok()).map(|n| n.chars().filter(|c| !c.is_control()).take(60).collect::<String>()).filter(|n| !n.trim().is_empty());
    Some(match (good, name) { (true, Some(n)) => Ok(Boss(Caller { user: PORTAL.into(), name: format!("{n} (portal)"), person: true, session: String::new(), token: None })), _ => fail(403, "Only an admin of this server can open this.") })
}
impl FromRequestParts<App> for Boss {
    type Rejection = Fail;
    async fn from_request_parts(p: &mut Parts, app: &App) -> Result<Self, Fail> {
        if let Some(b) = portal(&p.headers) { return b; }
        let who = Caller::from_request_parts(p, app).await?;
        who.person()?;
        let is: bool = sqlx::query_scalar("SELECT super FROM users WHERE id = $1").bind(&who.user).fetch_one(&app.db).await?;
        if is { Ok(Boss(who)) } else { fail(403, "Only an admin of this server can open this.") }
    }
}
pub async fn log<'e>(db: impl sqlx::PgExecutor<'e>, who: &Caller, action: &str, detail: &str) -> Result<(), sqlx::Error> {
    sqlx::query("INSERT INTO admin_log (actor, action, detail) VALUES ($1, $2, $3)").bind(&who.name).bind(action).bind(detail).execute(db).await.map(|_| ())
}
/// Reads the settings that can change while the server runs.
pub async fn load(app: &App) -> Result<(), Fail> {
    let (signup, mb, each, building, message): (Option<bool>, Option<i32>, Option<i32>, bool, String) = sqlx::query_as("SELECT open_signup, project_mb, projects_each, building, message FROM server_settings WHERE id = 1").fetch_one(&app.db).await?;
    *app.dials.write().unwrap() = Dials { open_signup: signup.unwrap_or(app.set.open_signup), project_bytes: mb.map_or(app.set.project_bytes, |m| m as i64 * 1_000_000), projects_each: each.map_or(app.set.projects_each, i64::from), building, message };
    Ok(())
}

pub async fn overview(State(app): St, _: Boss) -> Out {
    let t = Instant::now();
    run!(&app.db, "SELECT 1");
    let answer = t.elapsed().as_micros() as f64 / 1000.0;
    let totals = one!(&app.db, "SELECT jsonb_build_object(
        'people', (SELECT count(*) FROM users WHERE NOT robot), 'newPeople', (SELECT count(*) FROM users WHERE NOT robot AND created > now_ms() - 604800000), 'pausedPeople', (SELECT count(*) FROM users WHERE paused IS NOT NULL),
        'online', (SELECT count(DISTINCT p.user_id) FROM presence p JOIN users u ON u.id = p.user_id WHERE p.seen > now_ms() - 75000 AND NOT u.robot), 'agents', (SELECT count(DISTINCT p.project_id) FROM presence p JOIN users u ON u.id = p.user_id WHERE p.seen > now_ms() - 75000 AND u.robot),
        'orgs', (SELECT count(*) FROM orgs), 'projects', (SELECT count(*) FROM projects), 'versions', (SELECT coalesce(sum(head), 0) FROM projects), 'bytes', (SELECT coalesce(sum(bytes), 0) FROM projects),
        'working', (SELECT count(*) FROM requests WHERE state = 'accepted'), 'asked', (SELECT count(*) FROM requests), 'waiting', (SELECT count(*) FROM requests WHERE state IN ('pending','review','question')), 'building', (SELECT count(*) FROM requests WHERE state = 'building') + (SELECT count(*) FROM goals WHERE state = 'planning' AND attempt IS NOT NULL),
        'promises', (SELECT count(*) FROM promises WHERE state = 'active'), 'stopped', (SELECT count(*) FROM catches),
        'spent', (SELECT coalesce(sum(spent), 0)::float8 FROM requests) + (SELECT coalesce(sum(spent), 0)::float8 FROM goals))").unwrap_or(Value::Null);
    let days = rows!(&app.db, "SELECT to_jsonb(x) FROM (SELECT d AS day, (SELECT count(*) FROM versions WHERE at >= d * 86400000 AND at < (d + 1) * 86400000) versions, (SELECT count(*) FROM requests WHERE created >= d * 86400000 AND created < (d + 1) * 86400000) requests,
        (SELECT coalesce(sum(spent), 0)::float8 FROM requests WHERE created >= d * 86400000 AND created < (d + 1) * 86400000) + (SELECT coalesce(sum(spent), 0)::float8 FROM goals WHERE created >= d * 86400000 AND created < (d + 1) * 86400000) spent
        FROM generate_series(now_ms() / 86400000 - 29, now_ms() / 86400000) d ORDER BY d) x");
    let d = app.dials.read().unwrap().clone();
    let mut care = rows!(&app.db, "SELECT to_jsonb(x) FROM (
        SELECT 'github' kind, p.id project, p.name, g.detail FROM github g JOIN projects p ON p.id = g.project_id WHERE g.state = 'error'
        UNION ALL SELECT 'storage', id, name, round(bytes * 100.0 / $1)::text FROM projects WHERE bytes > $1 * 0.8
        UNION ALL SELECT 'agent', p.id, p.name, count(*)::text FROM requests r JOIN projects p ON p.id = r.project_id JOIN agents a ON a.project_id = p.id AND a.user_id = r.assignee WHERE r.state = 'approved' AND r.updated < now_ms() - 300000 AND p.paused IS NULL AND NOT EXISTS (SELECT 1 FROM presence s WHERE s.project_id = p.id AND s.user_id = a.user_id AND s.seen > now_ms() - 75000) GROUP BY p.id, p.name
        UNION ALL SELECT 'failed', p.id, p.name, count(*)::text FROM requests r JOIN projects p ON p.id = r.project_id WHERE r.state = 'failed' AND r.updated > now_ms() - 86400000 GROUP BY p.id, p.name
        UNION ALL SELECT 'paused', id, name, paused FROM projects WHERE paused IS NOT NULL LIMIT 50) x", d.project_bytes);
    let admins: i64 = sqlx::query_scalar("SELECT count(*) FROM users WHERE super AND paused IS NULL").fetch_one(&app.db).await?;
    if !d.building { care.insert(0, json!({ "kind": "building" })); }
    if admins < 2 { care.push(json!({ "kind": "alone" })); }
    if app.set.key.is_none() { care.push(json!({ "kind": "key" })); }
    if !app.set.secure { care.push(json!({ "kind": "http", "detail": app.set.public_url })); }
    let base = one!(&app.db, "SELECT jsonb_build_object('bytes', $1::int8, 'version', split_part(current_setting('server_version'), ' ', 1), 'connections', (SELECT count(*) FROM pg_stat_activity WHERE datname = current_database()), 'most', current_setting('max_connections')::int)", SIZE.load(std::sync::atomic::Ordering::Relaxed)).unwrap_or(Value::Null);
    Ok(Json(json!({ "totals": totals, "days": days, "care": care, "server": { "version": env!("CARGO_PKG_VERSION"), "started": *STARTED, "now": now(), "answerMs": answer, "database": base, "address": app.set.public_url, "sells": cfg!(feature = "sell") },
        "settings": { "openSignup": d.open_signup, "projectMb": d.project_bytes / 1_000_000, "projectsEach": d.projects_each, "serverMb": app.set.server_bytes / 1_000_000, "building": d.building, "message": d.message } })))
}
pub async fn people(State(app): St, _: Boss, Query(q): Query<HashMap<String, String>>) -> Out {
    let find = like(q.get("q"));
    Ok(Json(json!(rows!(&app.db, "SELECT to_jsonb(x) FROM (SELECT u.id, u.name, u.email, u.super, u.paused, u.created, EXISTS (SELECT 1 FROM second_steps s WHERE s.user_id = u.id AND s.since IS NOT NULL) AS \"second\", greatest((SELECT max(seen) FROM sessions WHERE user_id = u.id), (SELECT max(used) FROM tokens WHERE user_id = u.id)) seen, EXISTS (SELECT 1 FROM presence WHERE user_id = u.id AND seen > now_ms() - 75000) online,
        (SELECT count(*) FROM sessions WHERE user_id = u.id) browsers, (SELECT count(*) FROM tokens WHERE user_id = u.id) tokens, (SELECT coalesce(jsonb_agg(o.name ORDER BY o.name), '[]') FROM org_members m JOIN orgs o ON o.id = m.org_id WHERE m.user_id = u.id) orgs, (SELECT count(*) FROM requests WHERE requester = u.id) asked, (SELECT count(*) FROM versions WHERE author = u.id) shared
        FROM users u WHERE NOT u.robot AND (u.name ILIKE $1 OR u.email ILIKE $1) ORDER BY u.super DESC, 8 DESC NULLS LAST LIMIT 200) x", find))))
}
/// People who began to sign up and never confirmed their address.
pub async fn waiting(State(app): St, _: Boss) -> Out { Ok(Json(json!(crate::identity::unfinished(&app).await?))) }
pub async fn projects(State(app): St, _: Boss, Query(q): Query<HashMap<String, String>>) -> Out {
    let (find, room) = (like(q.get("q")), app.dials.read().unwrap().project_bytes);
    Ok(Json(json!(rows!(&app.db, "SELECT to_jsonb(x) FROM (SELECT p.id, p.name, p.slug, o.slug org, o.name \"orgName\", p.paused, p.head versions, p.bytes, $2::int8 room, p.created, (SELECT at FROM versions v WHERE v.project_id = p.id AND v.number = p.head) \"updatedAt\", (SELECT count(*) FROM project_members m JOIN users u ON u.id = m.user_id WHERE m.project_id = p.id AND NOT u.robot) people,
        (SELECT count(*) FROM requests WHERE project_id = p.id AND state = 'accepted') working, (SELECT count(*) FROM requests WHERE project_id = p.id) asked, (SELECT coalesce(sum(spent), 0)::float8 FROM requests WHERE project_id = p.id) + (SELECT coalesce(sum(spent), 0)::float8 FROM goals WHERE project_id = p.id) spent,
        (SELECT state FROM github WHERE project_id = p.id) github, (SELECT coalesce(max(s.seen) > now_ms() - 75000, false) FROM agents a LEFT JOIN presence s ON s.project_id = p.id AND s.user_id = a.user_id WHERE a.project_id = p.id GROUP BY a.project_id) agent
        FROM projects p JOIN orgs o ON o.id = p.org_id WHERE p.name ILIKE $1 OR o.name ILIKE $1 ORDER BY 11 DESC NULLS LAST, p.created DESC LIMIT 200) x", find, room))))
}
/// Every team with its people and its licence. No code, and nothing that was written in it.
pub async fn teams(State(app): St, _: Boss, Query(q): Query<HashMap<String, String>>) -> Out {
    let find = like(q.get("q"));
    Ok(Json(json!(rows!(&app.db, "SELECT to_jsonb(x) FROM (SELECT o.id, o.slug, o.name, o.person IS NOT NULL person, o.created, CASE WHEN o.support_until > now_ms() THEN o.support_until END support, (SELECT count(*) FROM projects WHERE org_id = o.id) projects, (SELECT coalesce(sum(bytes), 0)::bigint FROM projects WHERE org_id = o.id) bytes,
        (SELECT jsonb_agg(jsonb_build_object('id', u.id, 'name', u.name, 'email', u.email, 'role', m.role, 'visitor', m.visitor) ORDER BY m.role = 'owner' DESC, m.joined) FROM org_members m JOIN users u ON u.id = m.user_id WHERE m.org_id = o.id) people,
        (SELECT count(*) FROM org_members WHERE org_id = o.id AND NOT visitor) taken, greatest(4, (SELECT max(seats) FROM licences l WHERE l.org_id = o.id AND l.ended IS NULL AND (l.expires IS NULL OR l.expires > now_ms() - 2592000000))) seats
        FROM orgs o WHERE o.name ILIKE $1 OR o.slug ILIKE $1 OR EXISTS (SELECT 1 FROM org_members m JOIN users u ON u.id = m.user_id WHERE m.org_id = o.id AND (u.name ILIKE $1 OR u.email ILIKE $1)) ORDER BY o.created DESC LIMIT 200) x", find))))
}
/// Titles only. What was asked in detail stays with the team.
pub async fn work(State(app): St, _: Boss) -> Out {
    Ok(Json(json!(rows!(&app.db, "SELECT to_jsonb(x) FROM (SELECT * FROM (
        SELECT 'request' kind, r.project_id project, p.name \"projectName\", r.number id, r.title, r.state, u.name \"from\", b.name \"to\", r.spent::float8 spent, r.updated, (SELECT l.steps -> -1 ->> 'kind' FROM live l WHERE l.project_id = r.project_id AND l.kind = 'request' AND l.number = r.number AND l.at > now_ms() - 120000) doing FROM requests r JOIN projects p ON p.id = r.project_id JOIN users u ON u.id = r.requester LEFT JOIN users b ON b.id = r.assignee
        UNION ALL SELECT 'goal', g.project_id, p.name, g.number, g.title, g.state, u.name, NULL, g.spent::float8, g.updated, NULL FROM goals g JOIN projects p ON p.id = g.project_id JOIN users u ON u.id = g.creator) w
        ORDER BY (state IN ('building','planning')) DESC, updated DESC LIMIT 100) x"))))
}
pub async fn history(State(app): St, _: Boss) -> Out {
    Ok(Json(json!(rows!(&app.db, "SELECT to_jsonb(x) FROM (SELECT * FROM (SELECT at, actor, action, detail, NULL place, true server FROM admin_log
        UNION ALL (SELECT a.at, coalesce(u.name, a.actor), a.action, CASE WHEN t.name IS NOT NULL THEN regexp_replace(a.detail, '^\\S+', t.name) ELSE a.detail END, coalesce(p.name, o.name), false FROM audit a JOIN orgs o ON o.id = a.org_id LEFT JOIN projects p ON p.id = a.project_id LEFT JOIN users u ON u.id = a.actor LEFT JOIN users t ON t.id = split_part(a.detail, ' ', 1) ORDER BY a.id DESC LIMIT 300)) l ORDER BY at DESC LIMIT 300) x"))))
}
fn like(q: Option<&String>) -> String { format!("%{}%", q.map(|s| s.trim().chars().take(80).collect::<String>()).unwrap_or_default().replace('\\', "\\\\").replace('%', "\\%").replace('_', "\\_")) }

/// Taking over an account or a team is a big step, so it needs the password again, not only an open browser.
async fn sure(app: &App, who: &Caller, j: &Value) -> Result<(), Fail> {
    if who.user == PORTAL { return Ok(()); } // the portal asked for its own password
    if auth::knows_password(app, &who.user, j["password"].as_str().unwrap_or("")).await? { Ok(()) } else { fail(403, "That is not your password. If you sign in with Google or GitHub, first set one with \"Forgot your password?\" on the sign-in page.") }
}
pub async fn act_person(State(app): St, Boss(who): Boss, Path((id, action)): Path<(String, String)>, Json(j): Json<Value>) -> Out {
    if ["promote", "demote", "reset", "remove", "second"].contains(&action.as_str()) { sure(&app, &who, &j).await?; }
    let mut tx = app.db.begin().await?;
    // One admin action at a time, so two admins cannot remove each other in the same moment.
    run!(&mut *tx, "SELECT 1 FROM server_settings WHERE id = 1 FOR UPDATE");
    let still: bool = who.user == PORTAL || sqlx::query_scalar::<_, bool>("SELECT super AND paused IS NULL FROM users WHERE id = $1").bind(&who.user).fetch_one(&mut *tx).await?;
    if !still { return fail(403, "Only an admin of this server can do this."); }
    let row: Option<(String, bool, bool)> = sqlx::query_as("SELECT name, super, paused IS NOT NULL FROM users WHERE id = $1 AND NOT robot").bind(&id).fetch_optional(&mut *tx).await?;
    let Some((name, boss, paused)) = row else { return fail(404, "No such person.") };
    if id == who.user && action != "signout" && action != "demote" { return fail(400, "You cannot do this to your own account."); }
    let mut out = json!({ "ok": true });
    let cut = "DELETE FROM sessions WHERE user_id = $1";
    match action.as_str() {
        "pause" => {
            if boss { return fail(409, "This person runs the server too. Take that away first."); }
            run!(&mut *tx, "UPDATE users SET paused = now_ms() WHERE id = $1", &id);
            run!(&mut *tx, cut, &id);
            run!(&mut *tx, "DELETE FROM presence WHERE user_id = $1", &id);
        }
        "resume" => { run!(&mut *tx, "UPDATE users SET paused = NULL WHERE id = $1", &id); }
        "signout" => { run!(&mut *tx, cut, &id); run!(&mut *tx, "DELETE FROM tokens WHERE user_id = $1", &id); }
        "reset" => {
            let code = random(24);
            run!(&mut *tx, "INSERT INTO reset_links VALUES ($1, $2, $3)", sha(&code), &id, now() + 3_600_000);
            out = json!({ "url": crate::teams::link_to(&app.set, &format!("/reset/{code}")) });
        }
        // For somebody who lost their phone and the spare codes. Their password still counts.
        "second" => {
            if run!(&mut *tx, "DELETE FROM second_steps WHERE user_id = $1", &id) == 0 { return fail(409, "This person does not use two-step sign-in."); }
            let email: String = sqlx::query_scalar("SELECT email FROM users WHERE id = $1").bind(&id).fetch_one(&mut *tx).await?;
            crate::identity::tell(&app, &email, "Two-step sign-in is off", "Whoever runs the Counterpart server turned off two-step sign-in for your account. You can turn it on again on your account page.".into());
        }
        "promote" => {
            if paused { return fail(409, "This account is paused."); }
            run!(&mut *tx, "UPDATE users SET super = true WHERE id = $1", &id);
        }
        "demote" => {
            let n: i64 = sqlx::query_scalar("SELECT count(*) FROM users WHERE super AND paused IS NULL").fetch_one(&mut *tx).await?;
            if boss && n < 2 { return fail(409, "Someone has to run this server. Make another person an admin first."); }
            run!(&mut *tx, "UPDATE users SET super = false WHERE id = $1", &id);
        }
        // Everything that says who this was goes. What they gave to a team stays with the team, without their name.
        "remove" => {
            if boss { return fail(409, "This person runs the server too. Take that away first."); }
            let (email, auth_id): (String, Option<String>) = sqlx::query_as("SELECT email, auth_id FROM users WHERE id = $1 FOR UPDATE").bind(&id).fetch_one(&mut *tx).await?;
            if !j["email"].as_str().is_some_and(|e| e.trim().eq_ignore_ascii_case(&email)) { return fail(400, "Type the person's email address to confirm."); }
            let alone: Option<String> = sqlx::query_scalar("SELECT o.name FROM orgs o JOIN org_members m ON m.org_id = o.id AND m.user_id = $1 AND m.role = 'owner' WHERE o.person IS NULL AND EXISTS (SELECT 1 FROM org_members x WHERE x.org_id = o.id AND x.user_id <> $1) AND NOT EXISTS (SELECT 1 FROM org_members x WHERE x.org_id = o.id AND x.user_id <> $1 AND x.role = 'owner') LIMIT 1").bind(&id).fetch_optional(&mut *tx).await?;
            if let Some(team) = alone { return fail(409, format!("This person is the only owner of the team \"{team}\". It needs another owner first.")); }
            let guests: Option<String> = sqlx::query_scalar("SELECT p.name FROM orgs o JOIN projects p ON p.org_id = o.id JOIN project_members m ON m.project_id = p.id JOIN users u ON u.id = m.user_id WHERE o.person = $1 AND u.id <> $1 AND NOT u.robot LIMIT 1").bind(&id).fetch_optional(&mut *tx).await?;
            if let Some(project) = guests { return fail(409, format!("Others work in this person's own project \"{project}\". Move or delete it first.")); }
            let others: Vec<String> = sqlx::query_scalar("DELETE FROM other_logins WHERE user_id = $1 RETURNING auth_id").bind(&id).fetch_all(&mut *tx).await?;
            run!(&mut *tx, "DELETE FROM orgs o WHERE o.person = $1 OR (EXISTS (SELECT 1 FROM org_members m WHERE m.org_id = o.id AND m.user_id = $1) AND NOT EXISTS (SELECT 1 FROM org_members m WHERE m.org_id = o.id AND m.user_id <> $1))", &id);
            for sql in ["DELETE FROM org_members WHERE user_id = $1", "DELETE FROM project_members WHERE user_id = $1", "DELETE FROM tokens WHERE user_id = $1", "DELETE FROM reset_links WHERE user_id = $1", "DELETE FROM presence WHERE user_id = $1", "DELETE FROM chats WHERE user_id = $1", "DELETE FROM second_steps WHERE user_id = $1", "DELETE FROM licence_orders WHERE user_id = $1", cut] { sqlx::query(sql).bind(&id).execute(&mut *tx).await?; }
            run!(&mut *tx, "DELETE FROM invites WHERE email IS NOT NULL AND mailbox(email) = mailbox($1)", &email);
            run!(&mut *tx, "UPDATE users SET name = 'Someone who left', email = 'removed-' || id || '@removed.invalid', pass = '', auth_id = NULL, ways = NULL, paused = now_ms() WHERE id = $1", &id);
            // Last, so nothing is lost there when something here refuses.
            for a in auth_id.iter().chain(&others) { crate::identity::forget(&app, a).await?; }
        }
        _ => return fail(404, "Unknown action."),
    }
    log(&mut *tx, &who, &format!("person.{action}"), if action == "remove" { &id } else { &name }).await?;
    changed(&mut *tx).await?;
    tx.commit().await?;
    Ok(Json(out))
}
/// Work goes back in the queue, so nothing is lost. The computer that was building hears it at its next sign of life.
const LET_GO: &str = "UPDATE requests SET state = 'approved', attempt = NULL, lease = NULL, updated = now_ms() WHERE state = 'building' AND ($1::text IS NULL OR project_id = $1)";
const LET_PLANS_GO: &str = "UPDATE goals SET attempt = NULL, lease = NULL WHERE state = 'planning' AND ($1::text IS NULL OR project_id = $1)";
pub async fn act_project(State(app): St, Boss(who): Boss, Path((p, action)): Path<(String, String)>, Json(j): Json<Value>) -> Out {
    if action == "enter" || action == "delete" { sure(&app, &who, &j).await?; }
    let mut tx = app.db.begin().await?;
    let row: Option<(String, String)> = sqlx::query_as("SELECT name, org_id FROM projects WHERE id = $1 FOR UPDATE").bind(&p).fetch_optional(&mut *tx).await?;
    let Some((name, org)) = row else { return fail(404, "No such project.") };
    let mut detail = name.clone();
    match action.as_str() {
        "pause" => {
            let why = text(&j, "reason", 200);
            if why.is_empty() { return fail(400, "Say why. The project's people see it."); }
            run!(&mut *tx, "UPDATE projects SET paused = $2 WHERE id = $1", &p, &why);
            run!(&mut *tx, LET_GO, &p);
            run!(&mut *tx, LET_PLANS_GO, &p);
            detail = format!("{name}: {why}");
        }
        "resume" => { run!(&mut *tx, "UPDATE projects SET paused = NULL WHERE id = $1", &p); }
        // Joining is the only way in to code and notes, and it leaves a mark the team can see.
        "enter" => {
            if who.user == PORTAL { return fail(403, "Nobody enters a project from the portal. Use the control room in the app, after the team has let you in."); }
            // A team's code is theirs. Running the server is no reason to read it, so an owner has to open the door first.
            let open: bool = sqlx::query_scalar("SELECT coalesce(o.support_until > now_ms(), false) OR EXISTS (SELECT 1 FROM org_members WHERE org_id = o.id AND user_id = $2) FROM orgs o WHERE o.id = $1").bind(&org).bind(&who.user).fetch_one(&mut *tx).await?;
            if !open { return fail(403, "This team has not let you in. One of its owners can, for a day: on the team's page, under Settings."); }
            run!(&mut *tx, "INSERT INTO org_members (org_id, user_id, role, visitor) VALUES ($1, $2, 'admin', true) ON CONFLICT (org_id, user_id) DO UPDATE SET role = CASE WHEN org_members.role = 'owner' THEN 'owner' ELSE 'admin' END", &org, &who.user); }
        "delete" => {
            if j["name"].as_str() != Some(name.as_str()) { return fail(400, "Type the project's name to confirm."); }
            run!(&mut *tx, "DELETE FROM projects WHERE id = $1", &p);
        }
        _ => return fail(404, "Unknown action."),
    }
    audit(&mut *tx, &org, if action == "delete" { None } else { Some(&p) }, &who.user, &format!("server.{action}"), &detail).await?;
    log(&mut *tx, &who, &format!("project.{action}"), &detail).await?;
    announce(&mut *tx, &p, "hello").await?;
    tx.commit().await?;
    Ok(Json(json!({ "ok": true })))
}
pub async fn stop(State(app): St, Boss(who): Boss, Path((p, kind, n)): Path<(String, String, i32)>) -> Out {
    let mut tx = app.db.begin().await?;
    let title: Option<String> = if kind == "goal" {
        run!(&mut *tx, "WITH r AS (UPDATE requests SET state = 'cancelled', attempt = NULL, lease = NULL, updated = now_ms() WHERE project_id = $1 AND goal = $2 AND state NOT IN ('accepted','declined','cancelled') RETURNING number) INSERT INTO request_events (project_id, request, actor, kind, text) SELECT $1, number, $3, 'cancelled', 'Stopped by the server''s admin, with its goal.' FROM r", &p, n, &who.user);
        sqlx::query_scalar("UPDATE goals SET state = 'cancelled', attempt = NULL, lease = NULL, updated = now_ms() WHERE project_id = $1 AND number = $2 AND state NOT IN ('done','cancelled') RETURNING title").bind(&p).bind(n).fetch_optional(&mut *tx).await?
    } else {
        let t = sqlx::query_scalar("UPDATE requests SET state = 'cancelled', attempt = NULL, lease = NULL, updated = now_ms() WHERE project_id = $1 AND number = $2 AND state NOT IN ('accepted','declined','cancelled') RETURNING title").bind(&p).bind(n).fetch_optional(&mut *tx).await?;
        if t.is_some() { crate::requests::log(&mut tx, &p, n, &who.user, "cancelled", "Stopped by the server's admin.").await?; crate::goals::settle(&mut tx, &p, n).await?; }
        t
    };
    let Some(title) = title else { return fail(409, "This is already finished.") };
    let org: String = sqlx::query_scalar("SELECT org_id FROM projects WHERE id = $1").bind(&p).fetch_one(&mut *tx).await?;
    audit(&mut *tx, &org, Some(&p), &who.user, "server.stop", &title).await?;
    log(&mut *tx, &who, "work.stop", &title).await?;
    announce(&mut *tx, &p, "requests").await?;
    announce(&mut *tx, &p, "goals").await?;
    tx.commit().await?;
    Ok(Json(json!({ "ok": true })))
}
pub async fn settings(State(app): St, Boss(who): Boss, Json(j): Json<Value>) -> Out {
    let mut tx = app.db.begin().await?;
    if let Some(v) = j["openSignup"].as_bool() { run!(&mut *tx, "UPDATE server_settings SET open_signup = $1", v); log(&mut *tx, &who, "settings.signup", if v { "Anyone can create an account" } else { "New accounts need an invite" }).await?; }
    if let Some(v) = j["projectMb"].as_i64() {
        if !(1..=1_000_000).contains(&v) { return fail(400, "Pick between 1 and 1,000,000 MB."); }
        run!(&mut *tx, "UPDATE server_settings SET project_mb = $1", v as i32); log(&mut *tx, &who, "settings.storage", &format!("{v} MB for each project")).await?;
    }
    if let Some(v) = j["projectsEach"].as_i64() {
        if !(0..=10_000).contains(&v) { return fail(400, "Pick between 0 and 10,000."); }
        run!(&mut *tx, "UPDATE server_settings SET projects_each = $1", v as i32); log(&mut *tx, &who, "settings.projects", &if v == 0 { "No limit on projects".into() } else { format!("{v} projects for each person") }).await?;
    }
    if j["pay"].is_string() { run!(&mut *tx, "UPDATE server_settings SET pay = $1", text(&j, "pay", 400)); log(&mut *tx, &who, "settings.pay", "").await?; }
    if j["message"].is_string() { let m = text(&j, "message", 240); run!(&mut *tx, "UPDATE server_settings SET message = $1", &m); log(&mut *tx, &who, "settings.message", if m.is_empty() { "Removed" } else { &m }).await?; }
    if let Some(v) = j["building"].as_bool() {
        run!(&mut *tx, "UPDATE server_settings SET building = $1", v);
        if !v { run!(&mut *tx, LET_GO, None::<String>); run!(&mut *tx, LET_PLANS_GO, None::<String>); }
        log(&mut *tx, &who, "settings.building", if v { "AI agents may build again" } else { "Stopped all AI building" }).await?;
    }
    changed(&mut *tx).await?;
    tx.commit().await?;
    load(&app).await?;
    Ok(Json(json!({ "ok": true })))
}
async fn changed<'e>(db: impl sqlx::PgExecutor<'e>) -> Result<(), sqlx::Error> { announce(db, "server", "settings").await }

/// Everything that happens on this server, as it happens: which project, and what kind of thing. Never content.
pub async fn events(State(app): St, _: Boss) -> Sse<impl Stream<Item = Result<Event, Infallible>>> {
    let rx = { let mut live = app.live.write().unwrap(); live.entry("*".into()).or_insert_with(|| broadcast::channel(256).0).subscribe() };
    let first = futures_util::stream::iter([Ok(Event::default().data("hello"))]);
    let rest = tokio_stream::wrappers::BroadcastStream::new(rx).map(|m| Ok(Event::default().data(m.unwrap_or_else(|_| "hello".into()))));
    let end = tokio::time::sleep(Duration::from_secs(600));
    Sse::new(first.chain(rest).take_until(end)).keep_alive(KeepAlive::new().interval(Duration::from_secs(20)))
}
