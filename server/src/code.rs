//! Files and versions. A version records only what changed, and is refused unless it builds on the newest one.
use crate::{analyze, base::*, one, requests, rows, run};
use axum::{Json, body::Bytes, extract::{Path, Query, State}, http::header, response::{IntoResponse, Response}};
use regex::Regex;
use serde_json::{Map, Value, json};
use std::{collections::{HashMap, HashSet}, sync::LazyLock};

pub const MAX_BLOB: usize = 25_000_000;
const MAX_CODE: usize = 1_000_000;

/// The same rule as the client's src/shared/paths.ts. The cases in shared/paths.json keep them equal.
pub fn shareable(path: &str) -> bool {
    static BAD: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"[\\:*?"<>|\x00-\x1f]"#).unwrap());
    static PART: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^(\.git|git~.*|\.hg|\.svn|\.counterpart|\.claude|\.codex|\.gemini|\.grok|\.kimi|\.kimi-code|\.devin|node_modules|\.ds_store|thumbs\.db|(con|prn|aux|nul|com\d|lpt\d)(\..*)?)$").unwrap());
    static NAME: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^(\.env(\..+)?|\.envrc|\.mcp\.json|mcp(_config)?\.json|opencode\.jsonc?|\.npmrc|\.netrc|\.pypirc|id_(rsa|dsa|ecdsa|ed25519)(\..*)?|.*\.(pem|key|p12|pfx|jks|keystore))$").unwrap());
    if path.is_empty() || path.encode_utf16().count() > 400 || BAD.is_match(path) { return false; }
    let low = path.to_lowercase();
    if !low.split('/').all(|p| !p.is_empty() && !p.ends_with(['.', ' ']) && !PART.is_match(p)) { return false; }
    let name = low.rsplit('/').next().unwrap();
    name == ".env.example" || name == ".env.sample" || !NAME.is_match(name)
}
static KEYS: LazyLock<Vec<(String, Regex)>> = LazyLock::new(|| {
        // The database rule skips local and example hosts with a look-ahead, which this engine lacks, so that part is checked below.
        serde_json::from_str::<Vec<(String, String)>>(include_str!("../../shared/keys.json")).unwrap().into_iter().map(|(n, p)| (n, Regex::new(p.split("(?!").next().unwrap()).unwrap())).collect()
});
/// Finds text shaped like a real key. Clients check too, but an old or altered client must not be the only guard.
pub fn find_key(text: &str) -> Option<&'static str> {
    static LOCAL: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^(localhost|127\.0\.0\.1|\[::1\]|(db|postgres|mysql|mongo|redis|host)[:/]|example)").unwrap());
    KEYS.iter().find(|(n, r)| r.find_iter(text).any(|m| n != "database password" || !LOCAL.is_match(&text[m.end()..]))).map(|(n, _)| n.as_str())
}
/// Reports from running apps may carry a key in a message. It is blanked, not stored.
pub fn hide_keys(text: &str) -> String { KEYS.iter().fold(text.to_string(), |t, (n, r)| r.replace_all(&t, format!("[hidden {n}]")).into_owned()) }
pub fn unhex(h: &str) -> Option<Vec<u8>> { (h.len() == 64 && h.bytes().all(|b| b.is_ascii_hexdigit())).then(|| (0..32).map(|i| u8::from_str_radix(&h[i * 2..i * 2 + 2], 16).unwrap()).collect()) }
async fn hashes(j: &Value) -> Result<Vec<Vec<u8>>, Fail> { j["hashes"].as_array().map(|a| a.iter().filter_map(|h| unhex(h.as_str()?)).collect()).ok_or(Fail(400.try_into().unwrap(), "Expected a list of hashes.".into())) }

