//! A person takes their data with them, or deletes their account. An admin who removes somebody uses the same code.
use crate::{auth, base::*, identity, mail, rows, run, second};
use axum::{Json, extract::State, http::{HeaderValue, header::{CACHE_CONTROL, CONTENT_DISPOSITION, CONTENT_TYPE, SET_COOKIE}}, response::{IntoResponse, Response}};
use serde_json::{Map, Value, json};

/// How fresh a sign-in has to be when there is neither a password nor a phone to ask for.
const FRESH_MS: i64 = 15 * 60_000;

/// What stands in the way. Teams and projects that others need do not disappear, or stay without anybody who can manage them.
const ALONE: &str = "SELECT o.name FROM orgs o JOIN org_members m ON m.org_id = o.id AND m.user_id = $1 AND m.role = 'owner' WHERE o.person IS NULL AND EXISTS (SELECT 1 FROM org_members x WHERE x.org_id = o.id AND x.user_id <> $1) AND NOT EXISTS (SELECT 1 FROM org_members x WHERE x.org_id = o.id AND x.user_id <> $1 AND x.role = 'owner') ORDER BY 1";
const GUESTS: &str = "SELECT DISTINCT p.name FROM orgs o JOIN projects p ON p.org_id = o.id JOIN project_members m ON m.project_id = p.id JOIN users u ON u.id = m.user_id WHERE o.person = $1 AND u.id <> $1 AND NOT u.robot ORDER BY 1";
/// Their own space, and teams without anybody else.
const THEIRS: &str = "(o.person IS NOT DISTINCT FROM $1 OR (EXISTS (SELECT 1 FROM org_members m WHERE m.org_id = o.id AND m.user_id = $1) AND NOT EXISTS (SELECT 1 FROM org_members m WHERE m.org_id = o.id AND m.user_id <> $1)))";

/// Everything that says who this was goes. What they gave to a team stays with the team, without their name.
/// Returns their sign-ins at Supabase, which the caller ends last, so nothing is lost there when something here refuses.
pub async fn take(tx: &mut sqlx::PgConnection, id: &str) -> Result<Vec<String>, Fail> {
    let (email, auth_id): (String, Option<String>) = sqlx::query_as("SELECT email, auth_id FROM users WHERE id = $1 FOR UPDATE").bind(id).fetch_one(&mut *tx).await?;
    if let Some(team) = sqlx::query_scalar::<_, String>(ALONE).bind(id).fetch_optional(&mut *tx).await? { return fail(409, format!("This person is the only owner of the team \"{team}\". It needs another owner first.")); }
    if let Some(project) = sqlx::query_scalar::<_, String>(GUESTS).bind(id).fetch_optional(&mut *tx).await? { return fail(409, format!("Others work in this person's own project \"{project}\". Move or delete it first.")); }
    let mut logins: Vec<String> = sqlx::query_scalar("DELETE FROM other_logins WHERE user_id = $1 RETURNING auth_id").bind(id).fetch_all(&mut *tx).await?;
    sqlx::query(&format!("DELETE FROM orgs o WHERE {THEIRS}")).bind(id).execute(&mut *tx).await?;
    for table in ["org_members", "project_members", "tokens", "reset_links", "presence", "chats", "licence_orders", "second_steps", "half_ins", "app_passes", "push_devices", "news", "looks", "vault_folders", "sessions"] { sqlx::query(&format!("DELETE FROM {table} WHERE user_id = $1")).bind(id).execute(&mut *tx).await?; }
    run!(&mut *tx, "DELETE FROM invites WHERE email IS NOT NULL AND mailbox(email) = mailbox($1)", &email);
    run!(&mut *tx, "UPDATE users SET name = 'Someone who left', email = 'removed-' || id || '@removed.invalid', pass = '', auth_id = NULL, ways = NULL, news = '{}', paused = now_ms() WHERE id = $1", id);
    logins.extend(auth_id); Ok(logins)
}

