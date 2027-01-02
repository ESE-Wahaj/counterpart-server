//! What people and their agents said while they worked, found again by person, agent, file, version or word.
//! A chat belongs to its person. It is private until they share it, and deleting it really deletes it.
use crate::{base::*, one, rows, run};
use axum::{Json, extract::{Path, Query, State}};
use serde_json::{Value, json};
use std::collections::HashMap;

const LINE: usize = 20_000;
const LINES: i32 = 20_000;

/// Which versions a chat led to: the first version its person shared after the agent changed a file, that contains this file.
/// A chat that an agent saved itself is written down after the work, so there the version just before counts first.
/// Worked out from what was really shared, not from what the agent said it did.
const LED: &str = "SELECT DISTINCT v.number FROM chat_lines l CROSS JOIN LATERAL (SELECT v.number FROM versions v JOIN changes g ON g.project_id = v.project_id AND g.version = v.number AND g.path = l.file WHERE v.project_id = l.project_id AND v.author = c.user_id AND (v.at >= l.at OR (starts_with(c.source, 'mcp ') AND v.at > l.at - 86400000)) ORDER BY starts_with(c.source, 'mcp ') AND v.at > l.at, abs(v.at - l.at) LIMIT 1) v WHERE l.project_id = c.project_id AND l.chat = c.number AND l.file IS NOT NULL";
const MINE: &str = "c.project_id = $1 AND (c.shared OR c.user_id = $2)";