pub async fn missing(State(app): St, who: Caller, Path(p): Path<String>, Json(j): Json<Value>) -> Out {
    enter(&app, &who, &p, Role::Write, "code:write").await?;
    let want = hashes(&j).await?;
    let m: Vec<String> = sqlx::query_scalar("SELECT DISTINCT encode(h, 'hex') FROM unnest($2::bytea[]) h WHERE NOT EXISTS (SELECT 1 FROM blobs WHERE project_id = $1 AND hash = h)").bind(&p).bind(want).fetch_all(&app.db).await?;
    Ok(Json(json!(m)))
}
pub async fn put_blob(State(app): St, who: Caller, Path((p, hash)): Path<(String, String)>, body: Bytes) -> Out {
    enter(&app, &who, &p, Role::Write, "code:write").await?;
    if sha(&body) != hash { return fail(400, "File content does not match its hash."); }
    let size = body.len() as i64;
    let used: i64 = sqlx::query_scalar("SELECT bytes FROM projects WHERE id = $1").bind(&p).fetch_one(&app.db).await?;
    app.room_for(used, size)?;
    let packed = tokio::task::spawn_blocking(move || zstd::encode_all(&body[..], 3)).await.ok().and_then(Result::ok).ok_or(Fail(500.try_into().unwrap(), "Could not store the file.".into()))?;
    let stored = packed.len() as i64;
    let mut tx = app.db.begin().await?;
    if run!(&mut *tx, "INSERT INTO blobs (project_id, hash, size, data) VALUES ($1, $2, $3, $4) ON CONFLICT DO NOTHING", &p, unhex(&hash), size as i32, packed) > 0 { run!(&mut *tx, "UPDATE projects SET bytes = bytes + $2 WHERE id = $1", &p, stored); }
    tx.commit().await?;
    Ok(Json(json!({ "ok": true })))
}
pub async fn read_blob(db: impl sqlx::PgExecutor<'_>, p: &str, hash: Vec<u8>) -> Result<Vec<u8>, Fail> {
    let row: Option<Vec<u8>> = sqlx::query_scalar("SELECT data FROM blobs WHERE project_id = $1 AND hash = $2").bind(p).bind(hash).fetch_optional(db).await?;
    match row.map(|d| zstd::decode_all(&d[..])) { Some(Ok(d)) => Ok(d), Some(Err(_)) => fail(500, "This stored file is damaged."), None => fail(404, "No such file version.") }
}
pub async fn get_blob(State(app): St, who: Caller, Path((p, hash)): Path<(String, String)>) -> Result<Response, Fail> {
    enter(&app, &who, &p, Role::Read, "code:read").await?;
    let Some(h) = unhex(&hash) else { return fail(400, "Bad file hash.") };
    let data = read_blob(&app.db, &p, h).await?;
    Ok(([(header::CONTENT_TYPE, "application/octet-stream"), (header::CONTENT_DISPOSITION, "attachment"), (header::CACHE_CONTROL, "private, max-age=31536000, immutable")], data).into_response())
}

/// What someone at version `from` needs to reach the newest version.
pub async fn changes(State(app): St, who: Caller, Path(p): Path<String>, Query(q): Query<HashMap<String, String>>) -> Out {
    enter(&app, &who, &p, Role::Read, "code:read").await?;
    let from: i32 = q.get("from").and_then(|v| v.parse().ok()).unwrap_or(0);
    // One snapshot of the data, so the version number always matches the files.
    let mut tx = app.db.begin().await?;
    run!(&mut *tx, "SET TRANSACTION ISOLATION LEVEL REPEATABLE READ READ ONLY");
    let head: Option<i32> = sqlx::query_scalar("SELECT head FROM projects WHERE id = $1").bind(&p).fetch_one(&mut *tx).await?;
    let to = q.get("to").and_then(|v| v.parse().ok()).or(head).unwrap_or(0);
    if from > to { return fail(409, "This folder is ahead of the project. Its history may have been removed."); }
    let files: Vec<(String, Option<String>)> = if from == 0 && Some(to) == head { sqlx::query_as("SELECT path, encode(hash, 'hex') FROM tree WHERE project_id = $1").bind(&p).fetch_all(&mut *tx).await? }
        else { sqlx::query_as("SELECT DISTINCT ON (path) path, encode(hash, 'hex') FROM changes WHERE project_id = $1 AND version > $2 AND version <= $3 ORDER BY path, version DESC").bind(&p).bind(from).bind(to).fetch_all(&mut *tx).await? };
    let files: Map<String, Value> = files.into_iter().filter(|(_, h)| from > 0 || h.is_some()).map(|(k, v)| (k, json!(v))).collect();
    Ok(Json(json!({ "head": head, "to": if to == 0 { None } else { Some(to) }, "files": files })))
}

