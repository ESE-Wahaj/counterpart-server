//! Webhooks. Triggers in the database write down what has to be sent (migration 0028), and this sends it, signed, and again when it fails.
//! Signed in the way of standardwebhooks.com, so a receiver can check it with a ready-made library.
use crate::{base::*, one, outside, rows, run};
use axum::{Json, extract::{Path, State}};
use base64::{Engine, prelude::BASE64_STANDARD};
use reqwest::Url;
use serde_json::{Value, json};
use std::time::Duration;

pub const EVENTS: [&str; 7] = ["request.created", "request.changed", "goal.changed", "decision.changed", "version.shared", "test.finished", "release.changed"];
const MOST: i64 = 10;
/// Minutes until the next try. After the last one it is given up.
const AGAIN: [i64; 6] = [1, 5, 30, 120, 480, 960];
/// So many failed tries one after another, and the webhook is switched off until a person looks at it.
const ENOUGH: i32 = 30;
const KEPT_MS: i64 = 7 * 86_400_000;

fn place(id: &str) -> String { format!("hook {id}") }
fn sign(key: &[u8], id: &str, at: i64, body: &str) -> String {
    let k = ring::hmac::Key::new(ring::hmac::HMAC_SHA256, key);
    format!("v1,{}", BASE64_STANDARD.encode(ring::hmac::sign(&k, format!("{id}.{at}.{body}").as_bytes())))
}
fn chosen(j: &Value) -> Result<Vec<String>, Fail> {
    let mut on: Vec<String> = j["events"].as_array().into_iter().flatten().filter_map(|e| e.as_str()).map(str::to_string).collect(); on.sort_unstable(); on.dedup();
    if let Some(e) = on.iter().find(|e| !EVENTS.contains(&e.as_str())) { return fail(400, format!("There is no event \"{}\". There are: {}.", e.chars().take(60).collect::<String>(), EVENTS.join(", "))); }
    if on.is_empty() { return fail(400, "Choose at least one event."); } Ok(on)
}

