//! Where the team talks: the chat, the news each person gets, and one timeline of everything.
use crate::{base::*, code, mail, notes, one, requests, rows, run};
use axum::{Json, extract::{Path, Query, State}};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD as B64};
use ring::signature::{ECDSA_P256_SHA256_FIXED_SIGNING, EcdsaKeyPair, KeyPair};
use serde_json::{Value, json};
use std::{collections::HashMap, time::Duration};

type Asked = Query<HashMap<String, String>>;

/// Who is named with an @, longest name first, so "@Sara Khan" is not only "@Sara".
fn named<'a>(body: &str, people: &'a [(String, String)]) -> Vec<&'a str> {
    let low = body.to_lowercase();
    if ["@all", "@everyone"].iter().any(|w| low.split(|c: char| c.is_whitespace() || ",.;:!?()".contains(c)).any(|x| x == *w)) { return people.iter().map(|p| p.0.as_str()).collect(); }
    let mut sorted: Vec<_> = people.iter().map(|(id, n)| (id, n.trim().to_lowercase())).filter(|x| !x.1.is_empty()).collect();
    sorted.sort_by_key(|x| std::cmp::Reverse(x.1.len()));
    let (mut hits, mut taken): (Vec<&str>, Vec<usize>) = (vec![], vec![]);
    for (id, name) in sorted {
        let first = name.split_whitespace().next().unwrap_or(&name).to_string();
        for n in [name.clone(), first] {
            for (at, _) in low.match_indices(&format!("@{n}")) {
                let after = low[at + 1 + n.len()..].chars().next();
                let before = low[..at].chars().next_back();
                if taken.contains(&at) || after.is_some_and(char::is_alphanumeric) || before.is_some_and(char::is_alphanumeric) { continue; }
                taken.push(at); if !hits.contains(&id.as_str()) { hits.push(id); }
            }
        }
    }
    hits
}
/// What a message may be about, and who hears of an answer to it.
async fn subject(app: &App, p: &str, about: &str) -> Result<(String, Vec<String>), Fail> {
    let (k, n) = about.split_once(':').unwrap_or(("", ""));
    let n: i32 = n.parse().map_err(|_| Fail(axum::http::StatusCode::BAD_REQUEST, "Say what it is about like n:4 or r:12.".into()))?;
    let row: Option<(String, Vec<Option<String>>)> = match k {
        "n" => sqlx::query_as("SELECT title, ARRAY[author] FROM notes WHERE project_id = $1 AND number = $2"),
        "r" => sqlx::query_as("SELECT '#' || number || ' ' || title, ARRAY[requester, assignee] FROM requests WHERE project_id = $1 AND number = $2"),
        "t" => sqlx::query_as("SELECT 'Test run ' || number, ARRAY[asked_by] FROM test_runs WHERE project_id = $1 AND number = $2"),
        "v" => sqlx::query_as("SELECT 'Version ' || number || ': ' || message, ARRAY[author] FROM versions WHERE project_id = $1 AND number = $2"),
        _ => return fail(400, "A message can be about a note, a request, a test run or a version."),
    }.bind(p).bind(n).fetch_optional(&app.db).await?;
    match row { Some((t, who)) => Ok((t, who.into_iter().flatten().collect())), None => fail(404, "What this is about is not there any more.") }
}
const SHAPE: &str = "jsonb_build_object('id', m.id, 'authorId', m.author, 'author', u.name, 'app', m.app, 'text', CASE WHEN m.gone THEN '' ELSE m.body END, 'gone', m.gone, 'thread', m.thread, 'about', m.about, 'made', m.made, 'at', m.at, 'edited', m.edited, 'replies', (SELECT count(*) FROM messages r WHERE r.thread = m.id AND NOT r.gone), 'last', (SELECT max(at) FROM messages r WHERE r.thread = m.id AND NOT r.gone))";