type Known = Vec<(String, analyze::Facts)>;
/// What the code in these files offers, and which files hold a real key and must not be stored in a version.
pub async fn read_facts(app: &App, p: &str, paths: &[String], hash: &[Option<Vec<u8>>]) -> Result<(Known, Vec<(String, &'static str)>), Fail> {
    let mut read = Vec::new();
    for (path, h) in paths.iter().zip(hash) {
        let Some(h) = h else { continue };
        let size: Option<i32> = sqlx::query_scalar("SELECT size FROM blobs WHERE project_id = $1 AND hash = $2").bind(p).bind(h).fetch_optional(&app.db).await?;
        if size.is_some_and(|s| s as usize <= MAX_CODE) { read.push((path.clone(), String::from_utf8_lossy(&read_blob(&app.db, p, h.clone()).await?).into_owned())); }
    }
    tokio::task::spawn_blocking(move || {
        let (mut facts, mut refused) = (vec![], vec![]);
        for (p, s) in read {
            if let Some(k) = find_key(&s) { refused.push((p, k)); continue; }
            facts.push((p.clone(), if analyze::is_code(&p) { analyze::read(&p, &s) } else { Default::default() }));
        }
        (facts, refused)
    }).await.map_err(|_| Fail(500.try_into().unwrap(), "Could not read the code.".into()))
}
pub struct New<'a> { pub author: &'a str, pub message: &'a str, pub checks: &'a str, pub request: Option<i32> }
/// Records one version. The caller holds the project's row, so numbers never clash.
pub async fn write_version(tx: &mut sqlx::PgConnection, p: &str, number: i32, new: &New<'_>, paths: &[String], hash: &[Option<Vec<u8>>], facts: Known) -> Result<(), Fail> {
    run!(&mut *tx, "INSERT INTO versions (project_id, number, author, message, checks, request) VALUES ($1, $2, $3, $4, $5, $6)", p, number, new.author, new.message, new.checks, new.request);
    run!(&mut *tx, "INSERT INTO changes (project_id, path, version, hash) SELECT $1, path, $2, hash FROM unnest($3::text[], $4::bytea[]) AS c(path, hash)", p, number, paths, hash);
    // Deletions first, so renaming File.js to file.js works.
    run!(&mut *tx, "DELETE FROM tree t USING unnest($2::text[], $3::bytea[]) AS c(path, hash) WHERE t.project_id = $1 AND t.path = c.path AND c.hash IS NULL", p, paths, hash);
    if let Err(e) = sqlx::query("INSERT INTO tree (project_id, path, hash, author, version) SELECT $1, path, hash, $4, $5 FROM unnest($2::text[], $3::bytea[]) AS c(path, hash) WHERE hash IS NOT NULL ON CONFLICT (project_id, path) DO UPDATE SET hash = excluded.hash, author = excluded.author, version = excluded.version").bind(p).bind(paths).bind(hash).bind(new.author).bind(number).execute(&mut *tx).await {
        if taken(&e) { return fail(400, "A file differs from another only by upper or lower case, which breaks on Windows and macOS. Rename one of them."); }
        return Err(e.into());
    }
    run!(&mut *tx, "DELETE FROM symbols WHERE project_id = $1 AND path = ANY($2)", p, paths);
    run!(&mut *tx, "DELETE FROM imports WHERE project_id = $1 AND path = ANY($2)", p, paths);
    let (mut sp, mut sk, mut sn, mut sl, mut ss, mut sw, mut ip, mut is) = (vec![], vec![], vec![], vec![], vec![], vec![], vec![], vec![]);
    for (path, f) in facts {
        for s in f.symbols { sw.push(analyze::words(&format!("{} {}", s.name, path)).join(" ")); sp.push(path.clone()); sk.push(s.kind.to_string()); sn.push(s.name); sl.push(s.line); ss.push(s.snippet); }
        for spec in f.imports { ip.push(path.clone()); is.push(spec); }
    }
    run!(&mut *tx, "INSERT INTO symbols (project_id, path, kind, name, line, snippet, words) SELECT $1, p, k, n, l, s, to_tsvector('simple', w) FROM unnest($2::text[], $3::text[], $4::text[], $5::int[], $6::text[], $7::text[]) AS x(p, k, n, l, s, w)", p, sp, sk, sn, sl, ss, sw);
    run!(&mut *tx, "INSERT INTO imports (project_id, path, spec) SELECT $1, p, s FROM unnest($2::text[], $3::text[]) AS x(p, s)", p, ip, is);
    run!(&mut *tx, "UPDATE projects SET head = $2 WHERE id = $1", p, number);
    // Whatever is new here goes to GitHub at once, when it is connected.
    run!(&mut *tx, "UPDATE github SET due = 0 WHERE project_id = $1", p);
    announce(&mut *tx, p, "code").await?;
    Ok(())
}

