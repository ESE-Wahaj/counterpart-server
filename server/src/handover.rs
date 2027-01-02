//! Secrets, and handing one to a person. The server only ever holds copies that are locked for one computer or one browser.
use crate::{base::*, one, rows, run};
use axum::{Json, extract::{Path, Query, State}};
use regex::Regex;
use serde_json::{Value, json};
use std::{collections::HashMap, sync::LazyLock};

const DAY_MS: i64 = 86_400_000;
/// Computers and browsers that can hold a locked copy.
const HOLDS: &str = "t.kind IN ('device', 'browser') AND t.public_key IS NOT NULL";

pub async fn secrets(db: &sqlx::PgPool, p: &str) -> Result<Vec<Value>, Fail> {
    Ok(rows!(db, &format!("SELECT to_jsonb(x) FROM (SELECT s.name, s.owner, s.updated, s.purpose, s.remind_days \"remindDays\", (s.remind_days IS NOT NULL AND s.updated < now_ms() - s.remind_days * 86400000::bigint) old,
        coalesce((SELECT jsonb_agg(jsonb_build_object('member', g.user_id, 'granted', g.state = 'granted', 'opened', g.opened, 'openedOn', g.opened_on, 'at', g.at, 'until', g.until, 'uses', g.uses, 'every', g.every, 'once', g.once, 'used', g.used,
          'computers', (SELECT count(*) FROM sealed v JOIN tokens t ON t.id = v.device_id WHERE v.project_id = $1 AND v.name = s.name AND t.user_id = g.user_id),
          'computersMissing', CASE WHEN g.state = 'opened' THEN 0 ELSE (SELECT count(*) FROM tokens t WHERE t.project_id = $1 AND t.user_id = g.user_id AND {HOLDS} AND NOT EXISTS (SELECT 1 FROM sealed v WHERE v.project_id = $1 AND v.name = s.name AND v.device_id = t.id)) END) ORDER BY g.at) FROM grants g WHERE g.project_id = $1 AND g.name = s.name), '[]') access FROM secrets s WHERE s.project_id = $1 ORDER BY s.name) x"), p))
}
pub async fn list(State(app): St, who: Caller, Path(p): Path<String>) -> Out { enter(&app, &who, &p, Role::Read, "requests").await?; Ok(Json(json!(secrets(&app.db, &p).await?))) }

/// Which computer or browser is asking. A browser has to belong to whoever is signed in.
async fn holder(app: &App, who: &Caller, p: &str, said: Option<&str>) -> Result<String, Fail> {
    if !who.person { return Ok(who.device()?.to_string()); }
    let id = said.unwrap_or("");
    let ok: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM tokens WHERE id = $1 AND project_id = $2 AND user_id = $3 AND kind = 'browser')").bind(id).bind(p).bind(&who.user).fetch_one(&app.db).await?;
    if ok { Ok(id.to_string()) } else { fail(409, "This browser has no key for this project any more. Load the page again.") }
}
/// The copies for one computer. What may be used a number of times, or opened once, is never in here.
pub async fn mine(State(app): St, who: Caller, Path(p): Path<String>, Query(q): Query<HashMap<String, String>>) -> Out {
    enter(&app, &who, &p, Role::Write, "secrets").await?;
    let d = holder(&app, &who, &p, q.get("device").map(String::as_str)).await?;
    Ok(Json(json!(rows!(&app.db, "SELECT jsonb_build_object('name', v.name, 'sealed', v.value) FROM sealed v JOIN grants g ON g.project_id = v.project_id AND g.name = v.name AND g.user_id = $3 AND g.state = 'granted' AND NOT g.once AND g.uses IS NULL AND (g.until IS NULL OR g.until > now_ms()) WHERE v.project_id = $1 AND v.device_id = $2", &p, d, &who.user))))
}
/// A program is about to start with these. Counts the ones that have a number of uses.
pub async fn take(State(app): St, who: Caller, Path(p): Path<String>, Json(j): Json<Value>) -> Out {
    let room = enter(&app, &who, &p, Role::Write, "secrets").await?;
    let d = holder(&app, &who, &p, j["device"].as_str()).await?;
    let names: Vec<String> = j["names"].as_array().into_iter().flatten().filter_map(|n| n.as_str()).take(200).map(str::to_string).collect();
    let mut tx = app.db.begin().await?;
    let got: Vec<(String, String, bool)> = sqlx::query_as("WITH ok AS (SELECT g.name, g.used FROM grants g WHERE g.project_id = $1 AND g.user_id = $3 AND g.state = 'granted' AND NOT g.once AND (g.until IS NULL OR g.until > now_ms()) AND (g.uses IS NULL OR (g.uses > 0 AND g.name = ANY($4))) AND EXISTS (SELECT 1 FROM sealed v WHERE v.project_id = $1 AND v.name = g.name AND v.device_id = $2) FOR UPDATE),
          up AS (UPDATE grants g SET used = now_ms(), uses = g.uses - 1 FROM ok WHERE g.project_id = $1 AND g.user_id = $3 AND g.name = ok.name)
        SELECT v.name, v.value, coalesce(ok.used, 0) < now_ms() - 86400000 FROM ok JOIN sealed v ON v.project_id = $1 AND v.name = ok.name AND v.device_id = $2").bind(&p).bind(&d).bind(&who.user).bind(&names).fetch_all(&mut *tx).await?;
    // Once a day for each secret is enough to know that it is in use.
    for g in got.iter().filter(|g| g.2) { audit(&mut *tx, &room.org, Some(&p), &who.user, "secret.used", &g.0).await?; }
    if got.iter().any(|g| g.2) { announce(&mut *tx, &p, "secrets").await?; }
    tx.commit().await?;
    let missing: Vec<&String> = names.iter().filter(|n| !got.iter().any(|g| &g.0 == *n)).collect();
    Ok(Json(json!({ "secrets": got.iter().map(|g| json!({ "name": g.0, "sealed": g.1 })).collect::<Vec<_>>(), "missing": missing })))
}
/// A browser made a key pair. Only the public half comes here, the other never leaves that browser.
pub async fn browser(State(app): St, who: Caller, Path(p): Path<String>, Json(j): Json<Value>) -> Out {
    who.person()?;
    let room = enter(&app, &who, &p, Role::Write, "").await?;
    let key = text(&j, "publicKey", 200);
    static KEY: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^MCowBQYDK2VuAyEA[A-Za-z0-9+/]{43}=$").unwrap());
    if !KEY.is_match(&key) { return fail(400, "This browser sent a key we cannot use."); }
    let id = new_id();
    let mut tx = app.db.begin().await?;
    run!(&mut *tx, "INSERT INTO tokens (id, hash, kind, user_id, project_id, name, scopes, public_key) VALUES ($1, $2, 'browser', $3, $4, $5, '{}', $6)", &id, sha(random(32)), &who.user, &p, match text(&j, "name", 60) { n if n.is_empty() => "Browser".into(), n => n }, key);
    // Old browsers that were forgotten make room.
    run!(&mut *tx, "DELETE FROM tokens WHERE kind = 'browser' AND project_id = $1 AND user_id = $2 AND id NOT IN (SELECT id FROM tokens WHERE kind = 'browser' AND project_id = $1 AND user_id = $2 ORDER BY created DESC LIMIT 6)", &p, &who.user);
    audit(&mut *tx, &room.org, Some(&p), &who.user, "secret.browser", "").await?;
    announce(&mut *tx, &p, "secrets").await?; announce(&mut *tx, &p, "people").await?;
    tx.commit().await?;
    Ok(Json(json!({ "id": id })))
}
/// Saves copies that somebody's computer locked. Each has to be for a computer of someone who may have this secret.
async fn keep(tx: &mut sqlx::PgConnection, p: &str, name: &str, sealed: &Value) -> Result<usize, Fail> {
    let Some(map) = sealed.as_object() else { return Ok(0) };
    if map.len() > 500 { return fail(400, "That is too many computers."); }
    for (device, v) in map {
        let Some(v) = v.as_str().filter(|v| v.len() < 200_000) else { return fail(400, "That value is too long.") };
        let n = run!(&mut *tx, &format!("INSERT INTO sealed (project_id, name, device_id, value) SELECT $1, $2, t.id, $4 FROM tokens t JOIN grants g ON g.project_id = $1 AND g.name = $2 AND g.user_id = t.user_id AND g.state = 'granted' WHERE t.id = $3 AND t.project_id = $1 AND {HOLDS} ON CONFLICT (project_id, name, device_id) DO UPDATE SET value = excluded.value"), p, name, device, v);
        if n == 0 { return fail(409, "Their computers changed. Try again."); }
    }
    Ok(map.len())
}
pub async fn act(State(app): St, who: Caller, Path((p, name, action)): Path<(String, String, String)>, Json(j): Json<Value>) -> Out {
    let room = enter(&app, &who, &p, Role::Write, if action == "ask" { "requests" } else { "secrets" }).await?;
    let mut tx = app.db.begin().await?;
    let owner: Option<String> = sqlx::query_scalar("SELECT owner FROM secrets WHERE project_id = $1 AND name = $2 FOR UPDATE").bind(&p).bind(&name).fetch_optional(&mut *tx).await?;
    let mine = owner.as_deref() == Some(&who.user);
    let user = j["user"].as_str().unwrap_or("").to_string();
    let mut out = json!({ "ok": true });
    match action.as_str() {
        "set" => {
            static NAME: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[A-Z][A-Z0-9_]{0,99}$").unwrap());
            if !NAME.is_match(&name) { return fail(400, "Name secrets like STRIPE_KEY."); }
            if owner.is_some() && !mine { return fail(403, "This secret belongs to someone else."); }
            run!(&mut *tx, "INSERT INTO secrets (project_id, name, owner) VALUES ($1, $2, $3) ON CONFLICT (project_id, name) DO UPDATE SET updated = now_ms(), reminded = NULL", &p, &name, &who.user);
            run!(&mut *tx, "SELECT set_config('counterpart.actor', $1, true)", &who.user);
            if j["purpose"].is_string() { run!(&mut *tx, "UPDATE secrets SET purpose = $3 WHERE project_id = $1 AND name = $2", &p, &name, text(&j, "purpose", 200)); }
            if !j["remindDays"].is_null() { run!(&mut *tx, "UPDATE secrets SET remind_days = nullif($3, 0) WHERE project_id = $1 AND name = $2", &p, &name, j["remindDays"].as_i64().unwrap_or(0).clamp(0, 3650) as i32); }
            // Older copies hold the previous value. Whoever sends the new one for everybody keeps them in, others are asked again.
            run!(&mut *tx, "DELETE FROM sealed WHERE project_id = $1 AND name = $2", &p, &name);
            if j["keep"] == true { run!(&mut *tx, "DELETE FROM grants WHERE project_id = $1 AND name = $2 AND once", &p, &name); }
            else { run!(&mut *tx, "UPDATE grants SET state = 'asked' WHERE project_id = $1 AND name = $2 AND user_id <> $3", &p, &name, &who.user); }
            run!(&mut *tx, "INSERT INTO grants (project_id, name, user_id, state, every) VALUES ($1, $2, $3, 'granted', true) ON CONFLICT (project_id, name, user_id) DO UPDATE SET state = 'granted', every = true, once = false, uses = NULL, until = NULL", &p, &name, &who.user);
            if keep(&mut tx, &p, &name, &j["sealed"]).await? == 0 { return fail(400, "Connect a computer or open Tokens and secrets in a browser first, so there is somewhere to keep it."); }
        }
        _ if owner.is_none() => return fail(404, format!("No secret called {name}.")),
        "ask" => { run!(&mut *tx, "INSERT INTO grants (project_id, name, user_id, state) VALUES ($1, $2, $3, 'asked') ON CONFLICT (project_id, name, user_id) DO UPDATE SET state = 'asked', once = false, uses = NULL, until = NULL, opened = NULL WHERE grants.state = 'opened' OR grants.until < now_ms() OR grants.uses = 0", &p, &name, &who.user); }
        "about" if mine => { run!(&mut *tx, "UPDATE secrets SET purpose = $3, remind_days = nullif($4, 0) WHERE project_id = $1 AND name = $2", &p, &name, text(&j, "purpose", 200), j["remindDays"].as_i64().unwrap_or(0).clamp(0, 3650) as i32); }
        "grant" if mine => {
            if user == who.user { return fail(400, "This one is yours already."); }
            let there: bool = sqlx::query_scalar("SELECT in_project($1, $2) AND NOT EXISTS (SELECT 1 FROM project_members WHERE project_id = $1 AND user_id = $2 AND role = 'read')").bind(&p).bind(&user).fetch_one(&mut *tx).await?;
            if !there { return fail(404, "They are not in this project, or may only read here."); }
            let (every, once) = (j["every"] == true, j["once"] == true);
            let until = j["days"].as_i64().filter(|d| *d > 0).map(|d| now() + d.min(3650) * DAY_MS);
            let uses = j["uses"].as_i64().filter(|n| *n > 0 && !once).map(|n| n.min(100_000) as i32);
            if !every && j["sealed"].as_object().is_none_or(|m| m.is_empty()) { return fail(400, "They have not connected a computer to this project yet. Allow all their computers, and it reaches the first one by itself."); }
            // What they may still hold from before was given under other terms.
            run!(&mut *tx, "DELETE FROM sealed v USING tokens t WHERE v.project_id = $1 AND v.name = $2 AND t.id = v.device_id AND t.user_id = $3", &p, &name, &user);
            run!(&mut *tx, "DELETE FROM grants WHERE project_id = $1 AND name = $2 AND user_id = $3", &p, &name, &user);
            run!(&mut *tx, "INSERT INTO grants (project_id, name, user_id, state, every, once, until, uses) VALUES ($1, $2, $3, 'granted', $4, $5, $6, $7)", &p, &name, &user, every, once, until, uses);
            out["copies"] = json!(keep(&mut tx, &p, &name, &j["sealed"]).await?);
        }
        // More copies under the same terms: for a new computer of somebody who may have it.
        "copies" if mine => { out["copies"] = json!(keep(&mut tx, &p, &name, &j["sealed"]).await?); }
        // Shown to the person one time. Every copy is gone in the same moment.
        "open" => {
            let d = holder(&app, &who, &p, j["device"].as_str()).await?;
            let Some(v) = one!(&mut *tx, "SELECT to_jsonb(v.value) FROM sealed v JOIN grants g ON g.project_id = v.project_id AND g.name = v.name AND g.user_id = $4 AND g.state = 'granted' AND g.once AND (g.until IS NULL OR g.until > now_ms()) WHERE v.project_id = $1 AND v.name = $2 AND v.device_id = $3", &p, &name, &d, &who.user) else { return fail(409, "There is nothing to open here. It was opened already, was not meant to be opened once, or has not reached this computer yet.") };
            run!(&mut *tx, "DELETE FROM sealed v USING tokens t WHERE v.project_id = $1 AND v.name = $2 AND t.id = v.device_id AND t.user_id = $3", &p, &name, &who.user);
            run!(&mut *tx, "UPDATE grants SET state = 'opened', opened = now_ms(), opened_on = (SELECT name FROM tokens WHERE id = $4) WHERE project_id = $1 AND name = $2 AND user_id = $3", &p, &name, &who.user, &d);
            out["sealed"] = v;
        }
        "revoke" if mine || (room.role == Role::Admin && who.person) => {
            if Some(&user) == owner.as_ref() { return fail(400, "The owner always has it. Delete the secret instead."); }
            run!(&mut *tx, "DELETE FROM grants WHERE project_id = $1 AND name = $2 AND user_id = $3", &p, &name, &user);
            run!(&mut *tx, "DELETE FROM sealed v USING tokens t WHERE v.project_id = $1 AND v.name = $2 AND t.id = v.device_id AND t.user_id = $3", &p, &name, &user);
        }
        "delete" if mine || (room.role == Role::Admin && who.person) => { run!(&mut *tx, "DELETE FROM secrets WHERE project_id = $1 AND name = $2", &p, &name); run!(&mut *tx, "DELETE FROM news WHERE project_id = $1 AND about = $2 AND seen IS NULL", &p, format!("s:{name}")); }
        "grant" | "revoke" | "delete" | "copies" | "about" => return fail(403, "Only the secret's owner can do this."),
        _ => return fail(404, "Unknown action."),
    }
    if action != "copies" { audit(&mut *tx, &room.org, Some(&p), &who.user, &format!("secret.{action}"), format!("{user} {name}").trim()).await?; }
    announce(&mut *tx, &p, "secrets").await?;
    tx.commit().await?;
    Ok(Json(out))
}
/// What an agent may know: whether its person can use a secret. Never the value.
pub async fn status(app: &App, who: &Caller, p: &str, name: &str) -> Result<Value, Fail> {
    enter(app, who, p, Role::Read, "requests").await?;
    let all: Vec<(String, String, String, Option<String>, Option<i64>, Option<i32>, bool)> = sqlx::query_as("SELECT s.name, u.name, s.purpose, g.state, g.until, g.uses, coalesce(g.once, false) FROM secrets s JOIN users u ON u.id = s.owner LEFT JOIN grants g ON g.project_id = s.project_id AND g.name = s.name AND g.user_id = $2 WHERE s.project_id = $1 AND ($3 = '' OR s.name = $3) ORDER BY s.name LIMIT 200").bind(p).bind(&who.user).bind(name).fetch_all(&app.db).await?;
    if all.is_empty() && !name.is_empty() { return Ok(json!({ "name": name, "status": "unknown", "next": format!("There is no secret called {name} in this project. Whoever has the value adds it under Tokens and secrets: {}/{}/access. Never ask for the value here.", app.set.public_url, crate::vault::slugs(app, p).await?) })); }
    Ok(json!({ "secrets": all.into_iter().map(|(name, owner, purpose, state, until, uses, once)| {
        let ended = until.is_some_and(|u| u < now()) || uses == Some(0);
        let (status, next) = match state.as_deref() {
            Some("granted") if once => ("to be opened once", "Your person opens it themselves, in the web app or with: counterpart secret reveal. You cannot.".to_string()),
            Some("granted") if !ended => ("available", format!("Start programs that need it with: counterpart run -- <command>. For a tool that wants it as an argument: counterpart run --as-define {name} -- flutter run")),
            Some("opened") => ("opened", "Your person has the value already and keeps it themselves.".into()),
            Some("asked") => ("waiting", format!("{owner} was asked and has not answered yet.")),
            _ => ("not shared", format!("Ask {owner} for it with ask_for_secret.")),
        };
        json!({ "name": name, "purpose": purpose, "owner": owner, "status": status, "next": next })
    }).collect::<Vec<_>>() }))
}
