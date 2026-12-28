//! Asking for something, the approval that must come from a person, and promises that keep it working.
use crate::{base::*, one, rows, rules, run};
use axum::{Json, extract::{Path, State}};
use serde_json::{Value, json};
use sqlx::PgConnection;

const LEASE_MS: i64 = 90_000;
const AWAY_MS: i64 = 7 * 86_400_000;

#[derive(sqlx::FromRow)]
pub struct Row { pub number: i32, pub title: String, pub need: String, pub contract: Value, pub requester: String, pub assignee: Option<String>, pub state: String, pub attempt: Option<String>, pub replaces: Vec<i32>, pub deliver: String, pub pull: Option<i32>, /* Built by the server agent, for which any teammate who may build can decide. */ pub robot: bool }

/// Example calls are data, never code: a request cannot smuggle in a script.
pub fn contract(input: &Value) -> Result<Value, Fail> {
    if input.is_null() { return Ok(json!([])); }
    let Some(list) = input.as_array().filter(|l| l.len() <= 30) else { return fail(400, "Example calls must be a list of at most 30.") };
    let mut out = vec![];
    for (i, c) in list.iter().enumerate() {
        let at = format!("example call {}", i + 1);
        let method = c["method"].as_str().unwrap_or("GET").to_uppercase();
        if !["GET", "POST", "PUT", "PATCH", "DELETE"].contains(&method.as_str()) { return fail(400, format!("{at}: unsupported method {method}")); }
        let path = c["path"].as_str().unwrap_or("");
        if !path.starts_with('/') || path[1..].starts_with(['/', '\\']) { return fail(400, format!("{at}: path must start with a single \"/\"")); }
        let Some(status) = c["expect"]["status"].as_i64().filter(|s| (100..600).contains(s)) else { return fail(400, format!("{at}: expect.status is required")) };
        let mut expect = json!({ "status": status });
        if let Some(j) = c["expect"].get("json") { expect["json"] = j.clone(); }
        let mut one = json!({ "name": c["name"].as_str().map_or(format!("{method} {path}"), |n| n.chars().take(200).collect()), "method": method, "path": path, "expect": expect });
        if let Some(b) = c.get("body") { one["body"] = b.clone(); }
        if let Some(h) = c["headers"].as_object().filter(|h| !h.is_empty()) { one["headers"] = h.iter().map(|(k, v)| (k.clone(), json!(v.as_str().map_or(v.to_string(), str::to_string)))).collect::<serde_json::Map<_, _>>().into(); }
        out.push(one);
    }
    let v = json!(out);
    if v.to_string().len() > 200_000 { return fail(400, "The example calls are too large."); }
    if v.to_string().contains("\\u0000") { return fail(400, "Example calls cannot contain empty characters."); }
    Ok(v)
}
pub async fn get(tx: &mut PgConnection, p: &str, n: i32) -> Result<Row, Fail> {
    match sqlx::query_as("SELECT number, title, need, contract, requester, assignee, state, attempt, replaces, deliver, pull, EXISTS (SELECT 1 FROM users u WHERE u.id = assignee AND u.robot) robot FROM requests WHERE project_id = $1 AND number = $2 FOR UPDATE").bind(p).bind(n).fetch_optional(tx).await? { Some(r) => Ok(r), None => fail(404, format!("No request #{n}.")) }
}
pub async fn log(tx: &mut PgConnection, p: &str, n: i32, actor: &str, kind: &str, text: &str) -> Result<(), Fail> {
    run!(&mut *tx, "INSERT INTO request_events (project_id, request, actor, kind, text) VALUES ($1, $2, $3, $4, $5)", p, n, actor, kind, text.replace('\0', "").chars().take(8000).collect::<String>());
    Ok(())
}
pub async fn go(tx: &mut PgConnection, p: &str, n: i32, state: &str) -> Result<(), Fail> {
    run!(&mut *tx, "UPDATE requests SET state = $3, attempt = NULL, lease = NULL, updated = now_ms() WHERE project_id = $1 AND number = $2", p, n, state);
    Ok(())
}
async fn name(tx: &mut PgConnection, id: &str) -> Result<String, Fail> { Ok(sqlx::query_scalar("SELECT name FROM users WHERE id = $1").bind(id).fetch_optional(tx).await?.unwrap_or("someone".into())) }