pub async fn publish(State(app): St, who: Caller, Path(p): Path<String>, Json(j): Json<Value>) -> Out {
    enter(&app, &who, &p, Role::Write, "code:write").await?;
    let Some(input) = j["changes"].as_object() else { return fail(400, "Expected a list of changes.") };
    if input.is_empty() { return fail(400, "There is nothing to share."); }
    if input.len() > 20_000 { return fail(413, "That is more than 20,000 files at once. Check .gitignore for generated folders."); }
    let mut paths = Vec::with_capacity(input.len());
    let mut hash: Vec<Option<Vec<u8>>> = Vec::with_capacity(input.len());
    let mut seen = HashSet::new();
    for (path, h) in input {
        if !shareable(path) { return fail(400, format!("{path} is not allowed to be shared.")); }
        let h = match h { Value::Null => None, v => match v.as_str().and_then(unhex) { Some(h) => Some(h), None => return fail(400, "Bad file hash.") } };
        if h.is_some() && !seen.insert(path.to_lowercase()) { return fail(400, format!("{path} differs from another file only by upper or lower case, which breaks on Windows and macOS.")); }
        paths.push(path.clone()); hash.push(h);
    }
    let added: Vec<Vec<u8>> = hash.iter().flatten().cloned().collect();
    // Read the code before locking anything, so a large publish never holds others up.
    let (facts, refused) = read_facts(&app, &p, &paths, &hash).await?;
    if let Some((f, k)) = refused.first() { return fail(400, format!("{f} seems to contain a real {k}. Move it to a secret: counterpart secret set NAME")); }

    let mut tx = app.db.begin().await?;
    let head: Option<i32> = sqlx::query_scalar("SELECT head FROM projects WHERE id = $1 FOR UPDATE").bind(&p).fetch_one(&mut *tx).await?;
    if j["parent"].as_i64().map(|n| n as i32) != head { return fail(409, "Someone published first. Pull their version, then try again."); }
    let missing: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM unnest($2::bytea[]) h WHERE NOT EXISTS (SELECT 1 FROM blobs WHERE project_id = $1 AND hash = h))").bind(&p).bind(&added).fetch_one(&mut *tx).await?;
    if missing { return fail(400, "Some files were not uploaded."); }
    if let Some(t) = &who.token {
        let ahead: bool = sqlx::query_scalar("SELECT coalesce((SELECT device_id <> $2 FROM turns WHERE project_id = $1 AND until > now_ms() ORDER BY since, device_id LIMIT 1), false)").bind(&p).bind(&t.id).fetch_one(&mut *tx).await?;
        if ahead { return fail(409, "It is a teammate's turn to share. Wait for yours."); }
    }
    let request = match j["request"].as_i64() { Some(n) => Some(requests::may_land(&mut tx, &p, n as i32, &who, j["attempt"].as_str().unwrap_or("")).await?), None => None };
    // The person whose AI built it is the author, but only of exactly what it built. Anything merged on the way in belongs to whoever merged it.
    let mut author = who.user.clone();
    if let Some(r) = request.as_ref().filter(|r| r.assignee.as_deref() != Some(&who.user)) {
        let draft: Value = sqlx::query_scalar("SELECT changes FROM drafts WHERE project_id = $1 AND request = $2").bind(&p).bind(r.number).fetch_optional(&mut *tx).await?.unwrap_or(Value::Null);
        if let Some(path) = paths.iter().find(|f| draft.get(f.as_str()).is_none()) { return fail(403, format!("{path} was not part of what was built for request #{}.", r.number)); }
        if input.iter().all(|(k, v)| draft.get(k) == Some(v)) { author = r.assignee.clone().unwrap_or(author); }
    }
    let checked: Vec<i32> = j["promises"].as_array().into_iter().flatten().filter_map(|n| n.as_i64()).map(|n| n as i32).collect();
    let replaced = request.as_ref().map(|r| r.replaces.clone()).unwrap_or_default();
    let skipped: Option<i32> = sqlx::query_scalar("SELECT request FROM promises WHERE project_id = $1 AND state = 'active' AND NOT staging AND request <> ALL($2) AND request <> ALL($3) LIMIT 1").bind(&p).bind(&checked).bind(&replaced).fetch_optional(&mut *tx).await?;
    if skipped.is_some() { return fail(409, "A new promise was made while this was being checked. It needs checking again."); }

    let number = head.unwrap_or(0) + 1;
    let message = match text(&j, "message", 300) { m if m.is_empty() => "Update".into(), m => m };
    // Shared by itself, while an agent connected by address said what it is doing: its words say more than a list of files.
    let message = if j["auto"] == true { sqlx::query_scalar("SELECT what FROM intents WHERE project_id = $1 AND user_id = $2 AND starts_with(device_id, 'mcp ') AND at > now_ms() - 3600000 ORDER BY at DESC LIMIT 1").bind(&p).bind(&who.user).fetch_optional(&mut *tx).await?.unwrap_or(message) } else { message };
    write_version(&mut tx, &p, number, &New { author: &author, message: &message, checks: if j["checks"] == "passed" { "passed" } else { "none" }, request: request.as_ref().map(|r| r.number) }, &paths, &hash, facts).await?;
    if let Some(r) = &request { requests::landed(&mut tx, &p, r, &who.user, number, j["evidence"].as_str().unwrap_or("")).await?; announce(&mut *tx, &p, "requests").await?; }
    if let Some(t) = &who.token { run!(&mut *tx, "DELETE FROM turns WHERE project_id = $1 AND device_id = $2", &p, &t.id); }
    tx.commit().await?;
    Ok(Json(json!({ "id": number, "message": message, "checks": if j["checks"] == "passed" { "passed" } else { "none" } })))
}

pub async fn versions(State(app): St, who: Caller, Path(p): Path<String>, Query(q): Query<HashMap<String, String>>) -> Out {
    enter(&app, &who, &p, Role::Read, "code:read").await?;
    let before: i32 = q.get("before").and_then(|v| v.parse().ok()).unwrap_or(i32::MAX);
    let after: i32 = q.get("after").and_then(|v| v.parse().ok()).unwrap_or(0);
    Ok(Json(json!(rows!(&app.db, "SELECT to_jsonb(x) FROM (SELECT v.number id, v.author, u.name \"authorName\", v.at, v.message, v.checks, v.request, (SELECT count(*) FROM changes c WHERE c.project_id = $1 AND c.version = v.number) count, (SELECT jsonb_agg(path) FROM (SELECT path FROM changes c WHERE c.project_id = $1 AND c.version = v.number ORDER BY path LIMIT 20) y) files FROM versions v JOIN users u ON u.id = v.author WHERE v.project_id = $1 AND v.number < $2 AND v.number > $3 ORDER BY v.number DESC LIMIT 50) x", &p, before, after))))
}
/// One version: every file it changed, with the content hash before and after.
pub async fn version(State(app): St, who: Caller, Path((p, n)): Path<(String, i32)>) -> Out {
    enter(&app, &who, &p, Role::Read, "code:read").await?;
    let v = one!(&app.db, "SELECT to_jsonb(x) FROM (SELECT v.number id, v.author, u.name \"authorName\", v.at, v.message, v.checks, v.request, (SELECT jsonb_agg(jsonb_build_object('path', c.path, 'after', encode(c.hash, 'hex'), 'before', (SELECT encode(b.hash, 'hex') FROM changes b WHERE b.project_id = $1 AND b.path = c.path AND b.version < $2 ORDER BY b.version DESC LIMIT 1)) ORDER BY c.path) FROM changes c WHERE c.project_id = $1 AND c.version = $2) files FROM versions v JOIN users u ON u.id = v.author WHERE v.project_id = $1 AND v.number = $2) x", &p, n);
    match v { Some(v) => Ok(Json(v)), None => fail(404, format!("No version {n}.")) }
}