pub async fn list(State(app): St, who: Caller, Path(p): Path<String>) -> Out {
    who.person()?; enter(&app, &who, &p, Role::Admin, "").await?;
    Ok(Json(json!({ "events": EVENTS, "hooks": rows!(&app.db, "SELECT to_jsonb(x) FROM (SELECT h.id, h.name, h.host, h.events, h.active, h.problem, h.created, (SELECT coalesce(jsonb_agg(to_jsonb(l) ORDER BY l.id DESC), '[]') FROM (SELECT id, event, at, tries, next, status, problem, sent FROM hook_posts WHERE hook = h.id ORDER BY id DESC LIMIT 15) l) posts FROM hooks h WHERE h.project_id = $1 ORDER BY h.created) x", &p) })))
}
pub async fn make(State(app): St, who: Caller, Path(p): Path<String>, Json(j): Json<Value>) -> Out {
    who.person()?; let room = enter(&app, &who, &p, Role::Admin, "").await?;
    app.limit(format!("hooks {p}"), 20.0, 5.0)?;
    let (name, on) = (text(&j, "name", 60), chosen(&j)?); if name.is_empty() { return fail(400, "Give it a name."); }
    let u = outside::address(&app, j["url"].as_str().unwrap_or(""))?; if u.as_str().len() > 2000 { return fail(400, "That address is too long."); }
    // Looks the address up, so a private or misspelled one is noticed now.
    outside::client(&app, &u, 10).await?;
    let mut key = [0u8; 32]; { use rand::RngCore; rand::rng().fill_bytes(&mut key); }
    let (id, key) = (new_id(), format!("whsec_{}", BASE64_STANDARD.encode(key)));
    let mut tx = app.db.begin().await?;
    run!(&mut *tx, "SELECT 1 FROM projects WHERE id = $1 FOR UPDATE", &p);
    if sqlx::query_scalar::<_, i64>("SELECT count(*) FROM hooks WHERE project_id = $1").bind(&p).fetch_one(&mut *tx).await? >= MOST { return fail(409, format!("A project can have {MOST} webhooks. Remove one first.")); }
    run!(&mut *tx, "INSERT INTO hooks (id, project_id, name, sealed, host, events, by_whom) VALUES ($1, $2, $3, $4, $5, $6, $7)", &id, &p, &name, seal(&app.set.key, &place(&id), json!({ "url": u.as_str(), "key": &key }).to_string().as_bytes())?, u.host_str(), &on, &who.user);
    audit(&mut *tx, &room.org, Some(&p), &who.user, "hook.made", &name).await?;
    tx.commit().await?;
    Ok(Json(json!({ "id": id, "secret": key })))
}
/// `active` and `events`. Switching it on again forgets old failures.
pub async fn change(State(app): St, who: Caller, Path((p, id)): Path<(String, String)>, Json(j): Json<Value>) -> Out {
    who.person()?; let room = enter(&app, &who, &p, Role::Admin, "").await?;
    let on = if j["events"].is_array() { Some(chosen(&j)?) } else { None };
    let name: Option<String> = sqlx::query_scalar("UPDATE hooks SET events = coalesce($3, events), active = coalesce($4, active), fails = CASE WHEN $4 THEN 0 ELSE fails END, problem = CASE WHEN $4 THEN NULL ELSE problem END WHERE id = $2 AND project_id = $1 RETURNING name").bind(&p).bind(&id).bind(on).bind(j["active"].as_bool()).fetch_optional(&app.db).await?;
    let Some(name) = name else { return fail(404, "No such webhook.") };
    audit(&app.db, &room.org, Some(&p), &who.user, "hook.changed", &name).await?; Ok(Json(json!({ "ok": true })))
}
pub async fn remove(State(app): St, who: Caller, Path((p, id)): Path<(String, String)>) -> Out {
    who.person()?; let room = enter(&app, &who, &p, Role::Admin, "").await?;
    let name: Option<String> = sqlx::query_scalar("DELETE FROM hooks WHERE id = $2 AND project_id = $1 RETURNING name").bind(&p).bind(&id).fetch_optional(&app.db).await?;
    let Some(name) = name else { return fail(404, "No such webhook.") };
    audit(&app.db, &room.org, Some(&p), &who.user, "hook.removed", &name).await?; Ok(Json(json!({ "ok": true })))
}
/// Sends a test, or with `post` one of the last messages once more.
pub async fn again(State(app): St, who: Caller, Path((p, id)): Path<(String, String)>, Json(j): Json<Value>) -> Out {
    who.person()?; enter(&app, &who, &p, Role::Admin, "").await?;
    app.limit(format!("hook test {p}"), 10.0, 6.0)?;
    let n = match j["post"].as_i64() {
        Some(n) => run!(&app.db, "UPDATE hook_posts SET next = now_ms(), tries = 0 WHERE id = $3 AND next IS NULL AND hook = (SELECT id FROM hooks WHERE id = $2 AND project_id = $1 AND active)", &p, &id, n),
        None => run!(&app.db, "INSERT INTO hook_posts (hook, event, data) SELECT id, 'test', '{\"message\": \"Counterpart can reach you.\", \"page\": \"settings\"}' FROM hooks WHERE id = $2 AND project_id = $1 AND active", &p, &id),
    };
    if n == 0 { return fail(409, "This webhook is switched off, or the message is on its way already."); } Ok(Json(json!({ "ok": true })))
}

