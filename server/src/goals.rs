//! Goals: something too big for one change. An AI proposes the parts, a person decides, and each part is built, tested and remembered like any other request.
use crate::{base::*, code, one, requests, rows, rules, run};
use axum::{Json, extract::{Path, State}};
use serde_json::{Value, json};
use sqlx::PgConnection;

const LEASE_MS: i64 = 90_000;
const MOST: usize = 12;

#[derive(sqlx::FromRow)]
struct Goal { title: String, need: String, creator: String, state: String, plan: Option<Value>, attempt: Option<String> }
async fn get(tx: &mut PgConnection, p: &str, n: i32) -> Result<Goal, Fail> {
    match sqlx::query_as("SELECT title, need, creator, state, plan, attempt FROM goals WHERE project_id = $1 AND number = $2 FOR UPDATE").bind(p).bind(n).fetch_optional(tx).await? { Some(g) => Ok(g), None => fail(404, format!("No goal {n}.")) }
}
async fn robot_of(db: &mut PgConnection, p: &str) -> Result<String, Fail> {
    match sqlx::query_scalar("SELECT user_id FROM agents WHERE project_id = $1").bind(p).fetch_optional(db).await? { Some(a) => Ok(a), None => fail(409, "This project has no server agent yet. Add it first, because it plans and builds goals.") }
}
/// Whatever wrote it, a plan is data: at most twelve parts, and each part can only wait for earlier ones, so it can never go in circles.
pub fn plan(v: &Value) -> Result<Value, Fail> {
    let Some(parts) = v["parts"].as_array().filter(|p| !p.is_empty() && p.len() <= MOST) else { return fail(400, format!("A plan needs between 1 and {MOST} parts.")) };
    let mut out = vec![];
    for (i, x) in parts.iter().enumerate() {
        let (title, need) = (text(x, "title", 160), text(x, "need", 8000));
        if title.is_empty() || need.is_empty() { return fail(400, format!("Part {} needs a title and a description.", i + 1)); }
        let mut after: Vec<i64> = x["after"].as_array().into_iter().flatten().filter_map(|a| a.as_i64()).collect();
        after.sort(); after.dedup();
        if let Some(a) = after.iter().find(|a| **a < 1 || **a > i as i64) { return fail(400, format!("Part {} cannot wait for part {a}. It can only wait for earlier parts.", i + 1)); }
        let calls = requests::contract(&x["calls"]).map_err(|e| Fail(e.0, format!("Part {}: {}", i + 1, e.1)))?;
        out.push(json!({ "title": title, "need": need, "after": after, "calls": calls }));
    }
    let list = |k: &str| v[k].as_array().into_iter().flatten().filter_map(|q| q.as_str()).take(8).map(|q| q.chars().take(1000).collect::<String>()).collect::<Vec<_>>();
    Ok(json!({ "summary": text(v, "summary", 4000), "questions": list("questions"), "parts": out }))
}

const LIST: &str = "SELECT to_jsonb(x) FROM (SELECT g.number id, g.title, g.need, g.creator, g.state, g.plan, g.deliver, g.detail, g.created \"createdAt\", g.updated \"updatedAt\", g.spent + coalesce((SELECT sum(r.spent) FROM requests r WHERE r.project_id = $1 AND r.goal = g.number), 0) spent,
    coalesce((SELECT jsonb_agg(jsonb_build_object('id', r.number, 'part', r.part, 'title', r.title, 'need', r.need, 'state', r.state, 'after', r.after, 'pull', r.pull, 'pullUrl', r.pull_url, 'version', r.version, 'spent', r.spent, 'updatedAt', r.updated) ORDER BY r.part) FROM requests r WHERE r.project_id = $1 AND r.goal = g.number), '[]') parts FROM goals g WHERE g.project_id = $1";
