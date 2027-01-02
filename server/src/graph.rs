//! The project map, search, and the summary agents read when they start.
use crate::{analyze, code, base::*, recall::{self, Of}, requests, rows, teams};
use axum::{Json, extract::{Path, Query, State}};
use serde_json::{Value, json};
use std::{collections::{HashMap, HashSet}, sync::{Arc, LazyLock, Mutex}};

type Links = Arc<Vec<(String, String)>>;
static LINKS: LazyLock<Mutex<HashMap<String, (i32, Links)>>> = LazyLock::new(Default::default);

/// Which file uses which. Kept until the next version, because resolving imports needs every path.
pub async fn file_links(db: &sqlx::PgPool, p: &str) -> Result<Links, Fail> {
    let head: Option<i32> = sqlx::query_scalar("SELECT head FROM projects WHERE id = $1").bind(p).fetch_one(db).await?;
    let head = head.unwrap_or(0);
    if let Some((h, l)) = LINKS.lock().unwrap().get(p) { if *h == head { return Ok(l.clone()); } }
    let paths: Vec<String> = sqlx::query_scalar("SELECT path FROM tree WHERE project_id = $1").bind(p).fetch_all(db).await?;
    let imports: Vec<(String, String)> = sqlx::query_as("SELECT path, spec FROM imports WHERE project_id = $1").bind(p).fetch_all(db).await?;
    let files: HashSet<&str> = paths.iter().map(String::as_str).collect();
    let mut out: Vec<(String, String)> = imports.iter().filter_map(|(a, s)| analyze::resolve(a, s, &files).filter(|b| b != a).map(|b| (a.clone(), b))).collect();
    out.sort(); out.dedup();
    let l = Arc::new(out);
    let mut cache = LINKS.lock().unwrap();
    if cache.len() > 500 { cache.clear(); }
    cache.insert(p.into(), (head, l.clone()));
    Ok(l)
}

struct Known { name: String, path: String, line: i32, snippet: String }
/// Routes read from the code, plus ones a promise proves exist when the code is written in a way we cannot read.
async fn routes(db: &sqlx::PgPool, p: &str, promises: &[Value]) -> Result<Vec<Known>, Fail> {
    let mut out: Vec<Known> = sqlx::query_as::<_, (String, String, i32, String)>("SELECT name, path, line, snippet FROM symbols WHERE project_id = $1 AND kind = 'route' ORDER BY path, line LIMIT 3000").bind(p).fetch_all(db).await?.into_iter().map(|(name, path, line, snippet)| Known { name, path, line, snippet }).collect();
    for pr in promises {
        for c in pr["contract"].as_array().into_iter().flatten() {
            let (method, path) = (c["method"].as_str().unwrap_or(""), c["path"].as_str().unwrap_or("").split(['?', '#']).next().unwrap_or(""));
            if c["expect"]["status"].as_i64().unwrap_or(500) >= 400 || out.iter().any(|k| analyze::calls_route(method, path, &k.name)) { continue; }
            let word = path.split('/').rev().find(|w| w.chars().filter(|c| c.is_alphabetic()).count() >= 3).unwrap_or("");
            let built: Vec<(String, Vec<u8>)> = sqlx::query_as("SELECT t.path, t.hash FROM changes c JOIN tree t ON t.project_id = $1 AND t.path = c.path JOIN blobs b ON b.project_id = $1 AND b.hash = t.hash WHERE c.project_id = $1 AND c.version = $2 AND b.size < 300000 AND t.path !~* '(^|[/._-])(tests?|spec|__tests__)([/._-]|$)' ORDER BY t.path LIMIT 12").bind(p).bind(pr["version"].as_i64().unwrap_or(0) as i32).fetch_all(db).await?;
            let mut at: Option<(String, i32)> = None;
            for (f, h) in built.into_iter().filter(|(f, _)| analyze::is_code(f)) {
                let text = String::from_utf8_lossy(&code::read_blob(db, p, h).await?).into_owned();
                match text.lines().position(|l| !word.is_empty() && l.contains(word)) { Some(i) => { at = Some((f, i as i32 + 1)); break; } None => at = at.or(Some((f, 1))) }
            }
            if let Some((file, line)) = at { out.push(Known { name: format!("{method} {path}"), path: file, line, snippet: format!("Built for request #{}, \"{}\". Tested call:\n{}", pr["id"], pr["title"].as_str().unwrap_or(""), serde_json::to_string_pretty(c).unwrap_or_default()).chars().take(1500).collect() }); }
        }
    }
    Ok(out)
}

