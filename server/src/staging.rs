//! Promises for an API that already exists, and checking promises on a running copy of the app instead of with its code.
use crate::{base::*, code, one, outside, requests, rows, run};
use axum::{Json, extract::{Path, State}};
use reqwest::Url;
use serde_json::{Value, json};
use std::collections::HashSet;

/// Headers and fields that carry somebody's access. They never belong in a promise, which the whole team reads.
const PRIVATE: [&str; 7] = ["authorization", "cookie", "proxy-authorization", "x-api-key", "api-key", "x-auth-token", "x-access-token"];
const MOST: usize = 600;

/// Adds promises from a Postman collection or an OpenAPI file. The file is read on the person's side, so only the calls they picked arrive here.
pub async fn import(State(app): St, who: Caller, Path(p): Path<String>, Json(j): Json<Value>) -> Out {
    let room = enter(&app, &who, &p, Role::Write, "requests").await?;
    app.limit(format!("import {p}"), 10.0, 4.0)?;
    let groups = j["groups"].as_array().filter(|g| !g.is_empty() && g.len() <= 200).ok_or(Fail(axum::http::StatusCode::BAD_REQUEST, "Pick at least one call, in at most 200 groups.".into()))?;
    let from = match text(&j, "from", 120) { f if f.is_empty() => "a file".to_string(), f => f };
    let mut have: HashSet<(String, String, i64)> = HashSet::new();
    let key = |c: &Value| (c["method"].as_str().unwrap_or("").to_string(), c["path"].as_str().unwrap_or("").to_string(), c["expect"]["status"].as_i64().unwrap_or(0));
    let mut tx = app.db.begin().await?;
    // Holds the project, so the same file sent twice at once is still added once.
    run!(&mut *tx, "SELECT 1 FROM projects WHERE id = $1 FOR UPDATE", &p);
    for c in rows!(&mut *tx, "SELECT jsonb_array_elements(r.contract) FROM promises m JOIN requests r ON r.project_id = m.project_id AND r.number = m.request WHERE m.project_id = $1 AND m.state = 'active'", &p) { have.insert(key(&c)); }
    let (mut made, mut calls, mut already) = (vec![], 0, 0);
    for g in groups {
        let title = text(g, "title", 140);
        if title.is_empty() { return fail(400, "Every group needs a name."); }
        let list = g["contract"].as_array().cloned().unwrap_or_default();
        for (i, part) in list.chunks(30).enumerate() {
            let checked = requests::contract(&json!(part))?;
            let mut keep = vec![];
            for c in checked.as_array().into_iter().flatten() {
                if let Some(h) = c["headers"].as_object().and_then(|h| h.keys().find(|k| PRIVATE.contains(&k.to_lowercase().as_str()))) { return fail(400, format!("{} {} carries {h}. Leave it out: the whole team can read a promise. Give it with the staging address instead.", c["method"].as_str().unwrap_or(""), c["path"].as_str().unwrap_or(""))); }
                if have.insert(key(c)) { keep.push(c.clone()); } else { already += 1; }
            }
            if keep.is_empty() { continue; }
            if let Some(k) = code::find_key(&json!(keep).to_string()) { return fail(400, format!("\"{title}\" contains what looks like a real {k}. Take it out of the file first.")); }
            calls += keep.len();
            if calls > MOST { return fail(400, format!("That is more than {MOST} calls. Pick the ones your team relies on.")); }
            let n: i32 = sqlx::query_scalar("UPDATE projects SET next_request = next_request + 1 WHERE id = $1 RETURNING next_request - 1").bind(&p).fetch_one(&mut *tx).await?;
            let name = if i == 0 { title.clone() } else { format!("{title} ({})", i + 1) };
            run!(&mut *tx, "INSERT INTO requests (project_id, number, title, need, contract, requester, state, replaces, imported) VALUES ($1, $2, $3, $4, $5, $6, 'accepted', '{}', true)", &p, n, name, format!("These calls existed already. {} added them from {from}.", who.name), json!(keep), &who.user);
            run!(&mut *tx, "INSERT INTO promises (project_id, request, state, staging) VALUES ($1, $2, 'active', true)", &p, n);
            requests::log(&mut tx, &p, n, &who.user, "imported", &format!("Added from {from}.")).await?;
            made.push(n);
        }
    }
    if !made.is_empty() { audit(&mut *tx, &room.org, Some(&p), &who.user, "promises.imported", &format!("{calls} calls from {from}")).await?; announce(&mut *tx, &p, "requests").await?; }
    tx.commit().await?;
    Ok(Json(json!({ "promises": made, "calls": calls, "already": already })))
}