pub async fn list(State(app): St, who: Caller, Path(p): Path<String>) -> Out {
    enter(&app, &who, &p, Role::Read, "requests").await?;
    Ok(Json(json!(rows!(&app.db, &format!("{LIST} ORDER BY g.number DESC LIMIT 100) x"), &p))))
}
pub async fn show(State(app): St, who: Caller, Path((p, n)): Path<(String, i32)>) -> Out {
    enter(&app, &who, &p, Role::Read, "requests").await?;
    match one!(&app.db, &format!("{LIST} AND g.number = $2) x"), &p, n) { Some(g) => Ok(Json(g)), None => fail(404, format!("No goal {n}.")) }
}
pub async fn create(State(app): St, who: Caller, Path(p): Path<String>, Json(j): Json<Value>) -> Out {
    let room = enter(&app, &who, &p, Role::Read, "requests").await?;
    room.open()?; room.builds()?;
    app.limit(format!("goal {} {p}", who.user), 10.0, 5.0)?;
    let (title, need) = (text(&j, "title", 160), text(&j, "need", 12_000));
    if title.is_empty() || need.is_empty() { return fail(400, "Say what you want to reach."); }
    let mut tx = app.db.begin().await?;
    let robot = robot_of(&mut tx, &p).await?;
    // Planning reads the project and costs money, so a person says yes to that too.
    let told = who.person && room.role >= Role::Write;
    let n: i32 = sqlx::query_scalar("UPDATE projects SET next_goal = next_goal + 1 WHERE id = $1 RETURNING next_goal - 1").bind(&p).fetch_one(&mut *tx).await?;
    // A rule can allow the planning. Starting the plan is always a person's choice.
    let state = if told { "planning" } else { match rules::decide(&mut tx, &p, &who, room.role, &robot, true, "goal").await? { rules::Answer::Yes(_) => "planning", rules::Answer::Wait(_) => "asked", rules::Answer::No => return fail(403, format!("The rules of this project do not let {}'s AI ask for this. {} can still ask in the Counterpart app.", who.name, who.name)) } };
    run!(&mut *tx, "INSERT INTO goals (project_id, number, title, need, creator, state) VALUES ($1, $2, $3, $4, $5, $6)", &p, n, title, need, &who.user, state);
    announce(&mut *tx, &p, "goals").await?;
    tx.commit().await?;
    Ok(Json(json!({ "id": n, "state": state })))
}
/// The server agent asks for a goal to plan.
pub async fn next(State(app): St, who: Caller, Path(p): Path<String>) -> Out {
    enter(&app, &who, &p, Role::Write, "requests").await?;
    who.device()?;
    if !app.dials.read().unwrap().building { return Ok(Json(Value::Null)); }
    let mut tx = app.db.begin().await?;
    if robot_of(&mut tx, &p).await? != who.user { return fail(403, "Only the server agent plans goals."); }
    let n: Option<i32> = sqlx::query_scalar("SELECT number FROM goals WHERE project_id = $1 AND state = 'planning' AND attempt IS NULL ORDER BY number LIMIT 1 FOR UPDATE SKIP LOCKED").bind(&p).fetch_optional(&mut *tx).await?;
    let Some(n) = n else { return Ok(Json(Value::Null)) };
    let (g, attempt) = (get(&mut tx, &p, n).await?, random(18));
    run!(&mut *tx, "UPDATE goals SET attempt = $3, lease = $4 WHERE project_id = $1 AND number = $2", &p, n, &attempt, now() + LEASE_MS);
    announce(&mut *tx, &p, "goals").await?;
    tx.commit().await?;
    Ok(Json(json!({ "id": n, "title": g.title, "need": g.need, "plan": g.plan, "creator": g.creator, "attempt": attempt })))
}
pub async fn act(State(app): St, who: Caller, Path((p, n, action)): Path<(String, i32, String)>, Json(j): Json<Value>) -> Out {
    let room = enter(&app, &who, &p, Role::Write, "requests").await?;
    let mut tx = app.db.begin().await?;
    let g = get(&mut tx, &p, n).await?;
    let is = |s: &[&str]| -> Result<(), Fail> { if s.contains(&g.state.as_str()) { Ok(()) } else { fail(409, format!("This goal is {}, so this no longer applies.", g.state)) } };
    let mut out = json!({ "ok": true });
    match action.as_str() {
        // ---- the server agent ----
        "progress" | "planned" | "fail" => {
            who.device()?;
            if g.state != "planning" || g.attempt.is_none() || g.attempt.as_deref() != j["attempt"].as_str() { return fail(409, "This planning is no longer current."); }
            let spent = j["spent"].as_f64().unwrap_or(0.0).clamp(0.0, 1000.0);
            run!(&mut *tx, "UPDATE goals SET lease = $3, spent = spent + $4::float8 WHERE project_id = $1 AND number = $2", &p, n, now() + LEASE_MS, spent);
            if action == "planned" { run!(&mut *tx, "UPDATE goals SET state = 'ready', plan = $3, detail = '', attempt = NULL, lease = NULL, updated = now_ms() WHERE project_id = $1 AND number = $2", &p, n, plan(&j["plan"])?); }
            if action == "fail" { run!(&mut *tx, "UPDATE goals SET state = 'failed', detail = $3, attempt = NULL, lease = NULL, updated = now_ms() WHERE project_id = $1 AND number = $2", &p, n, code::hide_keys(&text(&j, "reason", 3000))); }
        }
        // ---- choices only a person can make ----
        "plan" => {
            who.person()?; is(&["asked", "ready", "failed"])?;
            let more = text(&j, "say", 4000);
            let need = if more.is_empty() { g.need.clone() } else { format!("{}\n\n{} adds: {more}", g.need, who.name) };
            if need.len() > 60_000 { return fail(400, "This goal has grown too long. Start a new one."); }
            run!(&mut *tx, "UPDATE goals SET state = 'planning', need = $3, detail = '', attempt = NULL, updated = now_ms() WHERE project_id = $1 AND number = $2", &p, n, need);
        }
        "start" => {
            who.person()?; is(&["ready"])?;
            // The plan as the person saw and changed it, not as the AI wrote it.
            let mut chosen = plan(if j["plan"].is_object() { &j["plan"] } else { g.plan.as_ref().unwrap_or(&Value::Null) })?;
            chosen["summary"] = g.plan.as_ref().map_or(Value::Null, |x| x["summary"].clone());
            let robot = robot_of(&mut tx, &p).await?;
            let connected: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM github WHERE project_id = $1)").bind(&p).fetch_one(&mut *tx).await?;
            let deliver = if j["deliver"] == "pull" && connected { "pull" } else { "share" };
            let parts = chosen["parts"].as_array().cloned().unwrap_or_default();
            let first: i32 = sqlx::query_scalar("UPDATE projects SET next_request = next_request + $2 WHERE id = $1 RETURNING next_request - $2").bind(&p).bind(parts.len() as i32).fetch_one(&mut *tx).await?;
            for (i, x) in parts.iter().enumerate() {
                let (number, after) = (first + i as i32, x["after"].as_array().into_iter().flatten().filter_map(|a| a.as_i64()).map(|a| first + a as i32 - 1).collect::<Vec<_>>());
                run!(&mut *tx, "INSERT INTO requests (project_id, number, title, need, contract, requester, assignee, state, deliver, goal, part, after) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12)", &p, number, x["title"].as_str(), x["need"].as_str(), &x["calls"], &who.user, &robot, if after.is_empty() { "approved" } else { "waiting" }, deliver, n, i as i32 + 1, &after);
                requests::log(&mut tx, &p, number, &who.user, "asked", &format!("Part {} of {} of the goal “{}”.", i + 1, parts.len(), g.title)).await?;
                requests::log(&mut tx, &p, number, &who.user, "approved", "Approved with the plan.").await?;
            }
            run!(&mut *tx, "UPDATE goals SET state = 'running', plan = $3, deliver = $4, updated = now_ms() WHERE project_id = $1 AND number = $2", &p, n, chosen, deliver);
            announce(&mut *tx, &p, "requests").await?;
            out = json!({ "first": first, "parts": parts.len() });
        }
        "cancel" => {
            who.person()?; is(&["asked", "planning", "ready", "running", "failed"])?;
            if g.creator != who.user && room.role < Role::Admin { return fail(403, "Only the person who set this goal, or an admin, can cancel it."); }
            let open: Vec<i32> = sqlx::query_scalar("UPDATE requests SET state = 'cancelled', attempt = NULL, lease = NULL, updated = now_ms() WHERE project_id = $1 AND goal = $2 AND state NOT IN ('accepted','declined','cancelled') RETURNING number").bind(&p).bind(n).fetch_all(&mut *tx).await?;
            for r in &open { requests::log(&mut tx, &p, *r, &who.user, "cancelled", "Cancelled with its goal.").await?; }
            run!(&mut *tx, "UPDATE goals SET state = 'cancelled', attempt = NULL, lease = NULL, updated = now_ms() WHERE project_id = $1 AND number = $2", &p, n);
            announce(&mut *tx, &p, "requests").await?;
        }
        _ => return fail(404, "Unknown action."),
    }
    if action != "progress" { announce(&mut *tx, &p, "goals").await?; }
    tx.commit().await?;
    Ok(Json(out))
}
/// Requests that waited for others may go on: once those are merged, and live where that was asked for.
pub async fn free(tx: &mut PgConnection, p: &str) -> Result<(), Fail> {
    let freed: Vec<(i32, String)> = sqlx::query_as("UPDATE requests w SET state = w.go_to, updated = now_ms() WHERE w.project_id = $1 AND w.state = 'waiting' AND NOT EXISTS (SELECT 1 FROM unnest(w.after) WITH ORDINALITY a(n, i) LEFT JOIN requests r ON r.project_id = $1 AND r.number = a.n WHERE r.state IS DISTINCT FROM 'accepted' OR (coalesce(w.after_place[a.i], '') <> '' AND NOT EXISTS (SELECT 1 FROM deploys d WHERE d.project_id = $1 AND d.state = 'live' AND (lower(d.place) = w.after_place[a.i] OR starts_with(lower(d.place), w.after_place[a.i] || ' ')) AND (d.version >= r.version OR (r.version IS NULL AND d.at >= r.updated))))) RETURNING w.number, w.go_to").bind(p).fetch_all(&mut *tx).await?;
    if freed.is_empty() { return Ok(()); }
    for (n, to) in freed { run!(&mut *tx, "INSERT INTO request_events (project_id, request, actor, kind, text) SELECT $1, $2, requester, 'ready', $3 FROM requests WHERE project_id = $1 AND number = $2", p, n, if to == "approved" { "What it waited for is finished, so it can start." } else { "What it waited for is finished. Now somebody has to approve it." }); }
    announce(&mut *tx, p, "requests").await?;
    Ok(())
}
/// After any request ends: parts that waited for it may start, and a goal with nothing left is finished.
pub async fn settle(tx: &mut PgConnection, p: &str, request: i32) -> Result<(), Fail> {
    // Numbers taken for work that will not be done are free again.
    run!(&mut *tx, "UPDATE reservations SET released = now_ms() WHERE project_id = $1 AND request = $2 AND released IS NULL AND EXISTS (SELECT 1 FROM requests WHERE project_id = $1 AND number = $2 AND state IN ('declined','cancelled'))", p, request);
    free(tx, p).await?;
    let ended = run!(&mut *tx, "UPDATE goals g SET state = CASE WHEN EXISTS (SELECT 1 FROM requests r WHERE r.project_id = $1 AND r.goal = g.number AND r.state = 'accepted') THEN 'done' ELSE 'cancelled' END, updated = now_ms() WHERE g.project_id = $1 AND g.state = 'running' AND g.number = (SELECT goal FROM requests WHERE project_id = $1 AND number = $2) AND NOT EXISTS (SELECT 1 FROM requests r WHERE r.project_id = $1 AND r.goal = g.number AND r.state NOT IN ('accepted','declined','cancelled'))", p, request);
    let part: bool = sqlx::query_scalar("SELECT goal IS NOT NULL FROM requests WHERE project_id = $1 AND number = $2").bind(p).bind(request).fetch_optional(&mut *tx).await?.unwrap_or(false);
    if ended > 0 || part { announce(&mut *tx, p, "goals").await?; }
    Ok(())
}
/// What the builder of one part should know about the rest.
pub async fn around(tx: &mut PgConnection, p: &str, request: i32) -> Result<Option<Value>, Fail> {
    Ok(one!(&mut *tx, "SELECT jsonb_build_object('goal', g.title, 'what_it_is_for', left(g.need, 4000), 'plan', g.plan->'summary', 'this_part', me.part, 'all_parts', (SELECT jsonb_agg(jsonb_build_object('part', r.part, 'title', r.title, 'state', r.state) ORDER BY r.part) FROM requests r WHERE r.project_id = $1 AND r.goal = g.number)) FROM requests me JOIN goals g ON g.project_id = $1 AND g.number = me.goal WHERE me.project_id = $1 AND me.number = $2", p, request))
}