pub async fn graph(State(app): St, who: Caller, Path(p): Path<String>) -> Out {
    enter(&app, &who, &p, Role::Read, "code:read").await?;
    let db = &app.db;
    let (files, links, promises, people) = tokio::try_join!(
        async { Ok::<_, Fail>(sqlx::query_as::<_, (String, String, i32)>("SELECT path, author, version FROM tree WHERE project_id = $1 ORDER BY path").bind(&p).fetch_all(db).await?) },
        file_links(db, &p), requests::promises(db, &p), async { Ok(sqlx::query_as::<_, (String, String)>("SELECT u.id, u.name FROM users u WHERE u.id IN (SELECT user_id FROM project_members WHERE project_id = $1 UNION SELECT author FROM tree WHERE project_id = $1 UNION SELECT requester FROM requests WHERE project_id = $1)").bind(&p).fetch_all(db).await?) })?;
    let routes = routes(db, &p, &promises).await?;
    let asked: Vec<(i32, String, String, String, Option<i32>)> = sqlx::query_as("SELECT number, title, requester, state, version FROM requests WHERE project_id = $1 AND state NOT IN ('declined','cancelled') ORDER BY number DESC LIMIT 500").bind(&p).fetch_all(db).await?;
    let built: Vec<(i32, String)> = sqlx::query_as("SELECT r.number, c.path FROM requests r JOIN changes c ON c.project_id = $1 AND c.version = r.version JOIN tree t ON t.project_id = $1 AND t.path = c.path WHERE r.project_id = $1 AND r.state NOT IN ('declined','cancelled') LIMIT 5000").bind(&p).fetch_all(db).await?;
    let notes: Vec<(i32, String, String, String, String, String)> = sqlx::query_as("SELECT number, title, kind, author, state, folder FROM notes WHERE project_id = $1 ORDER BY updated DESC LIMIT 2000").bind(&p).fetch_all(db).await?;
    let targets: Vec<(i32, String)> = sqlx::query_as("SELECT note, target FROM note_links WHERE project_id = $1").bind(&p).fetch_all(db).await?;

    let (asked, built, promises) = if who.may("requests") { (asked, built, promises) } else { Default::default() };
    let (notes, targets) = if who.may("notes") { (notes, targets) } else { Default::default() };
    let mut nodes = Vec::with_capacity(files.len() + routes.len() + 64);
    let mut edges: HashSet<(String, String, &str)> = HashSet::new();
    let known: HashSet<&str> = files.iter().map(|f| f.0.as_str()).collect();
    let owner: HashMap<&str, &str> = files.iter().map(|f| (f.0.as_str(), f.1.as_str())).collect();
    for (id, name) in &people { nodes.push(json!({ "id": format!("m:{id}"), "kind": "member", "label": name, "member": id })); }
    for (path, author, version) in &files { nodes.push(json!({ "id": format!("f:{path}"), "kind": "file", "label": path, "member": author, "version": version })); }
    for (a, b) in links.iter() { edges.insert((format!("f:{a}"), format!("f:{b}"), "uses")); }
    for r in &routes {
        let id = format!("c:{}:{}", r.path, r.name);
        nodes.push(json!({ "id": id, "kind": "route", "label": r.name, "member": owner.get(r.path.as_str()), "path": r.path, "line": r.line }));
        edges.insert((format!("f:{}", r.path), id, "offers"));
    }
    for (n, title, from, state, _) in &asked { nodes.push(json!({ "id": format!("r:{n}"), "kind": "request", "label": title, "member": from, "state": state, "number": n })); edges.insert((format!("m:{from}"), format!("r:{n}"), "asked")); }
    for (n, path) in &built { edges.insert((format!("r:{n}"), format!("f:{path}"), "built")); }
    for pr in &promises { for c in pr["contract"].as_array().into_iter().flatten() { for r in &routes {
        if analyze::calls_route(c["method"].as_str().unwrap_or(""), c["path"].as_str().unwrap_or(""), &r.name) { edges.insert((format!("m:{}", pr["requester"].as_str().unwrap_or("")), format!("c:{}:{}", r.path, r.name), "relies")); }
    } } }
    for (n, title, kind, author, state, folder) in &notes { nodes.push(json!({ "id": format!("n:{n}"), "kind": kind, "label": title, "member": author, "number": n, "state": state, "folder": folder })); }
    // A link may name a note, a file by path or name, a route, or a request like #12.
    let by_title: HashMap<String, i32> = notes.iter().map(|n| (n.1.to_lowercase(), n.0)).collect();
    let mut by_name: HashMap<&str, Option<&str>> = HashMap::new();
    for f in &known { let short = f.rsplit('/').next().unwrap_or(f); by_name.entry(short).and_modify(|v| *v = None).or_insert(Some(f)); }
    let numbers: HashSet<i32> = asked.iter().map(|a| a.0).collect();
    for (n, t) in &targets {
        let to = if let Some(x) = by_title.get(&t.to_lowercase()) { Some(format!("n:{x}")) } else if known.contains(t.as_str()) { Some(format!("f:{t}")) } else if let Some(Some(f)) = by_name.get(t.as_str()) { Some(format!("f:{f}")) }
            else if let Some(x) = t.strip_prefix('#').and_then(|x| x.parse::<i32>().ok()).filter(|x| numbers.contains(x)) { Some(format!("r:{x}")) } else { routes.iter().find(|r| &r.name == t).map(|r| format!("c:{}:{}", r.path, r.name)) };
        if let Some(to) = to { if to != format!("n:{n}") { edges.insert((format!("n:{n}"), to, "about")); } }
    }
    let head: Option<i32> = sqlx::query_scalar("SELECT head FROM projects WHERE id = $1").bind(&p).fetch_one(db).await?;
    let mut links: Vec<_> = edges.into_iter().collect(); links.sort();
    Ok(Json(json!({ "version": head, "nodes": nodes, "links": links.into_iter().map(|(a, b, k)| json!({ "from": a, "to": b, "kind": k })).collect::<Vec<_>>() })))
}