/// Shown before somebody deletes their account: what goes, what stays, and what they have to settle first.
pub async fn plan(State(app): St, who: Caller) -> Out {
    who.person()?;
    let names = |sql: String| { let (db, id) = (app.db.clone(), who.user.clone()); async move { sqlx::query_scalar::<_, String>(&sql).bind(id).fetch_all(&db).await } };
    let goes = names(format!("SELECT p.name FROM projects p JOIN orgs o ON o.id = p.org_id WHERE {THEIRS} ORDER BY 1")).await?;
    let teams = names(format!("SELECT o.name FROM orgs o WHERE o.person IS NULL AND {THEIRS} ORDER BY 1")).await?;
    let stays = names(format!("SELECT o.name FROM orgs o JOIN org_members m ON m.org_id = o.id AND m.user_id = $1 WHERE NOT {THEIRS} ORDER BY 1")).await?;
    let paid: bool = sqlx::query_scalar(&format!("SELECT EXISTS (SELECT 1 FROM licences l JOIN orgs o ON o.id = l.org_id WHERE l.ended IS NULL AND (l.expires IS NULL OR l.expires > now_ms()) AND {THEIRS})")).bind(&who.user).fetch_one(&app.db).await?;
    let (email, runs): (String, bool) = sqlx::query_as("SELECT email, super FROM users WHERE id = $1").bind(&who.user).fetch_one(&app.db).await?;
    Ok(Json(json!({ "email": email, "runs": runs, "alone": names(ALONE.into()).await?, "guests": names(GUESTS.into()).await?, "projects": goes, "teams": teams, "stays": stays, "licence": paid, "password": second::has_password(&app, &who.user).await?, "code": second::on(&app, &who.user).await? })))
}
pub async fn leave(State(app): St, who: Caller, Json(j): Json<Value>) -> Result<Response, Fail> {
    who.person()?;
    let (email, name): (String, String) = sqlx::query_as("SELECT email, name FROM users WHERE id = $1").bind(&who.user).fetch_one(&app.db).await?;
    if !text(&j, "email", 200).eq_ignore_ascii_case(&email) { return fail(400, "Type your email address to confirm."); }
    // A browser that somebody left open must not be enough for this.
    let (password, code) = (second::has_password(&app, &who.user).await?, second::on(&app, &who.user).await?);
    if password && !auth::knows_password(&app, &who.user, j["password"].as_str().unwrap_or("")).await? { return fail(403, "That is not your password."); }
    if code && !second::proves(&app, &who.user, &text(&j, "code", 40)).await? { return fail(403, second::WRONG); }
    if !password && !code && !sqlx::query_scalar::<_, bool>("SELECT EXISTS (SELECT 1 FROM sessions WHERE id = $1 AND created > $2)").bind(&who.session).bind(now() - FRESH_MS).fetch_one(&app.db).await? { return fail(403, "To be sure that it is you: sign out, sign in again, and come back here within 15 minutes."); }
    let mut tx = app.db.begin().await?;
    // The same lock as in the control room, so that nobody becomes an admin or an only owner in this moment.
    run!(&mut *tx, "SELECT 1 FROM server_settings WHERE id = 1 FOR UPDATE");
    if sqlx::query_scalar::<_, bool>("SELECT super FROM users WHERE id = $1").bind(&who.user).fetch_one(&mut *tx).await? { return fail(409, "You run this server. Make somebody else its admin in the control room, and take it away from yourself. Then you can go."); }
    let logins = take(&mut tx, &who.user).await.map_err(|Fail(c, m)| Fail(c, m.replace("This person is", "You are").replace("this person's own project", "your own project")))?;
    run!(&mut *tx, "INSERT INTO admin_log (actor, action, detail) VALUES ('The person', 'person.left', $1)", &who.user);
    announce(&mut *tx, "server", "settings").await?;
    for a in &logins { identity::forget(&app, a).await?; }
    tx.commit().await?;
    mail::send(&app, mail::Letter { to: email, subject: "Your account was deleted".into(), title: "Your account was deleted".into(), lines: vec![format!("Goodbye, {}. Your Counterpart account and everything in your own space are gone.", mail::named(&name)), "What you gave to teams is still there for them, without your name. Copies for emergencies disappear within seven days.".into()], button: None, small: "This is the last email from us about this account.".into() });
    let mut r = Json(json!({ "ok": true })).into_response();
    r.headers_mut().insert(SET_COOKIE, HeaderValue::from_str(&format!("{}=; Path=/; HttpOnly; SameSite=Lax; Max-Age=0{}", cookie_name(app.set.secure), if app.set.secure { "; Secure" } else { "" })).unwrap());
    Ok(r)
}

