//! Trying an API: calls the team saved, the places they go to, and sending them. The server makes the call, so keys never reach a browser or an agent.
use crate::{base::*, code, one, outside, rows, run, signin, staging};
use axum::{Json, extract::{Path, State}, http::StatusCode};
use reqwest::{Url, header::{HeaderMap, HeaderName, HeaderValue}};
use serde_json::{Map, Value, json};
use std::{collections::HashMap, time::Instant};

const METHODS: [&str; 7] = ["GET", "POST", "PUT", "PATCH", "DELETE", "HEAD", "OPTIONS"];
const SHOWN: usize = 1_000_000;
/// A header that signs somebody in belongs in a hidden value, not in a call that the whole team reads.
const SIGNS: [&str; 7] = ["authorization", "cookie", "proxy-authorization", "x-api-key", "api-key", "x-auth-token", "x-access-token"];
pub type Vars = HashMap<String, String>;

fn plain_name(s: &str) -> bool { !s.is_empty() && s.len() <= 60 && s.chars().all(|c| c.is_ascii_alphanumeric() || "_-.".contains(c)) }
/// Reads a call from the app or an agent, and refuses what would leak or could never be sent.
pub fn read(j: &Value) -> Result<Value, Fail> {
    let method = text(j, "method", 10).to_uppercase();
    if !METHODS.contains(&method.as_str()) { return fail(400, "Pick a method: GET, POST, PUT, PATCH, DELETE, HEAD or OPTIONS."); }
    let mut path = text(j, "path", 4000);
    if path.contains("://") { return fail(400, "Give only the path, such as /orders/42. The address before it belongs to the environment."); }
    if !path.starts_with('/') { path.insert(0, '/'); }
    let mut headers = Map::new();
    for (k, v) in j["headers"].as_object().into_iter().flatten().take(60) {
        let (k, v) = (k.trim(), v.as_str().map(str::to_string).unwrap_or_else(|| v.to_string()));
        if k.is_empty() { continue; }
        if HeaderName::from_bytes(k.as_bytes()).is_err() || v.len() > 8000 { return fail(400, format!("\"{}\" is not a header that can be sent.", k.chars().take(60).collect::<String>())); }
        if SIGNS.contains(&k.to_lowercase().as_str()) && !v.contains("{{") { return fail(400, format!("The value of {k} would be readable by the whole team. Keep it as a hidden value of the environment, and write {{{{its_name}}}} here.")); }
        headers.insert(k.into(), json!(v));
    }
    let body = j["body"].as_str().map(str::to_string).unwrap_or_else(|| if j["body"].is_null() { String::new() } else { serde_json::to_string_pretty(&j["body"]).unwrap_or_default() });
    if body.len() > 500_000 { return fail(400, "The body is larger than 500 KB."); }
    let mut expect = Map::new();
    if let Some(s) = j["expect"]["status"].as_i64() { if !(100..600).contains(&s) { return fail(400, "A status is a number from 100 to 599."); } expect.insert("status".into(), json!(s)); }
    if let Some(m) = j["expect"]["ms"].as_i64().filter(|m| *m > 0) { expect.insert("ms".into(), json!(m)); }
    if let Some(t) = j["expect"]["contains"].as_str().filter(|t| !t.is_empty()) { expect.insert("contains".into(), json!(t.chars().take(500).collect::<String>())); }
    if let Some(v) = j["expect"].get("json").filter(|v| !v.is_null()) { if v.to_string().len() > 200_000 { return fail(400, "The expected answer is too large."); } expect.insert("json".into(), v.clone()); }
    let mut take = Map::new();
    for (k, v) in j["take"].as_object().into_iter().flatten().take(20) { if !plain_name(k) { return fail(400, "Name a value with letters, numbers and _ only."); } if let Some(p) = v.as_str().filter(|p| !p.is_empty() && p.len() <= 300) { take.insert(k.clone(), json!(p)); } }
    // The answers this call can give. They are samples, so the same rule counts: nothing real that signs somebody in.
    let mut examples = vec![];
    for x in j["examples"].as_array().into_iter().flatten().take(20) {
        let status = x["status"].as_i64().unwrap_or(200);
        if !(100..600).contains(&status) { return fail(400, "A status is a number from 100 to 599."); }
        let body = x["body"].as_str().map(str::to_string).unwrap_or_else(|| if x["body"].is_null() { String::new() } else { serde_json::to_string_pretty(&x["body"]).unwrap_or_default() });
        if body.len() > 50_000 { return fail(400, "An expected answer is larger than 50 KB. Shorten it."); }
        let kind = match text(x, "kind", 100) { k if k.is_empty() => "application/json".to_string(), k => k };
        if HeaderValue::from_str(&kind).is_err() { return fail(400, "This is not a format that can be sent."); }
        examples.push(json!({ "name": text(x, "name", 100), "status": status, "kind": kind, "body": body, "about": text(x, "about", 500) }));
    }
    let whole = json!({ "path": path, "headers": headers, "body": body, "expect": expect, "examples": examples });
    if let Some(k) = code::find_key(&whole.to_string()) { return fail(400, format!("This call contains what looks like a real {k}. Keep it as a hidden value of the environment, and write {{{{its_name}}}} here.")); }
    Ok(json!({ "method": method, "path": path, "headers": headers, "body": body, "expect": expect, "take": take, "examples": examples, "auth": text(j, "auth", 60) }))
}

