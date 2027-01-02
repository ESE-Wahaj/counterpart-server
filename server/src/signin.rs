//! How calls sign in: named keys of an environment, and whether they still work. A key is written here only as {{its_name}}; its value stays among the hidden values.
use crate::{base::*, calls::{self, Env}, outside, run};
use axum::{Json, extract::{Path, State}};
use serde_json::{Map, Value, json};
use std::{collections::HashMap, sync::Mutex};

/// Kind, and which of its parts are secret.
const KINDS: [(&str, &str); 6] = [("bearer", "token"), ("basic", "pass"), ("header", "value"), ("query", "value"), ("client", "secret"), ("login", "")];
pub const NONE: &str = "none";
pub const FOR_NOW: &str = "For now";
/// Tokens that a sign-in fetched, until they run out. Only in memory.
static HELD: Mutex<Option<HashMap<String, (String, i64)>>> = Mutex::new(None);

/// `literal`: a key somebody typed for one call. Nothing of it is kept.
pub fn read(j: &Value, literal: bool) -> Result<Value, Fail> {
    let (name, kind) = (text(j, "name", 60), text(j, "kind", 20));
    if name.is_empty() || (!literal && [NONE, "for now"].contains(&name.to_lowercase().as_str())) { return fail(400, "Give the key a name of its own, such as Rider."); }
    let Some((_, secret)) = KINDS.iter().find(|k| k.0 == kind) else { return fail(400, "Pick how the key is sent: bearer, basic, header, query, client or login.") };
    let mut out = Map::from_iter([("name".to_string(), json!(name)), ("kind".into(), json!(kind)), ("main".into(), json!(j["main"] == true))]);
    let need: &[&str] = match kind.as_str() { "bearer" => &["token"], "basic" => &["user", "pass"], "header" | "query" => &["key", "value"], "client" => &["url", "id", "secret"], _ => &["call"] };
    for k in need { if j[*k].is_null() || text(j, k, 8000).is_empty() && !j[*k].is_number() { return fail(400, format!("The key {name} is not complete: {k} is missing.")); } }
    for k in ["token", "user", "pass", "key", "value", "url", "id", "secret", "scope", "take", "check"] {
        let v = text(j, k, 8000); if v.is_empty() { continue; }
        if k == *secret && !literal && !v.contains("{{") { return fail(400, format!("Keep the secret of {name} as a hidden value, and write {{{{its_name}}}} here.")); }
        if k != *secret && let Some(x) = crate::code::find_key(&v) { return fail(400, format!("{name} contains what looks like a real {x}. Keep it as a hidden value.")); }
        out.insert(k.into(), json!(v));
    }
    if kind == "header" && reqwest::header::HeaderName::from_bytes(text(j, "key", 200).as_bytes()).is_err() { return fail(400, "This is not the name of a header."); }
    if let Some(c) = out.get("check").and_then(|c| c.as_str()) && (!c.starts_with('/') || c.starts_with("//")) { return fail(400, "The path to test a key with starts with /, such as /me."); }
    if let Some(n) = j["call"].as_i64() { out.insert("call".into(), json!(n)); }
    Ok(Value::Object(out))
}
pub fn read_all(j: &Value) -> Result<Value, Fail> {
    let mut out: Vec<Value> = vec![];
    for a in j.as_array().into_iter().flatten().take(30) {
        let a = read(a, false)?;
        if out.iter().any(|x| x["name"].as_str().unwrap_or("").eq_ignore_ascii_case(a["name"].as_str().unwrap_or(""))) { return fail(400, format!("Two keys are called {}.", a["name"].as_str().unwrap_or(""))); }
        out.push(a);
    }
    if out.iter().filter(|a| a["main"] == true).count() > 1 { return fail(400, "Only one key can be the usual one."); }
    Ok(json!(out))
}