/// Everything about one file: its text, history, neighbours, notes and requests.
pub async fn file(State(app): St, who: Caller, Path(p): Path<String>, Query(q): Query<HashMap<String, String>>) -> Out {
    enter(&app, &who, &p, Role::Read, "code:read").await?;
    let path = q.get("path").cloned().unwrap_or_default();
    let row: Option<(Vec<u8>, String, i32, i32)> = sqlx::query_as("SELECT t.hash, u.name, t.version, b.size FROM tree t JOIN users u ON u.id = t.author JOIN blobs b ON b.project_id = t.project_id AND b.hash = t.hash WHERE t.project_id = $1 AND t.path = $2").bind(&p).bind(&path).fetch_optional(&app.db).await?;
    let Some((hash, author, version, size)) = row else { return fail(404, "This file is not in the newest version.") };
    let content = if size as usize > MAX_CODE { None } else { let d = read_blob(&app.db, &p, hash.clone()).await?; if d.contains(&0) { None } else { String::from_utf8(d).ok() } };
    let history = rows!(&app.db, "SELECT to_jsonb(x) FROM (SELECT v.number version, v.at, v.message, v.request, u.name author, encode(c.hash, 'hex') hash FROM changes c JOIN versions v ON v.project_id = $1 AND v.number = c.version JOIN users u ON u.id = v.author WHERE c.project_id = $1 AND c.path = $2 ORDER BY c.version DESC LIMIT 60) x", &p, &path);
    let symbols = rows!(&app.db, "SELECT jsonb_build_object('kind', kind, 'name', name, 'line', line) FROM symbols WHERE project_id = $1 AND path = $2 ORDER BY line", &p, &path);
    let notes = rows!(&app.db, "SELECT jsonb_build_object('number', n.number, 'title', n.title, 'kind', n.kind) FROM note_links l JOIN notes n ON n.project_id = $1 AND n.number = l.note WHERE l.project_id = $1 AND lower(l.target) IN (lower($2), lower(regexp_replace($2, '^.*/', ''))) ORDER BY n.updated DESC", &p, &path);
    let links = crate::graph::file_links(&app.db, &p).await?;
    Ok(Json(json!({ "path": path, "content": content, "size": size, "hash": hash.iter().map(|b| format!("{b:02x}")).collect::<String>(), "author": author, "version": version, "history": history, "symbols": symbols, "notes": notes,
        "uses": links.iter().filter(|(a, _)| *a == path).map(|(_, b)| b).collect::<Vec<_>>(), "usedBy": links.iter().filter(|(_, b)| *b == path).map(|(a, _)| a).collect::<Vec<_>>() })))
}