async fn on(app: &App, p: &str) -> Result<(), Fail> {
    let on: bool = sqlx::query_scalar("SELECT chats FROM projects WHERE id = $1").bind(p).fetch_one(&app.db).await?;
    if on { Ok(()) } else { fail(409, "An admin of this project switched conversations off.") }
}
/// Adds what is new. The computer has already taken out keys and passwords; the server looks for keys once more.
pub async fn add(State(app): St, who: Caller, Path(p): Path<String>, Json(j): Json<Value>) -> Out {
    enter(&app, &who, &p, Role::Read, "notes").await?.open()?;
    if who.machine() { return fail(403, "A test computer writes only notes and test results."); }
    app.limit(format!("chat {} {p}", who.user), 240.0, 240.0)?;
    on(&app, &p).await?;
    let (source, agent) = (text(&j, "source", 120), text(&j, "agent", 60));
    let lines = j["lines"].as_array().cloned().unwrap_or_default();
    if source.is_empty() || agent.is_empty() || lines.is_empty() { return fail(400, "A conversation needs an agent, a name of its own and at least one line."); }
    if lines.len() > 500 { return fail(413, "Send at most 500 lines at a time."); }
    let from = j["from"].as_i64().unwrap_or(0) as i32;
    let mut tx = app.db.begin().await?;
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1, 0))").bind(format!("chat {p} {} {source}", who.user)).execute(&mut *tx).await?;
    let old: Option<(i32, i32)> = sqlx::query_as("SELECT number, lines FROM chats WHERE project_id = $1 AND user_id = $2 AND source = $3").bind(&p).bind(&who.user).bind(&source).fetch_optional(&mut *tx).await?;
    let have = old.map_or(0, |o| o.1);
    // Sent twice after a lost connection, or a gap: the computer hears how far it is and goes on from there.
    if from != have { return Ok(Json(json!({ "lines": have, "number": old.map(|o| o.0) }))); }
    if have + lines.len() as i32 > LINES { return fail(413, "This conversation is too long to keep. Start a new one."); }
    let used: i64 = sqlx::query_scalar("SELECT p.bytes + coalesce((SELECT sum(bytes) FROM chats WHERE project_id = p.id), 0)::bigint FROM projects p WHERE id = $1").bind(&p).fetch_one(&mut *tx).await?;
    // The two clocks may differ, and the times are compared with the server's own later.
    let off = j["now"].as_i64().map_or(0, |t| now() - t);
    let clean: Vec<(String, i64, String, Option<String>)> = lines.iter().filter_map(|l| {
        let kind = l["who"].as_str().filter(|w| ["person", "agent", "step"].contains(w))?;
        let words = crate::code::hide_keys(&text(l, "text", LINE)); if words.is_empty() { return None; }
        Some((kind.into(), l["at"].as_i64().map_or_else(now, |t| (t + off).clamp(0, now())), words, l["file"].as_str().filter(|f| !f.is_empty() && f.len() < 500 && !f.contains('\0')).map(Into::into)))
    }).collect();
    if clean.len() != lines.len() { return fail(400, "Every line needs who said it and what."); }
    let size: i64 = clean.iter().map(|c| c.2.len() as i64).sum();
    app.room_for(used, size)?;
    let (first, last) = (clean.iter().map(|c| c.1).min().unwrap_or_else(now), clean.iter().map(|c| c.1).max().unwrap_or_else(now));
    let title = crate::code::hide_keys(&text(&j, "title", 160)).replace(['\n', '\r'], " ");
    let number = match old {
        Some((n, _)) => { run!(&mut *tx, "UPDATE chats SET lines = lines + $3, updated = greatest(updated, $4), bytes = bytes + $5 WHERE project_id = $1 AND number = $2", &p, n, clean.len() as i32, last, size); n }
        None => {
            let n: i32 = sqlx::query_scalar("UPDATE projects SET next_chat = next_chat + 1 WHERE id = $1 RETURNING next_chat - 1").bind(&p).fetch_one(&mut *tx).await?;
            run!(&mut *tx, "INSERT INTO chats (project_id, number, user_id, agent, source, title, shared, started, updated, lines, bytes) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11)", &p, n, &who.user, &agent, &source, if title.is_empty() { "Conversation" } else { &title }, j["shared"] == true, first, last, clean.len() as i32, size); n
        }
    };
    let (mut a, mut b, mut c, mut d) = (vec![], vec![], vec![], vec![]);
    for (k, t, w, f) in clean { a.push(k); b.push(t); c.push(w); d.push(f); }
    run!(&mut *tx, "INSERT INTO chat_lines (project_id, chat, n, who, at, text, file) SELECT $1, $2, $3 + (o - 1)::int, w, t, x, f FROM unnest($4::text[], $5::bigint[], $6::text[], $7::text[]) WITH ORDINALITY AS u(w, t, x, f, o)", &p, number, have, a, b, &c, d);
    announce(&mut *tx, &p, "chats").await?;
    tx.commit().await?;
    Ok(Json(json!({ "number": number, "lines": have + c.len() as i32 })))
}
pub async fn list(State(app): St, who: Caller, Path(p): Path<String>, Query(q): Query<HashMap<String, String>>) -> Out {
    enter(&app, &who, &p, Role::Read, "notes").await?;
    let get = |k: &str| q.get(k).map(|s| s.trim()).filter(|s| !s.is_empty() && !s.contains('\0'));
    let version: Option<i32> = get("version").and_then(|v| v.parse().ok());
    let v = rows!(&app.db, &format!("SELECT to_jsonb(x) FROM (SELECT c.number, c.title, c.agent, c.shared, c.started, c.updated, c.lines, u.id person, u.name author, c.user_id = $2 mine,
        coalesce((SELECT jsonb_agg(n ORDER BY n DESC) FROM ({LED} ORDER BY 1 DESC LIMIT 5) s(n)), '[]') versions, (SELECT count(DISTINCT file) FROM chat_lines l WHERE l.project_id = $1 AND l.chat = c.number AND file IS NOT NULL) files,
        CASE WHEN $6::text IS NULL THEN NULL ELSE (SELECT ts_headline('simple', left(l.text, 4000), plainto_tsquery('simple', $6), 'StartSel=\u{ab}, StopSel=\u{bb}, MaxWords=24, MinWords=8') FROM chat_lines l WHERE l.project_id = $1 AND l.chat = c.number AND l.words @@ plainto_tsquery('simple', $6) ORDER BY (l.who = 'step'), l.n LIMIT 1) END found
        FROM chats c JOIN users u ON u.id = c.user_id WHERE {MINE} AND ($3::text IS NULL OR c.user_id = $3) AND ($4::text IS NULL OR c.agent = $4) AND ($5::text IS NULL OR EXISTS (SELECT 1 FROM chat_lines l WHERE l.project_id = $1 AND l.chat = c.number AND l.file = $5))
        AND ($6::text IS NULL OR c.title ILIKE '%' || replace(replace(replace($6, '\\', '\\\\'), '%', '\\%'), '_', '\\_') || '%' OR EXISTS (SELECT 1 FROM chat_lines l WHERE l.project_id = $1 AND l.chat = c.number AND l.words @@ plainto_tsquery('simple', $6)))
        AND ($7::int IS NULL OR $7 IN ({LED})) AND ($8::bigint IS NULL OR c.updated < $8) ORDER BY c.updated DESC LIMIT 50) x"),
        &p, who.own(), get("person"), get("agent"), get("file"), get("q"), version, get("before").and_then(|v| v.parse::<i64>().ok()));
    let about = one!(&app.db, &format!("SELECT jsonb_build_object('on', (SELECT chats FROM projects WHERE id = $1), 'days', (SELECT chat_days FROM projects WHERE id = $1), 'agents', coalesce(jsonb_agg(DISTINCT c.agent), '[]'), 'people', coalesce(jsonb_agg(DISTINCT jsonb_build_object('id', u.id, 'name', u.name)), '[]')) FROM chats c JOIN users u ON u.id = c.user_id WHERE {MINE}"), &p, &who.user);
    Ok(Json(json!({ "chats": v, "about": about })))
}
pub async fn show(State(app): St, who: Caller, Path((p, n)): Path<(String, i32)>, Query(q): Query<HashMap<String, String>>) -> Out {
    enter(&app, &who, &p, Role::Read, "notes").await?;
    let from: i32 = q.get("from").and_then(|v| v.parse().ok()).unwrap_or(0);
    let v = one!(&app.db, &format!("SELECT to_jsonb(x) FROM (SELECT c.number, c.title, c.agent, c.shared, c.started, c.updated, c.lines, u.id person, u.name author, c.user_id = $2 mine,
        coalesce((SELECT jsonb_agg(jsonb_build_object('version', v.number, 'at', v.at, 'message', v.message, 'checks', v.checks, 'request', v.request, 'pull', (SELECT pull FROM requests r WHERE r.project_id = $1 AND r.number = v.request)) ORDER BY v.number) FROM versions v WHERE v.project_id = $1 AND v.number IN ({LED})), '[]') versions,
        coalesce((SELECT jsonb_agg(f ORDER BY f) FROM (SELECT DISTINCT file f FROM chat_lines l WHERE l.project_id = $1 AND l.chat = c.number AND file IS NOT NULL LIMIT 200) s), '[]') files,
        coalesce((SELECT jsonb_agg(jsonb_build_object('number', r.number, 'title', r.title, 'state', r.state) ORDER BY r.number) FROM requests r WHERE r.project_id = $1 AND r.number IN (SELECT (m[1])::int FROM chat_lines l, regexp_matches(l.text, '#([0-9]{{1,7}})\\M', 'g') m WHERE l.project_id = $1 AND l.chat = c.number)), '[]') requests,
        coalesce((SELECT jsonb_agg(jsonb_build_object('n', l.n, 'who', l.who, 'at', l.at, 'text', l.text, 'file', l.file) ORDER BY l.n) FROM (SELECT * FROM chat_lines WHERE project_id = $1 AND chat = c.number AND n >= $4 ORDER BY n LIMIT 400) l), '[]') said
        FROM chats c JOIN users u ON u.id = c.user_id WHERE {MINE} AND c.number = $3) x"), &p, who.own(), n, from);
    // The same answer for "missing" and "not shared", so nobody learns that a private conversation exists.
    match v { Some(v) => Ok(Json(v)), None => fail(404, "No such conversation, or it is not shared.") }
}
/// Rename, share, or stop sharing. Only its own person can, not even an admin.
pub async fn change(State(app): St, who: Caller, Path((p, n)): Path<(String, i32)>, Json(j): Json<Value>) -> Out {
    who.person()?;
    enter(&app, &who, &p, Role::Read, "notes").await?;
    let title = text(&j, "title", 160);
    if run!(&app.db, "UPDATE chats SET shared = coalesce($4, shared), title = CASE WHEN $5 = '' THEN title ELSE $5 END WHERE project_id = $1 AND number = $2 AND user_id = $3", &p, n, &who.user, j["shared"].as_bool(), title) == 0 { return fail(404, "Only the person who had this conversation can change it."); }
    announce(&app.db, &p, "chats").await?;
    Ok(Json(json!({ "ok": true })))
}
/// The person deletes it for good. An admin can take a shared one away.
pub async fn delete(State(app): St, who: Caller, Path((p, n)): Path<(String, i32)>) -> Out {
    who.person()?;
    let room = enter(&app, &who, &p, Role::Read, "notes").await?;
    if run!(&app.db, "DELETE FROM chats WHERE project_id = $1 AND number = $2 AND (user_id = $3 OR (shared AND $4))", &p, n, &who.user, room.role >= Role::Admin) == 0 { return fail(404, "No such conversation of yours."); }
    announce(&app.db, &p, "chats").await?;
    Ok(Json(json!({ "ok": true })))
}
pub async fn settings(State(app): St, who: Caller, Path(p): Path<String>, Json(j): Json<Value>) -> Out {
    who.person()?;
    let room = enter(&app, &who, &p, Role::Admin, "notes").await?;
    let days = j["days"].as_i64().unwrap_or(365);
    if ![30, 90, 365, 0].contains(&days) { return fail(400, "Keep them for 30, 90 or 365 days, or 0 for ever."); }
    run!(&app.db, "UPDATE projects SET chats = $2, chat_days = $3 WHERE id = $1", &p, j["on"].as_bool().unwrap_or(true), days as i32);
    audit(&app.db, &room.org, Some(&p), &who.user, "chats.settings", &format!("{}, {}", if j["on"] == false { "off" } else { "on" }, if days == 0 { "kept for ever".into() } else { format!("kept {days} days") })).await?;
    announce(&app.db, &p, "chats").await?;
    Ok(Json(json!({ "ok": true })))
}
/// Once a minute: conversations past their time go away.
pub async fn forget_old(db: &sqlx::PgPool) -> Result<(), sqlx::Error> {
    sqlx::query("DELETE FROM chats c USING projects p WHERE p.id = c.project_id AND p.chat_days > 0 AND c.updated < now_ms() - p.chat_days * 86400000::bigint").execute(db).await.map(|_| ())
}