#[derive(Default)]
pub struct Signed { pub headers: Vec<(String, String)>, pub query: Option<(String, String)>, pub secrets: Vec<String> }
/// Finds the key a call asks for. The flag says whether the call named it itself.
pub fn chosen<'a>(e: &'a Env, asked: &str) -> Result<Option<(&'a Value, bool)>, Fail> {
    if asked.eq_ignore_ascii_case(NONE) { return Ok(None); }
    if asked.is_empty() { return Ok(e.auths.iter().find(|a| a["main"] == true).map(|a| (a, false))); }
    match e.auths.iter().find(|a| a["name"].as_str().is_some_and(|n| n.eq_ignore_ascii_case(asked))) {
        Some(a) => Ok(Some((a, true))),
        None => { let all: Vec<&str> = e.auths.iter().filter_map(|a| a["name"].as_str()).collect(); fail(400, format!("{} has no key called {asked}. {}", e.name, if all.is_empty() { "An admin adds one under Keys.".to_string() } else { format!("It has: {}.", all.join(", ")) })) }
    }
}
/// `again`: the token that was held did not work, so fetch a new one.
pub async fn sign(app: &App, who: &Caller, p: &str, e: &Env, a: &Value, again: bool) -> Result<Signed, Fail> {
    let mut missing = vec![];
    let mut get = |k: &str| calls::fill(a[k].as_str().unwrap_or(""), &e.vars, calls::In::Header, &mut missing);
    let (name, kind) = (a["name"].as_str().unwrap_or(""), a["kind"].as_str().unwrap_or(""));
    let (token, user, pass, key, value, url, id, secret, scope) = (get("token"), get("user"), get("pass"), get("key"), get("value"), get("url"), get("id"), get("secret"), get("scope"));
    if !missing.is_empty() { return fail(400, format!("The key {name} has no value for {} in {}. An admin gives it under Keys.", missing.join(", "), e.name)); }
    let base64 = |s: String| { use base64::Engine; base64::engine::general_purpose::STANDARD.encode(s) };
    let one = |k: &str, v: String, hide: Vec<String>| Signed { headers: vec![(k.to_string(), v)], query: None, secrets: hide };
    Ok(match kind {
        "bearer" => one("authorization", format!("Bearer {token}"), vec![token]),
        "basic" => { let b = base64(format!("{user}:{pass}")); one("authorization", format!("Basic {b}"), vec![pass, b]) }
        "header" => one(&key, value.clone(), vec![value]),
        "query" => Signed { headers: vec![], query: Some((key, value.clone())), secrets: vec![value] },
        _ => {
            let held = format!("{} {}", e.id, sha(&format!("{a}{secret}")));
            if !again && let Some((t, until)) = HELD.lock().unwrap().get_or_insert_default().get(&held) && *until > now() { let t = t.clone(); return Ok(one("authorization", format!("Bearer {t}"), vec![t])); }
            let (t, lasts) = if kind == "client" {
                let u = outside::address(app, &url)?;
                let form = [("grant_type", "client_credentials"), ("client_id", id.as_str()), ("client_secret", secret.as_str()), ("scope", scope.as_str())];
                let r = outside::client(app, &u, 15).await?.post(u).header("accept", "application/json").form(&form.iter().filter(|x| !x.1.is_empty()).collect::<Vec<_>>()).send().await.map_err(|_| Fail(axum::http::StatusCode::BAD_REQUEST, format!("Nobody answers at the sign-in address of {name}.")))?;
                let status = r.status().as_u16();
                let j: Value = r.json().await.unwrap_or_default();
                match j["access_token"].as_str() { Some(t) if status < 400 => (t.to_string(), j["expires_in"].as_i64().unwrap_or(600)), _ => return fail(400, format!("The sign-in of {name} was refused ({status}){}.", j["error"].as_str().map_or(String::new(), |e| format!(": {}", e.chars().take(120).collect::<String>())))) }
            } else {
                let c = calls::saved(app, p, a["call"].as_i64().unwrap_or(0)).await?;
                let http = calls::client(app, e).await?;
                // A call that signs in may be a POST also where only reading is allowed: an admin chose it for this.
                let r = Box::pin(calls::fly(app, who, p, e, &http, &{ let mut c = c.clone(); c["auth"] = json!(NONE); c }, &Value::Null, true)).await?;
                let took = r["took"].as_object();
                let t = match a["take"].as_str() { Some(k) => took.and_then(|t| t.get(k)), None => took.and_then(|t| t.get("token").or_else(|| t.values().next())) };
                match t.and_then(|t| t.as_str()) { Some(t) if r["ok"] == true => (t.to_string(), 600), _ => return fail(400, format!("The key {name} signs in with “{}”, and that gave no token{}. Open that call, send it, and keep the token from its answer under Tests.", c["title"].as_str().unwrap_or(""), r["status"].as_i64().map_or(String::new(), |s| format!(" ({s})")))) }
            };
            HELD.lock().unwrap().get_or_insert_default().insert(held, (t.clone(), now() + (lasts - 30).clamp(5, 3300) * 1000));
            one("authorization", format!("Bearer {t}"), vec![t])
        }
    })
}

