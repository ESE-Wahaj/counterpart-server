//! What a test computer needs besides runs: whether it is ready, logins for test accounts, the shared scripts, pictures of failures, and runs that start by themselves.
use crate::{base::*, code, mail, outside, rows, run, testing::{self, Order, PLACES, Target}, timing, vault};
use axum::{Json, body::Bytes, extract::{Path, Query, State}, http::{StatusCode, header}, response::{IntoResponse, Response}};
use regex::Regex;
use serde_json::{Value, json};
use std::{collections::{BTreeMap, HashMap}, sync::LazyLock};

fn bad<T>(m: impl Into<String>) -> Result<T, Fail> { Err(Fail(StatusCode::BAD_REQUEST, m.into())) }
/// Calls that only the test computer itself may make.
async fn machine(app: &App, who: &Caller, p: &str) -> Result<String, Fail> {
    if !who.machine() { return fail(403, "Only a test computer can do this."); }
    enter(app, who, p, Role::Write, "tests").await?;
    match sqlx::query_scalar("SELECT id FROM testers WHERE project_id = $1 AND user_id = $2").bind(p).bind(&who.user).fetch_optional(&app.db).await? { Some(id) => Ok(id), None => fail(404, "That test computer was removed.") }
}

// ---- which parts were tested ----
#[derive(Default)]
pub struct Areas(BTreeMap<(String, String), (String, [i32; 3])>);
/// `areas`: names, or { area, role, passed, failed, blocked }.
pub fn areas(j: &Value) -> Result<Areas, Fail> {
    let mut out = Areas::default();
    let all = j["areas"].as_array().map_or(&[][..], |a| a);
    if all.len() > 300 { return bad("Send at most 300 areas."); }
    for a in all {
        let name = a.as_str().map_or_else(|| text(a, "area", 80), |s| s.trim().chars().take(80).collect());
        if name.is_empty() { return bad("Each of the areas needs a name."); }
        let n = |k: &str| a[k].as_i64().unwrap_or(0).clamp(0, 1_000_000) as i32;
        out.0.insert((name.to_lowercase(), if a.is_object() { text(a, "role", 60) } else { String::new() }), (name, if a.is_object() { [n("passed"), n("failed"), n("blocked")] } else { [0; 3] }));
    }
    Ok(out)
}
impl Areas {
    pub fn is_empty(&self) -> bool { self.0.is_empty() }
    pub fn add(&mut self, area: &str, role: &str, result: &str, n: i32) { let e = self.0.entry((area.to_lowercase(), role.into())).or_insert_with(|| (area.into(), [0; 3])); e.1[match result { "passed" => 0, "failed" => 1, _ => 2 }] += n; }
    /// A problem in an area nobody counted still says that somebody was there. Where the computer counted by role, its own numbers stand.
    pub fn saw(&mut self, area: &str, blocked: bool) {
        if area.is_empty() || self.0.iter().any(|((a, role), (_, n))| *a == area.to_lowercase() && (!role.is_empty() || n[if blocked { 2 } else { 1 }] > 0)) { return; }
        self.add(area, "", if blocked { "blocked" } else { "failed" }, 1);
    }
    pub async fn keep(self, tx: &mut sqlx::PgConnection, p: &str, run: i32) -> Result<(), Fail> {
        for ((_, role), (area, n)) in self.0.into_iter().take(400) { run!(&mut *tx, "INSERT INTO test_areas (project_id, run, area, role, passed, failed, blocked) VALUES ($1, $2, $3, $4, $5, $6, $7) ON CONFLICT DO NOTHING", p, run, area, role, n[0], n[1], n[2]); }
        Ok(())
    }
}
/// Every part of the app, as every role: how its last test ended, and when it last passed. Parts that only have test cases are there too, as never tested.
pub async fn coverage(db: &sqlx::PgPool, p: &str) -> Result<Vec<Value>, Fail> {
    Ok(rows!(db, "WITH a AS (SELECT lower(a.area) k, a.area, a.role, a.run, r.place, r.target_version version, r.finished at, CASE WHEN a.failed > 0 THEN 'failed' WHEN a.blocked > 0 AND a.passed = 0 THEN 'blocked' ELSE 'passed' END result FROM test_areas a JOIN test_runs r ON r.project_id = $1 AND r.number = a.run AND r.state = 'done' AND r.lane = '' WHERE a.project_id = $1 AND r.finished > now_ms() - 15552000000),
        l AS (SELECT DISTINCT ON (k, role) * FROM a ORDER BY k, role, at DESC), g AS (SELECT DISTINCT ON (k, role) * FROM a WHERE result = 'passed' ORDER BY k, role, at DESC)
        SELECT to_jsonb(x) FROM (SELECT l.area, l.role, l.result, l.run, l.place target, l.at, g.run \"passedRun\", g.place \"passedPlace\", g.version \"passedVersion\", g.at \"passedAt\" FROM l LEFT JOIN g ON g.k = l.k AND g.role = l.role
            UNION ALL SELECT DISTINCT ON (lower(c.area)) c.area, '', 'never', NULL, NULL, NULL, NULL, NULL, NULL, NULL FROM (SELECT trim(r.cells->>'c2') area FROM sheet_rows r JOIN sheets s ON s.project_id = $1 AND s.number = r.sheet AND s.kind = 'cases' WHERE r.project_id = $1) c WHERE coalesce(c.area, '') <> '' AND NOT EXISTS (SELECT 1 FROM l WHERE l.k = lower(c.area))) x ORDER BY lower(x.area), x.role LIMIT 400", p))
}

// ---- is it ready? ----
/// Why this computer cannot test that place now, if it said so itself.
pub fn unfit(ready: &Value, place: &str) -> Option<String> {
    if ready["error"].as_str().is_some_and(|e| !e.is_empty()) { return ready["error"].as_str().map(|e| format!("its check failed. {e}")); }
    if ready["browser"] == false { return Some("no browser works there.".into()); }
    if ready["unattended"] == false { return Some("its agent stops to ask for approvals, so nobody would answer it.".into()); }
    if !place.is_empty() {
        if ready["accounts"].as_array().is_some_and(|a| !a.iter().any(|x| x.as_str().is_some_and(|x| x.eq_ignore_ascii_case(place)))) { return Some(format!("it has no test accounts for {place}.")); }
        let until = match &ready["login_valid_until"] { Value::Object(o) => o.get(place).and_then(|v| v.as_i64()), v => v.as_i64() };
        if until.is_some_and(|u| u < now()) { return Some(format!("the login for {place} has expired.")); }
    }
    None
}
/// The computer says what it can do. Only the few things we know are kept.
pub async fn ready(State(app): St, who: Caller, Path(p): Path<String>, Json(j): Json<Value>) -> Out {
    let id = machine(&app, &who, &p).await?;
    let c = &j["capabilities"];
    let mut v = json!({});
    for k in ["browser", "unattended"] { if let Some(b) = c[k].as_bool() { v[k] = json!(b); } }
    if let Some(a) = c["accounts"].as_array() { v["accounts"] = json!(a.iter().filter_map(|x| x.as_str()).map(|x| x.trim().to_lowercase()).filter(|x| !x.is_empty() && x.len() <= 40).take(20).collect::<Vec<_>>()); }
    match &c["login_valid_until"] { Value::Number(n) => v["login_valid_until"] = json!(n), Value::Object(o) => v["login_valid_until"] = Value::Object(o.iter().filter(|(k, v)| k.len() <= 40 && v.is_i64()).take(20).map(|(k, v)| (k.to_lowercase(), v.clone())).collect()), _ => {} }
    let e = code::hide_keys(&text(&j, "error", 300)); if !e.is_empty() { v["error"] = json!(e); }
    run!(&app.db, "UPDATE testers SET ready = $2, ready_at = now_ms() WHERE id = $1", &id, &v);
    announce(&app.db, &p, "tests").await?;
    let problems: Vec<Value> = if let Some(w) = unfit(&v, "") { vec![json!({ "place": null, "why": w })] } else { PLACES.iter().filter(|x| **x != "preview").filter_map(|x| unfit(&v, x).map(|w| json!({ "place": x, "why": w }))).collect() };
    Ok(Json(json!({ "capabilities": v, "problems": problems })))
}

// ---- logins for test accounts ----
/// The computer's own lock. Whatever is locked with it, only that computer can open. A new lock makes the old values useless, so they go.
pub async fn lock(State(app): St, who: Caller, Path(p): Path<String>, Json(j): Json<Value>) -> Out {
    let id = machine(&app, &who, &p).await?; let key = text(&j, "publicKey", 200);
    if key.len() < 50 || !key.bytes().all(|b| b.is_ascii_alphanumeric() || b"+/=".contains(&b)) { return bad("That is not a public key."); }
    let t = &who.token.as_ref().unwrap().id;
    let was: Option<String> = sqlx::query_scalar("SELECT public_key FROM tokens WHERE id = $1").bind(t).fetch_one(&app.db).await?;
    if was.as_deref() == Some(&key) { return Ok(Json(json!({ "ok": true }))); }
    let mut tx = app.db.begin().await?;
    run!(&mut *tx, "UPDATE tokens SET public_key = $2 WHERE id = $1", t, &key);
    let gone = run!(&mut *tx, "DELETE FROM tester_secrets WHERE tester = $1", &id);
    announce(&mut *tx, &p, "tests").await?;
    tx.commit().await?;
    Ok(Json(json!({ "ok": true, "logins_to_give_again": gone })))
}
/// What this computer may open, for the run it is about to start.
pub async fn logins(State(app): St, who: Caller, Path(p): Path<String>) -> Out {
    let id = machine(&app, &who, &p).await?;
    Ok(Json(json!(rows!(&app.db, "SELECT jsonb_build_object('name', name, 'sealed', value) FROM tester_secrets WHERE tester = $1 ORDER BY name", &id))))
}
/// A person, or their own computer, gives a value. It arrives locked, so this server never sees it. Agents that connect by address cannot do this.
pub async fn give(State(app): St, who: Caller, Path((p, id)): Path<(String, String)>, Json(j): Json<Value>) -> Out {
    static NAME: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[A-Z][A-Z0-9_]{0,99}$").unwrap());
    if !who.person && who.token.as_ref().is_none_or(|t| t.kind != "device") { return fail(403, "Only a person can give a login to a test computer."); }
    let room = enter(&app, &who, &p, Role::Write, "secrets").await?;
    let ((user, computer), name) = (testing::mine(&app, &p, &id).await?, text(&j, "name", 100));
    if !NAME.is_match(&name) { return bad("Name it like STAGING_LOGIN: capital letters, digits and _."); }
    let mut tx = app.db.begin().await?;
    let what = if j["sealed"].is_null() {
        if run!(&mut *tx, "DELETE FROM tester_secrets WHERE tester = $1 AND name = $2 AND (set_by = $3 OR $4)", &id, &name, &who.user, room.role == Role::Admin && who.person) == 0 { return fail(403, "Only the person who gave it, or a project admin, can take it away."); }
        "tester.login.taken"
    } else {
        let v = text(&j, "sealed", 200_001); let lock = text(&j, "publicKey", 200);
        if v.is_empty() || v.len() > 200_000 { return bad("That value is empty or too long."); }
        let now: Option<String> = sqlx::query_scalar("SELECT max(public_key) FROM tokens WHERE project_id = $1 AND user_id = $2").bind(&p).bind(&user).fetch_one(&mut *tx).await?;
        // Locked for a computer that has another lock by now, it could never be opened.
        if now.as_deref() != Some(&lock) { return fail(409, if now.is_none() { "This test computer has not shown its lock yet. Start counterpart tester on it once." } else { "The test computer has a new lock. Try again." }); }
        if sqlx::query_scalar::<_, i64>("SELECT count(*) FROM tester_secrets WHERE tester = $1 AND name <> $2").bind(&id).bind(&name).fetch_one(&mut *tx).await? >= 50 { return fail(409, "A test computer can hold 50 logins."); }
        run!(&mut *tx, "INSERT INTO tester_secrets (tester, project_id, name, value, set_by) VALUES ($1, $2, $3, $4, $5) ON CONFLICT (tester, name) DO UPDATE SET value = excluded.value, set_by = excluded.set_by, at = now_ms()", &id, &p, &name, &v, &who.user);
        "tester.login.given"
    };
    audit(&mut *tx, &room.org, Some(&p), &who.user, what, &format!("{name}, {computer}")).await?;
    announce(&mut *tx, &p, "tests").await?;
    tx.commit().await?;
    Ok(Json(json!({ "ok": true })))
}

// ---- pictures and logs of failures ----
pub async fn keeps_files(db: &sqlx::PgPool, p: &str) -> Result<bool, Fail> { Ok(sqlx::query_scalar("SELECT coalesce(tests->>'files', 'true') <> 'false' FROM projects WHERE id = $1").bind(p).fetch_one(db).await?) }
/// What a file is, from its first bytes. A name proves nothing.
fn kind_of(name: &str, b: &[u8]) -> Option<&'static str> {
    if b.starts_with(b"\x89PNG\r\n\x1a\n") { return Some("image/png"); }
    if b.starts_with(&[0xff, 0xd8, 0xff]) { return Some("image/jpeg"); }
    if b.starts_with(b"GIF8") { return Some("image/gif"); }
    if b.len() > 12 && b.starts_with(b"RIFF") && &b[8..12] == b"WEBP" { return Some("image/webp"); }
    (["txt", "log", "json", "md", "xml"].contains(&name.rsplit('.').next().unwrap_or("").to_lowercase().as_str()) && std::str::from_utf8(b).is_ok_and(|t| !t.contains('\0'))).then_some("text/plain")
}
pub async fn put_file(State(app): St, who: Caller, Path((p, n)): Path<(String, i32)>, Query(q): Query<HashMap<String, String>>, body: Bytes) -> Out {
    machine(&app, &who, &p).await?;
    app.limit(format!("file {}", who.user), 60.0, 60.0)?;
    if !keeps_files(&app.db, &p).await? { return fail(403, "This project keeps no files of test runs."); }
    if body.len() > 2_000_000 { return fail(413, "A file can be 2 MB."); }
    let name: String = q.get("name").map_or("", |s| s.as_str()).rsplit(['/', '\\']).next().unwrap_or("").chars().filter(|c| !c.is_control() && !"\"<>|:*?".contains(*c)).take(100).collect();
    if name.is_empty() || body.is_empty() { return bad("The file needs a name and must not be empty."); }
    let Some(kind) = kind_of(&name, &body) else { return fail(415, "Send pictures (png, jpg, gif, webp) or text (txt, log, json, md, xml).") };
    // In a log a key may stand anywhere. In a picture we cannot look, so the guide says what to keep out of it.
    let data = if kind == "text/plain" { code::hide_keys(std::str::from_utf8(&body).unwrap()).into_bytes() } else { body.to_vec() };
    let spot = q.get("problem").map_or("", |s| s.as_str());
    let mut tx = app.db.begin().await?;
    let used: i64 = sqlx::query_scalar("SELECT bytes FROM projects WHERE id = $1 FOR UPDATE").bind(&p).fetch_one(&mut *tx).await?;
    app.room_for(used, data.len() as i64)?;
    // To one of its own runs, and only while the run is news.
    let problem: Option<i32> = sqlx::query_scalar("SELECT q.place FROM test_problems q JOIN test_runs r ON r.project_id = $1 AND r.number = q.run WHERE q.project_id = $1 AND q.run = $2 AND r.computer = $3 AND r.state = 'done' AND r.finished > now_ms() - 86400000 AND (q.place::text = $4 OR q.key = lower($4)) ORDER BY q.place::text = $4 DESC LIMIT 1").bind(&p).bind(n).bind(&who.user).bind(spot).fetch_optional(&mut *tx).await?;
    let Some(problem) = problem else { return fail(404, format!("Test run {n} of this computer has no problem \"{spot}\", or it is older than a day.")) };
    if sqlx::query_scalar::<_, i64>("SELECT count(*) FROM test_files WHERE project_id = $1 AND run = $2").bind(&p).bind(n).fetch_one(&mut *tx).await? >= 20 { return fail(409, "A run can have 20 files."); }
    let id = new_id();
    run!(&mut *tx, "INSERT INTO test_files (id, project_id, run, problem, name, kind, size, data) VALUES ($1, $2, $3, $4, $5, $6, $7, $8)", &id, &p, n, problem, &name, kind, data.len() as i32, &data);
    run!(&mut *tx, "UPDATE projects SET bytes = bytes + $2 WHERE id = $1", &p, data.len() as i64);
    announce(&mut *tx, &p, "tests").await?;
    tx.commit().await?;
    Ok(Json(json!({ "id": id })))
}
pub async fn file(State(app): St, who: Caller, Path((p, id)): Path<(String, String)>) -> Result<Response, Fail> {
    enter(&app, &who, &p, Role::Read, who.reads()).await?;
    let row: Option<(String, String, Vec<u8>)> = sqlx::query_as("SELECT name, kind, data FROM test_files WHERE project_id = $1 AND id = $2").bind(&p).bind(&id).fetch_optional(&app.db).await?;
    let Some((name, kind, data)) = row else { return fail(404, "This file is gone. Files of test runs are kept for 30 days.") };
    let plain: String = name.chars().map(|c| if c.is_ascii() && !c.is_control() && !"\"\\".contains(c) { c } else { '_' }).collect();
    Ok(([(header::CONTENT_TYPE, if kind == "text/plain" { "text/plain; charset=utf-8".to_string() } else { kind }), (header::X_CONTENT_TYPE_OPTIONS, "nosniff".into()), (header::CACHE_CONTROL, "private, max-age=300".into()), (header::CONTENT_DISPOSITION, format!("inline; filename=\"{plain}\""))], data).into_response())
}
/// What the project wants from its test runs: files kept, issues opened.
pub async fn settings(State(app): St, who: Caller, Path(p): Path<String>, Json(j): Json<Value>) -> Out {
    who.person()?;
    let room = enter(&app, &who, &p, Role::Admin, "").await?;
    if j["issues"] == true { crate::github::may_open_issues(&app, &p).await?; }
    let mut to = json!({}); for k in ["files", "issues"] { if let Some(b) = j[k].as_bool() { to[k] = json!(b); } }
    run!(&app.db, "UPDATE projects SET tests = tests || $2 WHERE id = $1", &p, &to);
    audit(&app.db, &room.org, Some(&p), &who.user, "tests.settings", &to.to_string()).await?;
    announce(&app.db, &p, "tests").await?;
    if j["files"] == false {
        // Switched off means gone, not only hidden.
        let mut tx = app.db.begin().await?;
        let freed: i64 = sqlx::query_scalar("WITH d AS (DELETE FROM test_files WHERE project_id = $1 RETURNING size) SELECT coalesce(sum(size), 0)::bigint FROM d").bind(&p).fetch_one(&mut *tx).await?;
        run!(&mut *tx, "UPDATE projects SET bytes = greatest(0, bytes - $2) WHERE id = $1", &p, freed);
        tx.commit().await?;
    }
    if j["issues"] == true { crate::github::issues_soon(&app, &p); }
    Ok(Json(json!({ "ok": true })))
}

// ---- the shared scripts ----
pub async fn kits(db: &sqlx::PgPool, p: &str) -> Result<Vec<Value>, Fail> {
    Ok(rows!(db, "SELECT to_jsonb(x) FROM (SELECT k.version, k.state, k.files, k.size, k.with_app \"withApp\", k.created, u.name \"by\", d.name \"decidedBy\" FROM test_kits k JOIN users u ON u.id = k.by_user LEFT JOIN users d ON d.id = k.decided_by WHERE k.project_id = $1 ORDER BY k.version DESC LIMIT 20) x", p))
}
fn safe_path(f: &str) -> bool {
    let ok = !f.is_empty() && f.len() <= 200 && !f.starts_with('/') && !f.contains(['\\', ':', '\0', '*', '?', '"', '<', '>', '|']) && !f.chars().any(char::is_control);
    ok && f.split('/').all(|s| !s.is_empty() && s != "." && s != ".." && !s.ends_with(['.', ' ']) && !["node_modules", ".git"].contains(&s.to_lowercase().as_str()))
}
/// A new version of the scripts. They run on the test computers, so whatever a program sends waits until a person has looked at it.
pub async fn push_kit(State(app): St, who: Caller, Path(p): Path<String>, Json(j): Json<Value>) -> Out {
    if who.machine() { return fail(403, "A test computer does not change its own scripts."); }
    let room = enter(&app, &who, &p, Role::Write, "requests").await?;
    app.limit(format!("kit {p}"), 10.0, 4.0)?;
    let Some(all) = j["files"].as_object().filter(|f| !f.is_empty()) else { return bad("Send at least one file.") };
    if all.len() > 300 { return fail(413, "A test kit can have 300 files."); }
    let (mut size, mut list, mut seen) = (0usize, vec![], std::collections::HashSet::new());
    for (f, v) in all {
        if !safe_path(f) || !seen.insert(f.to_lowercase()) { return bad(format!("\"{f}\" cannot be part of a test kit.")); }
        let Some(b) = v.as_str().and_then(|v| base64::Engine::decode(&base64::engine::general_purpose::STANDARD, v).ok()) else { return bad(format!("{f} did not arrive whole.")) };
        if let Some(k) = std::str::from_utf8(&b).ok().and_then(code::find_key) { return fail(400, format!("{f} contains what looks like a real {k}. Give it to the test computer as a login instead.")); }
        size += b.len(); list.push(json!({ "path": f, "size": b.len(), "hash": sha(&b)[..12].to_string() }));
    }
    if size > 5_000_000 { return fail(413, "A test kit can be 5 MB."); }
    let with: Option<String> = match &who.token { Some(t) => sqlx::query_scalar("SELECT name FROM tokens WHERE id = $1").bind(&t.id).fetch_optional(&app.db).await?, None => None };
    let data = serde_json::to_vec(&j["files"]).unwrap();
    let mut tx = app.db.begin().await?;
    let used: i64 = sqlx::query_scalar("SELECT bytes FROM projects WHERE id = $1 FOR UPDATE").bind(&p).fetch_one(&mut *tx).await?;
    app.room_for(used, data.len() as i64)?;
    let n: i32 = sqlx::query_scalar("SELECT coalesce(max(version), 0) + 1 FROM test_kits WHERE project_id = $1").bind(&p).fetch_one(&mut *tx).await?;
    let state = if who.person { "on" } else { "waiting" };
    if who.person { run!(&mut *tx, "UPDATE test_kits SET state = 'old' WHERE project_id = $1 AND state = 'on'", &p); }
    else { run!(&mut *tx, "UPDATE test_kits SET state = 'refused' WHERE project_id = $1 AND state = 'waiting'", &p); }
    run!(&mut *tx, "INSERT INTO test_kits (project_id, version, state, files, size, data, by_user, with_app, decided_by) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)", &p, n, state, json!(list), size as i32, &data, &who.user, &with, who.person.then_some(&who.user));
    // The last five stay, to go back to.
    let freed: i64 = sqlx::query_scalar("WITH d AS (DELETE FROM test_kits WHERE project_id = $1 AND version <= $2 - 5 AND state <> 'on' RETURNING length(data) n) SELECT coalesce(sum(n), 0)::bigint FROM d").bind(&p).bind(n).fetch_one(&mut *tx).await?;
    run!(&mut *tx, "UPDATE projects SET bytes = bytes + $2 WHERE id = $1", &p, data.len() as i64 - freed);
    audit(&mut *tx, &room.org, Some(&p), &who.user, "kit.sent", &format!("version {n}")).await?;
    announce(&mut *tx, &p, "tests").await?;
    tx.commit().await?;
    Ok(Json(json!({ "version": n, "state": state, "files": list.len(), "url": format!("{}/{}/tests", app.set.public_url, vault::slugs(&app, &p).await?) })))
}
/// A person switches a version on, also an older one, or refuses it.
pub async fn act_kit(State(app): St, who: Caller, Path((p, n, action)): Path<(String, i32, String)>) -> Out {
    who.person()?;
    let room = enter(&app, &who, &p, Role::Write, "").await?;
    let mut tx = app.db.begin().await?;
    run!(&mut *tx, "SELECT 1 FROM projects WHERE id = $1 FOR UPDATE", &p);
    let done = match action.as_str() {
        "on" => { run!(&mut *tx, "UPDATE test_kits SET state = 'old' WHERE project_id = $1 AND state = 'on' AND version <> $2", &p, n); run!(&mut *tx, "UPDATE test_kits SET state = 'on', decided_by = $3 WHERE project_id = $1 AND version = $2 AND state <> 'on'", &p, n, &who.user) }
        "refuse" => run!(&mut *tx, "UPDATE test_kits SET state = 'refused', decided_by = $3 WHERE project_id = $1 AND version = $2 AND state = 'waiting'", &p, n, &who.user),
        _ => return fail(404, "Unknown action."),
    };
    if done == 0 { return fail(409, "This changed in the meantime. Look again."); }
    audit(&mut *tx, &room.org, Some(&p), &who.user, if action == "on" { "kit.on" } else { "kit.refused" }, &format!("version {n}")).await?;
    announce(&mut *tx, &p, "tests").await?;
    tx.commit().await?;
    Ok(Json(json!({ "ok": true })))
}
/// The files of one version: for a test computer the one that is on, for a person any, to read before saying yes. Never for agents.
pub async fn kit(State(app): St, who: Caller, Path(p): Path<String>, Query(q): Query<HashMap<String, String>>) -> Out {
    let n: Option<i32> = q.get("version").and_then(|n| n.parse().ok());
    if who.machine() { machine(&app, &who, &p).await?; } else { who.person()?; enter(&app, &who, &p, Role::Read, "").await?; }
    let row: Option<(i32, Vec<u8>)> = sqlx::query_as("SELECT version, data FROM test_kits WHERE project_id = $1 AND CASE WHEN $3 THEN state = 'on' ELSE version = $2 END").bind(&p).bind(n).bind(who.machine() || n.is_none()).fetch_optional(&app.db).await?;
    let Some((version, data)) = row else { return if who.machine() { Ok(Json(json!({ "version": null }))) } else { fail(404, "There is no such version.") } };
    if who.machine() && n == Some(version) { return Ok(Json(json!({ "version": version, "same": true }))); }
    Ok(Json(json!({ "version": version, "files": serde_json::from_slice::<Value>(&data).unwrap_or_default() })))
}

// ---- runs that start by themselves ----
pub async fn plans(db: &sqlx::PgPool, p: &str) -> Result<Vec<Value>, Fail> {
    Ok(rows!(db, "SELECT to_jsonb(x) FROM (SELECT l.id, l.kind, l.cron, l.tz, l.place, l.what, l.ask, l.next, l.tester, u.name computer, b.name \"by\" FROM test_plans l JOIN testers t ON t.id = l.tester JOIN users u ON u.id = t.user_id JOIN users b ON b.id = l.created_by WHERE l.project_id = $1 ORDER BY l.created) x", p))
}
pub async fn plan(State(app): St, who: Caller, Path(p): Path<String>, Json(j): Json<Value>) -> Out {
    who.person()?;
    let room = enter(&app, &who, &p, Role::Admin, "").await?;
    let (kind, place, what, id) = (text(&j, "kind", 10), text(&j, "place", 20).to_lowercase(), text(&j, "what", 2000), new_id());
    let (_, computer) = testing::mine(&app, &p, &text(&j, "tester", 40)).await?;
    if !place.is_empty() && !PLACES.contains(&place.as_str()) { return bad("Choose staging, production or preview."); }
    if let Some(k) = code::find_key(&what) { return bad(format!("This contains what looks like a real {k}. Leave it out.")); }
    if sqlx::query_scalar::<_, i64>("SELECT count(*) FROM test_plans WHERE project_id = $1").bind(&p).fetch_one(&app.db).await? >= 20 { return fail(409, "A project can have 20 planned runs."); }
    let (cron, tz, next) = match kind.as_str() {
        "time" => { let (line, tz) = (text(&j, "cron", 60), timing::zone(&app.db, &text(&j, "tz", 60)).await?); let c = timing::cron(&line)?; let Some(n) = timing::next(&app.db, &c, &tz).await? else { return bad("That time never comes.") }; (line, tz, Some(n)) }
        "deploy" => { if place.is_empty() { return bad("Say where: a run after every release to staging, for example."); } (String::new(), "UTC".into(), None) }
        _ => return bad("A planned run starts at a time, or after a deploy."),
    };
    run!(&app.db, "INSERT INTO test_plans (id, project_id, tester, kind, cron, tz, place, what, ask, next, created_by) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11)", &id, &p, text(&j, "tester", 40), &kind, &cron, &tz, &place, &what, j["ask"] == true, next, &who.user);
    audit(&app.db, &room.org, Some(&p), &who.user, "tests.planned", &format!("{computer}: {}{}", if kind == "time" { cron.as_str() } else { "after a release" }, if place.is_empty() { String::new() } else { format!(", {place}") })).await?;
    announce(&app.db, &p, "tests").await?;
    Ok(Json(json!({ "id": id, "next": next })))
}
pub async fn end_plan(State(app): St, who: Caller, Path((p, id)): Path<(String, String)>) -> Out {
    who.person()?;
    let room = enter(&app, &who, &p, Role::Admin, "").await?;
    if run!(&app.db, "DELETE FROM test_plans WHERE project_id = $1 AND id = $2", &p, &id) == 0 { return fail(404, "This planned run is gone already."); }
    audit(&app.db, &room.org, Some(&p), &who.user, "tests.unplanned", "").await?;
    announce(&app.db, &p, "tests").await?;
    Ok(Json(json!({ "ok": true })))
}
#[derive(sqlx::FromRow)]
struct Plan { id: String, project_id: String, user_id: String, kind: String, cron: String, tz: String, place: String, what: String, ask: bool, ready: Option<Value>, name: String }
const PLAN: &str = "SELECT l.id, l.project_id, t.user_id, l.kind, l.cron, l.tz, l.place, l.what, l.ask, t.ready, u.name FROM test_plans l JOIN testers t ON t.id = l.tester JOIN users u ON u.id = t.user_id JOIN projects p ON p.id = l.project_id WHERE p.paused IS NULL";
async fn start(db: &sqlx::PgPool, l: &Plan) -> Result<(), Fail> {
    let mut goal = Target { place: l.place.clone(), ..Default::default() };
    testing::placed(db, &l.project_id, &mut goal, "", now()).await?;
    // It would only fail, so the team hears the reason now instead of a list of things that could not be tested.
    let why = l.ready.as_ref().and_then(|r| unfit(r, &l.place)).map(|w| format!("It was not started, because {} was not ready: {w}", l.name));
    let mut tx = db.begin().await?;
    let r = testing::line_up(&mut tx, &l.project_id, Order { computer: &l.user_id, state: if why.is_some() { "lost" } else if l.ask { "waiting" } else { "asked" }, branch: "", pull: None, lane: "", build: None, sha: "", what: &l.what, only: &[], target: &goal, by: None, with: None, plan: Some(&l.id), said: why.as_deref().unwrap_or("") }).await;
    if let Err(e) = r { tracing::warn!(why = e.1, "a planned test run could not be put in line"); return Ok(()); }
    announce(&mut *tx, &l.project_id, "tests").await?;
    tx.commit().await?;
    Ok(())
}
/// Something went live, so the runs that wait for that start. A run still in line then tests the newer version.
pub async fn went_live(db: &sqlx::PgPool, p: &str, place: &str) -> Result<(), Fail> {
    let all: Vec<Plan> = sqlx::query_as(&format!("{PLAN} AND l.project_id = $1 AND l.kind = 'deploy' AND (lower($2) = l.place OR starts_with(lower($2), l.place || ' '))")).bind(p).bind(place).fetch_all(db).await?;
    for l in &all { start(db, l).await?; }
    Ok(())
}
pub async fn sweep(app: &App) -> Result<(), Fail> {
    let due: Vec<Plan> = sqlx::query_as(&format!("{PLAN} AND l.next <= now_ms() LIMIT 100")).fetch_all(&app.db).await?;
    for l in &due {
        debug_assert_eq!(l.kind, "time");
        let next = match timing::cron(&l.cron) { Ok(c) => timing::next(&app.db, &c, &l.tz).await?, Err(_) => None };
        // Whoever moves the time on starts the run, so with several servers it starts once.
        if run!(&app.db, "UPDATE test_plans SET next = $2 WHERE id = $1 AND next <= now_ms()", &l.id, next) > 0 { start(&app.db, l).await?; }
    }
    // A planned run that nobody took within an hour, or that ended without a result, did not happen. Told once.
    let missed: Vec<(String, i32, String, String, String, bool, String)> = sqlx::query_as("UPDATE test_runs r SET missed = true FROM testers t, users u WHERE t.user_id = r.computer AND u.id = r.computer AND r.plan IS NOT NULL AND NOT r.missed AND (r.state = 'lost' OR (r.state = 'asked' AND r.created < now_ms() - 3600000 AND NOT EXISTS (SELECT 1 FROM test_runs o WHERE o.computer = r.computer AND o.state = 'running'))) RETURNING r.project_id, r.number, u.name, r.place, r.said, t.mail, t.created_by").fetch_all(&app.db).await?;
    for (p, n, name, place, said, by_mail, by) in missed {
        outside::news(app, &p, outside::News { subject: "A planned test run did not happen".into(), say: format!("The planned test run{} did not happen on \"{name}\".", if place.is_empty() { String::new() } else { format!(" of {place}") }), lines: vec![if said.is_empty() { "The test computer did not take it for an hour. It may be switched off.".into() } else { said }], page: format!("tests/{n}"), mail: by_mail && mail::on(), also: Some(by), small: None });
    }
    // Pictures and logs go after 30 days.
    let old: Vec<(String, i64)> = sqlx::query_as("WITH d AS (DELETE FROM test_files WHERE id IN (SELECT id FROM test_files WHERE at < now_ms() - 2592000000 LIMIT 500) RETURNING project_id, size) SELECT project_id, sum(size)::bigint FROM d GROUP BY project_id").fetch_all(&app.db).await?;
    for (p, n) in old { run!(&app.db, "UPDATE projects SET bytes = greatest(bytes - $2, 0) WHERE id = $1", p, n); }
    run!(&app.db, "DELETE FROM error_minutes WHERE minute < now_ms() / 60000 - 1500");
    outside::digests(app).await
}
/// Which run last tested what is live there now.
pub async fn tested(db: &sqlx::PgPool, p: &str) -> Result<HashMap<String, Value>, Fail> {
    Ok(sqlx::query_as::<_, (String, Value)>("SELECT DISTINCT ON (place) place, jsonb_build_object('run', number, 'at', finished, 'version', target_version, 'deploy', deploy, 'passed', passed, 'failed', failed, 'blocked', blocked) FROM test_runs WHERE project_id = $1 AND place <> '' AND state = 'done' AND lane = '' ORDER BY place, finished DESC").bind(p).fetch_all(db).await?.into_iter().collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_computer_that_is_not_ready_says_why() {
        assert!(unfit(&json!({}), "staging").is_none() && unfit(&json!({ "browser": true, "accounts": ["Staging"], "login_valid_until": now() + 60_000 }), "staging").is_none());
        assert!(unfit(&json!({ "browser": false }), "").unwrap().contains("browser")); assert!(unfit(&json!({ "accounts": ["staging"] }), "production").unwrap().contains("no test accounts"));
        assert!(unfit(&json!({ "login_valid_until": { "staging": 1 } }), "staging").unwrap().contains("expired") && unfit(&json!({ "login_valid_until": { "staging": 1 } }), "production").is_none());
    }
    #[test]
    fn only_harmless_paths_and_files() {
        for f in ["run.mjs", "lib/login page.ts", ".env.example"] { assert!(safe_path(f), "{f}"); }
        for f in ["", "/etc/x", "../x", "a/../b", "C:/x", "a\\b", "a//b", "node_modules/x", "x. "] { assert!(!safe_path(f), "{f}"); }
        assert_eq!(kind_of("a.png", b"\x89PNG\r\n\x1a\nxx"), Some("image/png")); assert_eq!(kind_of("a.png", b"<html>"), None); assert_eq!(kind_of("a.log", b"hello"), Some("text/plain")); assert_eq!(kind_of("a.svg", b"<svg/>"), None);
    }
    #[test]
    fn an_area_counts_each_part_once() {
        let mut a = areas(&json!({ "areas": ["Checkout", { "area": "Admin", "role": "manager", "passed": 3 }] })).unwrap();
        a.saw("checkout", false); a.saw("Checkout", false); assert_eq!(a.0[&("checkout".into(), String::new())].1, [0, 1, 0]); assert_eq!(a.0.len(), 2);
    }
}