pub async fn list(State(app): St, who: Caller, Path(p): Path<String>, Query(q): Asked) -> Out {
    enter(&app, &who, &p, Role::Read, "notes").await?;
    let (get, num) = (|k: &str| q.get(k).filter(|v| !v.is_empty()).map(String::as_str), |k: &str| q.get(k).and_then(|v| v.parse::<i64>().ok()));
    let mut v = rows!(&app.db, &format!("SELECT {SHAPE} FROM messages m JOIN users u ON u.id = m.author WHERE m.project_id = $1 AND ($2::bigint IS NULL OR m.id < $2) AND ($3::bigint IS NULL OR m.thread = $3 OR m.id = $3) AND ($4::text IS NULL OR m.about = $4) AND ($5::text IS NULL OR m.words @@ plainto_tsquery('simple', $5)) AND ($3::bigint IS NOT NULL OR $4::text IS NOT NULL OR $5::text IS NOT NULL OR m.thread IS NULL) AND (NOT m.gone OR EXISTS (SELECT 1 FROM messages r WHERE r.thread = m.id AND NOT r.gone)) ORDER BY m.id DESC LIMIT $6"),
        &p, num("before"), num("thread"), get("about"), get("q"), num("most").unwrap_or(60).clamp(1, 200));
    v.reverse();
    let looked: Option<i64> = sqlx::query_scalar("SELECT at FROM looks WHERE project_id = $1 AND user_id = $2 AND place = 'talk'").bind(&p).bind(&who.user).fetch_optional(&app.db).await?;
    Ok(Json(json!({ "messages": v, "looked": looked })))
}
pub async fn say(app: &App, who: &Caller, p: &str, j: &Value) -> Result<Value, Fail> {
    enter(app, who, p, Role::Read, "notes").await?.open()?;
    app.limit(format!("talk {} {p}", who.user), 40.0, 30.0)?;
    let body = text(j, "text", 12_000);
    if body.is_empty() { return fail(400, "Write something first."); }
    if let Some(k) = code::find_key(&body) { return fail(400, format!("This contains what looks like a real {k}, so it was not sent: everybody in the project reads the chat. Give it to one person under Tokens and secrets. If it is in use, change it.")); }
    let by = notes::app_of(app, who).await?.unwrap_or_default();
    let (mut about, mut hear, mut title) = (None, vec![], String::new());
    let mut thread: Option<i64> = None;
    if let Some(n) = j["thread"].as_i64() {
        let Some((root, a, first)) = sqlx::query_as::<_, (i64, Option<String>, String)>("SELECT coalesce(m.thread, m.id), r.about, r.body FROM messages m JOIN messages r ON r.id = coalesce(m.thread, m.id) WHERE m.id = $1 AND m.project_id = $2").bind(n).bind(p).fetch_optional(&app.db).await? else { return fail(404, "The message you answer is gone.") };
        thread = Some(root); about = a; title = first.lines().next().unwrap_or("").chars().take(120).collect();
        hear.extend(sqlx::query_scalar::<_, String>("SELECT DISTINCT author FROM messages WHERE (id = $1 OR thread = $1) AND NOT gone").bind(root).fetch_all(&app.db).await?);
    } else if let Some(a) = j["about"].as_str().filter(|a| !a.is_empty()) {
        let (t, w) = subject(app, p, a).await?;
        hear.extend(w); title = t; about = Some(a.to_string());
        hear.extend(sqlx::query_scalar::<_, String>("SELECT DISTINCT author FROM messages WHERE project_id = $1 AND about = $2 AND NOT gone").bind(p).bind(a).fetch_all(&app.db).await?);
    }
    let people: Vec<(String, String)> = sqlx::query_as("SELECT u.id, u.name FROM users u WHERE NOT u.robot AND (EXISTS (SELECT 1 FROM project_members m WHERE m.project_id = $1 AND m.user_id = u.id) OR EXISTS (SELECT 1 FROM org_members o JOIN projects x ON x.org_id = o.org_id WHERE x.id = $1 AND o.user_id = u.id AND NOT o.visitor AND o.role IN ('owner', 'admin')))").bind(p).fetch_all(&app.db).await?;
    let called = named(&body, &people);
    let mut tx = app.db.begin().await?;
    let id: i64 = sqlx::query_scalar("INSERT INTO messages (project_id, author, app, body, thread, about) VALUES ($1, $2, $3, $4, $5, $6) RETURNING id").bind(p).bind(&who.user).bind(&by).bind(&body).bind(thread).bind(&about).fetch_one(&mut *tx).await?;
    let first: String = body.lines().next().unwrap_or("").chars().take(160).collect();
    // Your own AI answering you is news for you. Your own words are not.
    let mine = |u: &str| u == who.user && by.is_empty();
    for u in called.iter().filter(|u| !mine(u)) { run!(&mut *tx, "SELECT tell($1, $2, 'mention', $3, $4, $5, $6)", p, u, format!("m:{id}"), &first, &who.user, &by); }
    hear.sort(); hear.dedup();
    for u in hear.iter().filter(|u| !mine(u) && !called.contains(&u.as_str())) { run!(&mut *tx, "SELECT tell($1, $2, 'reply', $3, $4, $5, $6)", p, u, format!("m:{id}"), &first, &who.user, &by); }
    announce(&mut *tx, p, "talk").await?;
    tx.commit().await?;
    let told: Vec<&str> = people.iter().filter(|x| called.contains(&x.0.as_str())).map(|x| x.1.as_str()).collect();
    Ok(json!({ "id": id, "thread": thread, "about": about, "title": title, "told": told }))
}
pub async fn add(State(app): St, who: Caller, Path(p): Path<String>, Json(j): Json<Value>) -> Out { Ok(Json(say(&app, &who, &p, &j).await?)) }
/// Change or take back your own message. An admin can take back any.
pub async fn change(State(app): St, who: Caller, Path((p, id)): Path<(String, i64)>, Json(j): Json<Value>) -> Out {
    who.person()?;
    let room = enter(&app, &who, &p, Role::Read, "notes").await?;
    let author: Option<String> = sqlx::query_scalar("SELECT author FROM messages WHERE id = $1 AND project_id = $2 AND NOT gone").bind(id).bind(&p).fetch_optional(&app.db).await?;
    let Some(author) = author else { return fail(404, "This message is gone.") };
    if j["gone"] == true {
        if author != who.user && room.role < Role::Admin { return fail(403, "Only its author or an admin can delete a message."); }
        run!(&app.db, "UPDATE messages SET gone = true, body = '' WHERE id = $1", id);
        run!(&app.db, "DELETE FROM news WHERE project_id = $1 AND about = $2", &p, format!("m:{id}"));
        if author != who.user { audit(&app.db, &room.org, Some(&p), &who.user, "talk.deleted", &format!("{author} message")).await?; }
    } else {
        if author != who.user { return fail(403, "Only its author can change a message."); }
        let body = text(&j, "text", 12_000);
        if body.is_empty() { return fail(400, "Write something first."); }
        if let Some(k) = code::find_key(&body) { return fail(400, format!("This contains what looks like a real {k}, so it was not saved.")); }
        run!(&app.db, "UPDATE messages SET body = $2, edited = now_ms() WHERE id = $1", id, body);
    }
    announce(&app.db, &p, "talk").await?;
    Ok(Json(json!({ "ok": true })))
}
/// One click makes a request, a decision, a handoff or a note of a message. Both keep a link to each other.
pub async fn make(State(app): St, who: Caller, Path((p, id)): Path<(String, i64)>, Json(j): Json<Value>) -> Out {
    who.person()?;
    enter(&app, &who, &p, Role::Read, "notes").await?;
    let Some((author, by, body, made)) = sqlx::query_as::<_, (String, String, String, Option<String>)>("SELECT u.name, m.app, m.body, m.made FROM messages m JOIN users u ON u.id = m.author WHERE m.id = $1 AND m.project_id = $2 AND NOT m.gone").bind(id).bind(&p).fetch_optional(&app.db).await? else { return fail(404, "This message is gone.") };
    if let Some(m) = made { return fail(409, format!("This message was already turned into {}.", m.replace("r:", "request #").replace("n:", "note "))); }
    let base = format!("{}/{}", app.set.public_url, crate::vault::slugs(&app, &p).await?);
    let line: String = body.lines().map(|l| l.trim_start_matches(['#', '-', '*', ' ']).trim()).find(|l| !l.is_empty()).unwrap_or("From the chat").to_string();
    let title = match text(&j, "title", 160) { t if t.is_empty() => { let t: String = line.chars().take(90).collect(); if line.chars().count() > 90 { format!("{}…", t.rsplit_once(' ').map_or(t.as_str(), |x| x.0)) } else { t } } t => t };
    let whole = format!("{body}\n\nFrom the team chat, written by {author}{}: {base}/talk/{id}", if by.is_empty() { String::new() } else { format!("'s AI ({by})") });
    let to = j["as"].as_str().unwrap_or("");
    let made = if to == "request" {
        let r = requests::ask(State(app.clone()), who, Path(p.clone()), Json(json!({ "title": title, "need": whole, "to": j["to"], "kind": j["kind"] }))).await?.0;
        format!("r:{}", r["id"])
    } else if ["decision", "handoff", "note"].contains(&to) {
        let n = notes::save(State(app.clone()), who, Path(p.clone()), Json(json!({ "title": title, "body": whole, "kind": to }))).await?.0;
        format!("n:{}", n["number"])
    } else { return fail(400, "Pick request, decision, handoff or note."); };
    run!(&app.db, "UPDATE messages SET made = $2 WHERE id = $1", id, &made);
    announce(&app.db, &p, "talk").await?;
    Ok(Json(json!({ "made": made })))
}