pub async fn list(State(app): St, who: Caller, Path(p): Path<String>) -> Out {
    enter(&app, &who, &p, Role::Read, "requests").await?;
    Ok(Json(json!({
        "calls": rows!(&app.db, "SELECT to_jsonb(x) FROM (SELECT number, folder, title, about, method, path, headers, body, expect, take, examples, auth, source, by_whom \"by\", edition, updated FROM calls WHERE project_id = $1 ORDER BY lower(folder), number) x", &p),
        "envs": rows!(&app.db, "SELECT to_jsonb(x) FROM (SELECT id, name, url, vars, hidden, writes, agents, auths, checked FROM envs WHERE project_id = $1 ORDER BY created) x", &p),
        "sources": rows!(&app.db, "SELECT to_jsonb(x) FROM (SELECT id, kind, name, address, auto, synced, result, problem FROM api_sources WHERE project_id = $1 ORDER BY created) x", &p),
        "log": rows!(&app.db, "SELECT to_jsonb(x) FROM (SELECT id, user_id \"user\", app, env, number, method, path, status, ms, size, ok, at FROM call_log WHERE project_id = $1 ORDER BY id DESC LIMIT 60) x", &p),
    })))
}
/// Saves one call, or many at once from a file. A number that exists is changed, and only if nobody else changed it meanwhile.
pub async fn save(State(app): St, who: Caller, Path(p): Path<String>, Json(j): Json<Value>) -> Out {
    let room = enter(&app, &who, &p, Role::Write, "requests").await?;
    app.limit(format!("calls {p}"), 60.0, 60.0)?;
    let one = vec![j.clone()];
    let all = j["calls"].as_array().unwrap_or(&one);
    if all.is_empty() || all.len() > 500 { return fail(400, "Save between 1 and 500 calls at a time."); }
    let mut tx = app.db.begin().await?;
    run!(&mut *tx, "SELECT 1 FROM projects WHERE id = $1 FOR UPDATE", &p);
    let (have, mut next): (i64, i32) = sqlx::query_as("SELECT count(*), coalesce(max(number), 0) + 1 FROM calls WHERE project_id = $1").bind(&p).fetch_one(&mut *tx).await?;
    let mut out = vec![];
    for c in all {
        let v = read(c)?;
        let title = match text(c, "title", 160) { t if t.is_empty() => format!("{} {}", v["method"].as_str().unwrap_or(""), v["path"].as_str().unwrap_or("")).chars().take(160).collect(), t => t };
        let (folder, about) = (text(c, "folder", 120), text(c, "about", 4000));
        let n = match c["number"].as_i64() {
            Some(n) => {
                let now: Option<i32> = sqlx::query_scalar("SELECT edition FROM calls WHERE project_id = $1 AND number = $2").bind(&p).bind(n as i32).fetch_optional(&mut *tx).await?;
                match now { None => return fail(404, format!("There is no call {n} any more.")), Some(e) if c["edition"].as_i64().is_some_and(|x| x != i64::from(e)) => return fail(409, "Somebody else changed this call meanwhile. Open it again, or save yours as a new one."), _ => {} }
                run!(&mut *tx, "UPDATE calls SET folder = $3, title = $4, about = $5, method = $6, path = $7, headers = $8, body = $9, expect = $10, take = $11, by_whom = $12, examples = CASE WHEN $13 THEN $14 ELSE examples END, auth = CASE WHEN $16 THEN $15 ELSE auth END, edition = edition + 1, updated = now_ms() WHERE project_id = $1 AND number = $2", &p, n as i32, folder, title, about, v["method"].as_str(), v["path"].as_str(), &v["headers"], v["body"].as_str(), &v["expect"], &v["take"], &who.user, c["examples"].is_array(), &v["examples"], v["auth"].as_str(), c["auth"].is_string());
                n as i32
            }
            None => {
                if have + out.len() as i64 >= 5000 { return fail(400, "This project already has 5,000 saved calls. Remove some first."); }
                run!(&mut *tx, "INSERT INTO calls (project_id, number, folder, title, about, method, path, headers, body, expect, take, by_whom, examples, auth) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14)", &p, next, folder, title, about, v["method"].as_str(), v["path"].as_str(), &v["headers"], v["body"].as_str(), &v["expect"], &v["take"], &who.user, &v["examples"], v["auth"].as_str());
                next += 1; next - 1
            }
        };
        out.push(n);
    }
    if all.len() > 1 { audit(&mut *tx, &room.org, Some(&p), &who.user, "calls.saved", &format!("{} calls", all.len())).await?; }
    announce(&mut *tx, &p, "calls").await?;
    tx.commit().await?;
    Ok(Json(json!({ "saved": out })))
}
pub async fn remove(State(app): St, who: Caller, Path((p, n)): Path<(String, i32)>) -> Out {
    who.person()?;
    enter(&app, &who, &p, Role::Write, "requests").await?;
    run!(&app.db, "DELETE FROM calls WHERE project_id = $1 AND number = $2", &p, n);
    announce(&app.db, &p, "calls").await?;
    Ok(Json(json!({ "ok": true })))
}