// ---- watching an agent work ----
pub async fn watch(State(app): St, who: Caller, Path((p, kind, n)): Path<(String, String, i32)>) -> Out {
    enter(&app, &who, &p, Role::Read, "requests").await?;
    Ok(Json(one!(&app.db, "SELECT jsonb_build_object('steps', steps, 'at', at) FROM live WHERE project_id = $1 AND kind = $2 AND number = $3", &p, kind, n).unwrap_or(json!({ "steps": [], "at": null }))))
}
pub async fn tell(State(app): St, who: Caller, Path((p, kind, n)): Path<(String, String, i32)>, Json(j): Json<Value>) -> Out {
    enter(&app, &who, &p, Role::Write, "requests").await?;
    who.device()?;
    let attempt = j["attempt"].as_str().unwrap_or("");
    let mine: bool = match kind.as_str() {
        "request" => sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM requests WHERE project_id = $1 AND number = $2 AND state = 'building' AND attempt = $3 AND assignee = $4)").bind(&p).bind(n).bind(attempt).bind(&who.user).fetch_one(&app.db).await?,
        "goal" => sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM goals g JOIN agents a ON a.project_id = $1 WHERE g.project_id = $1 AND g.number = $2 AND g.state = 'planning' AND g.attempt = $3 AND a.user_id = $4)").bind(&p).bind(n).bind(attempt).bind(&who.user).fetch_one(&app.db).await?,
        _ => return fail(404, "Unknown kind."),
    };
    if !mine { return fail(409, "This work is no longer current."); }
    let all: Vec<&Value> = j["steps"].as_array().into_iter().flatten().collect();
    let steps: Vec<Value> = all.iter().skip(all.len().saturating_sub(120)).map(|s| json!({ "at": s["at"].as_i64().unwrap_or(0), "kind": text(s, "kind", 10), "text": code::hide_keys(&text(s, "text", 600)) })).collect();
    run!(&app.db, "INSERT INTO live (project_id, kind, number, steps) VALUES ($1, $2, $3, $4) ON CONFLICT (project_id, kind, number) DO UPDATE SET steps = excluded.steps, at = now_ms()", &p, &kind, n, json!(steps));
    announce(&app.db, &p, "live").await?;
    Ok(Json(json!({ "ok": true })))
}
/// A planner that stopped answering must not hold a goal forever.
pub async fn sweep(db: &sqlx::PgPool) -> Result<(), Fail> {
    let stale: Vec<String> = sqlx::query_scalar("UPDATE goals SET state = 'failed', detail = 'The server agent stopped responding while it was planning. Try again.', attempt = NULL, lease = NULL, updated = now_ms() WHERE state = 'planning' AND lease < now_ms() RETURNING project_id").fetch_all(db).await?;
    for p in stale { announce(db, &p, "goals").await?; }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_plan_never_goes_in_circles() {
        let part = |after: Value| json!({ "title": "a", "need": "b", "after": after });
        assert!(plan(&json!({ "parts": [part(json!([])), part(json!([1])), part(json!([2, 1, 1]))] })).is_ok_and(|p| p["parts"][2]["after"] == json!([1, 2])));
        for bad in [json!([1]), json!([2]), json!([0]), json!([-1])] { assert!(plan(&json!({ "parts": [part(bad)] })).is_err()); }
        assert!(plan(&json!({ "parts": [] })).is_err());
        assert!(plan(&json!({ "parts": vec![part(json!([])); 13] })).is_err());
        assert!(plan(&json!({ "parts": [{ "title": "a", "need": "b", "calls": [{ "path": "//evil", "expect": { "status": 200 } }] }] })).is_err());
    }
}