// ---- one timeline ----
/// Everything that happened, from every table that remembers something. `formal` is what somebody asked, decided or allowed.
const ALL: &str = "
 SELECT 'm' || m.id k, m.at, m.author who, m.app, 'message' kind, CASE WHEN m.thread IS NULL THEN 'wrote' ELSE 'answered' END did, left(m.body, 400) words, 'm:' || m.id about, false formal, m.about part FROM messages m WHERE m.project_id = $1 AND NOT m.gone
 UNION ALL SELECT 'n' || n.number, n.updated, n.author, coalesce(n.app, ''), n.kind, CASE WHEN n.state = 'proposed' THEN 'proposed' WHEN n.state = 'retired' THEN 'retired' WHEN n.edition > 1 THEN 'changed' ELSE 'wrote' END, n.title, 'n:' || n.number, n.kind = 'decision', NULL FROM notes n WHERE n.project_id = $1
 UNION ALL SELECT 'r' || e.id, e.at, e.actor, '', 'request', e.kind, left(e.text, 400), 'r:' || e.request, e.kind NOT IN ('progress', 'started', 'checking', 'check-failed', 'limit'), r.title FROM request_events e JOIN requests r ON r.project_id = e.project_id AND r.number = e.request WHERE e.project_id = $1
 UNION ALL SELECT 'v' || v.number, v.at, v.author, '', 'version', 'shared', left(v.message, 300), 'v:' || v.number, false, NULL FROM versions v WHERE v.project_id = $1
 UNION ALL SELECT 'd' || d.id, d.at, d.user_id, d.app, 'work', CASE WHEN d.ended THEN 'finished' ELSE 'started' END, d.what, '', false, NULL FROM doings d WHERE d.project_id = $1
 UNION ALL SELECT 't' || t.number, coalesce(t.finished, t.created), t.computer, t.app, 'test', t.state, CASE WHEN t.state = 'done' THEN t.passed || ' passed, ' || t.failed || ' failed, ' || t.blocked || ' could not be tested' ELSE left(t.what, 300) END, 't:' || t.number, t.state = 'waiting', nullif(t.lane, '') FROM test_runs t WHERE t.project_id = $1
 UNION ALL SELECT 'p' || p.id, p.at, '', '', 'production', p.state, p.place, '', false, NULL FROM deploys p WHERE p.project_id = $1
 UNION ALL SELECT 'a' || a.id, a.at, a.actor, '', CASE WHEN a.action LIKE 'secret.%' THEN 'secret' ELSE 'change' END, a.action, left(a.detail, 200), '', true, (SELECT name FROM users WHERE id = split_part(a.detail, ' ', 1)) FROM audit a WHERE a.project_id = $1 AND ($3 OR a.action NOT LIKE ALL (ARRAY['token%', 'app%', 'invite%', 'support%'])) AND a.action NOT LIKE 'request%' AND a.action NOT IN ('decision.proposed', 'decision.made', 'decision.changed', 'note.saved')";