/// Tries every key of an environment, or the ones that are named, once with and once without it. A path that answers without a key proves nothing.
pub async fn check(app: &App, who: &Caller, p: &str, which: &str, names: &Value) -> Result<Value, Fail> {
    enter(app, who, p, Role::Write, "requests").await?;
    app.limit(format!("keys {p}"), 12.0, 12.0)?;
    let e = calls::env(app, p, which).await?;
    if e.id.is_empty() { return fail(400, "Pick a real environment. The examples have no keys."); }
    if !who.person && !e.agents { return fail(403, format!("Agents may not send calls to {}. An admin can allow it on the Promises page, under Environments.", e.name)); }
    if e.auths.is_empty() { return fail(409, format!("{} has no keys yet. An admin adds them on the Promises page, under Keys.", e.name)); }
    let http = calls::client(app, &e).await?;
    let only: Vec<&str> = names.as_array().into_iter().flatten().filter_map(|n| n.as_str()).collect();
    let mut out = vec![];
    for a in e.auths.iter().filter(|a| only.is_empty() || only.iter().any(|n| a["name"].as_str().unwrap_or("").eq_ignore_ascii_case(n))) {
        let name = a["name"].as_str().unwrap_or("");
        let (state, detail) = match (sign(app, who, p, &e, a, true).await, a["check"].as_str()) {
            (Err(f), _) => ("refused", f.1),
            (Ok(_), None) if ["client", "login"].contains(&a["kind"].as_str().unwrap_or("")) => ("works", "It signs in and gets a token.".to_string()),
            (Ok(_), None) => ("unproven", "Give a path that needs this key, such as /me. Then it can be tested.".into()),
            (Ok(_), Some(path)) => {
                let go = |auth: &str| json!({ "method": "GET", "path": path, "auth": auth });
                let with = calls::fly(app, who, p, &e, &http, &go(name), &Value::Null, true).await;
                let bare = calls::fly(app, who, p, &e, &http, &go(NONE), &Value::Null, true).await;
                let s = |r: &Result<Value, Fail>| r.as_ref().ok().and_then(|r| r["status"].as_i64()).unwrap_or(0);
                match (s(&with), s(&bare)) {
                    (0, _) => ("unreachable", with.map_or_else(|f| f.1, |r| r["failed"].as_str().unwrap_or("No answer.").to_string())),
                    (w @ (401 | 403), _) => ("refused", format!("{path} answers {w} with this key.")),
                    (w, 401 | 403) if w < 400 => ("works", format!("{path} answers {w} with it, and refuses without it.")),
                    (w, b) if w < 400 && b > 0 && b < 400 => ("unproven", format!("{path} answers without a key too, so this says nothing. Give a path that needs the key.")),
                    (w, _) => ("unproven", format!("{path} answers {w}, so this does not say whether the key is good.")),
                }
            }
        };
        out.push(json!({ "name": name, "state": state, "detail": detail, "at": now() }));
    }
    if out.is_empty() { return fail(404, "There is no key with that name."); }
    let seen: Map<String, Value> = out.iter().map(|r| (r["name"].as_str().unwrap_or("").to_string(), r.clone())).collect();
    run!(&app.db, "UPDATE envs SET checked = checked || $2 WHERE id = $1", &e.id, json!(seen));
    announce(&app.db, p, "calls").await?;
    Ok(json!({ "environment": e.name, "keys": out }))
}
pub async fn check_page(State(app): St, who: Caller, Path(p): Path<String>, Json(j): Json<Value>) -> Out { Ok(Json(check(&app, &who, &p, j["env"].as_str().unwrap_or(""), &j["names"]).await?)) }
/// One call with every key, and with none: who may do this, and who may not.
pub async fn each(State(app): St, who: Caller, Path(p): Path<String>, Json(j): Json<Value>) -> Out {
    enter(&app, &who, &p, Role::Write, "requests").await?;
    app.limit(format!("each {}", who.user), 10.0, 10.0)?;
    let e = calls::env(&app, &p, j["env"].as_str().unwrap_or("")).await?;
    if e.auths.is_empty() { return fail(409, format!("{} has no keys yet.", e.name)); }
    let http = calls::client(&app, &e).await?;
    let mut out = vec![];
    for name in std::iter::once(NONE).chain(e.auths.iter().filter_map(|a| a["name"].as_str())) {
        let mut c = j["call"].clone(); c["auth"] = json!(name);
        out.push(match calls::make(&app, &who, &p, &e, &http, &c, &j["vars"]).await { Ok(r) => json!({ "name": name, "status": r["status"], "ms": r["ms"], "failed": r["failed"] }), Err(f) => json!({ "name": name, "failed": f.1 }) });
    }
    announce(&app.db, &p, "calls").await?;
    Ok(Json(json!({ "keys": out })))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_key_is_never_written_down_in_the_open() {
        assert!(read(&json!({ "name": "Rider", "kind": "bearer", "token": "abc" }), false).is_err());
        assert!(read(&json!({ "name": "Rider", "kind": "bearer", "token": "abc" }), true).is_ok());
        assert_eq!(read(&json!({ "name": "Rider", "kind": "bearer", "token": "{{rider}}", "junk": 1 }), false).unwrap(), json!({ "name": "Rider", "kind": "bearer", "main": false, "token": "{{rider}}" }));
        assert!(read(&json!({ "name": "none", "kind": "bearer", "token": "{{a}}" }), false).is_err() && read(&json!({ "name": "x", "kind": "basic", "user": "a" }), false).is_err() && read(&json!({ "name": "x", "kind": "bearer", "token": "{{a}}", "check": "//evil.example" }), false).is_err());
        assert!(read_all(&json!([{ "name": "A", "kind": "bearer", "token": "{{a}}" }, { "name": "a", "kind": "bearer", "token": "{{b}}" }])).is_err());
    }
}