// ---- many files in one trip: [32-byte hash][4-byte length][content], repeated ----
const BUNDLE: usize = 24_000_000;
pub async fn get_bundle(State(app): St, who: Caller, Path(p): Path<String>, Json(j): Json<Value>) -> Result<Response, Fail> {
    enter(&app, &who, &p, Role::Read, "code:read").await?;
    let want = hashes(&j).await?;
    if want.len() > 2000 { return fail(400, "Ask for at most 2,000 files at a time."); }
    // As many as fit; the client asks again for the rest.
    let rows: Vec<(Vec<u8>, i32)> = sqlx::query_as("SELECT hash, size FROM blobs WHERE project_id = $1 AND hash = ANY($2)").bind(&p).bind(&want).fetch_all(&app.db).await?;
    let (mut total, mut pick) = (0usize, vec![]);
    for (h, size) in rows { if !pick.is_empty() && total + size as usize > BUNDLE { continue; } total += size as usize; pick.push(h); }
    let data: Vec<(Vec<u8>, Vec<u8>)> = sqlx::query_as("SELECT hash, data FROM blobs WHERE project_id = $1 AND hash = ANY($2)").bind(&p).bind(&pick).fetch_all(&app.db).await?;
    let out = tokio::task::spawn_blocking(move || {
        let mut out = Vec::with_capacity(total + data.len() * 36);
        for (h, d) in data { if let Ok(d) = zstd::decode_all(&d[..]) { out.extend_from_slice(&h); out.extend_from_slice(&(d.len() as u32).to_be_bytes()); out.extend_from_slice(&d); } }
        out
    }).await.map_err(|_| Fail(500.try_into().unwrap(), "Could not read the files.".into()))?;
    Ok(([(header::CONTENT_TYPE, "application/octet-stream")], out).into_response())
}
pub async fn put_bundle(State(app): St, who: Caller, Path(p): Path<String>, body: Bytes) -> Out {
    enter(&app, &who, &p, Role::Write, "code:write").await?;
    let used: i64 = sqlx::query_scalar("SELECT bytes FROM projects WHERE id = $1").bind(&p).fetch_one(&app.db).await?;
    app.room_for(used, body.len() as i64)?;
    let parsed = tokio::task::spawn_blocking(move || {
        let (mut at, mut h, mut s, mut d) = (0usize, vec![], vec![], vec![]);
        while at < body.len() {
            let head = body.get(at..at + 36)?;
            let len = u32::from_be_bytes(head[32..].try_into().unwrap()) as usize;
            let data = body.get(at + 36..(at + 36).checked_add(len)?)?;
            if unhex(&sha(data))? != head[..32] { return None; }
            h.push(head[..32].to_vec()); s.push(len as i32); d.push(zstd::encode_all(data, 3).ok()?);
            at += 36 + len;
        }
        Some((h, s, d))
    }).await.ok().flatten();
    let Some((h, s, d)) = parsed else { return fail(400, "The files did not arrive whole. Try again.") };
    let mut tx = app.db.begin().await?;
    let added: i64 = sqlx::query_scalar("WITH i AS (INSERT INTO blobs (project_id, hash, size, data) SELECT DISTINCT ON (h) $1, h, s, d FROM unnest($2::bytea[], $3::int[], $4::bytea[]) AS x(h, s, d) ORDER BY h ON CONFLICT DO NOTHING RETURNING length(data) n) SELECT coalesce(sum(n), 0)::bigint FROM i").bind(&p).bind(h).bind(s).bind(d).fetch_one(&mut *tx).await?;
    if added > 0 { run!(&mut *tx, "UPDATE projects SET bytes = bytes + $2 WHERE id = $1", &p, added); }
    tx.commit().await?;
    Ok(Json(json!({ "ok": true })))
}
/// Erases one old file's content for good, for example after a leaked key. History keeps the entry, not the content.
pub async fn purge(State(app): St, who: Caller, Path((p, hash)): Path<(String, String)>) -> Out {
    who.person()?;
    let room = enter(&app, &who, &p, Role::Admin, "").await?;
    let Some(h) = unhex(&hash) else { return fail(400, "Bad file hash.") };
    let mut tx = app.db.begin().await?;
    run!(&mut *tx, "SELECT 1 FROM projects WHERE id = $1 FOR UPDATE", &p);
    let used: Option<String> = sqlx::query_scalar("SELECT path FROM tree WHERE project_id = $1 AND hash = $2 LIMIT 1").bind(&p).bind(&h).fetch_optional(&mut *tx).await?;
    if let Some(f) = used { return fail(409, format!("{f} still has this content in the newest version. Share a version without it first.")); }
    run!(&mut *tx, "DELETE FROM attachments WHERE project_id = $1 AND hash = $2", &p, &h);
    let freed: Option<i64> = sqlx::query_scalar("DELETE FROM blobs WHERE project_id = $1 AND hash = $2 RETURNING length(data)::bigint").bind(&p).bind(&h).fetch_optional(&mut *tx).await?;
    if freed.is_none() { return fail(404, "No such file version."); }
    run!(&mut *tx, "UPDATE projects SET bytes = bytes - $2 WHERE id = $1", &p, freed);
    audit(&mut *tx, &room.org, Some(&p), &who.user, "content.erased", &hash[..12]).await?;
    tx.commit().await?;
    Ok(Json(json!({ "ok": true })))
}