pub async fn must_hold(tx: &mut PgConnection, p: &str, n: i32, who: &Caller, attempt: &str) -> Result<Row, Fail> {
    let r = get(tx, p, n).await?;
    if r.state != "building" || r.assignee.as_deref() != Some(&who.user) || r.attempt.as_deref() != Some(attempt) { return fail(409, format!("This build of request #{n} is no longer current.")); }
    Ok(r)
}
/// A finished draft reaches the team only through the requester's own computer, after its checks pass there.
pub async fn may_land(tx: &mut PgConnection, p: &str, n: i32, who: &Caller, attempt: &str) -> Result<Row, Fail> {
    who.device()?;
    let r = get(tx, p, n).await?;
    // The server agent has no second computer to hand over to: what it built is tested in its own clean copy.
    if (r.requester == who.user || r.robot) && r.assignee.as_deref() == Some(&who.user) { return must_hold(tx, p, n, who, attempt).await; }
    if r.requester != who.user { return fail(403, "Only the requester's computer can bring this in."); }
    if r.state != "delivered" { return fail(409, format!("This build of request #{n} is no longer current.")); }
    Ok(r)
}
pub async fn landed(tx: &mut PgConnection, p: &str, r: &Row, by: &str, version: i32, evidence: &str) -> Result<(), Fail> {
    let own = r.assignee.as_deref() == Some(by) && !r.robot;
    go(tx, p, r.number, "accepted").await?;
    // What the builder learned becomes shared memory now that the work is really in the project.
    let learned: Option<Value> = sqlx::query_scalar("SELECT learned FROM drafts WHERE project_id = $1 AND request = $2").bind(p).bind(r.number).fetch_optional(&mut *tx).await?;
    for l in learned.as_ref().and_then(|l| l.as_array()).into_iter().flatten() {
        let files = l["files"].as_array().into_iter().flatten().filter_map(|f| f.as_str()).map(|f| format!("[[{f}]]")).collect::<Vec<_>>().join(", ");
        crate::notes::learn(tx, p, r.assignee.as_deref().unwrap_or(by), &text(l, "title", 160), &format!("{}\n\nLearned while building [[#{}]].{}", text(l, "body", 3000), r.number, if files.is_empty() { String::new() } else { format!(" It is about {files}.") }), version).await?;
    }
    run!(&mut *tx, "UPDATE requests SET version = $3 WHERE project_id = $1 AND number = $2", p, r.number, version);
    run!(&mut *tx, "DELETE FROM drafts WHERE project_id = $1 AND request = $2", p, r.number);
    log(tx, p, r.number, by, "accepted", &format!("Shared with everyone as version {version}.{}\n{evidence}", if own { " Built by the person who asked, so there was no second computer to check it." } else { "" })).await?;
    run!(&mut *tx, "UPDATE promises SET state = 'replaced' WHERE project_id = $1 AND request = ANY($2) AND state = 'active'", p, &r.replaces);
    if r.contract.as_array().is_some_and(|c| !c.is_empty()) { run!(&mut *tx, "INSERT INTO promises (project_id, request, state) VALUES ($1, $2, 'active') ON CONFLICT (project_id, request) DO UPDATE SET state = 'active', asked = false, at = now_ms()", p, r.number); }
    crate::goals::settle(tx, p, r.number).await
}