/// Where calls go. Only an admin sets one, because its hidden values are sent there.
pub async fn set_env(State(app): St, who: Caller, Path(p): Path<String>, Json(j): Json<Value>) -> Out {
    who.person()?;
    let room = enter(&app, &who, &p, Role::Admin, "").await?;
    app.limit(format!("envs {p}"), 30.0, 10.0)?;
    let name = text(&j, "name", 60);
    if name.is_empty() { return fail(400, "Give it a name, such as Staging."); }
    let u = outside::address(&app, &text(&j, "url", 500))?;
    if u.query().is_some() { return fail(400, "Leave out everything from the ? on."); }
    let id = text(&j, "id", 60);
    let old: Option<(String, Option<Vec<u8>>)> = sqlx::query_as("SELECT url, sealed FROM envs WHERE id = $1 AND project_id = $2").bind(&id).bind(&p).fetch_optional(&app.db).await?;
    if !id.is_empty() && old.is_none() { return fail(404, "This environment was removed."); }
    let new = if id.is_empty() { new_id() } else { id };
    let mut vars = Map::new();
    for (k, v) in j["vars"].as_object().into_iter().flatten().take(100) {
        if !plain_name(k) { return fail(400, format!("\"{}\": use letters, numbers and _ in a name.", k.chars().take(60).collect::<String>())); }
        let v = v.as_str().map(str::to_string).unwrap_or_else(|| v.to_string());
        if let Some(kind) = code::find_key(&v) { return fail(400, format!("{k} looks like a real {kind}. Make it a hidden value.")); }
        vars.insert(k.clone(), json!(v.chars().take(4000).collect::<String>()));
    }
    // Hidden values that were not typed again stay, but only for the server they were given for.
    let same = old.as_ref().is_some_and(|(was, _)| Url::parse(was).is_ok_and(|w| w.origin() == u.origin()));
    let before = match &old { Some((_, Some(s))) if same => open(&app, &new, s)?, _ => Vars::new() };
    let mut hidden = Vars::new();
    for (k, v) in j["hidden"].as_object().into_iter().flatten().take(50) {
        if !plain_name(k) { return fail(400, format!("\"{}\": use letters, numbers and _ in a name.", k.chars().take(60).collect::<String>())); }
        if vars.contains_key(k) { return fail(400, format!("{k} is there twice.")); }
        let v = match v.as_str().filter(|v| !v.is_empty()) { Some(v) => v.chars().take(8000).collect(), None => match before.get(k) { Some(v) => v.clone(), None => return fail(400, format!("Give the value of {k}{}.", if old.is_some() && !same { " again. It is not carried over to another address" } else { "" })) } };
        hidden.insert(k.clone(), v);
    }
    // Left out, the keys stay as they are.
    let auths = if j["auths"].is_array() { Some(signin::read_all(&j["auths"])?) } else { None };
    let every: Vars = vars.iter().map(|(k, _)| (k.clone(), String::new())).chain(hidden.keys().map(|k| (k.clone(), String::new()))).collect();
    let mut lost = vec![]; for a in auths.iter().flat_map(|a| a.as_array()).flatten() { for v in a.as_object().into_iter().flatten().filter_map(|(_, v)| v.as_str()) { fill(v, &every, In::Header, &mut lost); } }
    if !lost.is_empty() { return fail(400, format!("A key uses {}, and this environment has no such value.", lost.join(", "))); }
    let mut names: Vec<String> = hidden.keys().cloned().collect(); names.sort();
    let sealed = if hidden.is_empty() { None } else { Some(seal(&app.set.key, &format!("env {new}"), json!(hidden).to_string().as_bytes())?) };
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM envs WHERE project_id = $1").bind(&p).fetch_one(&app.db).await?;
    if old.is_none() && count >= 20 { return fail(400, "A project has at most 20 environments."); }
    let taken: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM envs WHERE project_id = $1 AND name = $2 AND id <> $3)").bind(&p).bind(&name).bind(&new).fetch_one(&app.db).await?;
    if taken { return fail(409, format!("There is already an environment called {name}.")); }
    run!(&app.db, "INSERT INTO envs (id, project_id, name, url, vars, hidden, sealed, writes, agents, auths) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, coalesce($10, '[]')) ON CONFLICT (id) DO UPDATE SET name = excluded.name, url = excluded.url, vars = excluded.vars, hidden = excluded.hidden, sealed = excluded.sealed, writes = excluded.writes, agents = excluded.agents, auths = coalesce($10, envs.auths)", &new, &p, &name, u.as_str().trim_end_matches('/'), json!(vars), &names, sealed, j["writes"] == true, j["agents"] == true, auths);
    audit(&app.db, &room.org, Some(&p), &who.user, "env.set", &name).await?;
    announce(&app.db, &p, "calls").await?;
    Ok(Json(json!({ "id": new })))
}
pub async fn remove_env(State(app): St, who: Caller, Path((p, id)): Path<(String, String)>) -> Out {
    who.person()?;
    let room = enter(&app, &who, &p, Role::Admin, "").await?;
    let name: Option<String> = sqlx::query_scalar("DELETE FROM envs WHERE id = $1 AND project_id = $2 RETURNING name").bind(&id).bind(&p).fetch_optional(&app.db).await?;
    if let Some(n) = name { audit(&app.db, &room.org, Some(&p), &who.user, "env.removed", &n).await?; announce(&app.db, &p, "calls").await?; }
    Ok(Json(json!({ "ok": true })))
}
fn open(app: &App, id: &str, sealed: &[u8]) -> Result<Vars, Fail> { Ok(serde_json::from_slice(&unseal(&app.set.key, &format!("env {id}"), sealed)?).unwrap_or_default()) }