pub async fn timeline(State(app): St, who: Caller, Path(p): Path<String>, Query(q): Asked) -> Out {
    let room = enter(&app, &who, &p, Role::Read, "notes").await?;
    if !who.may("requests") { return fail(403, "The timeline shows requests too, so this connection needs that permission."); }
    Ok(Json(past(&app, &who, &p, room.role == Role::Admin && who.person, &q).await?))
}
pub async fn past(app: &App, who: &Caller, p: &str, admin: bool, q: &HashMap<String, String>) -> Result<Value, Fail> {
    let get = |k: &str| q.get(k).filter(|v| !v.is_empty()).map(String::as_str);
    let kinds: Option<Vec<&str>> = get("kinds").map(|k| k.split(',').collect());
    let items = rows!(&app.db, &format!("SELECT to_jsonb(y) FROM (SELECT x.k key, x.at, x.who \"byId\", coalesce(u.name, '') \"by\", coalesce(u.robot, false) robot, x.app, x.kind, x.did, x.words, x.about, x.formal, x.part FROM ({ALL}) x LEFT JOIN users u ON u.id = x.who
        WHERE ($2::bigint IS NULL OR x.at < $2) AND ($4::text IS NULL OR x.who = $4) AND ($5::text[] IS NULL OR x.kind = ANY($5)) AND ($6::boolean IS NULL OR x.formal = $6) AND ($7::boolean IS NULL OR (x.app <> '' OR coalesce(u.robot, false)) = $7) AND ($8::text IS NULL OR EXISTS (SELECT 1 FROM project_members m WHERE m.project_id = $1 AND m.user_id = x.who AND m.area = $8)) AND ($9::bigint IS NULL OR x.at > $9) ORDER BY x.at DESC, x.k DESC LIMIT $10) y"),
        p, get("before").and_then(|v| v.parse::<i64>().ok()), admin, get("who"), kinds, get("formal").map(|v| v == "1"), get("agents").map(|v| v == "1"), get("area"), get("after").and_then(|v| v.parse::<i64>().ok()), get("most").and_then(|v| v.parse::<i64>().ok()).unwrap_or(60).clamp(1, 200));
    let looked: Option<i64> = sqlx::query_scalar("SELECT at FROM looks WHERE project_id = $1 AND user_id = $2 AND place = 'timeline'").bind(p).bind(&who.user).fetch_optional(&app.db).await?;
    Ok(json!({ "items": items, "looked": looked }))
}
/// Remembers how far somebody has read, in the chat or in the timeline.
pub async fn look(State(app): St, who: Caller, Path((p, place)): Path<(String, String)>) -> Out {
    who.person()?;
    enter(&app, &who, &p, Role::Read, "").await?;
    if !["talk", "timeline"].contains(&place.as_str()) { return fail(404, "Not found."); }
    run!(&app.db, "INSERT INTO looks (project_id, user_id, place, at) VALUES ($1, $2, $3, now_ms()) ON CONFLICT (project_id, user_id, place) DO UPDATE SET at = excluded.at", &p, &who.user, &place);
    if place == "talk" { run!(&app.db, "UPDATE news SET seen = now_ms() WHERE project_id = $1 AND user_id = $2 AND seen IS NULL AND about LIKE 'm:%'", &p, &who.user); }
    Ok(Json(json!({ "ok": true })))
}
/// The line on top of every page.
pub async fn at_a_glance(State(app): St, who: Caller, Path(p): Path<String>) -> Out {
    who.person()?;
    let room = enter(&app, &who, &p, Role::Read, "").await?;
    // Whoever has the app open asks this every minute.
    run!(&app.db, "INSERT INTO looks (project_id, user_id, place, at) VALUES ($1, $2, 'here', now_ms()) ON CONFLICT (project_id, user_id, place) DO UPDATE SET at = excluded.at WHERE looks.at < now_ms() - 20000", &p, &who.user);
    let v = one!(&app.db, &format!("SELECT jsonb_build_object('here', (SELECT coalesce(jsonb_agg(user_id), '[]') FROM looks WHERE project_id = $1 AND place = 'here' AND at > now_ms() - 150000), 'talk', (SELECT count(*) FROM messages m WHERE m.project_id = $1 AND NOT m.gone AND (m.author <> $2 OR m.app <> '') AND m.at > coalesce((SELECT at FROM looks WHERE project_id = $1 AND user_id = $2 AND place = 'talk'), 0)),
        'fresh', (SELECT count(*) FROM (SELECT 1 FROM ({ALL}) x WHERE x.who <> $2 AND x.at > l.at LIMIT 100) c), 'looked', nullif(l.at, 0), 'test', (SELECT jsonb_build_object('number', number, 'state', state, 'failed', failed, 'passed', passed, 'at', coalesce(finished, started, created)) FROM test_runs WHERE project_id = $1 AND state <> 'cancelled' ORDER BY number DESC LIMIT 1))
        FROM (SELECT greatest(coalesce((SELECT at FROM looks WHERE project_id = $1 AND user_id = $2 AND place = 'timeline'), 0), now_ms() - 14 * 86400000::bigint) at) l"), &p, &who.user, room.role == Role::Admin);
    Ok(Json(v.unwrap_or_default()))
}

// ---- news for one person, over all projects ----
pub async fn news(State(app): St, who: Caller) -> Out {
    who.person()?;
    let list = rows!(&app.db, "SELECT to_jsonb(x) FROM (SELECT n.id, n.project_id project, o.slug || '/' || p.slug place, p.name \"projectName\", n.kind, n.about, n.title, n.actor \"byId\", u.name \"by\", n.app, n.at, n.seen, r.state, r.need, r.kind \"requestKind\", (r.assignee = $1 OR r.assignee IS NULL OR a.robot) IS TRUE \"canApprove\" FROM news n JOIN projects p ON p.id = n.project_id JOIN orgs o ON o.id = p.org_id LEFT JOIN users u ON u.id = n.actor LEFT JOIN requests r ON r.project_id = n.project_id AND n.about = 'r:' || r.number LEFT JOIN users a ON a.id = r.assignee WHERE n.user_id = $1 AND in_project(n.project_id, $1) ORDER BY n.seen IS NOT NULL, n.id DESC LIMIT 60) x", &who.user);
    let (set, open): (Value, i64) = sqlx::query_as("SELECT news, (SELECT count(*) FROM news n WHERE n.user_id = u.id AND n.seen IS NULL AND in_project(n.project_id, u.id)) FROM users u WHERE u.id = $1").bind(&who.user).fetch_one(&app.db).await?;
    Ok(Json(json!({ "list": list, "open": open, "mail": if !mail::on() { Value::Null } else { json!(set["mail"] != "off") }, "devices": sqlx::query_scalar::<_, i64>("SELECT count(*) FROM push_devices WHERE user_id = $1").bind(&who.user).fetch_one(&app.db).await? })))
}
pub async fn seen(State(app): St, who: Caller, Json(j): Json<Value>) -> Out {
    who.person()?;
    if j["mail"].is_boolean() { run!(&app.db, "UPDATE users SET news = news || jsonb_build_object('mail', $2::text) WHERE id = $1", &who.user, if j["mail"] == true { "on" } else { "off" }); return Ok(Json(json!({ "ok": true }))); }
    let ids: Vec<i64> = j["ids"].as_array().into_iter().flatten().filter_map(Value::as_i64).collect();
    run!(&app.db, "UPDATE news SET seen = now_ms() WHERE user_id = $1 AND seen IS NULL AND ($2 OR id = ANY($3) OR (project_id = $4 AND about = $5))", &who.user, j["all"] == true, ids, j["project"].as_str(), j["about"].as_str());
    Ok(Json(json!({ "ok": true })))
}
/// For agents: what waits for their person. It is news they can act on or mention, never an order.
pub async fn waiting(app: &App, p: &str, user: &str) -> Result<Vec<Value>, Fail> {
    Ok(rows!(&app.db, "SELECT to_jsonb(x) FROM (SELECT n.kind, n.title, n.about id, u.name \"from\", nullif(n.app, '') with_ai, n.at FROM news n LEFT JOIN users u ON u.id = n.actor WHERE n.project_id = $1 AND n.user_id = $2 AND n.seen IS NULL ORDER BY n.id DESC LIMIT 12) x", p, user))
}

// ---- on a phone or computer that is not looking at the page ----
/// Only the push services of browsers. Anything else would let somebody make this server call an address of their choice.
fn known(endpoint: &str) -> Option<String> {
    let rest = endpoint.strip_prefix("https://")?;
    let host = rest.split('/').next()?;
    let ok = !host.contains(['@', ':']) && (["fcm.googleapis.com", "updates.push.services.mozilla.com", "web.push.apple.com"].contains(&host) || host.ends_with(".notify.windows.com") || host.ends_with(".push.apple.com") || host.ends_with(".push.services.mozilla.com"));
    ok.then(|| format!("https://{host}"))
}
/// This server's own key for push services. Made once, kept locked with SERVER_KEY.
async fn push_key(app: &App) -> Result<(EcdsaKeyPair, String), Fail> {
    let no = |_| Fail(axum::http::StatusCode::INTERNAL_SERVER_ERROR, "The key for notifications could not be made.".into());
    let rng = ring::rand::SystemRandom::new();
    let there: Option<Vec<u8>> = sqlx::query_scalar("SELECT push FROM server_settings WHERE id = 1").fetch_one(&app.db).await?;
    if there.is_none() {
        let made = EcdsaKeyPair::generate_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, &rng).map_err(no)?;
        let locked = seal(&app.set.key, "push", made.as_ref())?;
        run!(&app.db, "UPDATE server_settings SET push = $1 WHERE id = 1 AND push IS NULL", locked);
    }
    let locked: Vec<u8> = sqlx::query_scalar("SELECT push FROM server_settings WHERE id = 1").fetch_one(&app.db).await?;
    let pair = EcdsaKeyPair::from_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, &unseal(&app.set.key, "push", &locked)?, &rng).map_err(|_| Fail(axum::http::StatusCode::INTERNAL_SERVER_ERROR, "The key for notifications cannot be read.".into()))?;
    let public = B64.encode(pair.public_key().as_ref());
    Ok((pair, public))
}
pub async fn push(State(app): St, who: Caller) -> Out { who.person()?; Ok(Json(json!({ "key": push_key(&app).await.ok().map(|k| k.1) }))) }
pub async fn push_on(State(app): St, who: Caller, Json(j): Json<Value>) -> Out {
    who.person()?;
    let to = text(&j, "endpoint", 1000);
    if j["off"] == true { run!(&app.db, "DELETE FROM push_devices WHERE endpoint = $1 AND user_id = $2", to, &who.user); return Ok(Json(json!({ "ok": true }))); }
    if known(&to).is_none() { return fail(400, "This browser uses a notification service we do not know."); }
    if sqlx::query_scalar::<_, i64>("SELECT count(*) FROM push_devices WHERE user_id = $1").bind(&who.user).fetch_one(&app.db).await? >= 10 { return fail(409, "Notifications are on for ten devices already."); }
    run!(&app.db, "INSERT INTO push_devices (endpoint, user_id, name) VALUES ($1, $2, $3) ON CONFLICT (endpoint) DO UPDATE SET user_id = excluded.user_id, name = excluded.name", to, &who.user, text(&j, "name", 80));
    Ok(Json(json!({ "ok": true })))
}
fn pass(pair: &EcdsaKeyPair, aud: &str, from: &str) -> Option<String> {
    let part = |v: Value| B64.encode(v.to_string());
    let head = format!("{}.{}", part(json!({ "typ": "JWT", "alg": "ES256" })), part(json!({ "aud": aud, "exp": now() / 1000 + 12 * 3600, "sub": from })));
    let sig = pair.sign(&ring::rand::SystemRandom::new(), head.as_bytes()).ok()?;
    Some(format!("{head}.{}", B64.encode(sig.as_ref())))
}
/// Every few seconds: tells devices, and writes one email for what somebody has not seen after two minutes.
pub async fn sweep(app: &App) -> Result<(), Fail> {
    for sql in ["DELETE FROM news WHERE at < now_ms() - 60 * 86400000::bigint", "DELETE FROM doings WHERE at < now_ms() - 365 * 86400000::bigint",
        // What was given until a day, or for a number of times, ends by itself.
        "WITH g AS (DELETE FROM grants WHERE until < now_ms() RETURNING project_id, name, user_id) DELETE FROM sealed v USING g, tokens t WHERE v.project_id = g.project_id AND v.name = g.name AND t.id = v.device_id AND t.user_id = g.user_id",
        "WITH s AS (UPDATE secrets SET reminded = now_ms() WHERE remind_days IS NOT NULL AND updated < now_ms() - remind_days * 86400000::bigint AND coalesce(reminded, 0) < now_ms() - 7 * 86400000::bigint RETURNING project_id, name, owner) SELECT tell(project_id, owner, 'old', 's:' || name, name, NULL, '') FROM s"] { run!(&app.db, sql); }
    let to: Vec<(String, String)> = sqlx::query_as("SELECT DISTINCT d.endpoint, d.user_id FROM push_devices d JOIN news n ON n.user_id = d.user_id WHERE n.seen IS NULL AND n.pushed IS NULL AND n.at > now_ms() - 600000 LIMIT 200").fetch_all(&app.db).await?;
    if !to.is_empty() {
        let (pair, public) = push_key(app).await?;
        let from = if app.set.public_url.starts_with("https://") { app.set.public_url.clone() } else { "https://counter-part.org".into() };
        let ours: Vec<String> = sqlx::query_scalar("WITH n AS (UPDATE news SET pushed = now_ms() WHERE seen IS NULL AND pushed IS NULL AND user_id = ANY($1) RETURNING user_id) SELECT DISTINCT user_id FROM n").bind(to.iter().map(|x| x.1.clone()).collect::<Vec<_>>()).fetch_all(&app.db).await?;
        for (endpoint, _) in to.into_iter().filter(|t| ours.contains(&t.1)) {
            let Some(aud) = known(&endpoint) else { continue }; let Some(jwt) = pass(&pair, &aud, &from) else { continue };
            // Without words: the device asks this server what is new, so no push service ever reads it.
            let r = app.http.post(&endpoint).header("ttl", "86400").header("urgency", "high").header("content-length", "0").header("authorization", format!("vapid t={jwt}, k={public}")).timeout(Duration::from_secs(10));
            let db = app.db.clone();
            tokio::spawn(async move { if let Ok(x) = r.send().await { if [404, 410].contains(&x.status().as_u16()) { let _ = sqlx::query("DELETE FROM push_devices WHERE endpoint = $1").bind(&endpoint).execute(&db).await; } } });
        }
    }
    if !mail::on() { return Ok(()); }
    let late: Vec<(String, String, Value)> = sqlx::query_as("SELECT u.id, u.email, jsonb_agg(jsonb_build_object('kind', n.kind, 'title', n.title, 'by', a.name, 'app', n.app, 'about', n.about, 'at', o.slug || '/' || p.slug, 'project', p.name) ORDER BY n.id) FROM news n JOIN users u ON u.id = n.user_id JOIN projects p ON p.id = n.project_id JOIN orgs o ON o.id = p.org_id LEFT JOIN users a ON a.id = n.actor
        WHERE n.seen IS NULL AND n.mailed IS NULL AND n.kind NOT IN ('tool') AND n.at > now_ms() - 86400000 AND in_project(n.project_id, u.id) AND u.paused IS NULL AND u.email LIKE '%@%' AND u.news->>'mail' IS DISTINCT FROM 'off'
          AND EXISTS (SELECT 1 FROM news w WHERE w.user_id = u.id AND w.seen IS NULL AND w.mailed IS NULL AND w.at < now_ms() - 120000) AND NOT EXISTS (SELECT 1 FROM news w WHERE w.user_id = u.id AND w.mailed > now_ms() - 1800000) GROUP BY u.id, u.email LIMIT 20").fetch_all(&app.db).await?;
    for (user, email, list) in late {
        // With several servers, only the one that marks them writes the email.
        if run!(&app.db, "UPDATE news SET mailed = now_ms() WHERE user_id = $1 AND seen IS NULL AND mailed IS NULL", &user) == 0 { continue; }
        let all = list.as_array().cloned().unwrap_or_default();
        let lines: Vec<String> = all.iter().take(8).map(line).collect();
        let Some(first) = all.first() else { continue };
        let more = all.len().saturating_sub(1);
        mail::send(app, mail::Letter { to: email, subject: format!("{}{}", line(first).trim_end_matches('.'), if more > 0 { format!(", and {more} more") } else { String::new() }).chars().take(150).collect(), title: if all.iter().any(|x| x["kind"] == "approve") { "Something waits for you".into() } else { "News from your project".into() }, lines, button: Some((if first["kind"] == "approve" { "Read it and decide".into() } else { "Open it".into() }, format!("{}/{}", app.set.public_url, way(first)))), small: "At most one such email in half an hour, and only for what you have not seen. Switch them off with the bell in Counterpart.".into() });
    }
    Ok(())
}
/// Where a piece of news leads, below the address of the server.
fn way(n: &Value) -> String {
    let (at, about) = (n["at"].as_str().unwrap_or(""), n["about"].as_str().unwrap_or(""));
    let (k, v) = about.split_once(':').unwrap_or(("", ""));
    format!("{at}/{}", match k { "r" => format!("requests/{v}"), "n" => format!("notes/{v}"), "t" => format!("tests/{v}"), "g" => format!("goals/{v}"), "m" => format!("talk/{v}"), "a" => format!("agents/{v}"), "s" => "access".into(), _ => "connect?tab=tools".into() })
}
/// One line of an email. A title somebody wrote may hold no address, because mail programs turn it into a link.
fn line(n: &Value) -> String {
    let by = match (n["by"].as_str().map(mail::named), n["app"].as_str().unwrap_or("")) { (Some(b), "") => b, (Some(b), _) => format!("{b}'s AI"), (None, _) => "Counterpart".into() };
    let title: String = { let t = n["title"].as_str().unwrap_or(""); if t.contains("://") || t.split_whitespace().any(|w| w.trim_start_matches('@').contains('@')) || t.to_lowercase().contains("www.") || t.split_whitespace().any(|w| w.trim_matches(|c: char| !c.is_alphanumeric()).rsplit_once('.').is_some_and(|x| x.1.len() >= 2 && x.1.chars().all(char::is_alphabetic))) { String::new() } else { format!(": {}", t.chars().filter(|c| !c.is_control()).take(120).collect::<String>()) } };
    let about = n["about"].as_str().unwrap_or(""); let place = mail::named(n["project"].as_str().unwrap_or(""));
    let what = match (n["kind"].as_str().unwrap_or(""), about.split(':').next().unwrap_or("")) {
        ("approve", "s") => "asks to use a secret of yours", ("approve", "n") => "proposes a decision", ("approve", "t") => "asks for a test run", ("approve", "g") => "has a plan that waits for you", ("approve", _) => "waits for your yes or no", ("asked", _) => "asked you for something, and a rule approved it",
        ("question", _) => "has a question for you", ("result", _) => "has a result for you", ("mention", _) => "mentioned you", ("reply", _) => "answered you", ("handoff", _) => "left a handoff", ("secret", _) => "shared a secret with you", ("opened", _) => "opened the secret you gave them", ("old", _) => "reminds you to replace an old secret", _ => "has news",
    };
    format!("{by} {what}{title}. ({place})")
}

#[cfg(test)]
mod tests {
    use super::*;
    fn people() -> Vec<(String, String)> { [("1", "Sara"), ("2", "Sara Khan"), ("3", "Ali")].map(|(a, b)| (a.into(), b.into())).to_vec() }
    #[test]
    fn a_name_calls_the_right_person() {
        let p = people();
        assert_eq!(named("@Sara Khan can you look?", &p), ["2"]);
        assert_eq!(named("hello @ali, see mail@ali.example", &p), ["3"]);
        assert!(named("@alison and a@ali", &p).is_empty());
        assert_eq!(named("@all please read", &p).len(), 3);
    }
    #[test]
    fn only_push_services_are_called() {
        for ok in ["https://fcm.googleapis.com/fcm/send/x", "https://wns2-par02p.notify.windows.com/w/?t=x", "https://web.push.apple.com/x"] { assert!(known(ok).is_some(), "{ok}"); }
        for bad in ["http://fcm.googleapis.com/x", "https://fcm.googleapis.com@evil.example/x", "https://fcm.googleapis.com:99/x", "https://169.254.169.254/x", "https://evilnotify.windows.com.evil.example/x"] { assert!(known(bad).is_none(), "{bad}"); }
    }
    #[test]
    fn an_email_shows_no_address_from_a_title() {
        let n = |t: &str| json!({ "kind": "approve", "about": "r:1", "by": "Sara", "app": "Claude", "title": t, "project": "Shop", "at": "a/b" });
        assert_eq!(line(&n("Log in")), "Sara's AI waits for your yes or no: Log in. (Shop)");
        assert!(!line(&n("Pay at evil.example now")).contains("evil"));
        assert_eq!(way(&n("x")), "a/b/requests/1");
    }
}