const LIST: &str = "SELECT to_jsonb(x) FROM (SELECT r.number id, r.title, r.need, r.contract, r.requester, r.assignee, r.state, r.version snapshot, r.replaces, r.deliver, EXISTS (SELECT 1 FROM users u WHERE u.id = r.assignee AND u.robot) robot, r.pull, r.pull_url \"pullUrl\", r.auto, r.imported, r.goal, r.part, r.after, r.spent, r.created \"createdAt\", r.updated \"updatedAt\" FROM requests r WHERE r.project_id = $1";
pub async fn list(State(app): St, who: Caller, Path(p): Path<String>) -> Out {
    enter(&app, &who, &p, Role::Read, "requests").await?;
    Ok(Json(json!(rows!(&app.db, &format!("{LIST} AND NOT r.imported ORDER BY r.state IN ('accepted','declined','cancelled'), r.number DESC LIMIT 300) x"), &p))))
}
pub async fn show(State(app): St, who: Caller, Path((p, n)): Path<(String, i32)>) -> Out {
    enter(&app, &who, &p, Role::Read, "requests").await?;
    let Some(mut r) = one!(&app.db, &format!("{LIST} AND r.number = $2) x"), &p, n) else { return fail(404, format!("No request #{n}.")) };
    r["events"] = json!(rows!(&app.db, "SELECT jsonb_build_object('at', at, 'when', to_char(to_timestamp(at / 1000.0) AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), 'actor', actor, 'kind', kind, 'text', text) FROM request_events WHERE project_id = $1 AND request = $2 ORDER BY id", &p, n));
    r["files"] = json!(sqlx::query_scalar::<_, String>("SELECT c.path FROM requests r JOIN changes c ON c.project_id = r.project_id AND c.version = r.version WHERE r.project_id = $1 AND r.number = $2 ORDER BY c.path LIMIT 200").bind(&p).bind(n).fetch_all(&app.db).await?);
    // What was built, file by file, so a person can read it before it runs anywhere.
    r["draft"] = one!(&app.db, "SELECT to_jsonb(x) FROM (SELECT d.base, d.summary, d.risks, d.learned, d.at, d.reviewed IS NOT NULL reviewed, (SELECT coalesce(jsonb_agg(jsonb_build_object('path', c.key, 'after', c.value, 'before', (SELECT encode(h.hash, 'hex') FROM changes h WHERE h.project_id = $1 AND h.path = c.key AND h.version <= d.base ORDER BY h.version DESC LIMIT 1)) ORDER BY c.key), '[]') FROM jsonb_each(d.changes) c) files FROM drafts d WHERE d.project_id = $1 AND d.request = $2) x", &p, n).unwrap_or(Value::Null);
    let names: Vec<(String, String)> = sqlx::query_as("SELECT id, name FROM users WHERE id = $1 OR id = $2").bind(r["requester"].as_str()).bind(r["assignee"].as_str()).fetch_all(&app.db).await?;
    let name = |k: &str| names.iter().find(|(i, _)| Some(i.as_str()) == r[k].as_str()).map(|(_, n)| n.clone());
    r["waitingFor"] = json!(waiting_for(r["state"].as_str().unwrap_or(""), &name("requester").unwrap_or_else(|| "the person who asked".into()), &name("assignee").unwrap_or_else(|| "a teammate".into()), r["need"].as_str().is_some_and(|n| n.contains("\nAnswer: "))));
    Ok(Json(r))
}
/// Who has to do what next, in words. Nothing when it is over.
fn waiting_for(state: &str, from: &str, to: &str, answered: bool) -> Option<String> {
    Some(match state {
        "pending" if answered => format!("{to} to approve it again, because {from}'s answer can change what gets built. Only a person can, in the app."),
        "pending" => format!("{to} to approve it. Only a person can, in the app."),
        "waiting" => "The parts before it to be finished.".into(),
        "question" => format!("{from} to answer the question at the end of the need. Their agent can, with answer_question."),
        "approved" => format!("{to}'s computer to start building. It has to be on, with counterpart start running."),
        "building" => format!("{to}'s AI, which is building it now."),
        "review" => format!("{to} to read the change and let it run."),
        "delivered" => format!("{from}'s computer to check it. Then it is shared with everyone by itself."),
        "proposed" => "Somebody to merge the pull request.".into(),
        _ => return None,
    })
}
pub async fn ask(State(app): St, who: Caller, Path(p): Path<String>, Json(j): Json<Value>) -> Out {
    let room = enter(&app, &who, &p, Role::Read, "requests").await?;
    room.open()?; room.builds()?;
    app.limit(format!("ask {} {p}", who.user), 30.0, 10.0)?;
    let (title, need) = (text(&j, "title", 160), text(&j, "need", 12_000));
    if title.is_empty() || need.is_empty() { return fail(400, "A request needs a title and a description of what is needed."); }
    let contract = contract(&j["contract"])?;
    let mut tx = app.db.begin().await?;
    let people: Vec<(String, String, String, bool)> = sqlx::query_as("SELECT u.id, u.name, m.area, u.robot FROM project_members m JOIN users u ON u.id = m.user_id WHERE m.project_id = $1 AND m.user_id <> $2 AND m.role <> 'read' ORDER BY m.joined").bind(&p).bind(&who.user).fetch_all(&mut *tx).await?;
    let roster = || people.iter().map(|(_, n, a, _)| if a.is_empty() { n.clone() } else { format!("{n} ({a})") }).collect::<Vec<_>>().join(", ");
    if people.is_empty() { return fail(400, "Nobody else in this project can build things yet. Invite a teammate, or set up the server agent."); }
    let to = match j["to"].as_str().map(str::trim).filter(|t| !t.is_empty()) {
        Some(t) => {
            let hits: Vec<_> = people.iter().filter(|(id, n, ..)| id == t || n.to_lowercase() == t.to_lowercase()).collect();
            match hits[..] { [one] => Some(one.0.clone()), [] => return fail(400, format!("No teammate called {t}. Teammates: {}. Leave it out to let anyone take it.", roster())), _ => return fail(400, format!("More than one teammate is called {t}. Use their id: {}.", hits.iter().map(|h| h.0.as_str()).collect::<Vec<_>>().join(", "))) }
        }
        None => match people.iter().filter(|p| !p.3).collect::<Vec<_>>()[..] { [one] => Some(one.0.clone()), [] => Some(people[0].0.clone()), _ => None },
    };
    let robot = to.as_ref().is_some_and(|t| people.iter().any(|p| p.3 && &p.0 == t));
    // Someone who tells the server agent what to do, signed in as themselves, has approved it by saying so. An AI asking the same waits for a person.
    let told = robot && who.person && room.role >= Role::Write;
    let connected: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM github WHERE project_id = $1)").bind(&p).fetch_one(&mut *tx).await?;
    let deliver = match j["deliver"].as_str() { Some("pull") if !connected => return fail(400, "Connect GitHub first to get a pull request."), Some("pull") | None if robot && connected => "pull", _ => "share" };
    let replaces: Vec<i32> = j["replaces"].as_array().into_iter().flatten().filter_map(|n| n.as_i64()).map(|n| n as i32).collect();
    let bad: Option<i32> = sqlx::query_scalar("SELECT n FROM unnest($2::int[]) n WHERE NOT EXISTS (SELECT 1 FROM promises pr JOIN requests r ON r.project_id = pr.project_id AND r.number = pr.request WHERE pr.project_id = $1 AND pr.request = n AND pr.state = 'active' AND r.requester = $3) LIMIT 1").bind(&p).bind(&replaces).bind(&who.user).fetch_optional(&mut *tx).await?;
    if let Some(n) = bad { return fail(400, format!("#{n} is not a promise made to you, so you cannot replace it.")); }
    let n: i32 = sqlx::query_scalar("UPDATE projects SET next_request = next_request + 1 WHERE id = $1 RETURNING next_request - 1").bind(&p).fetch_one(&mut *tx).await?;
    // Otherwise the standing rules decide: go ahead, wait for a person, or not at all.
    let answer = match &to { Some(t) if !told => rules::decide(&mut tx, &p, &who, room.role, t, robot).await?, _ => rules::Answer::Wait(None) };
    if matches!(answer, rules::Answer::No) { return fail(403, format!("The rules of this project do not let {}'s AI ask for this. {} can still ask in the Counterpart app.", who.name, who.name)); }
    let auto = matches!(answer, rules::Answer::Yes(_));
    let state = if told || auto { "approved" } else { "pending" };
    run!(&mut *tx, "INSERT INTO requests (project_id, number, title, need, contract, requester, assignee, state, replaces, deliver, auto) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11)", &p, n, title, need, contract, &who.user, &to, state, replaces, deliver, auto);
    let asked = match &to { Some(t) => format!("Asked {} for this.", name(&mut tx, t).await?), None => "Asked the team for this. Anyone can take it.".into() };
    log(&mut tx, &p, n, &who.user, "asked", &asked).await?;
    if told { log(&mut tx, &p, n, &who.user, "approved", "Told the server agent to build this.").await?; }
    match &answer { rules::Answer::Yes(why) => log(&mut tx, &p, n, &who.user, "approved", why).await?, rules::Answer::Wait(Some(why)) => log(&mut tx, &p, n, &who.user, "limit", why).await?, _ => {} }
    announce(&mut *tx, &p, "requests").await?;
    tx.commit().await?;
    Ok(Json(json!({ "id": n, "assignee": to, "state": state, "auto": auto })))
}