#[derive(sqlx::FromRow)]
struct Post { id: i64, hook: String, event: String, data: Value, at: i64, tries: i32, sealed: Vec<u8>, project_id: String, project: String }
/// Sends what is due. Every copy of the server runs this, and each message is taken by one of them.
pub async fn work(app: App) {
    let mut round = 0u32;
    loop {
        tokio::time::sleep(Duration::from_secs(2)).await;
        if round % 1800 == 0 { let _ = sqlx::query("DELETE FROM hook_posts WHERE at < now_ms() - $1").bind(KEPT_MS).execute(&app.db).await; } round = round.wrapping_add(1);
        // Taken for two minutes. If this server stops in the middle, another one tries again after that.
        let due: Result<Vec<Post>, _> = sqlx::query_as("WITH due AS (SELECT o.id FROM hook_posts o JOIN hooks h ON h.id = o.hook WHERE o.next <= now_ms() AND h.active ORDER BY o.next LIMIT 20 FOR UPDATE OF o SKIP LOCKED) UPDATE hook_posts o SET next = now_ms() + 120000, tries = o.tries + 1 FROM due, hooks h, projects p WHERE o.id = due.id AND h.id = o.hook AND p.id = h.project_id RETURNING o.id, o.hook, o.event, o.data, o.at, o.tries, h.sealed, h.project_id, p.name project").fetch_all(&app.db).await;
        match due { Ok(l) => futures_util::future::join_all(l.into_iter().map(|o| deliver(&app, o))).await.into_iter().for_each(|r| if let Err(e) = r { tracing::warn!(why = e.1, "a webhook was not noted"); }), Err(e) => tracing::warn!(error = %e, "webhooks") }
    }
}
async fn deliver(app: &App, o: Post) -> Result<(), Fail> {
    let (status, problem) = match post(app, &o).await { Ok(s) if (200..300).contains(&s) => (Some(s), None), Ok(410) => (Some(410), Some("It said that it does not want messages any more (410).".to_string())), Ok(s) => (Some(s), Some(format!("It answered with an error ({s})."))), Err(e) => (None, Some(e.1)) };
    let good = problem.is_none(); let next = if good || status == Some(410) { None } else { AGAIN.get(o.tries as usize - 1).map(|m| now() + m * 60_000) };
    run!(&app.db, "UPDATE hook_posts SET next = $2, status = $3, problem = $4, sent = CASE WHEN $5 THEN now_ms() ELSE sent END WHERE id = $1", o.id, next, status, &problem, good);
    let off = run!(&app.db, "UPDATE hooks SET fails = CASE WHEN $2 THEN 0 ELSE fails + 1 END, problem = $3, active = active AND ($2 OR (fails + 1 < $4 AND $5 IS DISTINCT FROM 410)) WHERE id = $1 AND ($2 IS FALSE OR fails > 0 OR problem IS NOT NULL)", &o.hook, good, &problem, ENOUGH, status) > 0 && !good
        && one!(&app.db, "SELECT to_jsonb(active) FROM hooks WHERE id = $1", &o.hook) == Some(json!(false));
    if off { announce(&app.db, &o.project_id, "hooks").await?; }
    Ok(())
}
async fn post(app: &App, o: &Post) -> Result<i32, Fail> {
    let to: Value = serde_json::from_slice(&unseal(&app.set.key, &place(&o.hook), &o.sealed)?).unwrap_or_default();
    let u = Url::parse(to["url"].as_str().unwrap_or("")).map_err(|_| Fail(axum::http::StatusCode::BAD_REQUEST, "The address cannot be read.".into()))?;
    let key = BASE64_STANDARD.decode(to["key"].as_str().unwrap_or("").trim_start_matches("whsec_")).unwrap_or_default();
    let base = format!("{}/{}", app.set.public_url, crate::vault::slugs(app, &o.project_id).await?);
    let mut data = o.data.clone(); if let Some(d) = data.as_object_mut() { let page = d.remove("page"); d.insert("url".into(), json!(format!("{base}/{}", page.as_ref().and_then(|p| p.as_str()).unwrap_or("")))); d.retain(|_, v| !v.is_null()); }
    // The same number for every try of one message, so a receiver can tell that it has seen it.
    let (id, at) = (format!("msg_{}", o.id), now() / 1000);
    let body = json!({ "type": o.event, "timestamp": o.at, "project": { "id": o.project_id, "name": o.project, "url": base }, "data": data }).to_string();
    let r = outside::client(app, &u, 10).await?.post(u).header("content-type", "application/json").header("webhook-id", &id).header("webhook-timestamp", at).header("webhook-signature", sign(&key, &id, at, &body)).body(body).send().await.map_err(|e| Fail(axum::http::StatusCode::BAD_GATEWAY, if e.is_timeout() { "It did not answer within 10 seconds." } else { "Nobody answered at that address." }.into()))?;
    Ok(r.status().as_u16().into())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn signed_as_in_the_standard() {
        // The example of the standard's own libraries.
        let key = BASE64_STANDARD.decode("MfKQ9r8GKYqrTwjUPD8ILPZIo2LaLaSw").unwrap();
        assert_eq!(sign(&key, "msg_p5jXN8AQM9LWM0D4loKWxJek", 1614265330, "{\"test\": 2432232314}"), "v1,g0hM9SsE+OTPJTGt/tmIKtSyZlE3uFJELVlNIOLJ1OE=");
    }
    #[test]
    fn only_events_that_exist() { assert!(chosen(&json!({ "events": ["request.created", "request.created"] })).unwrap().len() == 1); assert!(chosen(&json!({ "events": ["x"] })).is_err()); assert!(chosen(&json!({})).is_err()); }
}