/// Each part of the file, and how it is found. Only what is about this person or comes from them. Keys and passwords are not in it.
const PARTS: [(&str, &str); 19] = [
    ("account", "SELECT id, name, email, to_timestamp(created / 1000.0) created, ways, news FROM users WHERE id = $1"),
    ("teams", "SELECT o.name, o.slug, m.role, to_timestamp(m.joined / 1000.0) joined FROM org_members m JOIN orgs o ON o.id = m.org_id WHERE m.user_id = $1 ORDER BY m.joined"),
    ("projects", "SELECT p.name, o.slug team, p.slug, m.role, m.area, to_timestamp(m.joined / 1000.0) joined FROM project_members m JOIN projects p ON p.id = m.project_id JOIN orgs o ON o.id = p.org_id WHERE m.user_id = $1 ORDER BY m.joined"),
    ("browsers", "SELECT agent, to_timestamp(created / 1000.0) signed_in, to_timestamp(seen / 1000.0) last_used FROM sessions WHERE user_id = $1 ORDER BY created"),
    ("computers_and_tokens", "SELECT kind, name, to_timestamp(created / 1000.0) created, to_timestamp(used / 1000.0) last_used FROM tokens WHERE user_id = $1 ORDER BY created"),
    ("push_devices", "SELECT name, to_timestamp(created / 1000.0) created FROM push_devices WHERE user_id = $1 ORDER BY created"),
    ("requests", "SELECT p.name project, r.number, r.title, r.need, r.state, to_timestamp(r.created / 1000.0) created FROM requests r JOIN projects p ON p.id = r.project_id WHERE r.requester = $1 ORDER BY r.created"),
    ("goals", "SELECT p.name project, g.number, g.title, g.need, g.state, to_timestamp(g.created / 1000.0) created FROM goals g JOIN projects p ON p.id = g.project_id WHERE g.creator = $1 ORDER BY g.created"),
    ("notes", "SELECT p.name project, n.number, n.kind, n.title, n.body, to_timestamp(n.created / 1000.0) created FROM notes n JOIN projects p ON p.id = n.project_id WHERE n.author = $1 ORDER BY n.created"),
    ("older_notes", "SELECT p.name project, n.note, n.edition, n.title, n.body, to_timestamp(n.at / 1000.0) written FROM note_editions n JOIN projects p ON p.id = n.project_id WHERE n.author = $1 ORDER BY n.at"),
    ("proposed_decisions", "SELECT p.name project, n.note, n.title, n.body, to_timestamp(n.at / 1000.0) written FROM note_proposals n JOIN projects p ON p.id = n.project_id WHERE n.author = $1 ORDER BY n.at"),
    ("messages", "SELECT p.name project, m.body, to_timestamp(m.at / 1000.0) written FROM messages m JOIN projects p ON p.id = m.project_id WHERE m.author = $1 ORDER BY m.at"),
    ("sheet_rows", "SELECT p.name project, s.title sheet, r.n, r.cells, to_timestamp(r.created / 1000.0) created FROM sheet_rows r JOIN sheets s ON s.project_id = r.project_id AND s.number = r.sheet JOIN projects p ON p.id = r.project_id WHERE r.author = $1 ORDER BY r.created"),
    ("shared_versions", "SELECT p.name project, v.number, v.message, to_timestamp(v.at / 1000.0) shared FROM versions v JOIN projects p ON p.id = v.project_id WHERE v.author = $1 ORDER BY v.at"),
    ("files", "SELECT p.name project, a.path, a.size, to_timestamp(a.at / 1000.0) added FROM attachments a JOIN projects p ON p.id = a.project_id WHERE a.author = $1 ORDER BY a.at"),
    ("conversations", "SELECT p.name project, c.title, c.agent, to_timestamp(c.started / 1000.0) started, (SELECT coalesce(jsonb_agg(jsonb_build_object('who', l.who, 'text', l.text, 'at', to_timestamp(l.at / 1000.0)) ORDER BY l.n), '[]') FROM chat_lines l WHERE l.project_id = c.project_id AND l.chat = c.number) lines FROM chats c JOIN projects p ON p.id = c.project_id WHERE c.user_id = $1 ORDER BY c.started"),
    ("orders", "SELECT o.name team, l.seats, l.note, l.state, to_timestamp(l.at / 1000.0) ordered FROM licence_orders l JOIN orgs o ON o.id = l.org_id WHERE l.user_id = $1 ORDER BY l.at"),
    ("news", "SELECT p.name project, n.title, to_timestamp(n.at / 1000.0) at FROM news n JOIN projects p ON p.id = n.project_id WHERE n.user_id = $1 ORDER BY n.at"),
    ("history", "SELECT to_timestamp(a.at / 1000.0) at, o.name team, p.name project, a.action, a.detail FROM audit a JOIN orgs o ON o.id = a.org_id LEFT JOIN projects p ON p.id = a.project_id WHERE a.actor = $1 ORDER BY a.at"),
];
pub async fn data(State(app): St, who: Caller) -> Result<Response, Fail> {
    who.person()?;
    app.limit(format!("my data {}", who.user), 3.0, 0.1)?;
    let mut all = Map::new();
    all.insert("about".into(), json!(format!("What {} keeps about you and what you wrote there. Code and whole projects are not in this file: take them from each project, or from the folder on your computer.", app.set.public_url)));
    for (part, sql) in PARTS { let list = rows!(&app.db, &format!("SELECT to_jsonb(x) FROM ({sql}) x"), &who.user); all.insert(part.into(), if part == "account" { list.into_iter().next().unwrap_or_default() } else { json!(list) }); }
    Ok(([(CONTENT_TYPE, "application/json"), (CONTENT_DISPOSITION, "attachment; filename=\"counterpart-my-data.json\""), (CACHE_CONTROL, "no-store")], serde_json::to_string_pretty(&Value::Object(all)).unwrap()).into_response())
}
