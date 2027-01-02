//! Numbers that two people must not both take: the next migration, the next error code. Handed out one at a time.
use crate::{base::*, one, rows, run};
use axum::{Json, extract::{Path, State}};
use serde_json::{Value, json};

const ALL: &str = "SELECT to_jsonb(x) FROM (SELECT r.kind, r.scope, r.n, r.what, u.name \"user\", r.user_id \"userId\", r.app, r.request, r.at FROM reservations r JOIN users u ON u.id = r.user_id WHERE r.project_id = $1 AND r.released IS NULL ORDER BY r.at DESC LIMIT 200) x";
pub async fn list(State(app): St, who: Caller, Path(p): Path<String>) -> Out { enter(&app, &who, &p, Role::Read, "requests").await?; Ok(Json(json!(rows!(&app.db, ALL, &p)))) }

/// The highest number at the start of a file or folder name in that folder, such as 0042_orders.sql.
fn leading(name: &str) -> Option<i32> { let d: String = name.trim_start_matches(['V', 'v']).chars().take_while(char::is_ascii_digit).collect(); if d.is_empty() || d.len() > 8 { None } else { d.parse().ok() } }

pub async fn reserve(State(app): St, who: Caller, Path(p): Path<String>, Json(j): Json<Value>) -> Out {
    let room = enter(&app, &who, &p, Role::Write, "requests").await?;
    app.limit(format!("reserve {} {p}", who.user), 30.0, 10.0)?;
    let (kind, scope, what) = (text(&j, "kind", 40).to_lowercase(), text(&j, "scope", 200).replace('\\', "/").trim_matches('/').to_string(), text(&j, "what", 200));
    if kind.is_empty() || !kind.chars().all(|c| c.is_alphanumeric() || " _-".contains(c)) { return fail(400, "Say what kind of number it is, such as migration."); }
    let above = match &j["above"] { Value::Null => 0, v => match v.as_i64() { Some(n @ 0..=2_000_000_000) => n as i32, _ => return fail(400, "above is the highest number that is in use already.") } };
    let request = j["request"].as_i64().map(|n| n as i32);
    if let Some(n) = request { if one!(&app.db, "SELECT to_jsonb(true) FROM requests WHERE project_id = $1 AND number = $2", &p, n).is_none() { return fail(404, format!("There is no request #{n}.")); } }
    // What the shared code holds already counts too, so the first one to ask need not know it.
    let seen: i32 = if kind == "migration" && !room.notes_only {
        let files: Vec<String> = sqlx::query_scalar("SELECT path FROM tree WHERE project_id = $1 AND ($2 = '' OR starts_with(path, $2 || '/')) AND path ~* '(^|/)(migrations?|migrate|versions)/[Vv]?[0-9]'").bind(&p).bind(&scope).fetch_all(&app.db).await?;
        files.iter().filter_map(|f| { let l = f.to_lowercase(); let at = l.rfind("migrations/").map(|i| i + 11).or_else(|| l.rfind("migration/").map(|i| i + 10)).or_else(|| l.rfind("migrate/").map(|i| i + 8)).or_else(|| l.rfind("versions/").map(|i| i + 9))?; leading(f.get(at..)?) })
            // Dates as names, such as 20261229120000, are no numbers in a row.
            .filter(|n| *n < 1_000_000).max().unwrap_or(0)
    } else { 0 };
    let with: Option<String> = match &who.token { Some(t) => sqlx::query_scalar("SELECT name FROM tokens WHERE id = $1").bind(&t.id).fetch_optional(&app.db).await?, None => None };
    let mut tx = app.db.begin().await?;
    run!(&mut *tx, "SELECT 1 FROM projects WHERE id = $1 FOR UPDATE", &p);
    // One that was given back is used again only if nothing after it was taken, so the order never breaks.
    let top: i32 = sqlx::query_scalar("SELECT coalesce(max(n), 0) FROM reservations WHERE project_id = $1 AND kind = $2 AND scope = $3 AND released IS NULL").bind(&p).bind(&kind).bind(&scope).fetch_one(&mut *tx).await?;
    let n = top.max(above).max(seen).checked_add(1).ok_or(Fail(axum::http::StatusCode::BAD_REQUEST, "There is no higher number.".into()))?;
    run!(&mut *tx, "INSERT INTO reservations (project_id, kind, scope, n, what, user_id, app, request) VALUES ($1, $2, $3, $4, $5, $6, $7, $8) ON CONFLICT (project_id, kind, scope, n) DO UPDATE SET what = excluded.what, user_id = excluded.user_id, app = excluded.app, request = excluded.request, at = now_ms(), released = NULL", &p, &kind, &scope, n, &what, &who.user, &with, request);
    announce(&mut *tx, &p, "requests").await?;
    tx.commit().await?;
    Ok(Json(json!({ "number": n, "kind": kind, "scope": scope, "next": "It is yours until you give it back. Nobody else gets it. If you do not use it after all, call reserve again with release and this number." })))
}
pub async fn release(State(app): St, who: Caller, Path(p): Path<String>, Json(j): Json<Value>) -> Out {
    let room = enter(&app, &who, &p, Role::Write, "requests").await?;
    let n = j["number"].as_i64().unwrap_or(0) as i32;
    let done = run!(&app.db, "UPDATE reservations SET released = now_ms() WHERE project_id = $1 AND kind = $2 AND scope = $3 AND n = $4 AND released IS NULL AND (user_id = $5 OR $6)", &p, text(&j, "kind", 40).to_lowercase(), text(&j, "scope", 200).replace('\\', "/").trim_matches('/'), n, &who.user, who.person && room.role == Role::Admin);
    if done == 0 { return fail(404, format!("You do not hold the number {n} there.")); }
    announce(&app.db, &p, "requests").await?;
    Ok(Json(json!({ "ok": true })))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reads_the_number_a_file_starts_with() {
        for (f, n) in [("0042_orders.sql", Some(42)), ("V7__users.sql", Some(7)), ("12-add/up.sql", Some(12)), ("readme.md", None), ("20261229120000_x.sql", None)] { assert_eq!(leading(f), n, "{f}"); }
    }
}