pub fn ts_query(want: &[String]) -> String { want.iter().flat_map(|w| std::iter::once(w.as_str()).chain(analyze::similar(w).iter().copied())).map(|w| format!("'{}':*", w.replace(['\'', '\\'], ""))).collect::<Vec<_>>().join(" | ") }
pub async fn lookup(db: &sqlx::PgPool, p: &str, q: &str, limit: usize) -> Result<Vec<Value>, Fail> {
    let want = analyze::words(&q.chars().take(2000).collect::<String>());
    if want.is_empty() { return Ok(vec![]); }
    let rows: Vec<(String, String, String, i32, String)> = sqlx::query_as("SELECT kind, name, path, line, snippet FROM symbols WHERE project_id = $1 AND words @@ $2::tsquery ORDER BY ts_rank(words, $2::tsquery) DESC LIMIT 300").bind(p).bind(ts_query(&want)).fetch_all(db).await?;
    let mut found: Vec<(f64, String, Known)> = rows.into_iter().map(|(k, name, path, line, snippet)| (analyze::score(&want, &name, &path, &snippet, k == "route"), k, Known { name, path, line, snippet })).collect();
    let have: HashSet<(String, String)> = found.iter().map(|f| (f.2.path.clone(), f.2.name.clone())).collect();
    let promises = requests::promises(db, p).await?;
    for r in routes(db, p, &promises).await?.into_iter().filter(|r| !have.contains(&(r.path.clone(), r.name.clone()))) { found.push((analyze::score(&want, &r.name, &r.path, &r.snippet, true), "route".into(), r)); }
    found.retain(|f| f.0 >= 0.7);
    // Code that means the same in other words. It comes after what matched, and only when it is close.
    let near = recall::ask(db, p, Of::Code, q, limit, |_| true).await?;
    for (d, h) in near.into_iter().filter(|x| x.1.score >= 0.45) { if !found.iter().any(|f| f.2.path == d.id && f.2.name == d.title) { found.push((0.69, d.kind, Known { name: d.title, path: d.id, line: h.line, snippet: h.passage.split_once('\n').map_or("", |x| x.1).to_string() })); } }
    found.sort_by(|a, b| b.0.total_cmp(&a.0));
    found.truncate(limit);
    let paths: Vec<&str> = found.iter().map(|f| f.2.path.as_str()).collect();
    let owners: HashMap<String, String> = sqlx::query_as::<_, (String, String)>("SELECT t.path, u.name FROM tree t JOIN users u ON u.id = t.author WHERE t.project_id = $1 AND t.path = ANY($2)").bind(p).bind(paths).fetch_all(db).await?.into_iter().collect();
    Ok(found.into_iter().map(|(s, kind, k)| json!({ "score": s, "kind": kind, "name": k.name, "file": k.path, "line": k.line, "snippet": k.snippet, "owner": owners.get(&k.path) })).collect())
}
pub async fn find(State(app): St, who: Caller, Path(p): Path<String>, Query(q): Query<HashMap<String, String>>) -> Out {
    enter(&app, &who, &p, Role::Read, "code:read").await?;
    let q = q.get("q").map_or("", |s| s);
    // Something already asked for is as good a reason not to ask again as something already built.
    let want = analyze::words(q);
    let open: Vec<(i32, String, String)> = sqlx::query_as("SELECT number, title, state FROM requests WHERE project_id = $1 AND state NOT IN ('accepted','declined','cancelled') ORDER BY number DESC LIMIT 200").bind(&p).fetch_all(&app.db).await?;
    let asked: Vec<Value> = open.into_iter().filter(|(_, t, _)| analyze::score(&want, t, "", "", false) >= 1.4).take(5).map(|(n, t, s)| json!({ "id": n, "title": t, "state": s })).collect();
    Ok(Json(json!({ "code": lookup(&app.db, &p, q, 8).await?, "requests": if who.may("requests") { asked } else { vec![] } })))
}
/// Notes that answer a question, best first: by what they mean, and by the very words of their title.
pub async fn remembered(db: &sqlx::PgPool, p: &str, q: &str, most: usize) -> Result<Vec<Value>, Fail> {
    let hits = recall::ask(db, p, Of::Memory, q, 40, |d| d.id.starts_with("n:")).await?;
    let mut v: Vec<(f64, Value)> = hits.iter().map(|(d, h)| (f64::from(h.score) - if d.state == "retired" { 0.3 } else { 0.0 }, json!({ "number": d.id[2..].parse::<i32>().unwrap_or(0), "kind": d.kind, "state": d.state, "title": d.title, "preview": recall::glimpse(h, q) }))).collect();
    let like = format!("%{}%", q.trim().replace('\\', "\\\\").replace('%', "\\%").replace('_', "\\_"));
    for n in rows!(db, "SELECT jsonb_build_object('number', number, 'kind', kind, 'state', state, 'title', title, 'preview', left(body, 180)) FROM notes WHERE project_id = $1 AND title ILIKE $2 ORDER BY length(title), updated DESC LIMIT 20", p, &like) {
        match v.iter_mut().find(|x| x.1["number"] == n["number"]) { Some(x) => x.0 += 1.0, None => v.push((if n["state"] == "retired" { 0.7 } else { 1.0 }, n)) }
    }
    v.sort_by(|a, b| b.0.total_cmp(&a.0)); v.truncate(most);
    Ok(v.into_iter().map(|(s, mut n)| { n["score"] = json!((s * 100.0).round() / 100.0); n }).collect())
}
/// One box that finds files, code, notes, requests, test problems and rows of sheets. The best answer is first, whatever it is.
pub async fn search(State(app): St, who: Caller, Path(p): Path<String>, Query(q): Query<HashMap<String, String>>) -> Out {
    // Each kind of result needs its own permission, so an agent that may only read notes can still look for one.
    enter(&app, &who, &p, Role::Read, who.reads()).await?;
    let q = q.get("q").map_or("", |s| s).trim().chars().take(400).collect::<String>();
    if q.is_empty() { return Ok(Json(json!([]))); }
    let like = format!("%{}%", q.replace('\\', "\\\\").replace('%', "\\%").replace('_', "\\_"));
    let (see_code, see_notes, see_asked, low) = (who.may("code:read"), who.may("notes"), who.may("requests"), q.to_lowercase());
    let mut out: Vec<(f64, Value)> = vec![];
    if see_code { for f in sqlx::query_scalar::<_, String>("SELECT path FROM tree WHERE project_id = $1 AND path ILIKE $2 ORDER BY length(path) LIMIT 12").bind(&p).bind(&like).fetch_all(&app.db).await? { let name = f.rsplit('/').next().unwrap_or("").to_lowercase(); out.push((if name == low || f.to_lowercase() == low { 3.0 } else if name.starts_with(&low) { 1.1 } else { 0.6 }, json!({ "kind": "file", "id": format!("f:{f}"), "title": f }))); } }
    if see_notes { out.extend(remembered(&app.db, &p, &q, 10).await?.into_iter().map(|n| { let said = n["preview"].as_str().unwrap_or(""); (n["score"].as_f64().unwrap_or(0.0), json!({ "kind": n["kind"], "id": format!("n:{}", n["number"]), "title": n["title"], "detail": if n["state"] == "accepted" { said.to_string() } else { format!("{}: {said}", n["state"].as_str().unwrap_or("")) } })) })); }
    let hits = recall::ask(&app.db, &p, Of::Memory, &q, 14, move |d| match d.id.as_bytes()[0] { b'r' => see_asked, b's' => see_notes, b't' => see_notes || see_asked, b'f' => see_code, _ => false }).await?;
    out.extend(hits.iter().map(|(d, h)| { let said = recall::glimpse(h, &q); let mut v = json!({ "kind": d.kind, "id": d.id, "title": d.title, "detail": if d.kind == "request" { format!("#{} {}: {said}", &d.id[2..], d.state) } else { said } }); if d.kind == "file" { v["line"] = json!(h.line); } (f64::from(h.score) - if ["declined", "cancelled"].contains(&d.state.as_str()) { 0.2 } else { 0.0 }, v) }));
    if see_notes { out.extend(rows!(&app.db, "SELECT jsonb_build_object('kind', 'chat', 'id', 'h:' || c.number, 'title', c.title, 'detail', u.name || ' with ' || c.agent) FROM chats c JOIN users u ON u.id = c.user_id WHERE c.project_id = $1 AND (c.shared OR c.user_id = $4) AND (c.title ILIKE $2 OR EXISTS (SELECT 1 FROM chat_lines l WHERE l.project_id = $1 AND l.chat = c.number AND l.words @@ plainto_tsquery('simple', $3))) ORDER BY c.updated DESC LIMIT 5", &p, &like, &q, who.own()).into_iter().map(|c| (0.4, c))); }
    if who.may("notes") { out.extend(rows!(&app.db, "SELECT jsonb_build_object('kind', 'message', 'id', 'm:' || m.id, 'title', left(m.body, 120), 'detail', u.name || CASE WHEN m.app <> '' THEN ' with ' || m.app ELSE '' END || ' in the team chat') FROM messages m JOIN users u ON u.id = m.author WHERE m.project_id = $1 AND NOT m.gone AND (m.words @@ plainto_tsquery('simple', $3) OR m.body ILIKE $2) ORDER BY m.id DESC LIMIT 6", &p, &like, &q).into_iter().map(|c| (0.4, c))); }
    if see_asked { out.extend(rows!(&app.db, "SELECT jsonb_build_object('kind', 'request', 'id', 'r:' || number, 'title', title, 'detail', '#' || number || ' ' || state) FROM requests WHERE project_id = $1 AND (title ILIKE $2 OR '#' || number = $3) ORDER BY number DESC LIMIT 8", &p, &like, &q).into_iter().map(|r| (1.0, r))); }
    if see_code { for f in lookup(&app.db, &p, &q, 10).await? { let (k, n, file) = (f["kind"].as_str().unwrap_or(""), f["name"].as_str().unwrap_or(""), f["file"].as_str().unwrap_or("")); out.push((f["score"].as_f64().unwrap_or(0.0) / 3.0, json!({ "kind": k, "id": if k == "route" { format!("c:{file}:{n}") } else { format!("f:{file}") }, "title": n, "detail": format!("{file}:{}", f["line"]), "line": f["line"] }))); } }
    out.sort_by(|a, b| b.0.total_cmp(&a.0));
    let mut seen = HashSet::new();
    Ok(Json(json!(out.into_iter().filter(|(_, v)| seen.insert((v["id"].as_str().unwrap_or("").to_string(), v["kind"] != "file" && v["id"].as_str().is_some_and(|i| i.starts_with("f:")), if v["kind"] == "export" { v["title"].as_str().unwrap_or("").to_string() } else { String::new() }))).take(30).map(|x| x.1).collect::<Vec<_>>())))
}