/// Sharing takes turns when people collide, so nobody's checks are thrown away again and again.
pub async fn turn(State(app): St, who: Caller, Path(p): Path<String>, Json(j): Json<Value>) -> Out {
    enter(&app, &who, &p, Role::Write, "code:write").await?;
    let d = who.device()?;
    if j["done"] == true { run!(&app.db, "DELETE FROM turns WHERE project_id = $1 AND device_id = $2", &p, d); return Ok(Json(json!({ "ok": true }))); }
    run!(&app.db, "DELETE FROM turns WHERE project_id = $1 AND until < now_ms()", &p);
    run!(&app.db, "INSERT INTO turns (project_id, device_id, until) VALUES ($1, $2, now_ms() + 45000) ON CONFLICT (project_id, device_id) DO UPDATE SET until = excluded.until", &p, d);
    let ahead: i64 = sqlx::query_scalar("SELECT count(*) FROM turns t, turns me WHERE t.project_id = $1 AND me.project_id = $1 AND me.device_id = $2 AND t.until > now_ms() AND (t.since, t.device_id) < (me.since, me.device_id)").bind(&p).bind(d).fetch_one(&app.db).await?;
    Ok(Json(json!({ "ahead": ahead })))
}
/// Promises whose request changed one of these files, or a file connected to them.
async fn promised(db: &sqlx::PgPool, p: &str, files: &[String], near: &[String]) -> Result<Vec<Value>, Fail> {
    Ok(rows!(db, "SELECT to_jsonb(x) FROM (SELECT r.number id, r.title, u.name relied_on_by, (SELECT coalesce(jsonb_agg(concat(c->>'method', ' ', c->>'path', ' -> ', c->'expect'->>'status')), '[]') FROM jsonb_array_elements(r.contract) c) calls FROM promises m JOIN requests r ON r.project_id = m.project_id AND r.number = m.request JOIN users u ON u.id = r.requester WHERE m.project_id = $1 AND m.state = 'active' AND EXISTS (SELECT 1 FROM changes g WHERE g.project_id = $1 AND g.version = r.version AND (g.path = ANY($2) OR g.path = ANY($3))) ORDER BY r.number LIMIT 20) x", p, files, near))
}
/// The work is finished: versions that were shared meanwhile under the plan's words get the words that say what changed.
pub async fn finished(app: &App, who: &Caller, p: &str, message: &str) -> Result<Vec<Value>, Fail> {
    enter(app, who, p, Role::Write, who.reads()).await?;
    let d = format!("mcp {}", who.token.as_ref().map_or("", |t| &t.id));
    let mut tx = app.db.begin().await?;
    let Some((what, at)) = sqlx::query_as::<_, (String, i64)>("DELETE FROM intents WHERE project_id = $1 AND device_id = $2 RETURNING what, at").bind(p).bind(&d).fetch_optional(&mut *tx).await? else { return fail(409, "Nothing was started from here. Call start_work first.") };
    run!(&mut *tx, "UPDATE versions SET message = $5 WHERE project_id = $1 AND author = $2 AND at >= $3 AND message = $4", p, &who.user, at, &what, message);
    run!(&mut *tx, "INSERT INTO doings (project_id, user_id, app, ended, what) VALUES ($1, $2, coalesce((SELECT name FROM tokens WHERE id = $3), ''), true, $4)", p, &who.user, who.token.as_ref().map(|t| t.id.as_str()), if message.is_empty() { &what } else { message });
    let out = rows!(&mut *tx, "SELECT jsonb_build_object('version', number, 'what', message, 'checks', checks) FROM versions WHERE project_id = $1 AND author = $2 AND at >= $3 ORDER BY number", p, &who.user, at);
    announce(&mut *tx, p, "people").await?; announce(&mut *tx, p, "code").await?;
    tx.commit().await?;
    Ok(out)
}
/// The words of an agent that says what it does.
fn what_said(j: &Value) -> &str { j["what"].as_str().unwrap_or("") }
/// A call as one fixed name, whatever its parameter is called: GET /users/{id} and get /users/:user are the same.
fn route(r: &str) -> Option<String> {
    let mut w = r.split_whitespace(); let (m, path) = (w.next()?.to_uppercase(), w.next()?);
    if !m.chars().all(|c| c.is_ascii_alphabetic()) || !path.starts_with('/') || path.len() > 300 { return None; }
    let path = path.split(['?', '#']).next()?.trim_end_matches('/');
    Some(format!("{m} {}", if path.is_empty() { "/".into() } else { path.split('/').map(|s| if s.starts_with([':', '{', '[', '<', '$']) { "{}" } else { s }).collect::<Vec<_>>().join("/") }))
}
/// An agent says what it is about to change, and hears who is already there.
pub async fn intent(State(app): St, who: Caller, Path(p): Path<String>, Json(j): Json<Value>) -> Out {
    enter(&app, &who, &p, Role::Read, who.reads()).await?;
    if who.machine() { return fail(403, "A test computer changes nothing, so it announces no work."); }
    // An agent connected by address has no computer of its own here, so its connection stands for it.
    let by_address = who.token.as_ref().filter(|t| t.kind != "device").map(|t| format!("mcp {}", t.id));
    let d = match &by_address { Some(d) => d.as_str(), None => who.device()? };
    let (what, files) = (text(&j, "what", 300), j["files"].as_array().into_iter().flatten().filter_map(|f| f.as_str()).filter(|f| shareable(f)).take(100).map(str::to_string).collect::<Vec<_>>());
    // Calls it touches: the ones named, and the ones that live in these files. Two people can break one call from two different files.
    let promises = if what.is_empty() { vec![] } else { crate::requests::promises(&app.db, &p).await? };
    let mut routes: Vec<String> = j["routes"].as_array().into_iter().flatten().filter_map(|r| r.as_str()).filter_map(route).take(100).collect();
    for n in j["promises"].as_array().into_iter().flatten().filter_map(|n| n.as_i64()) { for r in promises.iter().filter(|r| r["id"].as_i64() == Some(n)) { for c in r["contract"].as_array().into_iter().flatten() { routes.extend(route(&format!("{} {}", c["method"].as_str().unwrap_or(""), c["path"].as_str().unwrap_or("")))); } } }
    if !files.is_empty() { routes.extend(sqlx::query_scalar::<_, String>("SELECT name FROM symbols WHERE project_id = $1 AND kind = 'route' AND path = ANY($2) LIMIT 300").bind(&p).bind(&files).fetch_all(&app.db).await?.iter().filter_map(|r| route(r))); }
    routes.sort(); routes.dedup(); routes.truncate(300);
    if what.is_empty() { run!(&app.db, "DELETE FROM intents WHERE project_id = $1 AND device_id = $2", &p, d); announce(&app.db, &p, "people").await?; return Ok(Json(json!({ "overlaps": [] }))); }
    run!(&app.db, "INSERT INTO intents (project_id, user_id, device_id, what, files, routes) VALUES ($1, $2, $3, $4, $5, $6) ON CONFLICT (project_id, device_id) DO UPDATE SET what = excluded.what, files = excluded.files, routes = excluded.routes, at = now_ms()", &p, &who.user, d, what, &files, &routes);
    run!(&app.db, "INSERT INTO doings (project_id, user_id, app, ended, what) VALUES ($1, $2, $3, false, $4)", &p, &who.user, crate::notes::app_of(&app, &who).await?.unwrap_or_default(), what_said(&j).chars().take(300).collect::<String>());
    let links = crate::graph::file_links(&app.db, &p).await?;
    let near: Vec<String> = links.iter().filter(|(a, b)| files.contains(a) != files.contains(b)).map(|(a, b)| if files.contains(a) { b.clone() } else { a.clone() }).collect();
    let overlaps = rows!(&app.db, "SELECT to_jsonb(x) FROM (SELECT u.name who, i.what, (SELECT coalesce(array_agg(DISTINCT f), '{}') FROM unnest(coalesce(i.files, '{}') || coalesce(pr.editing, '{}')) f WHERE f = ANY($3)) same, (SELECT coalesce(array_agg(DISTINCT f), '{}') FROM unnest(coalesce(i.files, '{}') || coalesce(pr.editing, '{}')) f WHERE f = ANY($4) AND f <> ALL($3)) nearby, (SELECT coalesce(array_agg(r ORDER BY r), '{}') FROM unnest(coalesce(i.routes, '{}')) r WHERE r = ANY($7)) same_calls
        FROM (SELECT * FROM presence WHERE project_id = $1 AND seen > now_ms() - 75000 AND device_id <> $2) pr FULL JOIN (SELECT * FROM intents WHERE project_id = $1 AND at > now_ms() - 3600000 AND device_id <> $2) i ON i.device_id = pr.device_id JOIN users u ON u.id = coalesce(i.user_id, pr.user_id) WHERE NOT ($5 AND u.id = $6)) x WHERE cardinality(same) + cardinality(nearby) + cardinality(same_calls) > 0", &p, d, &files, &near, by_address.is_some(), &who.user, &routes);
    let keep = promised(&app.db, &p, &files, &near).await?;
    announce(&app.db, &p, "people").await?;
    // Work that is only on GitHub so far. The branch that Counterpart itself keeps there is not somebody's work.
    let pulls = if files.is_empty() { vec![] } else { rows!(&app.db, "SELECT to_jsonb(x) FROM (SELECT u.number, u.title, u.author, u.url, (SELECT array_agg(f ORDER BY f) FROM unnest(u.files) f WHERE f = ANY($2)) same FROM pulls u LEFT JOIN github g ON g.project_id = u.project_id WHERE u.project_id = $1 AND u.open AND u.files && $2 AND u.number IS DISTINCT FROM g.pull ORDER BY u.updated DESC LIMIT 10) x", &p, &files) };
    Ok(Json(json!({ "overlaps": overlaps, "keep": keep, "pulls": pulls, "broken": crate::testing::near(&app, &p, what_said(&j), &files).await? })))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn path_rule_matches_the_client() {
        let c: Value = serde_json::from_str(include_str!("../../shared/paths.json")).unwrap();
        for p in c["private"].as_array().unwrap() { assert!(!shareable(p.as_str().unwrap()), "{p}"); }
        for p in c["shared"].as_array().unwrap() { assert!(shareable(p.as_str().unwrap()), "{p}"); }
    }
    #[test]
    fn one_call_has_one_name() {
        assert_eq!(route("get /users/:user/"), route("GET /users/{id}?full=1")); assert_eq!(route("POST /").as_deref(), Some("POST /")); assert!(route("users").is_none() && route("GET users").is_none());
    }
    #[test]
    fn notices_real_keys_only() {
        assert_eq!(find_key("url = \"postgres://admin:hunter22@db.company.com/app\""), Some("database password"));
        assert_eq!(find_key("postgres://postgres:postgres@localhost:5432/dev"), None);
        assert_eq!(find_key("postgres://user:${PASSWORD}@prod.company.com"), None);
        assert_eq!(find_key(&format!("xoxb-{}", "1234567890-abc")), Some("Slack token"));
        assert_eq!(find_key("process.env.STRIPE_KEY // sk-... here"), None);
    }
}