#[derive(Clone, Copy, PartialEq)]
pub enum In { Path, Header, Body }
/// Made-up data for trying things. No real person, address or number: the names of the sites and the phone numbers are kept free for examples.
fn dummy(name: &str) -> Option<String> {
    fn pick(l: &[&str]) -> String { l[rand::random::<u32>() as usize % l.len()].to_string() }
    const FIRST: [&str; 10] = ["Ada", "Omar", "Mina", "Leo", "Sofia", "Noah", "Zara", "Ivan", "Lina", "Tom"];
    const LAST: [&str; 10] = ["Berg", "Khan", "Silva", "Novak", "Okoro", "Lind", "Rossi", "Haddad", "Mori", "Walker"];
    let n = |most: u32| rand::random::<u32>() % most;
    Some(match name {
        "$first_name" => pick(&FIRST), "$last_name" => pick(&LAST), "$name" => format!("{} {}", pick(&FIRST), pick(&LAST)),
        "$email" => format!("{}.{}@example.com", pick(&FIRST).to_lowercase(), n(100_000)), "$phone" => format!("+1202555{:04}", 100 + n(100)),
        "$company" => format!("{} {}", pick(&["Blue", "North", "Little", "Bright", "Green"]), pick(&["Bakery", "Studio", "Logistics", "Market", "Labs"])),
        "$street" => format!("{} {}", 1 + n(200), pick(&["Example Street", "Sample Road", "Test Avenue"])), "$city" => pick(&["Berlin", "Lahore", "Lisbon", "Nairobi", "Osaka", "Toronto"]), "$country" => pick(&["DE", "PK", "PT", "KE", "JP", "CA"]),
        "$product" => pick(&["Coffee mug", "Desk lamp", "Notebook", "Backpack", "Headphones"]), "$price" => format!("{}.{:02}", 1 + n(200), n(100)), "$currency" => pick(&["EUR", "USD", "GBP"]), "$id" => (1 + n(99_999)).to_string(), "$count" => (1 + n(9)).to_string(), "$bool" => (n(2) == 1).to_string(),
        "$text" => pick(&["Please deliver after five.", "The second one was better.", "This is only a test."]), "$url" => format!("https://example.com/{}", n(10_000)),
        "$date" => crate::vault::day(&json!(now())), "$tomorrow" => crate::vault::day(&json!(now() + 86_400_000)), "$date_time" => format!("{}T12:00:00Z", crate::vault::day(&json!(now()))),
        _ => return None,
    })
}
/// Puts values where {{name}} stands. What it cannot fill is named, so nobody sends "{{id}}" by mistake.
pub fn fill(s: &str, vars: &Vars, at: In, missing: &mut Vec<String>) -> String {
    let (mut out, mut rest) = (String::with_capacity(s.len()), s);
    while let Some(a) = rest.find("{{") {
        let Some(b) = rest[a..].find("}}") else { break };
        let name = rest[a + 2..a + b].trim();
        out.push_str(&rest[..a]);
        let v = match name { "$uuid" => { let r: [u8; 16] = rand::random(); let h = hex(&r); Some(format!("{}-{}-4{}-a{}-{}", &h[..8], &h[8..12], &h[13..16], &h[17..20], &h[20..32])) } "$now" => Some((now() / 1000).to_string()), "$random" => Some((rand::random::<u32>() % 1_000_000).to_string()), n => vars.get(n).cloned().or_else(|| dummy(n)) };
        match v {
            Some(v) => match at {
                In::Header => out.push_str(&v),
                In::Body => { let q = Value::String(v).to_string(); out.push_str(&q[1..q.len() - 1]); }
                In::Path => for b in v.bytes() { if b.is_ascii_alphanumeric() || b"-_.~,:@".contains(&b) { out.push(b as char); } else { out.push_str(&format!("%{b:02X}")); } },
            },
            None => { if !missing.iter().any(|m| m == name) { missing.push(name.to_string()); } out.push_str(&rest[a..a + b + 2]); }
        }
        rest = &rest[a + b + 2..];
    }
    out.push_str(rest); out
}
/// Finds "data.items[0].id" in an answer.
fn dig<'a>(v: &'a Value, path: &str) -> Option<&'a Value> {
    path.trim_start_matches("$.").replace('[', ".").replace(']', "").split('.').filter(|s| !s.is_empty()).try_fold(v, |v, k| match v { Value::Array(a) => k.parse::<usize>().ok().and_then(|i| a.get(i)), Value::Object(o) => o.get(k), _ => None })
}
/// Hides what must not be seen, also where a server repeats it in another writing.
fn hide(mut s: String, secrets: &[String]) -> String { for v in secrets { s = s.replace(v.as_str(), "[hidden]"); } s }