pub async fn show(State(app): St, who: Caller, Path(p): Path<String>) -> Out {
    enter(&app, &who, &p, Role::Read, "requests").await?;
    Ok(Json(one!(&app.db, "SELECT jsonb_build_object('url', url, 'header', header, 'writes', writes, 'busy', coalesce(busy > now_ms(), false), 'checked', checked, 'by', by_whom) FROM staging WHERE project_id = $1", &p).unwrap_or(Value::Null)))
}
pub async fn set(State(app): St, who: Caller, Path(p): Path<String>, Json(j): Json<Value>) -> Out {
    who.person()?;
    let room = enter(&app, &who, &p, Role::Admin, "").await?;
    if text(&j, "url", 500).is_empty() {
        run!(&app.db, "DELETE FROM staging WHERE project_id = $1", &p);
        run!(&app.db, "UPDATE promises SET works = NULL, checked = NULL, detail = '' WHERE project_id = $1", &p);
    } else {
        let u = outside::address(&app, &text(&j, "url", 500))?;
        if u.query().is_some() { return fail(400, "Leave out everything from the ? on."); }
        let url = u.as_str().trim_end_matches('/').to_string();
        let old: Option<(String, Option<String>, Option<Vec<u8>>)> = sqlx::query_as("SELECT url, header, sealed FROM staging WHERE project_id = $1").bind(&p).fetch_optional(&app.db).await?;
        let (name, value) = (text(&j, "header", 80), text(&j, "value", 4000));
        let (header, sealed) = if name.is_empty() { (None, None) }
            else if !value.is_empty() {
                if reqwest::header::HeaderName::from_bytes(name.as_bytes()).is_err() || reqwest::header::HeaderValue::from_str(&value).is_err() || SET_BY_US.contains(&name.to_lowercase().as_str()) { return fail(400, "That is not a header that can be sent."); }
                (Some(name.clone()), Some(seal(&app.set.key, &format!("staging {p}"), value.as_bytes())?))
            } else { match old {
                // A key is only ever sent to the server it was given for.
                Some((was, Some(h), Some(s))) if h.eq_ignore_ascii_case(&name) && Url::parse(&was).is_ok_and(|w| w.origin() == u.origin()) => (Some(h), Some(s)),
                _ => return fail(400, format!("Give the value of {name} too. It is not carried over to another address.")),
            } };
        run!(&app.db, "INSERT INTO staging (project_id, url, header, sealed, writes) VALUES ($1, $2, $3, $4, $5) ON CONFLICT (project_id) DO UPDATE SET url = excluded.url, header = excluded.header, sealed = excluded.sealed, writes = excluded.writes", &p, &url, header, sealed, j["writes"] == true);
    }
    audit(&app.db, &room.org, Some(&p), &who.user, "staging.set", "").await?;
    announce(&app.db, &p, "requests").await?;
    Ok(Json(json!({ "ok": true })))
}