pub async fn brief(State(app): St, who: Caller, Path(p): Path<String>) -> Out {
    enter(&app, &who, &p, Role::Read, who.reads()).await?;
    let db = &app.db;
    let (members, promises, secrets) = tokio::try_join!(teams::members(db, &p), requests::promises(db, &p), crate::handover::secrets(db, &p))?;
    let routes = routes(db, &p, &promises).await?;
    let (name, about, head, org): (String, String, Option<i32>, String) = sqlx::query_as("SELECT p.name, p.about, p.head, o.slug FROM projects p JOIN orgs o ON o.id = p.org_id WHERE p.id = $1").bind(&p).fetch_one(db).await?;
    let open = if !who.may("requests") { vec![] } else { rows!(db, "SELECT to_jsonb(x) FROM (SELECT number id, title, need, requester, assignee, state FROM requests WHERE project_id = $1 AND state NOT IN ('accepted','declined','cancelled') ORDER BY number DESC LIMIT 40) x", &p) };
    let decisions = rows!(db, "SELECT to_jsonb(x) FROM (SELECT number, title, left(body, 2000) body, author, coalesce((SELECT jsonb_agg(target) FROM note_links l WHERE l.project_id = $1 AND l.note = n.number), '[]') files, review_by < now_ms() \"reviewDue\" FROM notes n WHERE project_id = $1 AND kind = 'decision' AND state = 'accepted' ORDER BY pinned DESC, updated DESC LIMIT 60) x", &p);
    let handoffs = rows!(db, "SELECT to_jsonb(x) FROM (SELECT n.number, n.title, left(n.body, 4000) body, u.name author, n.updated FROM notes n JOIN users u ON u.id = n.author WHERE n.project_id = $1 AND n.kind = 'handoff' ORDER BY n.updated DESC LIMIT 5) x", &p);
    let pinned = if who.may("notes") { rows!(db, "SELECT to_jsonb(x) FROM (SELECT number, title, left(body, 4000) body FROM notes WHERE project_id = $1 AND pinned AND kind = 'note' ORDER BY updated DESC LIMIT 10) x", &p) } else { vec![] };
    let titles: Vec<String> = sqlx::query_scalar("SELECT title FROM notes WHERE project_id = $1 AND kind = 'note' ORDER BY pinned DESC, updated DESC LIMIT 60").bind(&p).fetch_all(db).await?;
    let env: Vec<String> = sqlx::query_scalar("SELECT DISTINCT name FROM symbols WHERE project_id = $1 AND kind = 'env' ORDER BY name LIMIT 200").bind(&p).fetch_all(db).await?;
    let (decisions, handoffs, titles) = if who.may("notes") { (decisions, handoffs, titles) } else { Default::default() };
    let (routes, env) = if who.may("code:read") { (routes, env) } else { Default::default() };
    // Kept apart, because a promise that is checked on a running app has nothing to do with sharing code.
    let (elsewhere, promises): (Vec<Value>, Vec<Value>) = promises.into_iter().partition(|r| r["staging"] == true);
    Ok(Json(json!({ "pinned": pinned, "stagingPromises": elsewhere, "project": name, "about": about, "org": org, "version": head, "members": members, "requests": open, "decisions": decisions, "handoffs": handoffs, "notes": titles, "promises": promises, "secrets": secrets, "env": env,
        "routes": routes.iter().take(200).map(|r| json!({ "name": r.name, "file": r.path, "line": r.line })).collect::<Vec<_>>() })))
}