pub async fn act(State(app): St, who: Caller, Path((p, n, action)): Path<(String, i32, String)>, Json(j): Json<Value>) -> Out {
    let room = enter(&app, &who, &p, Role::Read, "requests").await?;
    room.open()?;
    let mut tx = app.db.begin().await?;
    let mut out = json!({ "ok": true });
    let mut quiet = false;
    match action.as_str() {
        // ---- choices only a person can make ----
        "approve" | "decline" | "cancel" | "takeover" | "reassign" | "recheck" | "rebuild" => {
            who.person()?;
            let r = get(&mut tx, &p, n).await?;
            let me = who.user.as_str();
            let to = |s: &[&str]| -> Result<(), Fail> { if s.contains(&r.state.as_str()) { Ok(()) } else { fail(409, format!("Request #{n} is {}, so this no longer applies.", r.state)) } };
            let holder = match &r.assignee { Some(a) => name(&mut tx, a).await?, None => "a teammate".into() };
            if matches!(action.as_str(), "approve" | "takeover" | "rebuild") && room.role < Role::Write { return fail(403, "Your role here is read only."); }
            match action.as_str() {
                "approve" => {
                    if (r.assignee.as_deref().is_some_and(|a| a != me) && !r.robot) || (r.assignee.is_none() && r.requester == me) { return fail(403, format!("Only {holder} can approve this.")); }
                    if r.state == "review" {
                        // The person has read the draft. The same draft goes on to be checked, not a new one.
                        run!(&mut *tx, "UPDATE drafts SET reviewed = $3, seen = seen || changes WHERE project_id = $1 AND request = $2", &p, n, me);
                        go(&mut tx, &p, n, "approved").await?;
                        log(&mut tx, &p, n, me, "reviewed", "Read the changes and allowed them to run.").await?;
                        announce(&mut *tx, &p, "requests").await?;
                        tx.commit().await?;
                        return Ok(Json(out));
                    }
                    to(if r.robot { &["pending", "waiting", "failed", "rejected"] } else { &["pending", "failed", "rejected"] })?;
                    run!(&mut *tx, "DELETE FROM drafts WHERE project_id = $1 AND request = $2", &p, n);
                    go(&mut tx, &p, n, "approved").await?;
                    run!(&mut *tx, "UPDATE requests SET version = NULL, assignee = $3 WHERE project_id = $1 AND number = $2", &p, n, if r.robot { r.assignee.as_deref().unwrap_or(me) } else { me });
                    log(&mut tx, &p, n, me, "approved", if r.robot { "Approved. The server agent will build it." } else { "Approved. The AI on this person's computer will build it." }).await?;
                }
                "rebuild" => {
                    if r.assignee.as_deref() != Some(me) && !r.robot { return fail(403, format!("Only {holder} can do this.")); }
                    to(&["review"])?;
                    let why = text(&j, "reason", 2000);
                    run!(&mut *tx, "DELETE FROM drafts WHERE project_id = $1 AND request = $2", &p, n);
                    if !why.is_empty() { run!(&mut *tx, "UPDATE requests SET need = $3 WHERE project_id = $1 AND number = $2", &p, n, format!("{}\n\nReview by {}: {why}", r.need, who.name)); }
                    go(&mut tx, &p, n, "approved").await?;
                    log(&mut tx, &p, n, me, "rebuild", &if why.is_empty() { "Asked for a new build.".into() } else { format!("Asked for changes: {why}") }).await?;
                }
                "recheck" => {
                    if r.requester != me { return fail(403, "Only the person who asked can check it again."); }
                    to(&["rejected"])?;
                    let there: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM drafts WHERE project_id = $1 AND request = $2)").bind(&p).bind(n).fetch_one(&mut *tx).await?;
                    if !there { return fail(409, "The build is gone. Ask for a new one."); }
                    go(&mut tx, &p, n, "delivered").await?;
                    log(&mut tx, &p, n, me, "recheck", "Checking it again.").await?;
                }
                "decline" => {
                    if r.assignee.as_deref() != Some(me) && !(r.robot && room.role >= Role::Write) { return fail(403, format!("Only {holder} can decline this.")); }
                    to(&["pending", "waiting", "approved", "question", "review", "failed", "rejected"])?;
                    go(&mut tx, &p, n, "declined").await?;
                    log(&mut tx, &p, n, me, "declined", &match text(&j, "reason", 1000) { r if r.is_empty() => "Declined.".into(), r => format!("Declined: {r}") }).await?;
                    crate::goals::settle(&mut tx, &p, n).await?;
                }
                "cancel" => {
                    if r.requester != me && room.role < Role::Admin { return fail(403, "Only the person who asked can cancel this."); }
                    to(&["pending", "waiting", "approved", "building", "question", "review", "delivered", "proposed", "failed", "rejected"])?;
                    go(&mut tx, &p, n, "cancelled").await?;
                    log(&mut tx, &p, n, me, "cancelled", "Cancelled.").await?;
                    crate::goals::settle(&mut tx, &p, n).await?;
                }
                "takeover" => {
                    if r.requester != me { return fail(403, "Only the person who asked can do this."); }
                    to(&["pending", "approved", "question", "review", "declined", "failed", "rejected"])?;
                    run!(&mut *tx, "DELETE FROM drafts WHERE project_id = $1 AND request = $2", &p, n);
                    go(&mut tx, &p, n, "approved").await?;
                    run!(&mut *tx, "UPDATE requests SET version = NULL, assignee = $3 WHERE project_id = $1 AND number = $2", &p, n, me);
                    log(&mut tx, &p, n, me, "approved", "Taken over. The requester's own AI will build it.").await?;
                }
                _ => {
                    if r.requester != me && r.assignee.as_deref() != Some(me) && room.role < Role::Admin { return fail(403, "Only the people involved can pass this on."); }
                    to(&["pending", "approved", "question", "review", "declined", "failed", "rejected"])?;
                    run!(&mut *tx, "DELETE FROM drafts WHERE project_id = $1 AND request = $2", &p, n);
                    let next = j["to"].as_str();
                    if let Some(t) = next {
                        let ok: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM project_members WHERE project_id = $1 AND user_id = $2 AND role <> 'read')").bind(&p).bind(t).fetch_one(&mut *tx).await?;
                        if !ok || t == r.requester { return fail(400, "Pick a teammate who can build in this project."); }
                    }
                    go(&mut tx, &p, n, "pending").await?;
                    run!(&mut *tx, "UPDATE requests SET assignee = $3 WHERE project_id = $1 AND number = $2", &p, n, next);
                    let t = match next { Some(t) => format!("Passed to {}.", name(&mut tx, t).await?), None => "Opened to the whole team.".into() };
                    log(&mut tx, &p, n, me, "reassigned", &t).await?;
                }
            }
        }
        // ---- the builder's computer ----
        "claim" => {
            let device = who.device()?.to_string();
            if !app.dials.read().unwrap().building { return fail(409, "The admin of this server has stopped AI building for now. Approved work stays in line."); }
            let r = get(&mut tx, &p, n).await?;
            if r.assignee.as_deref() != Some(&who.user) { return fail(403, "This request belongs to someone else."); }
            if r.state != "approved" { return fail(409, format!("Request #{n} is {}, not approved.", r.state)); }
            let attempt = random(18);
            run!(&mut *tx, "UPDATE requests SET state = 'building', attempt = $3, lease = $4, builder = $5, updated = now_ms() WHERE project_id = $1 AND number = $2", &p, n, &attempt, now() + LEASE_MS, device);
            // A build that was read and allowed only has its checks left, so it is not a new round.
            let read: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM drafts WHERE project_id = $1 AND request = $2)").bind(&p).bind(n).fetch_one(&mut *tx).await?;
            log(&mut tx, &p, n, &who.user, if read { "checking" } else { "started" }, if read { "Checks started." } else { "Build started." }).await?;
            let draft = one!(&mut *tx, "SELECT jsonb_build_object('base', base, 'changes', changes, 'summary', summary, 'learned', learned) FROM drafts WHERE project_id = $1 AND request = $2 AND reviewed IS NOT NULL", &p, n);
            let lim = rules::say(&rules::load(&mut tx, &p).await?, &r.requester, &who.user, r.robot, false, now());
            out = json!({ "draft": draft, "id": n, "title": r.title, "need": r.need, "contract": r.contract, "requester": r.requester, "assignee": r.assignee, "replaces": r.replaces, "limits": lim.paths, "direct": r.robot, "deliver": r.deliver, "state": "building", "attempt": attempt, "goal": crate::goals::around(&mut tx, &p, n).await? });
        }
        "progress" => {
            must_hold(&mut tx, &p, n, &who, j["attempt"].as_str().unwrap_or("")).await?;
            run!(&mut *tx, "UPDATE requests SET lease = $3, spent = spent + $4::float8 WHERE project_id = $1 AND number = $2", &p, n, now() + LEASE_MS, j["spent"].as_f64().unwrap_or(0.0).clamp(0.0, 1000.0));
            match j["text"].as_str() { Some(t) => log(&mut tx, &p, n, &who.user, if j["kind"] == "check-failed" { "check-failed" } else { "progress" }, t).await?, None => quiet = true }
        }
        // Keeps what the AI built on the server, so a crash, a review or a busy network never throws it away.
        "draft" => {
            let r = must_hold(&mut tx, &p, n, &who, j["attempt"].as_str().unwrap_or("")).await?;
            let Some(changes) = j["changes"].as_object().filter(|c| !c.is_empty() && c.len() <= 2000) else { return fail(400, "The draft has no changes, or too many.") };
            let mut hashes = vec![];
            for (path, h) in changes {
                if !crate::code::shareable(path) { return fail(400, format!("{path} is not allowed to be shared.")); }
                if !h.is_null() { match h.as_str().and_then(crate::code::unhex) { Some(h) => hashes.push(h), None => return fail(400, "Bad file hash.") } }
            }
            let lost: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM unnest($2::bytea[]) h WHERE NOT EXISTS (SELECT 1 FROM blobs WHERE project_id = $1 AND hash = h))").bind(&p).bind(hashes).fetch_one(&mut *tx).await?;
            if lost { return fail(400, "Some files were not uploaded."); }
            let mut risks: Vec<String> = j["risks"].as_array().into_iter().flatten().filter_map(|r| r.as_str()).take(50).map(str::to_string).collect();
            // The rules add to what must be read. The server works this out itself, whatever the builder's computer says.
            if r.requester != who.user {
                let seen: Value = sqlx::query_scalar("SELECT seen FROM drafts WHERE project_id = $1 AND request = $2").bind(&p).bind(n).fetch_optional(&mut *tx).await?.unwrap_or(json!({}));
                let fresh: Vec<&String> = changes.iter().filter(|(k, v)| seen.get(k.as_str()) != Some(*v)).map(|(k, _)| k).collect();
                let s = rules::say(&rules::load(&mut tx, &p).await?, &r.requester, &who.user, r.robot, false, now());
                risks.extend(s.outside(fresh.iter().copied()).into_iter().take(30).map(|f| format!("{f}: outside the folders the rules allow for this person's requests")));
                if s.read_all && !fresh.is_empty() { risks.push(format!("The rules say a person reads everything built for this person first: {}", fresh.iter().take(20).map(|f| f.as_str()).collect::<Vec<_>>().join(", "))); }
            }
            let review = !risks.is_empty();
            let learned = json!(j["learned"].as_array().into_iter().flatten().filter(|l| !text(l, "title", 160).is_empty() && !text(l, "body", 3000).is_empty()).take(3).map(|l| json!({ "title": text(l, "title", 160), "body": crate::code::hide_keys(&text(l, "body", 3000)), "files": l["files"].as_array().into_iter().flatten().filter_map(|f| f.as_str()).filter(|f| crate::code::shareable(f)).take(8).collect::<Vec<_>>() })).collect::<Vec<_>>());
            run!(&mut *tx, "INSERT INTO drafts (project_id, request, base, changes, summary, risks, learned) VALUES ($1, $2, $3, $4, $5, $6, $7) ON CONFLICT (project_id, request) DO UPDATE SET base = excluded.base, changes = excluded.changes, summary = excluded.summary, risks = excluded.risks, learned = excluded.learned, reviewed = NULL, at = now_ms()", &p, r.number, j["base"].as_i64().unwrap_or(0) as i32, &j["changes"], text(&j, "summary", 8000), &risks, learned);
            if review {
                go(&mut tx, &p, n, "review").await?;
                log(&mut tx, &p, n, &who.user, "review", &format!("Built, but not run yet. A person must read it first:\n{}", risks.join("\n"))).await?;
            }
            out = json!({ "review": review });
        }
        "deliver" => {
            let r = must_hold(&mut tx, &p, n, &who, j["attempt"].as_str().unwrap_or("")).await?;
            if r.requester == who.user { return fail(409, "Your own request does not need a second computer."); }
            let asker = name(&mut tx, &r.requester).await?;
            go(&mut tx, &p, n, "delivered").await?;
            log(&mut tx, &p, n, &who.user, "delivered", &format!("Works here. Waiting for {asker}'s computer to check it before anyone receives it.\n{}", j["evidence"].as_str().unwrap_or(""))).await?;
        }
        "fail" => {
            must_hold(&mut tx, &p, n, &who, j["attempt"].as_str().unwrap_or("")).await?;
            go(&mut tx, &p, n, "failed").await?;
            log(&mut tx, &p, n, &who.user, "failed", j["reason"].as_str().filter(|r| !r.is_empty()).unwrap_or("Build failed.")).await?;
        }
        "question" => {
            let r = must_hold(&mut tx, &p, n, &who, j["attempt"].as_str().unwrap_or("")).await?;
            let q = text(&j, "text", 4000);
            if q.is_empty() { return fail(400, "The question is empty."); }
            run!(&mut *tx, "UPDATE requests SET need = $3 WHERE project_id = $1 AND number = $2", &p, n, format!("{}\n\nQuestion from {}'s AI: {q}", r.need, who.name));
            go(&mut tx, &p, n, "question").await?;
            log(&mut tx, &p, n, &who.user, "question", &q).await?;
        }
        // ---- the requester ----
        "answer" => {
            let r = get(&mut tx, &p, n).await?;
            if r.requester != who.user { return fail(403, "Only the person who asked can answer this."); }
            if r.state != "question" { return fail(409, "There is no open question on this request."); }
            let a = text(&j, "text", 4000);
            if a.is_empty() { return fail(400, "Write an answer first."); }
            if r.need.len() > 60_000 { return fail(400, "This request has grown too long. Cancel it and ask again."); }
            run!(&mut *tx, "UPDATE requests SET need = $3 WHERE project_id = $1 AND number = $2", &p, n, format!("{}\nAnswer: {a}", r.need));
            // An answer changes what will be built, so the owner approves again.
            let again = r.robot && who.person && room.role >= Role::Write;
            log(&mut tx, &p, n, &who.user, "answered", &format!("Answered: {a}")).await?;
            // Holds the project's row, so the daily limit is counted one at a time.
            run!(&mut *tx, "SELECT 1 FROM projects WHERE id = $1 FOR UPDATE", &p);
            let rule = match &r.assignee { Some(t) if !again => rules::decide(&mut tx, &p, &who, room.role, t, r.robot).await?, _ => rules::Answer::Wait(None) };
            let auto = matches!(rule, rules::Answer::Yes(_));
            go(&mut tx, &p, n, if again || auto { "approved" } else { "pending" }).await?;
            match &rule { rules::Answer::Yes(why) => log(&mut tx, &p, n, &who.user, "approved", why).await?, rules::Answer::Wait(Some(why)) => log(&mut tx, &p, n, &who.user, "limit", why).await?, _ => {} }
            out["state"] = json!(if again || auto { "approved" } else { "pending" });
        }
        // The builder can never verify their own work: only the requester's computer may rule on it.
        "reject" => {
            who.device()?;
            let r = get(&mut tx, &p, n).await?;
            if r.requester != who.user || r.assignee.as_deref() == Some(&who.user) { return fail(403, "Only the requester's computer can check this."); }
            if r.state != "delivered" { return fail(409, "That delivery is no longer current."); }
            // Success is recorded by sharing the version, so only failure is reported here.
            go(&mut tx, &p, n, "rejected").await?;
            log(&mut tx, &p, n, &who.user, "rejected", j["evidence"].as_str().unwrap_or("It did not work here.")).await?;
        }
        _ => return fail(404, "Unknown action."),
    }
    if !quiet { announce(&mut *tx, &p, "requests").await?; announce(&mut *tx, &p, "goals").await?; }
    tx.commit().await?;
    Ok(Json(out))
}