/// Compares an answer with what was expected, and keeps the values that later calls need.
struct Got<'a> { status: u16, ms: i64, words: Option<&'a str>, parsed: Option<&'a Value> }
fn judge(c: &Value, got: &Got, secrets: &[String]) -> (Vec<Value>, Map<String, Value>) {
    let (x, mut checks, mut took) = (&c["expect"], vec![], Map::new());
    if let Some(want) = x["status"].as_i64() { checks.push(json!({ "name": format!("The status is {want}"), "ok": want == i64::from(got.status), "detail": format!("It was {}", got.status) })); }
    if let Some(most) = x["ms"].as_i64() { checks.push(json!({ "name": format!("It answers within {most} ms"), "ok": got.ms <= most, "detail": format!("It took {} ms", got.ms) })); }
    if let Some(t) = x["contains"].as_str() { checks.push(json!({ "name": format!("The answer contains “{t}”"), "ok": got.words.is_some_and(|w| w.contains(t)), "detail": "It does not" })); }
    if let Some(want) = x.get("json") { let wrong = match got.parsed { Some(v) => staging::mismatch(want, Some(v), "response"), None => Some("the answer is not JSON".into()) }; checks.push(json!({ "name": "The answer has the expected shape", "ok": wrong.is_none(), "detail": hide(wrong.unwrap_or_default(), secrets) })); }
    for (k, at) in c["take"].as_object().into_iter().flatten() {
        let found = got.parsed.and_then(|v| dig(v, at.as_str().unwrap_or(""))).filter(|v| !v.is_null() && !v.is_object() && !v.is_array());
        match found { Some(v) => { took.insert(k.clone(), json!(v.as_str().map(str::to_string).unwrap_or_else(|| v.to_string()))); } None => checks.push(json!({ "name": format!("{k} is in the answer"), "ok": false, "detail": format!("Nothing at {}", at.as_str().unwrap_or("")) })) }
    }
    (checks, took)
}
/// Answers from the samples of a call, so it can be tried before a server exists. Nothing is sent, and nothing is logged.
fn sample(c: &Value, call: &Value, vars: &Value) -> Result<Value, Fail> {
    let all = c["examples"].as_array().map(Vec::as_slice).unwrap_or_default();
    let hit = match call["example"].as_u64() { Some(i) => all.get(i as usize), None => c["expect"]["status"].as_i64().and_then(|s| all.iter().find(|x| x["status"] == s)).or_else(|| all.iter().find(|x| x["status"].as_i64().unwrap_or(500) < 400)).or(all.first()) };
    let Some(x) = hit else { return fail(409, "This call has no expected answer yet. Add one under Answers, or send the call to a real environment."); };
    let known: Vars = vars.as_object().into_iter().flatten().take(50).filter_map(|(k, v)| v.as_str().map(|v| (k.clone(), v.to_string()))).collect();
    let (kind, status) = (x["kind"].as_str().unwrap_or(""), x["status"].as_u64().unwrap_or(200) as u16);
    let body = fill(x["body"].as_str().unwrap_or(""), &known, if kind.contains("json") { In::Body } else { In::Header }, &mut vec![]);
    let parsed = serde_json::from_str::<Value>(&body).ok();
    let (checks, took) = judge(c, &Got { status, ms: 0, words: Some(&body), parsed: parsed.as_ref() }, &[]);
    let ok = if checks.is_empty() { status < 400 } else { checks.iter().all(|c| c["ok"] == true) };
    Ok(json!({ "sample": true, "status": status, "says": StatusCode::from_u16(status).ok().and_then(|s| s.canonical_reason()).unwrap_or(""), "ms": 0, "first": 0, "size": body.len(), "cut": false, "kind": kind, "headers": [["content-type", kind]], "body": body, "checks": checks, "took": took, "ok": ok, "url": fill(c["path"].as_str().unwrap_or("/"), &known, In::Path, &mut vec![]) }))
}

pub struct Env { sample: bool, pub id: String, pub name: String, url: String, writes: bool, pub agents: bool, pub vars: Vars, secrets: Vec<String>, pub auths: Vec<Value> }
pub async fn env(app: &App, p: &str, which: &str) -> Result<Env, Fail> {
    let all: Vec<(String, String, String, Value, Option<Vec<u8>>, bool, bool, Value)> = sqlx::query_as("SELECT id, name, url, vars, sealed, writes, agents, auths FROM envs WHERE project_id = $1 ORDER BY created").bind(p).fetch_all(&app.db).await?;
    if which.eq_ignore_ascii_case("examples") && !all.iter().any(|e| e.1.eq_ignore_ascii_case(which)) { return Ok(Env { sample: true, id: String::new(), auths: vec![], name: "Examples".into(), url: String::new(), writes: true, agents: true, vars: Vars::new(), secrets: vec![] }); }
    if all.is_empty() { return fail(409, "This project has no environment yet, so there is nowhere to send a call. An admin adds one on the Promises page, under Environments. Until then, choose Examples to get the expected answer of a saved call."); }
    let hit = if which.is_empty() { if all.len() == 1 { all.first() } else { None } } else { all.iter().find(|e| e.0 == which || e.1.eq_ignore_ascii_case(which)) };
    let Some((id, name, url, vars, sealed, writes, agents, auths)) = hit else { return fail(400, format!("Say which environment: {}.", all.iter().map(|e| e.1.as_str()).collect::<Vec<_>>().join(", "))) };
    let mut v: Vars = vars.as_object().into_iter().flatten().map(|(k, v)| (k.clone(), v.as_str().unwrap_or("").to_string())).collect();
    let hidden = match sealed { Some(s) => open(app, id, s)?, None => Vars::new() };
    let mut secrets = vec![];
    for s in hidden.values().flat_map(|v| std::iter::once(v.as_str()).chain(v.split_whitespace())).filter(|v| v.len() > 3) { for w in [s.to_string(), Value::String(s.into()).to_string().trim_matches('"').to_string(), fill("{{x}}", &HashMap::from([("x".to_string(), s.to_string())]), In::Path, &mut vec![])] { if !secrets.contains(&w) { secrets.push(w); } } }
    longest(&mut secrets);
    v.extend(hidden);
    Ok(Env { sample: false, id: id.clone(), auths: auths.as_array().cloned().unwrap_or_default(), name: name.clone(), url: url.clone(), writes: *writes, agents: *agents, vars: v, secrets })
}