/// Starts a check. It runs on by itself, and the page shows the answers as they are written.
pub async fn check(State(app): St, who: Caller, Path(p): Path<String>) -> Out {
    enter(&app, &who, &p, Role::Write, "requests").await?;
    app.limit(format!("staging {p}"), 12.0, 4.0)?;
    let row: Option<(String, Option<String>, Option<Vec<u8>>, bool)> = sqlx::query_as("SELECT url, header, sealed, writes FROM staging WHERE project_id = $1").bind(&p).fetch_optional(&app.db).await?;
    let Some((url, header, sealed, writes)) = row else { return fail(409, "Set the address of the running app first.") };
    let base = outside::address(&app, &url)?;
    let secret = match (header, sealed) { (Some(h), Some(s)) => Some((h, String::from_utf8_lossy(&unseal(&app.set.key, &format!("staging {p}"), &s)?).into_owned())), _ => None };
    let http = outside::client(&app, &base, 10).await?;
    let all = requests::promises(&app.db, &p).await?;
    if all.is_empty() { return fail(409, "There are no promises to check yet."); }
    let mine = run!(&app.db, "UPDATE staging SET busy = now_ms() + 900000 WHERE project_id = $1 AND (busy IS NULL OR busy < now_ms())", &p);
    if mine == 0 { return fail(409, "A check is already running."); }
    announce(&app.db, &p, "requests").await?;
    let n = all.len();
    tokio::spawn(async move {
        let r = run_all(&app, &p, &http, &base, secret, writes, all).await;
        if let Err(e) = r { tracing::warn!(why = e.1, "a staging check stopped"); }
        let _ = sqlx::query("UPDATE staging SET busy = NULL, checked = now_ms(), by_whom = $2 WHERE project_id = $1").bind(&p).bind(&who.name).execute(&app.db).await;
        let _ = announce(&app.db, &p, "requests").await;
    });
    Ok(Json(json!({ "checking": n })))
}
async fn run_all(app: &App, p: &str, http: &reqwest::Client, base: &Url, secret: Option<(String, String)>, writes: bool, all: Vec<Value>) -> Result<(), Fail> {
    let mut left = MOST;
    // One after the other: a test server is often small, and calls may lean on each other.
    for m in all {
        let (mut ok, mut ran, mut lines) = (true, 0, vec![]);
        for c in m["contract"].as_array().into_iter().flatten() {
            let (method, path) = (c["method"].as_str().unwrap_or("GET"), c["path"].as_str().unwrap_or("/"));
            let name = c["name"].as_str().unwrap_or(path);
            if method != "GET" && !writes { lines.push(format!("– {name}: not called, because it changes data")); continue; }
            if left == 0 { lines.push(format!("– {name}: not called, because this check already made {MOST} calls")); continue; }
            left -= 1; ran += 1;
            let problem = call(http, base, c, method, path, secret.as_ref()).await;
            if problem.is_some() { ok = false; }
            lines.push(problem.map_or(format!("✓ {name}"), |w| format!("✗ {name}: {w}")));
        }
        store(app, p, m["id"].as_i64().unwrap_or(0) as i32, if ran == 0 { None } else { Some(ok) }, &lines.join("\n")).await?;
    }
    Ok(())
}
async fn store(app: &App, p: &str, n: i32, works: Option<bool>, detail: &str) -> Result<(), Fail> {
    run!(&app.db, "UPDATE promises SET works = $3, detail = $4, checked = now_ms() WHERE project_id = $1 AND request = $2 AND state = 'active'", p, n, works, code::hide_keys(detail).replace('\0', "").chars().take(6000).collect::<String>());
    Ok(())
}
/// These belong to the connection itself, and a promise may not choose them.
pub const SET_BY_US: [&str; 6] = ["host", "content-length", "connection", "transfer-encoding", "upgrade", "te"];
async fn call(http: &reqwest::Client, base: &Url, c: &Value, method: &str, path: &str, secret: Option<&(String, String)>) -> Option<String> {
    let Some(to) = Url::parse(&format!("{}{path}", base.as_str().trim_end_matches('/'))).ok().filter(|u| u.origin() == base.origin()) else { return Some("the path leads away from the app".into()) };
    let mut r = http.request(method.parse().ok()?, to);
    let mut headers = reqwest::header::HeaderMap::new();
    for (k, v) in c["headers"].as_object().into_iter().flatten().filter(|(k, _)| !SET_BY_US.contains(&k.to_lowercase().as_str())).map(|(k, v)| (k.as_str(), v.as_str().unwrap_or(""))).chain(secret.map(|(k, v)| (k.as_str(), v.as_str()))) {
        if let (Ok(k), Ok(v)) = (reqwest::header::HeaderName::from_bytes(k.as_bytes()), reqwest::header::HeaderValue::from_str(v)) { headers.insert(k, v); }
    }
    if let Some(b) = c.get("body").filter(|_| method != "GET") { r = r.json(b); }
    let hide = |t: String| match secret { Some((_, v)) => { let bare = v.split_whitespace().last().unwrap_or(v); if bare.len() > 3 { t.replace(bare, "[hidden]") } else { t } } None => t };
    let mut res = match r.headers(headers).send().await { Ok(r) => r, Err(e) => return Some(if e.is_timeout() { "no answer within 10 seconds".into() } else { "nobody answered".into() }) };
    let status = res.status().as_u16();
    let mut body = vec![];
    loop { match res.chunk().await { Ok(Some(b)) => { body.extend_from_slice(&b); if body.len() > 2_000_000 { return Some("the answer is larger than 2 MB".into()); } } Ok(None) => break, Err(_) => return Some("the answer stopped halfway".into()) } }
    let said = String::from_utf8_lossy(&body);
    let want = c["expect"]["status"].as_i64().unwrap_or(200);
    if i64::from(status) != want { return Some(hide(format!("expected status {want} but got {status}: {}", said.chars().take(200).collect::<String>()))); }
    let expected = c["expect"].get("json")?;
    match serde_json::from_slice::<Value>(&body) { Ok(v) => mismatch(expected, Some(&v), "response").map(hide), Err(_) => Some(hide(format!("expected JSON but got: {}", said.chars().take(200).collect::<String>()))) }
}
/// The same comparison as on people's computers (src/shared/contract.ts): extra fields are fine, "<string>" matches by type.
pub fn mismatch(want: &Value, got: Option<&Value>, at: &str) -> Option<String> {
    if let Some(kind) = want.as_str().and_then(|s| s.strip_prefix('<')).and_then(|s| s.strip_suffix('>')).filter(|k| ["string", "number", "boolean", "array", "object", "any"].contains(k)) {
        let is = match got { None => "undefined", Some(Value::Null) => "null", Some(Value::Bool(_)) => "boolean", Some(Value::Number(_)) => "number", Some(Value::String(_)) => "string", Some(Value::Array(_)) => "array", Some(Value::Object(_)) => "object" };
        return if kind == "any" { got.is_none().then(|| format!("{at} is missing")) } else { (is != kind).then(|| format!("{at} should be a {kind} but was {is}")) };
    }
    match want {
        Value::Array(w) => { let Some(g) = got.and_then(|g| g.as_array()) else { return Some(format!("{at} should be a list")) }; w.iter().enumerate().find_map(|(i, w)| mismatch(w, g.get(i), &format!("{at}[{i}]"))) }
        Value::Object(w) => { let Some(g) = got.and_then(|g| g.as_object()) else { return Some(format!("{at} should be an object")) }; w.iter().find_map(|(k, w)| mismatch(w, g.get(k), &format!("{at}.{k}"))) }
        Value::Number(w) => (!got.and_then(|g| g.as_f64()).is_some_and(|g| Some(g) == w.as_f64())).then(|| format!("{at} should be {w} but was {}", got.map_or("missing".into(), Value::to_string))),
        _ => (got != Some(want)).then(|| format!("{at} should be {want} but was {}", got.map_or("missing".into(), Value::to_string))),
    }
}
/// A computer that can reach the test server, or a build machine, made the calls itself and says how they went.
pub async fn report(State(app): St, who: Caller, Path(p): Path<String>, Json(j): Json<Value>) -> Out {
    enter(&app, &who, &p, Role::Write, "requests").await?;
    app.limit(format!("staging report {p}"), 20.0, 10.0)?;
    let Some(all) = j["results"].as_array().filter(|r| r.len() <= 2000) else { return fail(400, "Expected a list of results.") };
    for r in all { store(&app, &p, r["id"].as_i64().unwrap_or(0) as i32, r["ok"].as_bool(), r["detail"].as_str().unwrap_or("")).await?; }
    run!(&app.db, "UPDATE staging SET checked = now_ms(), by_whom = $2 WHERE project_id = $1", &p, &who.name);
    announce(&app.db, &p, "requests").await?;
    Ok(Json(json!({ "ok": true })))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn answers_are_compared_like_on_a_computer() {
        let is = |w: Value, g: Value| mismatch(&w, Some(&g), "response");
        assert_eq!(is(json!({ "id": "<number>", "name": "<string>" }), json!({ "id": 1.5, "name": "a", "more": [] })), None);
        assert_eq!(is(json!({ "id": "<number>" }), json!({ "id": "1" })).as_deref(), Some("response.id should be a number but was string"));
        assert_eq!(is(json!({ "a": "<any>" }), json!({})).as_deref(), Some("response.a is missing"));
        assert_eq!(is(json!({ "a": "<any>" }), json!({ "a": null })), None);
        assert_eq!(is(json!([1, 2]), json!([1.0, 2, 3])), None);
        assert_eq!(is(json!([{ "a": true }]), json!([])).as_deref(), Some("response[0] should be an object"));
        assert!(is(json!({}), json!([])).is_some() && is(json!("x"), json!("y")).is_some());
    }
}