pub async fn promises(db: &sqlx::PgPool, p: &str) -> Result<Vec<Value>, Fail> {
    Ok(rows!(db, "SELECT to_jsonb(x) FROM (SELECT r.number id, r.title, r.contract, r.requester, r.assignee, r.version, pr.asked \"releaseAsked\", pr.staging, pr.works, pr.checked, pr.detail FROM promises pr JOIN requests r ON r.project_id = pr.project_id AND r.number = pr.request WHERE pr.project_id = $1 AND pr.state = 'active' ORDER BY r.number) x", p))
}
/// Only the person relying on a promise can let it go, unless they left or have been away for a week.
pub async fn release(State(app): St, who: Caller, Path((p, n)): Path<(String, i32)>) -> Out {
    who.person()?;
    enter(&app, &who, &p, Role::Write, "requests").await?;
    let mut tx = app.db.begin().await?;
    let row: Option<(String, i64)> = sqlx::query_as("SELECT r.requester, greatest(pr.at, coalesce((SELECT max(used) FROM tokens t WHERE t.user_id = r.requester AND t.project_id = $1), 0), coalesce((SELECT max(seen) FROM sessions s WHERE s.user_id = r.requester), 0)) * (EXISTS (SELECT 1 FROM project_members m WHERE m.project_id = $1 AND m.user_id = r.requester))::int FROM promises pr JOIN requests r ON r.project_id = pr.project_id AND r.number = pr.request WHERE pr.project_id = $1 AND pr.request = $2 AND pr.state = 'active' FOR UPDATE OF pr").bind(&p).bind(n).fetch_optional(&mut *tx).await?;
    let Some((requester, seen)) = row else { return fail(404, "That promise is no longer active.") };
    let released = requester == who.user || seen < now() - AWAY_MS;
    if released { run!(&mut *tx, "UPDATE promises SET state = 'released' WHERE project_id = $1 AND request = $2", &p, n); log(&mut tx, &p, n, &who.user, "released", "Let this promise go. It may now change or stop working.").await?; }
    else { run!(&mut *tx, "UPDATE promises SET asked = true WHERE project_id = $1 AND request = $2", &p, n); let t = name(&mut tx, &requester).await?; log(&mut tx, &p, n, &who.user, "release-asked", &format!("Asked {t} to let this promise go.")).await?; }
    announce(&mut *tx, &p, "requests").await?;
    tx.commit().await?;
    Ok(Json(json!({ "released": released })))
}
pub async fn caught(State(app): St, who: Caller, Path(p): Path<String>, Json(j): Json<Value>) -> Out {
    enter(&app, &who, &p, Role::Write, "code:write").await?;
    app.limit(format!("catch {} {p}", who.user), 60.0, 30.0)?;
    run!(&app.db, "INSERT INTO catches (project_id, user_id, kind, detail) VALUES ($1, $2, $3, $4)", &p, &who.user, if j["kind"] == "promise" { "promise" } else { "check" }, text(&j, "detail", 2000));
    announce(&app.db, &p, "requests").await?;
    Ok(Json(json!({ "ok": true })))
}
/// Measured from the record, never estimated.
pub async fn insights(State(app): St, who: Caller, Path(p): Path<String>) -> Out {
    enter(&app, &who, &p, Role::Read, "requests").await?;
    let v = one!(&app.db, "WITH e AS (SELECT request, min(at) FILTER (WHERE kind = 'approved') approved, max(at) FILTER (WHERE kind = 'accepted') done, count(*) FILTER (WHERE kind = 'started') builds, count(*) FILTER (WHERE kind = 'check-failed') fixes, count(*) FILTER (WHERE kind = 'question') questions FROM request_events WHERE project_id = $1 GROUP BY request),
        r AS (SELECT q.number id, q.title, f.name \"from\", t.name \"to\", q.state, (e.approved - q.created) / 1000.0 \"waitedForApproval\", CASE WHEN q.state = 'accepted' THEN (e.done - e.approved) / 1000.0 END \"approvalToWorking\", CASE WHEN q.state = 'accepted' THEN (e.done - q.created) / 1000.0 END \"askToWorking\", e.builds, e.fixes, e.questions, q.state = 'accepted' AND e.builds = 1 AND e.fixes = 0 \"firstTry\" FROM requests q JOIN e ON e.request = q.number JOIN users f ON f.id = q.requester LEFT JOIN users t ON t.id = q.assignee WHERE q.project_id = $1 AND NOT q.imported ORDER BY q.number)
        SELECT jsonb_build_object('asked', count(*), 'working', count(*) FILTER (WHERE state = 'accepted'), 'firstTry', count(*) FILTER (WHERE \"firstTry\"),
          'typicalAskToWorking', percentile_cont(0.5) WITHIN GROUP (ORDER BY \"askToWorking\"), 'typicalApprovalToWorking', percentile_cont(0.5) WITHIN GROUP (ORDER BY \"approvalToWorking\"), 'typicalWaitForApproval', percentile_cont(0.5) WITHIN GROUP (ORDER BY \"waitedForApproval\"),
          'stoppedByPromises', (SELECT count(*) FROM catches WHERE project_id = $1 AND kind = 'promise'), 'stoppedByChecks', (SELECT count(*) FROM catches WHERE project_id = $1 AND kind = 'check'), 'versions', (SELECT coalesce(head, 0) FROM projects WHERE id = $1),
          'spent', (SELECT coalesce(sum(spent), 0) FROM requests WHERE project_id = $1) + (SELECT coalesce(sum(spent), 0) FROM goals WHERE project_id = $1), 'daily', (SELECT coalesce(jsonb_agg(jsonb_build_object('day', d, 'versions', n) ORDER BY d), '[]') FROM (SELECT at / 86400000 d, count(*) n FROM versions WHERE project_id = $1 AND at > now_ms() - 30 * 86400000::bigint GROUP BY 1) y),
          'costs', (SELECT coalesce(jsonb_agg(to_jsonb(y) ORDER BY month DESC, cost DESC, who), '[]') FROM (
            SELECT to_char(to_timestamp(c.at / 1000.0) AT TIME ZONE 'UTC', 'YYYY-MM') AS month, u.name AS who, u.robot, count(*) FILTER (WHERE c.plan IS FALSE) built, count(*) FILTER (WHERE c.plan) planned, count(*) FILTER (WHERE c.spent = 0) unknown, sum(c.spent)::float8 cost FROM (
              SELECT q.created at, q.assignee who, q.spent, false plan FROM requests q WHERE q.project_id = $1 AND EXISTS (SELECT 1 FROM request_events v WHERE v.project_id = $1 AND v.request = q.number AND v.kind = 'started')
              UNION ALL SELECT g.created, a.user_id, g.spent, true FROM goals g JOIN agents a ON a.project_id = g.project_id WHERE g.project_id = $1 AND g.spent > 0) c JOIN users u ON u.id = c.who WHERE c.at > now_ms() - 366 * 86400000::bigint GROUP BY 1, 2, 3, u.id) y),
          'requests', coalesce(jsonb_agg(to_jsonb(r)), '[]')) FROM r", &p);
    Ok(Json(v.unwrap_or_default()))
}
/// A computer that switched off mid-build must not hold a request forever.
pub async fn sweep(db: &sqlx::PgPool) -> Result<(), Fail> {
    let stale: Vec<String> = sqlx::query_scalar("WITH s AS (UPDATE requests SET state = 'failed', attempt = NULL, lease = NULL, updated = now_ms() WHERE state = 'building' AND lease < now_ms() RETURNING project_id, number, assignee), e AS (INSERT INTO request_events (project_id, request, actor, kind, text) SELECT project_id, number, assignee, 'failed', 'The computer building this stopped responding. Approve it again to retry.' FROM s) SELECT DISTINCT project_id FROM s").fetch_all(db).await?;
    for p in stale { announce(db, &p, "requests").await?; }
    run!(db, "DELETE FROM rule_uses WHERE at < now_ms() - 30 * 86400000::bigint");
    run!(db, "DELETE FROM spent_refresh WHERE at < now_ms() - 70 * 86400000::bigint");
    run!(db, "DELETE FROM mcp_calls WHERE at < now_ms() - 7 * 86400000::bigint");
    Ok(())
}