fn longest(s: &mut [String]) { s.sort_by_key(|s| std::cmp::Reverse(s.len())); }
/// Any address at all, for one person who is trying something. It has no values and no keys of the team, so nothing can leak there.
fn anywhere(app: &App, who: &Caller, url: &str) -> Result<Env, Fail> {
    who.person()?;
    let u = outside::address(app, url)?;
    Ok(Env { sample: false, id: String::new(), name: u.host_str().unwrap_or("Any address").to_string(), url: u.origin().ascii_serialization(), writes: true, agents: false, vars: Vars::new(), secrets: vec![], auths: vec![] })
}
/// Makes one call and says what came back. `vars` are values from earlier answers, such as the token of a sign-in.
pub async fn make(app: &App, who: &Caller, p: &str, e: &Env, http: &reqwest::Client, call: &Value, vars: &Value) -> Result<Value, Fail> { fly(app, who, p, e, http, call, vars, false).await }
/// `own`: the server signs in or tests a key by itself. That is not in the list of what people sent, and may write.
#[allow(clippy::too_many_arguments)]
pub async fn fly(app: &App, who: &Caller, p: &str, e: &Env, http: &reqwest::Client, call: &Value, vars: &Value, own: bool) -> Result<Value, Fail> {
    let c = read(call)?;
    if e.sample { return sample(&c, call, vars); }
    let method = c["method"].as_str().unwrap_or("GET").to_string();
    if !who.person && !e.agents { return fail(403, format!("Agents may not send calls to {}. An admin can allow it on the Promises page, under Environments.", e.name)); }
    if !e.writes && !own && !["GET", "HEAD", "OPTIONS"].contains(&method.as_str()) { return fail(403, format!("{method} may change data, and {} is set to reading only. An admin can change that under Environments, if it holds test data.", e.name)); }
    if own && !["GET", "HEAD", "POST"].contains(&method.as_str()) { return fail(400, "Only a call with GET or POST can be used to sign in."); }
    let mut all = e.vars.clone();
    // A value from an answer never replaces a hidden one.
    for (k, v) in vars.as_object().into_iter().flatten().take(50) { if let Some(v) = v.as_str().filter(|v| v.len() <= 8000) { if plain_name(k) { all.insert(k.clone(), v.to_string()); } } }
    let mut missing = vec![];
    let path = fill(c["path"].as_str().unwrap_or("/"), &all, In::Path, &mut missing);
    let mut headers = HeaderMap::new();
    let key = signin::chosen(e, c["auth"].as_str().unwrap_or(""))?;
    for (k, v) in c["headers"].as_object().into_iter().flatten() {
        if staging::SET_BY_US.contains(&k.to_lowercase().as_str()) { continue; }
        let mut without = vec![];
        let v = fill(v.as_str().unwrap_or(""), &all, In::Header, &mut without);
        // "Bearer {{token}}" without a token yet: the key of the environment signs in instead.
        if !without.is_empty() && key.is_some() && k.eq_ignore_ascii_case("authorization") { continue; }
        missing.append(&mut without);
        match (HeaderName::from_bytes(k.as_bytes()), HeaderValue::from_str(&v)) { (Ok(k), Ok(v)) => { headers.insert(k, v); } _ => return fail(400, format!("The header {k} cannot be sent. Its value may have a line break in it.")) }
    }
    let body = fill(c["body"].as_str().unwrap_or(""), &all, In::Body, &mut missing);
    if !missing.is_empty() { return fail(400, format!("There is no value for {}. Add it to {}, or send a call first that takes it from its answer.", missing.join(", "), e.name)); }
    let base = outside::address(app, &e.url)?;
    let Some(to) = Url::parse(&format!("{}{path}", e.url)).ok().filter(|u| u.origin() == base.origin()) else { return fail(400, "This path leads away from the environment's address.") };
    let mut secrets = e.secrets.clone();
    let shown = hide(to.to_string(), &secrets);
    let verb: reqwest::Method = method.parse().map_err(|_| Fail(StatusCode::BAD_REQUEST, "Unknown method.".into()))?;
    let has_body = !body.trim().is_empty() && method != "GET" && method != "HEAD";
    if has_body && !headers.contains_key("content-type") { headers.insert("content-type", HeaderValue::from_static(if serde_json::from_str::<Value>(&body).is_ok() { "application/json" } else { "text/plain; charset=utf-8" })); }
    let mut turn = 0;
    let (answered, began) = loop {
        let (mut heads, mut to) = (headers.clone(), to.clone());
        if let Some((a, named)) = key {
            let s = signin::sign(app, who, p, e, a, turn > 0).await?;
            for (k, v) in s.headers { let (Ok(k), Ok(mut v)) = (HeaderName::from_bytes(k.as_bytes()), HeaderValue::from_str(&v)) else { return fail(400, format!("The key {} cannot be sent. Its value may have a line break in it.", a["name"].as_str().unwrap_or(""))) }; v.set_sensitive(true); if named || !heads.contains_key(&k) { heads.insert(k, v); } }
            if let Some((k, v)) = s.query { to.query_pairs_mut().append_pair(&k, &v); }
            for w in s.secrets { if w.len() > 3 && !secrets.contains(&w) { secrets.push(w); } }
            longest(&mut secrets);
        }
        let mut r = http.request(verb.clone(), to).headers(heads);
        if has_body { r = r.body(body.clone()); }
        let began = Instant::now();
        let got = r.send().await;
        // A token that was fetched earlier may have ended meanwhile. Once more with a new one.
        if turn == 0 && key.is_some_and(|(a, _)| ["client", "login"].contains(&a["kind"].as_str().unwrap_or(""))) && got.as_ref().is_ok_and(|r| r.status() == 401) { turn = 1; continue; }
        break (got, began);
    };
    let mut out = match answered {
        Err(e) => json!({ "failed": if e.is_timeout() { "No answer within 20 seconds." } else if e.is_connect() { "Nobody answers at this address." } else { "The connection broke off." }, "ms": began.elapsed().as_millis() as i64, "size": 0 }),
        Ok(mut res) => {
            let first = began.elapsed().as_millis() as i64;
            let status = res.status();
            let heads: Vec<Value> = res.headers().iter().take(80).map(|(k, v)| json!([k.as_str(), if k == "set-cookie" { format!("{}=[hidden]", v.to_str().unwrap_or("").split('=').next().unwrap_or("")) } else { hide(v.to_str().unwrap_or("(not text)").chars().take(2000).collect(), &secrets) }])).collect();
            let kind = res.headers().get("content-type").and_then(|v| v.to_str().ok()).unwrap_or("").to_string();
            let (mut bytes, mut cut) = (vec![], false);
            loop { match res.chunk().await { Ok(Some(b)) => { bytes.extend_from_slice(&b); if bytes.len() > SHOWN { cut = true; break; } } Ok(None) => break, Err(_) => { cut = true; break; } } }
            let ms = began.elapsed().as_millis() as i64;
            let parsed = if cut { None } else { serde_json::from_slice::<Value>(&bytes).ok() };
            let words = std::str::from_utf8(&bytes).ok().map(str::to_string).or_else(|| (cut || kind.starts_with("text/")).then(|| String::from_utf8_lossy(&bytes).into_owned()));
            let (checks, took) = judge(&c, &Got { status: status.as_u16(), ms, words: words.as_deref(), parsed: parsed.as_ref() }, &secrets);
            json!({ "status": status.as_u16(), "says": status.canonical_reason().unwrap_or(""), "ms": ms, "first": first, "size": bytes.len(), "cut": cut, "kind": kind, "headers": heads, "body": words.map(|w| hide(w, &secrets)), "checks": checks, "took": took })
        }
    };
    // Without a test, an answer below 400 counts as fine.
    let ok = out["failed"].is_null() && match out["checks"].as_array() { Some(l) if !l.is_empty() => l.iter().all(|c| c["ok"] == true), _ => out["status"].as_i64().unwrap_or(500) < 400 };
    out["ok"] = json!(ok); out["url"] = json!(shown);
    if let Some((a, _)) = key { out["key"] = a["name"].clone(); }
    if own { return Ok(out); }
    // The log keeps the call as it was written, with {{names}} and without values, and nothing of the answer.
    run!(&app.db, "INSERT INTO call_log (project_id, user_id, app, env, number, method, path, status, ms, size, ok) VALUES ($1, $2, coalesce((SELECT name FROM tokens WHERE id = $3), ''), $4, $5, $6, $7, $8, $9, $10, $11)", p, &who.user, who.token.as_ref().map(|t| t.id.as_str()), &e.name, call["number"].as_i64().map(|n| n as i32), &method, c["path"].as_str().unwrap_or("").split('?').next().unwrap_or("").chars().take(300).collect::<String>(), out["status"].as_i64().map(|n| n as i32), out["ms"].as_i64().unwrap_or(0) as i32, out["size"].as_i64().unwrap_or(0) as i32, ok);
    Ok(out)
}
pub async fn client(app: &App, e: &Env) -> Result<reqwest::Client, Fail> { if e.sample { return Ok(reqwest::Client::new()); } outside::client(app, &outside::address(app, &e.url)?, 20).await }
pub async fn send(State(app): St, who: Caller, Path(p): Path<String>, Json(j): Json<Value>) -> Out {
    enter(&app, &who, &p, Role::Write, "requests").await?;
    app.limit(format!("send {}", who.user), 120.0, 120.0)?;
    let mut e = if j["env"] == "any" { anywhere(&app, &who, j["url"].as_str().unwrap_or(""))? } else { env(&app, &p, j["env"].as_str().unwrap_or("")).await? };
    let mut call = j["call"].clone();
    // A key that somebody typed for this one call. It is used once and kept nowhere.
    if j["once"].is_object() { who.person()?; let mut o = j["once"].clone(); o["name"] = json!(signin::FOR_NOW); e.auths.push(signin::read(&o, true)?); call["auth"] = json!(signin::FOR_NOW); }
    let http = client(&app, &e).await?;
    let out = make(&app, &who, &p, &e, &http, &call, &j["vars"]).await?;
    announce(&app.db, &p, "calls").await?;
    Ok(Json(out))
}
/// Saved calls by number, folder or all of them, one after the other. Each may use what an earlier one took from its answer.
pub async fn run_saved(app: &App, who: &Caller, p: &str, which: &Value, env_name: &str) -> Result<Value, Fail> {
    enter(app, who, p, Role::Write, "requests").await?;
    app.limit(format!("run {}", who.user), 10.0, 10.0)?;
    let e = env(app, p, env_name).await?;
    let http = client(app, &e).await?;
    let numbers: Option<Vec<i32>> = which["numbers"].as_array().map(|l| l.iter().filter_map(|n| n.as_i64()).map(|n| n as i32).collect());
    let list = rows!(&app.db, "SELECT to_jsonb(x) FROM (SELECT number, title, folder, method, path, headers, body, expect, take, examples, auth FROM calls WHERE project_id = $1 AND ($2::int[] IS NULL OR number = ANY($2)) AND ($3::text IS NULL OR lower(folder) = lower($3)) ORDER BY lower(folder), number LIMIT 200) x", p, numbers, which["folder"].as_str());
    if list.is_empty() { return fail(404, "There are no saved calls like that. See list_calls."); }
    let (mut vars, mut out, began, mut left) = (Map::new(), vec![], Instant::now(), 0);
    for c in &list {
        let c = &{ let mut c = c.clone(); if let Some(k) = which["key"].as_str().filter(|k| !k.is_empty()) { c["auth"] = json!(k); } c };
        if began.elapsed().as_secs() > 45 { left += 1; continue; }
        out.push(match make(app, who, p, &e, &http, c, &Value::Object(vars.clone())).await {
            Ok(r) => { for (k, v) in r["took"].as_object().into_iter().flatten() { vars.insert(k.clone(), v.clone()); } json!({ "number": c["number"], "title": c["title"], "ok": r["ok"], "status": r["status"], "ms": r["ms"], "wrong": r["checks"].as_array().into_iter().flatten().filter(|c| c["ok"] == false).map(|c| format!("{}: {}", c["name"].as_str().unwrap_or(""), c["detail"].as_str().unwrap_or(""))).chain(r["failed"].as_str().map(str::to_string)).collect::<Vec<_>>() }) }
            Err(e) => json!({ "number": c["number"], "title": c["title"], "ok": false, "wrong": [e.1] }),
        });
    }
    announce(&app.db, p, "calls").await?;
    let good = out.iter().filter(|r| r["ok"] == true).count();
    Ok(json!({ "environment": e.name, "worked": good, "failed": out.len() - good, "not_run_in_time": left, "results": out }))
}
pub async fn saved(app: &App, p: &str, n: i64) -> Result<Value, Fail> { one!(&app.db, "SELECT to_jsonb(x) FROM (SELECT number, title, folder, method, path, headers, body, expect, take, examples, auth, edition FROM calls WHERE project_id = $1 AND number = $2) x", p, n as i32).ok_or(Fail(StatusCode::NOT_FOUND, format!("There is no saved call {n}."))) }

