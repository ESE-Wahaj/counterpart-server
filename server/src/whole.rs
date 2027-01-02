//! Bringing in a whole API at once: a Postman collection, an OpenAPI description, or the routes in the shared code. It can be done again at any time, and what the team changed by hand is never written over.
use crate::{analyze, base::*, calls, code, outside, run};
use axum::{Json, extract::{Path, State}, http::StatusCode};
use reqwest::Url;
use serde_json::{Map, Value, json};
use std::{collections::{HashMap, HashSet}, sync::LazyLock};
use regex::Regex;

macro_rules! re { ($n:ident, $s:expr) => { static $n: LazyLock<Regex> = LazyLock::new(|| Regex::new($s).unwrap()); } }
re!(PRIVATE, r"(?i)^(authorization|cookie|proxy-authorization)$|api[-_]?key|token|secret|password|passwd|signature|credential|^(sig|auth|key|pwd|pin|otp|cvv|cvc)$");
re!(SKIP, r"(?i)^(content-length|host|user-agent|accept-encoding|connection|postman-token|cache-control)$");
re!(HOST, r"(?i)^(\{\{[^{}]+\}\}|[a-z][a-z0-9+.-]*://[^/?#]*|[^/?#]*)([^?#]*)(?:\?([^#]*))?");
re!(TESTED, r"(?:to\.have\.status|status\)\.to\.(?:eql|equal|be\.equal)|to\.be\.equal|responseCode\.code\s*===?)\s*\(?\s*(\d{3})");
re!(TAKES, r#"\.set\(\s*["']([\w.-]+)["']\s*,\s*(?:pm\.response\.json\(\)|\w+)\.([\w.\[\]]+)\s*\)"#);
re!(NAMED, r"\{\{\s*([^{}]+?)\s*\}\}");
re!(PLACE, r"^(?::(\w+)[?*+]?|\{([^{}:]+)(?::[^{}]*)?\}|<(?:\w+:)?(\w+)>|\[+(?:\.\.\.)?(\w+)\]+|\$(\w+)|\*\w*)$");
const METHODS: [&str; 7] = ["GET", "POST", "PUT", "PATCH", "DELETE", "HEAD", "OPTIONS"];
const MOST: usize = 1500;

/// One call as it is saved, with the name it has where it came from.
pub struct Found { source: String, call: Value }
#[derive(Default)]
pub struct Api { pub title: String, base: String, found: Vec<Found>, skipped: Vec<String>, key: Value }

fn s<'a>(v: &'a Value, k: &str) -> &'a str { v[k].as_str().unwrap_or("") }
fn put(name: &str) -> String { format!("{{{{{}}}}}", name.trim().chars().map(|c| if c.is_ascii_alphanumeric() || "_-.".contains(c) { c } else { '_' }).collect::<String>()) }
fn cut(t: &str, n: usize) -> String { t.trim().chars().take(n).collect() }
/// What signs somebody in becomes a named value. A name that stands there already stays.
fn clean(v: &mut Value) {
    match v {
        Value::Array(a) => a.iter_mut().for_each(clean),
        Value::Object(o) => for (k, x) in o.iter_mut() { match x { Value::String(t) if PRIVATE.is_match(k) && !t.is_empty() && !t.contains("{{") => *x = json!(put(k)), Value::Object(_) | Value::Array(_) => clean(x), _ => {} } },
        _ => {}
    }
}
/// The type of every value, because the values differ from server to server.
fn shape(v: &Value, deep: usize) -> Value {
    json!(match v { Value::Null => "<any>", Value::Array(_) => "<array>", Value::Bool(_) => "<boolean>", Value::Number(_) => "<number>", Value::String(_) => "<string>", Value::Object(_) if deep > 3 => "<object>", Value::Object(o) => return Value::Object(o.iter().take(60).map(|(k, x)| (k.clone(), shape(x, deep + 1))).collect()) })
}
fn sample(status: i64, kind: &str, body: &str, name: &str, about: &str) -> Value {
    fn hide(v: &mut Value) { match v { Value::Array(a) => { a.truncate(5); a.iter_mut().for_each(hide) } Value::Object(o) => for (k, x) in o.iter_mut() { if x.is_string() && PRIVATE.is_match(k) { *x = json!("example") } else { hide(x) } }, _ => {} } }
    let (body, json) = match serde_json::from_str::<Value>(body) { Ok(mut v) => { hide(&mut v); (serde_json::to_string_pretty(&v).unwrap_or_default(), true) } Err(_) => (body.to_string(), false) };
    let kind = match kind.split(';').next().unwrap_or("").trim() { "" => if json { "application/json" } else { "text/plain" }, k => k };
    json!({ "name": cut(name, 100), "status": status, "kind": kind, "body": body.chars().take(40_000).collect::<String>(), "about": cut(about, 500) })
}
/// Writes a query again. Names in {{ }} stay as they are.
fn query(list: &[(String, String)]) -> String {
    let enc = |t: &str| { let (mut o, mut at) = (String::new(), 0); let e = |x: &str| x.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-_.~,:@/".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect::<String>(); for m in NAMED.find_iter(t) { o += &e(&t[at..m.start()]); o += m.as_str(); at = m.end(); } o + &e(&t[at..]) };
    if list.is_empty() { return String::new(); }
    format!("?{}", list.iter().map(|(k, v)| format!("{}={}", enc(k), enc(&if PRIVATE.is_match(k) && !v.contains("{{") { put(k) } else { v.clone() }))).collect::<Vec<_>>().join("&"))
}

pub fn read(d: &Value) -> Result<Api, Fail> {
    let d = if d["collection"]["item"].is_array() { &d["collection"] } else { d };
    let api = if d["item"].is_array() && d["info"].is_object() { postman(d) } else if d["openapi"].is_string() || d["swagger"].is_string() { openapi(d) } else { return fail(400, "This is neither a Postman collection (version 2) nor an OpenAPI description.") };
    if api.found.is_empty() { return fail(400, format!("There is no call in it that can be sent.{}", api.skipped.first().map_or(String::new(), |x| format!(" {x}.")))); }
    Ok(api)
}

// ---- Postman ----
fn postman(d: &Value) -> Api {
    struct Walk { id: String, api: Api, bases: HashMap<String, usize>, vars: HashMap<String, String> }
    fn part(a: &Value, kind: &str, key: &str) -> String { match &a[kind] { Value::Array(l) => l.iter().find(|x| x["key"] == key).and_then(|x| x["value"].as_str()).unwrap_or("").to_string(), o => s(o, key).to_string() } }
    /// A sign-in that is written with names can go along as a header. Anything else belongs to a key of the environment.
    fn header(a: &Value) -> Option<(String, String)> {
        let named = |v: String, n: &str| if v.contains("{{") { v } else { put(n) };
        match s(a, "type") { "bearer" => Some(("Authorization".into(), format!("Bearer {}", named(part(a, "bearer", "token"), "token")))), "apikey" if part(a, "apikey", "in") != "query" => { let k = part(a, "apikey", "key"); (!k.is_empty()).then(|| (k.clone(), named(part(a, "apikey", "value"), &k))) } _ => None }
    }
    fn walk(w: &mut Walk, items: &[Value], folder: &str, auth: Option<&Value>, deep: usize) {
        for it in items {
            let name = cut(s(it, "name"), 160);
            if let Some(l) = it["item"].as_array() { if deep < 20 { let f = if folder.is_empty() { name } else { format!("{folder} / {name}") }; walk(w, l, &cut(&f, 120), it["auth"].is_object().then_some(&it["auth"]).or(auth), deep + 1); } }
            else if !it["request"].is_null() { if let Err(why) = one(w, it, folder, auth) { w.api.skipped.push(format!("{name}: {why}")); } }
        }
    }
    fn one(w: &mut Walk, it: &Value, folder: &str, auth: Option<&Value>) -> Result<(), String> {
        let r = &it["request"]; let plain = json!({ "url": r }); let r = if r.is_string() { &plain } else { r };
        let method = match s(r, "method") { "" => "GET".into(), m => m.to_uppercase() };
        if !METHODS.contains(&method.as_str()) { return Err(format!("{method} is not a method that can be sent")); }
        let raw = r["url"].as_str().or(r["url"]["raw"].as_str()).unwrap_or("").trim().to_string();
        if raw.is_empty() { return Err("it has no address".into()); }
        let m = HOST.captures(&raw).ok_or("its address cannot be read")?;
        let host = m[1].to_string(); if host.to_lowercase().starts_with("ws") && host.contains("://") { return Err("it is a WebSocket".into()); }
        let real = NAMED.replace_all(&host, |c: &regex::Captures| w.vars.get(&c[1]).cloned().unwrap_or_else(|| c[0].to_string())).trim_end_matches('/').to_string();
        // {{url}} may hold a path of its own, such as https://api.example.com/v1. That belongs to the environment's address.
        *w.bases.entry(real).or_default() += 1;
        let own = |k: &str| r["url"]["variable"].as_array().into_iter().flatten().find(|v| v["key"] == k).and_then(|v| v["value"].as_str()).filter(|v| !v.is_empty()).map(str::to_string);
        let path = m[2].split('/').map(|x| match x.strip_prefix(':') { Some(k) if !k.is_empty() => own(k).unwrap_or_else(|| put(k)), _ => x.to_string() }).collect::<Vec<_>>().join("/");
        let path = format!("/{}", path.trim_start_matches('/'));
        let pairs: Vec<(String, String)> = match r["url"]["query"].as_array() { Some(q) => q.iter().filter(|q| q["disabled"] != true && !s(q, "key").is_empty()).map(|q| (s(q, "key").into(), s(q, "value").into())).collect(), None => m.get(3).map_or("", |x| x.as_str()).split('&').filter(|x| !x.is_empty()).map(|x| { let (k, v) = x.split_once('=').unwrap_or((x, "")); let un = |t: &str| percent(t); (un(k), un(v)) }).collect() };
        let mut headers = Map::new();
        for h in r["header"].as_array().into_iter().flatten() { let (k, v) = (s(h, "key").trim(), s(h, "value")); if k.is_empty() || h["disabled"] == true || SKIP.is_match(k) { continue; } headers.insert(k.into(), json!(if PRIVATE.is_match(k) && !v.contains("{{") { put(k) } else { v.to_string() })); }
        let b = &r["body"]; let mut kind = "";
        let mut body = match s(b, "mode") {
            "raw" => { let t = s(b, "raw"); match serde_json::from_str::<Value>(t) { Ok(mut v) => { let was = v.clone(); clean(&mut v); if v == was { t.to_string() } else { serde_json::to_string_pretty(&v).unwrap_or_default() } } Err(_) => { kind = match s(&b["options"]["raw"], "language") { "xml" => "application/xml", "html" => "text/html", "text" => "text/plain", "json" => "application/json", _ => "" }; t.to_string() } } }
            "urlencoded" => { kind = "application/x-www-form-urlencoded"; query(&b["urlencoded"].as_array().into_iter().flatten().filter(|x| x["disabled"] != true).map(|x| (s(x, "key").to_string(), s(x, "value").to_string())).collect::<Vec<_>>()).trim_start_matches('?').to_string() }
            "formdata" => { let l: Vec<&Value> = b["formdata"].as_array().into_iter().flatten().filter(|x| x["disabled"] != true).collect(); if l.iter().any(|x| x["type"] == "file") { return Err("it sends a file".into()); } kind = "multipart/form-data; boundary=counterpart"; l.iter().map(|x| { let (k, v) = (s(x, "key"), s(x, "value")); format!("--counterpart\r\nContent-Disposition: form-data; name=\"{k}\"\r\n\r\n{}\r\n", if PRIVATE.is_match(k) && !v.contains("{{") { put(k) } else { v.to_string() }) }).collect::<String>() + "--counterpart--\r\n" }
            "graphql" => { let g = &b["graphql"]; let vars = g["variables"].as_str().and_then(|v| serde_json::from_str::<Value>(v).ok()).unwrap_or(json!({})); serde_json::to_string_pretty(&json!({ "query": g["query"], "variables": vars })).unwrap_or_default() }
            "file" => return Err("it sends a file".into()),
            _ => String::new(),
        };
        if ["GET", "HEAD"].contains(&method.as_str()) { body.clear(); kind = ""; }
        if !kind.is_empty() && !headers.keys().any(|k| k.eq_ignore_ascii_case("content-type")) { headers.insert("Content-Type".into(), json!(kind)); }
        let mine = r["auth"].is_object().then_some(&r["auth"]).or(auth); let mut key = "";
        if let Some(a) = mine { if s(a, "type") == "noauth" { key = "none"; } else if let Some((k, v)) = header(a) { if !headers.keys().any(|h| h.eq_ignore_ascii_case(&k)) { headers.insert(k, json!(v)); } } }
        let script = it["event"].as_array().into_iter().flatten().filter(|e| e["listen"] == "test").map(|e| match &e["script"]["exec"] { Value::Array(l) => l.iter().filter_map(|x| x.as_str()).collect::<Vec<_>>().join("\n"), x => x.as_str().unwrap_or("").to_string() }).collect::<Vec<_>>().join("\n");
        let mut take = Map::new(); for c in TAKES.captures_iter(&script).take(20) { take.insert(c[1].into(), json!(&c[2])); }
        let said: Vec<&Value> = it["response"].as_array().into_iter().flatten().filter(|x| x["code"].is_i64()).take(20).collect();
        let good = said.iter().find(|x| (200..300).contains(&x["code"].as_i64().unwrap_or(0)));
        let mut expect = Map::new();
        if let Some(n) = TESTED.captures(&script).and_then(|c| c[1].parse::<i64>().ok()).or(good.and_then(|x| x["code"].as_i64())) { expect.insert("status".into(), json!(n)); }
        if let Some(v) = good.and_then(|x| serde_json::from_str::<Value>(s(x, "body")).ok()) { expect.insert("json".into(), shape(&v, 0)); }
        let examples: Vec<Value> = said.iter().map(|x| sample(x["code"].as_i64().unwrap_or(200), x["header"].as_array().into_iter().flatten().find(|h| s(h, "key").eq_ignore_ascii_case("content-type")).map_or("", |h| s(h, "value")), s(x, "body"), s(x, "name"), "")).collect();
        let about = r["description"].as_str().or(r["description"]["content"].as_str()).unwrap_or("");
        let (id, title) = (it["id"].as_str().or(it["uid"].as_str()).map(str::to_string).unwrap_or_else(|| format!("{folder}/{}", s(it, "name"))), cut(s(it, "name"), 160));
        w.api.found.push(Found { source: format!("postman:{}:{id}", w.id), call: json!({ "folder": if folder.is_empty() { cut(&w.api.title, 120) } else { folder.to_string() }, "title": title, "about": cut(about, 4000), "method": method, "path": format!("{path}{}", query(&pairs)), "headers": headers, "body": body, "expect": expect, "take": take, "examples": examples, "auth": key }) });
        Ok(())
    }
    let mut w = Walk { id: cut(d["info"]["_postman_id"].as_str().unwrap_or(s(&d["info"], "name")), 100), api: Api { title: cut(s(&d["info"], "name"), 120), ..Api::default() }, bases: HashMap::new(), vars: d["variable"].as_array().into_iter().flatten().filter(|v| !PRIVATE.is_match(s(v, "key"))).filter_map(|v| Some((v["key"].as_str()?.to_string(), v["value"].as_str().filter(|x| !x.is_empty())?.to_string()))).collect() };
    // The sign-in of the whole collection is the usual key of the environment, unless it is written with names that other calls fill in.
    let shared = Some(&d["auth"]).filter(|a| header(a).is_some_and(|_| a.to_string().contains("{{")));
    walk(&mut w, d["item"].as_array().map(Vec::as_slice).unwrap_or_default(), "", shared, 0);
    let mut b: Vec<_> = w.bases.iter().filter(|b| b.0.starts_with("http")).collect(); b.sort_by(|a, b| b.1.cmp(a.1).then(a.0.cmp(b.0)));
    w.api.base = b.first().map(|b| b.0.clone()).unwrap_or_default();
    let a = &d["auth"];
    w.api.key = match s(a, "type") { "bearer" => json!({ "kind": "bearer" }), "basic" => json!({ "kind": "basic", "user": part(a, "basic", "username") }), "apikey" => json!({ "kind": if part(a, "apikey", "in") == "query" { "query" } else { "header" }, "key": part(a, "apikey", "key") }), "oauth2" => json!({ "kind": "client", "url": part(a, "oauth2", "accessTokenUrl"), "id": part(a, "oauth2", "clientId"), "scope": part(a, "oauth2", "scope") }), _ => Value::Null };
    w.api
}
fn percent(t: &str) -> String { let (b, mut o, mut i) = (t.as_bytes(), vec![], 0); while i < b.len() { if b[i] == b'%' && let Some(x) = t.get(i + 1..i + 3).and_then(|h| u8::from_str_radix(h, 16).ok()) { o.push(x); i += 3; } else { o.push(if b[i] == b'+' { b' ' } else { b[i] }); i += 1; } } String::from_utf8_lossy(&o).into_owned() }

// ---- OpenAPI ----
fn openapi(d: &Value) -> Api {
    let title = cut(match s(&d["info"], "title") { "" => "API", t => t }, 120);
    let mut api = Api { title: title.clone(), ..Api::default() };
    fn follow<'a>(d: &'a Value, v: &'a Value) -> &'a Value { let mut v = v; for _ in 0..20 { match v["$ref"].as_str().and_then(|r| r.strip_prefix('#')) { Some(r) => v = d.pointer(&percent(r)).unwrap_or(&Value::Null), None => break } } v }
    /// Everything in allOf counts together.
    fn whole(d: &Value, v: &Value, n: usize) -> Value {
        let v = follow(d, v); let Some(all) = v["allOf"].as_array().filter(|_| n < 10) else { return v.clone() };
        let (mut out, mut props, mut must) = (Map::new(), Map::new(), vec![]); let mut own = v.clone(); own.as_object_mut().map(|o| o.remove("allOf"));
        for x in all.iter().map(|x| whole(d, x, n + 1)).chain([own]) { for (k, y) in x.as_object().into_iter().flatten() { match (k.as_str(), y) { ("properties", Value::Object(o)) => props.extend(o.clone()), ("required", Value::Array(l)) => must.extend(l.clone()), _ => { out.insert(k.clone(), y.clone()); } } } }
        out.insert("properties".into(), Value::Object(props)); out.insert("required".into(), json!(must)); Value::Object(out)
    }
    fn kind(v: &Value) -> (String, bool) { match &v["type"] { Value::Array(l) => { let t: Vec<&str> = l.iter().filter_map(|x| x.as_str()).collect(); (t.iter().find(|x| **x != "null").unwrap_or(&"").to_string(), t.contains(&"null")) } t => (t.as_str().unwrap_or("").to_string(), v["nullable"] == true || v["x-nullable"] == true) } }
    fn given(v: &Value) -> Option<Value> { [&v["example"], &v["examples"][0], &v["default"], &v["const"], &v["enum"][0]].into_iter().find(|x| !x.is_null()).cloned() }
    /// Only what the description guarantees: the fields that are required, by type.
    fn sure(d: &Value, v: &Value, deep: usize) -> Value {
        let v = whole(d, v, 0); let (t, empty) = kind(&v);
        if empty || !v["oneOf"].is_null() || !v["anyOf"].is_null() || !v["not"].is_null() { return json!("<any>"); }
        if t == "object" || v["properties"].is_object() { let l: Map<String, Value> = if deep > 3 { Map::new() } else { v["required"].as_array().into_iter().flatten().filter_map(|k| k.as_str()).filter(|k| v["properties"][*k].is_object() && whole(d, &v["properties"][*k], 0)["writeOnly"] != true).map(|k| (k.to_string(), sure(d, &v["properties"][k], deep + 1))).collect() }; return if l.is_empty() { json!("<object>") } else { Value::Object(l) }; }
        json!(match t.as_str() { "integer" | "number" => "<number>", "string" => "<string>", "boolean" => "<boolean>", "array" => "<array>", _ => "<any>" })
    }
    /// Something that fits. `out`: what the server answers, otherwise what is sent.
    fn made(d: &Value, v: &Value, out: bool, name: &str, deep: usize) -> Value {
        let v = whole(d, v, 0); if let Some(x) = given(&v) { return x; }
        for k in ["oneOf", "anyOf"] { if !v[k][0].is_null() && deep < 6 { return made(d, &v[k][0], out, name, deep + 1); } }
        let (t, _) = kind(&v);
        if t == "object" || v["properties"].is_object() { if deep > 4 { return json!({}); } let hidden = if out { "writeOnly" } else { "readOnly" }; return Value::Object(v["properties"].as_object().into_iter().flatten().take(60).filter(|(_, x)| whole(d, x, 0)[hidden] != true).map(|(k, x)| (k.clone(), made(d, x, out, k, deep + 1))).collect()); }
        match t.as_str() {
            "array" => if deep < 5 { json!([made(d, &v["items"], out, name, deep + 1)]) } else { json!([]) },
            "integer" | "number" => if v["minimum"].is_number() { v["minimum"].clone() } else { json!(1) }, "boolean" => json!(true),
            _ if !out && PRIVATE.is_match(name) => json!(put(name)),
            _ => json!(match s(&v, "format") { "email" => "someone@example.com", "date" => "2026-01-01", "date-time" => "2026-01-01T00:00:00Z", "uuid" => "00000000-0000-4000-8000-000000000000", "uri" => "https://example.com", _ => "example" }),
        }
    }
    fn example(d: &Value, m: &Value) -> Option<Value> { if !m["example"].is_null() { return Some(m["example"].clone()); } m["examples"].as_object().and_then(|e| e.values().next()).map(|x| follow(d, x)["value"].clone()).filter(|x| !x.is_null()) }
    fn media(content: &Value) -> Option<(&String, &Value)> { let o = content.as_object()?; o.iter().find(|(k, _)| k.to_lowercase().contains("json")).or(o.iter().next()) }
    let as_text = |v: &Value| match v { Value::String(t) => t.clone(), Value::Null => String::new(), v => serde_json::to_string_pretty(v).unwrap_or_default() };
    for (path, item) in d["paths"].as_object().into_iter().flatten() {
        let item = follow(d, item); if !path.starts_with('/') { continue; }
        for method in METHODS {
            let op = &item[method.to_lowercase()]; if !op.is_object() { continue; }
            if op["deprecated"] == true { api.skipped.push(format!("{method} {path}: the description says it is going away")); continue; }
            let mut params: Vec<&Value> = vec![]; for x in item["parameters"].as_array().into_iter().flatten().chain(op["parameters"].as_array().into_iter().flatten()) { let x = follow(d, x); params.retain(|y| y["name"] != x["name"] || y["in"] != x["in"]); params.push(x); }
            let value = |x: &Value| { let n = s(x, "name"); if PRIVATE.is_match(n) { return put(n); } match example(d, x).or_else(|| given(&whole(d, if x["schema"].is_object() { &x["schema"] } else { x }, 0))) { Some(Value::Array(l)) => l.iter().map(&as_text).collect::<Vec<_>>().join(","), Some(v) if !v.is_object() => as_text(&v), _ => put(n) } };
            let mut to = path.clone(); for x in params.iter().filter(|x| x["in"] == "path") { let n = s(x, "name"); to = to.replace(&format!("{{{n}}}"), &value(x)); }
            to += &query(&params.iter().filter(|x| x["in"] == "query" && x["required"] == true).map(|x| (s(x, "name").to_string(), value(x))).collect::<Vec<_>>());
            let mut headers = Map::new(); for x in params.iter().filter(|x| x["in"] == "header" && x["required"] == true && !SKIP.is_match(s(x, "name")) && !s(x, "name").eq_ignore_ascii_case("accept") && !s(x, "name").eq_ignore_ascii_case("authorization")) { headers.insert(s(x, "name").into(), json!(value(x))); }
            let mut body = String::new();
            if !["GET", "HEAD"].contains(&method) {
                let content = &follow(d, &op["requestBody"])["content"];
                if let Some((k, m)) = media(content) {
                    let v = example(d, m).unwrap_or_else(|| made(d, &m["schema"], false, "", 0));
                    if k.contains("json") { let mut v = v; clean(&mut v); body = as_text(&v); } else if k.contains("urlencoded") { headers.insert("Content-Type".into(), json!(k)); body = query(&v.as_object().into_iter().flatten().map(|(k, v)| (k.clone(), as_text(v))).collect::<Vec<_>>()).trim_start_matches('?').into(); } else if k.contains("multipart") || k.contains("octet") { api.skipped.push(format!("{method} {path}: it sends a file")); continue; } else { headers.insert("Content-Type".into(), json!(k)); body = as_text(&v); }
                } else if let Some(x) = params.iter().find(|x| x["in"] == "body") { let mut v = made(d, &x["schema"], false, "", 0); clean(&mut v); body = as_text(&v); }
            }
            let mut told = vec![]; let mut expect = Map::new();
            for (code, r) in op["responses"].as_object().into_iter().flatten() {
                let r = follow(d, r); let n = match code.to_uppercase().strip_suffix("XX").and_then(|x| x.parse::<i64>().ok()) { Some(x) => x * 100, None => code.parse().unwrap_or(0) }; if !(100..600).contains(&n) { continue; }
                let (k, schema, ex) = match media(&r["content"]) { Some((k, m)) => (k.as_str(), &m["schema"], example(d, m)), None => ("", &r["schema"], None) };
                let v = ex.or_else(|| schema.is_object().then(|| made(d, schema, true, "", 0)));
                told.push(sample(n, k, &v.as_ref().map(&as_text).unwrap_or_default(), "", s(r, "description")));
                if (200..300).contains(&n) && !expect.contains_key("status") { expect.insert("status".into(), json!(n)); if schema.is_object() && (k.is_empty() || k.contains("json")) { let x = sure(d, schema, 0); if x != "<any>" { expect.insert("json".into(), x); } } }
            }
            told.truncate(20);
            let free = |l: &Value| l.as_array().is_some_and(|l| l.is_empty() || l.iter().any(|x| x.as_object().is_some_and(|o| o.is_empty())));
            let folder = op["tags"][0].as_str().map(str::to_string).unwrap_or_else(|| path.split('/').find(|x| !x.is_empty() && !x.starts_with('{') && *x != "api" && !(x.starts_with('v') && x[1..].chars().all(|c| c.is_ascii_digit()))).unwrap_or(&title).to_string());
            let name = [s(op, "summary"), s(op, "operationId")].into_iter().find(|x| !x.is_empty()).map(str::to_string).unwrap_or_else(|| format!("{method} {path}"));
            api.found.push(Found { source: format!("openapi:{title}:{method} {path}"), call: json!({ "folder": cut(&folder, 120), "title": cut(&name, 160), "about": cut(s(op, "description"), 4000), "method": method, "path": to, "headers": headers, "body": body, "expect": expect, "take": {}, "examples": told, "auth": if free(if op["security"].is_array() { &op["security"] } else { &d["security"] }) { "none" } else { "" } }) });
        }
    }
    let server = &d["servers"][0];
    api.base = match server["url"].as_str() { Some(u) => { let mut u = u.to_string(); for (k, v) in server["variables"].as_object().into_iter().flatten() { u = u.replace(&format!("{{{k}}}"), s(v, "default")); } u } None if d["host"].is_string() => format!("{}://{}{}", d["schemes"][0].as_str().unwrap_or("https"), s(d, "host"), s(d, "basePath")), None => String::new() }.trim_end_matches('/').to_string();
    let schemes = d["components"]["securitySchemes"].as_object().or(d["securityDefinitions"].as_object());
    api.key = schemes.and_then(|o| o.values().next()).map_or(Value::Null, |a| match (s(a, "type"), s(a, "scheme").to_lowercase().as_str()) { ("http", "basic") | ("basic", _) => json!({ "kind": "basic" }), ("apiKey", _) if s(a, "in") != "cookie" => json!({ "kind": if s(a, "in") == "query" { "query" } else { "header" }, "key": s(a, "name") }), ("oauth2", _) => json!({ "kind": "client", "url": a["flows"]["clientCredentials"]["tokenUrl"].as_str().or(a["tokenUrl"].as_str()).unwrap_or("") }), _ => json!({ "kind": "bearer" }) });
    api
}

// ---- the routes in the code itself ----
fn from_code(routes: Vec<(String, String)>) -> Api {
    let mut api = Api { title: "The shared code".into(), ..Api::default() };
    for (name, file) in routes {
        let Some((m, path)) = name.split_once(' ') else { continue };
        let method = if m == "ANY" { "GET" } else { m }; if !METHODS.contains(&method) || !path.starts_with('/') { continue; }
        let to = path.split('/').enumerate().map(|(i, x)| match PLACE.captures(x) { Some(c) => put(&(1..6).find_map(|n| c.get(n)).map_or(format!("part{i}"), |x| x.as_str().to_string())), None => x.to_string() }).collect::<Vec<_>>().join("/");
        api.found.push(Found { source: format!("code:{method} {path}"), call: json!({ "folder": cut(path.split('/').find(|x| !x.is_empty() && *x != "api" && !PLACE.is_match(x)).unwrap_or("Routes"), 120), "title": cut(&name, 160), "about": format!("Found in {file}."), "method": method, "path": to, "headers": {}, "body": if ["POST", "PUT", "PATCH"].contains(&method) { "{\n}" } else { "" }, "expect": {}, "take": {}, "examples": [], "auth": "" }) });
    }
    api
}
/// The same address with other names for its parts is the same call.
fn form(method: &str, path: &str) -> String { format!("{method} {}", NAMED.replace_all(path.split('?').next().unwrap_or(""), "*").trim_end_matches('/')) }

/// Puts calls in, or brings them up to date. `dry` only counts.
async fn keep(app: &App, p: &str, by: &str, api: &mut Api, dry: bool) -> Result<Value, Fail> {
    if api.found.len() > MOST { return fail(400, format!("This has {} calls. At most {MOST} can come in at once.", api.found.len())); }
    let mut tx = app.db.begin().await?;
    run!(&mut *tx, "SELECT 1 FROM projects WHERE id = $1 FOR UPDATE", p);
    type Old = (i32, Option<String>, i32, Option<i32>, String, String, Value);
    let old: Vec<Old> = sqlx::query_as("SELECT number, source, edition, source_edition, method, path, jsonb_build_object('folder', folder, 'title', title, 'about', about, 'method', method, 'path', path, 'headers', headers, 'body', body, 'expect', expect, 'take', take, 'examples', examples, 'auth', auth) FROM calls WHERE project_id = $1").bind(p).fetch_all(&mut *tx).await?;
    let by_source: HashMap<&str, &Old> = old.iter().filter_map(|o| Some((o.1.as_deref()?, o))).collect();
    // A family is everything that came from the same place. Its members are found by name, the calls of others by their address.
    let family = |s: &str| s.rsplit_once(':').map_or(s.to_string(), |x| x.0.to_string());
    let families: HashSet<String> = api.found.iter().map(|f| family(&f.source)).collect();
    let others: HashSet<String> = old.iter().filter(|o| o.1.as_deref().is_none_or(|s| !families.contains(&family(s)))).map(|o| form(&o.4, &o.5)).collect();
    let (mut next, mut count) = (old.iter().map(|o| o.0).max().unwrap_or(0) + 1, old.len());
    let (mut added, mut changed, mut yours, mut same, mut there, mut seen, mut list) = (0, 0, vec![], 0, 0, HashSet::new(), vec![]);
    for f in &mut api.found {
        let mut name = f.source.chars().take(400).collect::<String>(); let mut n = 2; while !seen.insert(name.clone()) { name = format!("{} {n}", f.source.chars().take(390).collect::<String>()); n += 1; }
        let v = match calls::read(&f.call) { Ok(v) => v, Err(e) => { api.skipped.push(format!("{}: {}", s(&f.call, "title"), e.1.trim_end_matches('.'))); continue; } };
        let c = json!({ "folder": f.call["folder"], "title": f.call["title"], "about": f.call["about"], "method": v["method"], "path": v["path"], "headers": v["headers"], "body": v["body"], "expect": v["expect"], "take": v["take"], "examples": v["examples"], "auth": v["auth"] });
        let line = |did: &str| json!({ "did": did, "method": v["method"], "path": v["path"], "title": f.call["title"], "folder": f.call["folder"] });
        match by_source.get(name.as_str()) {
            Some(o) if o.6 == c => same += 1,
            Some(o) if o.3 != Some(o.2) => { yours.push(s(&f.call, "title").to_string()); }
            Some(o) => { changed += 1; list.push(line("changed")); run!(&mut *tx, "UPDATE calls SET folder = $3, title = $4, about = $5, method = $6, path = $7, headers = $8, body = $9, expect = $10, take = $11, examples = $12, auth = $13, by_whom = $14, edition = edition + 1, source_edition = edition + 1, updated = now_ms() WHERE project_id = $1 AND number = $2", p, o.0, s(&c, "folder"), s(&c, "title"), s(&c, "about"), s(&c, "method"), s(&c, "path"), &c["headers"], s(&c, "body"), &c["expect"], &c["take"], &c["examples"], s(&c, "auth"), by); }
            None if others.contains(&form(s(&c, "method"), s(&c, "path"))) => there += 1,
            None => {
                if count >= 5000 { return fail(400, "This project would have more than 5,000 saved calls. Remove some first."); }
                run!(&mut *tx, "INSERT INTO calls (project_id, number, folder, title, about, method, path, headers, body, expect, take, examples, auth, by_whom, source, source_edition) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, 1)", p, next, s(&c, "folder"), s(&c, "title"), s(&c, "about"), s(&c, "method"), s(&c, "path"), &c["headers"], s(&c, "body"), &c["expect"], &c["take"], &c["examples"], s(&c, "auth"), by, &name);
                next += 1; count += 1; added += 1; list.push(line("new"));
            }
        }
    }
    let gone: Vec<&str> = old.iter().filter(|o| o.1.as_deref().is_some_and(|x| families.contains(&family(x)) && !seen.contains(x))).map(|o| s(&o.6, "title")).collect();
    // Names that nothing gives a value to yet.
    let have: Vec<String> = sqlx::query_scalar("SELECT k FROM envs, jsonb_object_keys(vars) k WHERE project_id = $1 UNION SELECT unnest(hidden) FROM envs WHERE project_id = $1 UNION SELECT k FROM calls, jsonb_object_keys(take) k WHERE project_id = $1").bind(p).fetch_all(&mut *tx).await?;
    let taken: HashSet<&str> = have.iter().map(String::as_str).chain(api.found.iter().flat_map(|f| f.call["take"].as_object().into_iter().flatten().map(|x| x.0.as_str()))).collect();
    let mut missing: Vec<String> = vec![];
    for f in &api.found { for c in NAMED.captures_iter(&format!("{} {} {}", s(&f.call, "path"), f.call["headers"], s(&f.call, "body"))) { let n = c[1].to_string(); if !n.starts_with('$') && !taken.contains(n.as_str()) && !missing.contains(&n) && missing.len() < 60 { missing.push(n); } } }
    let out = json!({ "title": api.title, "new": added, "changed": changed, "same": same, "already_there": there, "changed_by_your_team": yours, "no_longer_in_it": gone, "left_out": api.skipped.iter().take(100).collect::<Vec<_>>(), "values_needed": missing, "address": api.base, "key": api.key, "calls": list.iter().take(500).collect::<Vec<_>>() });
    if dry { tx.rollback().await?; return Ok(out); }
    if added + changed > 0 { announce(&mut *tx, p, "calls").await?; }
    tx.commit().await?;
    Ok(out)
}
/// Several files count together.
fn sum(all: Vec<Value>) -> Value {
    let mut it = all.into_iter(); let Some(mut a) = it.next() else { return Value::Null };
    for b in it { for (k, v) in b.as_object().into_iter().flatten() { match (&mut a[k], v) { (Value::Number(x), Value::Number(y)) => a[k] = json!(x.as_i64().unwrap_or(0) + y.as_i64().unwrap_or(0)), (Value::Array(x), Value::Array(y)) => { for i in y { if !x.contains(i) { x.push(i.clone()); } } } (x @ (Value::Null | Value::String(_)), y) if x.as_str().unwrap_or("").is_empty() => *x = y.clone(), _ => {} } } }
    a
}

// ---- where it comes from ----
const TRY: [&str; 9] = ["/openapi.json", "/swagger.json", "/v3/api-docs", "/api/openapi.json", "/api-json", "/swagger/v1/swagger.json", "/docs/openapi.json", "/api/docs.json", "/api-docs"];
async fn load(app: &App, u: &Url, key: Option<&str>) -> Result<(u16, String), Fail> {
    let mut r = outside::client(app, u, 20).await?.get(u.clone()).header("accept", "application/json, application/yaml, */*");
    if let Some(k) = key { r = r.header("x-api-key", k); }
    let mut r = r.send().await.map_err(|_| Fail(StatusCode::BAD_REQUEST, format!("Nobody answers at {}.", u.host_str().unwrap_or("this address"))))?;
    let (status, mut body) = (r.status().as_u16(), vec![]);
    while let Some(b) = r.chunk().await.map_err(|_| Fail(StatusCode::BAD_REQUEST, "The connection broke off.".into()))? { body.extend_from_slice(&b); if body.len() > 12_000_000 { return fail(400, "This description is larger than 12 MB."); } }
    Ok((status, String::from_utf8_lossy(&body).into_owned()))
}
enum Text { Json(Box<Value>), Yaml(String), Other }
fn text_of(t: &str) -> Text { match serde_json::from_str::<Value>(t.trim_start_matches('\u{feff}')) { Ok(v) if v.is_object() => Text::Json(Box::new(v)), _ if t.lines().take(400).any(|l| l.starts_with("openapi:") || l.starts_with("swagger:")) => Text::Yaml(t.into()), _ => Text::Other } }
/// A description at an address. If the address is only the server, the usual places are tried.
async fn at(app: &App, given: &str) -> Result<Text, Fail> {
    let u = outside::address(app, given)?;
    let (status, body) = load(app, &u, None).await?;
    if status < 300 { match text_of(&body) { Text::Json(v) if v["openapi"].is_string() || v["swagger"].is_string() || v["item"].is_array() || v["collection"].is_object() => return Ok(Text::Json(v)), Text::Yaml(t) => return Ok(Text::Yaml(t)), _ => {} } }
    let base = u.path().trim_end_matches('/').to_string();
    if !base.ends_with(".json") && !base.ends_with(".yaml") && !base.ends_with(".yml") { for t in TRY { let mut x = u.clone(); x.set_query(None); x.set_path(&format!("{base}{t}")); if let Ok((s, b)) = load(app, &x, None).await && s < 300 { match text_of(&b) { Text::Json(v) if v["openapi"].is_string() || v["swagger"].is_string() => return Ok(Text::Json(v)), Text::Yaml(t) => return Ok(Text::Yaml(t)), _ => {} } } } }
    if status >= 400 { return fail(400, format!("{} answers {status}, and no API description was found in the usual places either.", u.host_str().unwrap_or(""))); }
    fail(400, "There is no OpenAPI description or Postman collection at this address, nor in the usual places such as /openapi.json.")
}
fn postman_at(path: &str) -> Result<Url, Fail> { Url::parse(&format!("{}{path}", std::env::var("POSTMAN_API_URL").unwrap_or("https://api.getpostman.com".into()).trim_end_matches('/'))).map_err(|_| Fail(StatusCode::INTERNAL_SERVER_ERROR, "Postman's address is not set up right.".into())) }
async fn from_postman(app: &App, key: &str, path: &str) -> Result<Value, Fail> {
    let (status, body) = load(app, &postman_at(path)?, Some(key)).await?;
    match status { 200..300 => serde_json::from_str(&body).map_err(|_| Fail(StatusCode::BAD_REQUEST, "Postman's answer could not be read.".into())), 401 | 403 => fail(400, "Postman refused this key. Make a new one in Postman, under your picture, Settings, API keys."), 429 => fail(400, "Postman allows no more calls for the moment. Try again later."), s => fail(400, format!("Postman answered {s}.")) }
}
/// Everything one connected place holds, brought in.
async fn sync(app: &App, p: &str, id: &str, by: &str) -> Result<Value, Fail> {
    let row: Option<(String, String, Option<Vec<u8>>)> = sqlx::query_as("SELECT kind, address, sealed FROM api_sources WHERE id = $1 AND project_id = $2").bind(id).bind(p).fetch_optional(&app.db).await?;
    let Some((kind, address, sealed)) = row else { return fail(404, "This connection was removed.") };
    let go = async {
        let mut out = vec![];
        if kind == "postman" {
            let key = String::from_utf8_lossy(&unseal(&app.set.key, &format!("source {id}"), &sealed.unwrap_or_default())?).into_owned();
            let ids: Vec<String> = if address.is_empty() { from_postman(app, &key, "/collections").await?["collections"].as_array().into_iter().flatten().filter_map(|c| c["uid"].as_str().map(str::to_string)).take(50).collect() } else { address.split(',').map(str::to_string).collect() };
            for c in ids { if !c.chars().all(|x| x.is_ascii_alphanumeric() || x == '-') { continue; } let d = from_postman(app, &key, &format!("/collections/{c}")).await?; match read(&d) { Ok(mut api) => out.push(keep(app, p, by, &mut api, false).await?), Err(e) => out.push(json!({ "left_out": [format!("{}: {}", s(&d["collection"]["info"], "name"), e.1)] })) } }
        } else { match at(app, &address).await? { Text::Json(d) => out.push(keep(app, p, by, &mut read(&d)?, false).await?), _ => return fail(400, "This description is written in YAML. Give its JSON address, or bring it in as a file in the app.") } }
        Ok(sum(out))
    };
    let r = go.await;
    let short = |v: &Value| json!({ "new": v["new"], "changed": v["changed"], "same": v["same"], "values_needed": v["values_needed"], "no_longer_in_it": v["no_longer_in_it"], "changed_by_your_team": v["changed_by_your_team"], "address": v["address"], "key": v["key"] });
    match &r { Ok(v) => run!(&app.db, "UPDATE api_sources SET synced = now_ms(), result = $2, problem = NULL WHERE id = $1", id, short(v)), Err(e) => run!(&app.db, "UPDATE api_sources SET synced = now_ms(), problem = $2 WHERE id = $1", id, &e.1) };
    announce(&app.db, p, "calls").await?;
    r
}
/// Places that stay in step by themselves, once an hour.
pub async fn sweep(app: &App) -> Result<(), Fail> {
    let due: Vec<(String, String, String)> = sqlx::query_as("UPDATE api_sources SET synced = now_ms() WHERE id IN (SELECT s.id FROM api_sources s JOIN projects p ON p.id = s.project_id WHERE s.auto AND p.paused IS NULL AND coalesce(s.synced, 0) < now_ms() - 3600000 LIMIT 3) RETURNING id, project_id, by_whom").fetch_all(&app.db).await?;
    for (id, p, by) in due { let app = app.clone(); tokio::spawn(async move { if let Err(e) = sync(&app, &p, &id, &by).await { tracing::info!(why = e.1, "an API could not be brought up to date"); } }); }
    Ok(())
}

/// `from`: content, address, source, postman, files or code. `dry`: only say what would happen.
pub async fn bring(app: &App, who: &Caller, p: &str, j: &Value) -> Result<Value, Fail> {
    let room = enter(app, who, p, Role::Write, "requests").await?;
    room.open()?;
    app.limit(format!("whole {p}"), 20.0, 10.0)?;
    let dry = j["dry"] == true; let from = s(j, "from");
    let out = match from {
        "content" => { let v = if j["content"].is_object() { j["content"].clone() } else { match text_of(s(j, "content")) { Text::Json(v) => *v, Text::Yaml(_) => return fail(400, "This is YAML. Give it as JSON, or bring the file in through the app, which reads both."), Text::Other => return fail(400, "This is not valid JSON.") } }; keep(app, p, &who.user, &mut read(&v)?, dry).await? }
        "address" => {
            let given = s(j, "address"); let u = outside::address(app, given)?;
            // An agent may only look where the project already sends its calls.
            if !who.person { let ours: Vec<String> = sqlx::query_scalar("SELECT url FROM envs WHERE project_id = $1 AND agents UNION SELECT address FROM api_sources WHERE project_id = $1 AND kind = 'address'").bind(p).fetch_all(&app.db).await?; if !ours.iter().any(|x| Url::parse(x).is_ok_and(|x| x.origin() == u.origin())) { return fail(403, "An agent can only read the description from a server that is an environment of this project. A person can connect another address on the Promises page, under Bring in."); } }
            match at(app, given).await? { Text::Json(d) => keep(app, p, &who.user, &mut read(&d)?, dry).await?, Text::Yaml(t) if who.person => return Ok(json!({ "yaml": t })), _ => return fail(400, "This description is written in YAML. Give its JSON address, or bring it in as a file in the app.") }
        }
        "source" => {
            let list: Vec<(String, String)> = sqlx::query_as("SELECT id, name FROM api_sources WHERE project_id = $1 ORDER BY created").bind(p).fetch_all(&app.db).await?; let want = s(j, "name");
            let pick: Vec<_> = list.iter().filter(|x| want.is_empty() || x.0 == want || x.1.eq_ignore_ascii_case(want)).collect();
            if pick.is_empty() { return fail(404, if list.is_empty() { "No Postman account or API address is connected yet. An admin connects one on the Promises page, under Bring in. Until then you can bring in the routes of the code, or a file.".into() } else { format!("Connected are: {}.", list.iter().map(|x| x.1.as_str()).collect::<Vec<_>>().join(", ")) }); }
            let mut all = vec![]; for x in pick { all.push(sync(app, p, &x.0, &who.user).await?); } sum(all)
        }
        "files" => {
            enter(app, who, p, Role::Read, "code:read").await?;
            let list: Vec<(String, Vec<u8>)> = sqlx::query_as("SELECT t.path, t.hash FROM tree t JOIN blobs b ON b.project_id = t.project_id AND b.hash = t.hash WHERE t.project_id = $1 AND b.size < 12000000 AND t.path ~* '(postman_collection|(^|/)(openapi|swagger)[^/]*)\\.json$' ORDER BY t.path LIMIT 20").bind(p).fetch_all(&app.db).await?;
            let mut all = vec![]; for (path, h) in list { if let Text::Json(d) = text_of(&String::from_utf8_lossy(&code::read_blob(&app.db, p, h).await?)) { match read(&d) { Ok(mut a) => all.push(keep(app, p, &who.user, &mut a, dry).await?), Err(e) => all.push(json!({ "left_out": [format!("{path}: {}", e.1)] })) } } }
            if all.is_empty() { return fail(404, "The shared code has no Postman collection and no OpenAPI file in JSON. Bring in the routes of the code instead."); } sum(all)
        }
        "code" => {
            enter(app, who, p, Role::Read, "code:read").await?;
            let l: Vec<(String, String)> = sqlx::query_as("SELECT DISTINCT ON (name) name, path FROM symbols WHERE project_id = $1 AND kind = 'route' ORDER BY name, path LIMIT 1500").bind(p).fetch_all(&app.db).await?;
            let mut api = from_code(l.into_iter().filter(|(_, f)| analyze::is_code(f)).collect()); if api.found.is_empty() { return fail(404, "No routes were found in the shared code."); }
            keep(app, p, &who.user, &mut api, dry).await?
        }
        _ => return fail(400, "Say where from: content, address, source, files or code."),
    };
    if !dry && out["new"].as_i64().unwrap_or(0) + out["changed"].as_i64().unwrap_or(0) > 0 { audit(&app.db, &room.org, Some(p), &who.user, "calls.saved", &format!("{} new and {} changed calls, from {}", out["new"], out["changed"], match from { "code" => "the code", "files" => "files in the code", "source" => "a connected place", _ => s(&out, "title") })).await?; }
    Ok(out)
}
pub async fn page(State(app): St, who: Caller, Path(p): Path<String>, Json(j): Json<Value>) -> Out { Ok(Json(bring(&app, &who, &p, &j).await?)) }
/// Which collections a Postman key opens. The key is not kept here.
pub async fn look(State(app): St, who: Caller, Path(p): Path<String>, Json(j): Json<Value>) -> Out {
    who.person()?; enter(&app, &who, &p, Role::Admin, "").await?;
    app.limit(format!("whole {p}"), 20.0, 10.0)?;
    let v = from_postman(&app, s(&j, "key").trim(), "/collections").await?;
    Ok(Json(json!(v["collections"].as_array().into_iter().flatten().take(200).map(|c| json!({ "uid": c["uid"], "name": c["name"], "updated": c["updatedAt"] })).collect::<Vec<_>>())))
}
pub async fn connect(State(app): St, who: Caller, Path(p): Path<String>, Json(j): Json<Value>) -> Out {
    who.person()?; let room = enter(&app, &who, &p, Role::Admin, "").await?;
    let kind = s(&j, "kind"); let id = new_id();
    let name = match text(&j, "name", 60) { n if n.is_empty() => if kind == "postman" { "Postman".into() } else { "API description".into() }, n => n };
    let (address, sealed) = match kind {
        "postman" => { let k = s(&j, "key").trim(); if k.is_empty() { return fail(400, "Give the key from Postman."); } from_postman(&app, k, "/collections").await?; (j["collections"].as_array().into_iter().flatten().filter_map(|c| c.as_str()).filter(|c| c.chars().all(|x| x.is_ascii_alphanumeric() || x == '-')).take(50).collect::<Vec<_>>().join(","), Some(seal(&app.set.key, &format!("source {id}"), k.as_bytes())?)) }
        "address" => (outside::address(&app, s(&j, "address"))?.to_string(), None),
        _ => return fail(400, "Connect Postman, or an address."),
    };
    let n: i64 = sqlx::query_scalar("SELECT count(*) FROM api_sources WHERE project_id = $1").bind(&p).fetch_one(&app.db).await?; if n >= 10 { return fail(400, "At most ten places can be connected."); }
    run!(&app.db, "INSERT INTO api_sources (id, project_id, kind, name, address, sealed, auto, by_whom) VALUES ($1, $2, $3, $4, $5, $6, $7, $8)", &id, &p, kind, &name, &address, sealed, j["auto"] == true, &who.user);
    audit(&app.db, &room.org, Some(&p), &who.user, "api.connected", &name).await?;
    match sync(&app, &p, &id, &who.user).await { Ok(v) => Ok(Json(json!({ "id": id, "result": v }))), Err(e) => { run!(&app.db, "DELETE FROM api_sources WHERE id = $1", &id); Err(e) } }
}
pub async fn unlink(State(app): St, who: Caller, Path((p, id)): Path<(String, String)>) -> Out {
    who.person()?; let room = enter(&app, &who, &p, Role::Admin, "").await?;
    let name: Option<String> = sqlx::query_scalar("DELETE FROM api_sources WHERE id = $1 AND project_id = $2 RETURNING name").bind(&id).bind(&p).fetch_optional(&app.db).await?;
    if let Some(n) = name { audit(&app.db, &room.org, Some(&p), &who.user, "api.disconnected", &n).await?; announce(&app.db, &p, "calls").await?; }
    Ok(Json(json!({ "ok": true })))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_collection_keeps_its_folders_names_tests_and_answers_but_no_key() {
        let d = json!({ "info": { "name": "Shop", "_postman_id": "abc" }, "variable": [{ "key": "baseUrl", "value": "https://api.example.com/v1" }], "auth": { "type": "bearer", "bearer": [{ "key": "token", "value": "real-secret" }] }, "item": [
            { "name": "Auth", "item": [{ "id": "1", "name": "Sign in", "request": { "method": "POST", "url": { "raw": "{{baseUrl}}/login" }, "auth": { "type": "noauth" }, "body": { "mode": "raw", "raw": "{\"email\":\"a@b.c\",\"password\":\"hunter22\"}" } }, "event": [{ "listen": "test", "script": { "exec": ["pm.test('ok', () => pm.response.to.have.status(201));", "const j = pm.response.json();", "pm.environment.set('token', j.data.token);"] } }], "response": [{ "name": "Fine", "code": 201, "header": [{ "key": "Content-Type", "value": "application/json; charset=utf-8" }], "body": "{\"data\":{\"token\":\"abc\"}}" }] }] },
            { "name": "Orders", "item": [{ "name": "Deep", "item": [{ "id": "2", "name": "One order", "request": { "url": { "raw": "{{baseUrl}}/orders/:id?api_key=123&full=yes&note={{n}}", "variable": [{ "key": "id", "value": "" }] }, "header": [{ "key": "X-Api-Key", "value": "topsecret" }] } }] }] },
            { "id": "3", "name": "Form", "request": { "method": "POST", "url": "https://api.example.com/v1/form", "body": { "mode": "urlencoded", "urlencoded": [{ "key": "name", "value": "Ada Berg" }] } } }, { "name": "Upload", "request": { "method": "POST", "url": "{{baseUrl}}/up", "body": { "mode": "file" } } }] });
        let a = read(&d).ok().unwrap(); let c = |i: usize| &a.found[i].call;
        assert_eq!((a.title.as_str(), a.base.as_str(), a.found.len(), a.skipped.len()), ("Shop", "https://api.example.com/v1", 3, 1)); assert_eq!(a.key["kind"], "bearer");
        assert_eq!((s(c(0), "path"), s(c(0), "auth"), c(0)["expect"]["status"].as_i64(), s(&c(0)["take"], "token")), ("/login", "none", Some(201), "data.token"));
        assert!(s(c(0), "body").contains("{{password}}")); assert_eq!(c(0)["expect"]["json"], json!({ "data": { "token": "<string>" } })); assert!(!s(&c(0)["examples"][0], "body").contains("abc"));
        assert_eq!((s(c(1), "folder"), s(c(1), "path"), s(&c(1)["headers"], "X-Api-Key")), ("Orders / Deep", "/orders/{{id}}?api_key={{api_key}}&full=yes&note={{n}}", "{{X-Api-Key}}"));
        assert_eq!((s(c(2), "body"), s(&c(2)["headers"], "Content-Type"), s(c(2), "path")), ("name=Ada%20Berg", "application/x-www-form-urlencoded", "/v1/form"));
        let all = a.found.iter().map(|f| f.call.to_string()).collect::<String>(); for k in ["hunter22", "topsecret", "real-secret", "api_key=123"] { assert!(!all.contains(k), "{k}"); }
    }
    #[test]
    fn a_description_becomes_calls_that_can_be_sent() {
        let d = json!({ "openapi": "3.0.0", "info": { "title": "Shop" }, "servers": [{ "url": "https://{r}.example.com/", "variables": { "r": { "default": "eu" } } }], "security": [{ "k": [] }], "components": { "securitySchemes": { "k": { "type": "apiKey", "in": "header", "name": "X-Key" } }, "schemas": { "Order": { "allOf": [{ "type": "object", "required": ["id"], "properties": { "id": { "type": "integer" } } }, { "properties": { "note": { "type": "string" }, "next": { "$ref": "#/components/schemas/Order" } } }] } } },
            "paths": { "/orders/{id}": { "parameters": [{ "name": "id", "in": "path", "required": true, "schema": { "type": "integer" } }], "get": { "tags": ["Orders"], "summary": "One order", "responses": { "200": { "description": "Fine", "content": { "application/json": { "schema": { "$ref": "#/components/schemas/Order" } } } }, "404": { "description": "Not there" } } } }, "/login": { "post": { "security": [], "requestBody": { "content": { "application/json": { "schema": { "type": "object", "properties": { "email": { "type": "string", "format": "email" }, "password": { "type": "string" } } } } } }, "responses": { "201": {} } } }, "/old": { "get": { "deprecated": true } } } });
        let a = read(&d).ok().unwrap(); let c = |t: &str| &a.found.iter().find(|f| f.source.ends_with(t)).unwrap().call;
        assert_eq!((a.base.as_str(), a.found.len(), a.skipped.len(), s(&a.key, "key")), ("https://eu.example.com", 2, 1, "X-Key"));
        let o = c("GET /orders/{id}"); assert_eq!((s(o, "path"), s(o, "auth"), s(o, "folder")), ("/orders/{{id}}", "", "Orders")); assert_eq!(o["expect"], json!({ "status": 200, "json": { "id": "<number>" } })); assert_eq!(o["examples"].as_array().unwrap().len(), 2);
        let l = c("POST /login"); assert_eq!(s(l, "auth"), "none"); assert!(s(l, "body").contains("{{password}}") && s(l, "body").contains("someone@example.com"));
        assert!(read(&json!({ "a": 1 })).is_err());
    }
    #[test]
    fn routes_of_the_code_get_named_places() {
        let a = from_code([("GET /api/orders/:id", "a.ts"), ("POST /users/{user_id:int}/x", "b.py"), ("GET /p/<int:n>", "c.py"), ("ANY /files/*", "d.go")].map(|(a, b)| (a.into(), b.into())).to_vec());
        assert_eq!(a.found.iter().map(|f| s(&f.call, "path")).collect::<Vec<_>>(), ["/api/orders/{{id}}", "/users/{{user_id}}/x", "/p/{{n}}", "/files/{{part2}}"]);
        assert_eq!(form("GET", "/a/{{x}}/b?c=1"), form("GET", "/a/{{y}}/b/"));
    }
}