#[cfg(test)]
mod tests {
    use super::*;
    fn v(l: &[(&str, &str)]) -> Vars { l.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect() }
    #[test]
    fn values_are_put_in_safely() {
        let mut m = vec![];
        assert_eq!(fill("/a/{{ id }}?q={{q}}", &v(&[("id", "x/../y?z"), ("q", "a b&c")]), In::Path, &mut m), "/a/x%2F..%2Fy%3Fz?q=a%20b%26c");
        assert_eq!(fill(r#"{"n":"{{n}}","i":{{i}}}"#, &v(&[("n", "a\"b\n"), ("i", "3")]), In::Body, &mut m), r#"{"n":"a\"b\n","i":3}"#);
        assert!(m.is_empty());
        assert_eq!(fill("Bearer {{t}} {{", &v(&[]), In::Header, &mut m), "Bearer {{t}} {{"); assert_eq!(m, ["t"]);
        assert_eq!(fill("{{$uuid}}", &v(&[]), In::Path, &mut m).len(), 36);
    }
    #[test]
    fn values_are_found_in_an_answer() {
        let a = json!({ "data": { "items": [{ "id": 7 }], "a": null } });
        assert_eq!(dig(&a, "data.items[0].id"), Some(&json!(7))); assert_eq!(dig(&a, "$.data.items.0.id"), Some(&json!(7))); assert_eq!(dig(&a, "data.items[4].id"), None);
    }
    #[test]
    fn a_call_that_leaks_is_refused() {
        assert!(read(&json!({ "method": "GET", "path": "/x", "headers": { "Authorization": "Bearer abc" } })).is_err());
        assert!(read(&json!({ "method": "GET", "path": "/x", "headers": { "Authorization": "Bearer {{token}}" } })).is_ok());
        assert!(read(&json!({ "method": "GET", "path": "https://evil.example/x" })).is_err() && read(&json!({ "method": "TRACE", "path": "/" })).is_err());
        assert_eq!(read(&json!({ "method": "get", "path": "x" })).unwrap()["path"], "/x");
    }
}
