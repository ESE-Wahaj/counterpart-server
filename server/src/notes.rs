//! Shared memory: linked notes, decisions and handoffs that people and agents read and write. Also sealed secrets.
use crate::{base::*, code, one, outside, rows, run};
use axum::{Json, extract::{Path, State}};
use regex::Regex;
use serde_json::{Value, json};
use std::sync::LazyLock;

static LINK: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\[\[([^\[\]|\n]{1,300})(?:\|[^\[\]\n]*)?\]\]").unwrap());
pub fn links(body: &str) -> Vec<String> {
    let mut v: Vec<String> = LINK.captures_iter(body).map(|c| c[1].trim().to_string()).filter(|t| !t.is_empty()).collect();
    v.sort(); v.dedup(); v.truncate(200); v
}

pub async fn list(State(app): St, who: Caller, Path(p): Path<String>) -> Out {
    enter(&app, &who, &p, Role::Read, "notes").await?;
    Ok(Json(json!(rows!(&app.db, "SELECT to_jsonb(x) FROM (SELECT n.number, n.kind, n.title, left(n.body, 240) preview, n.edition, n.updated, n.state, n.pinned, n.review_by \"reviewBy\", n.review_by < now_ms() due, n.app, n.reads, n.read_at \"readAt\", n.created, EXISTS (SELECT 1 FROM note_proposals x WHERE x.project_id = $1 AND x.note = n.number) proposal, u.name author, u.robot, (SELECT jsonb_agg(DISTINCT c.path) FROM note_links l JOIN changes c ON c.project_id = $1 AND c.path = l.target AND c.version > n.fresh JOIN versions v ON v.project_id = $1 AND v.number = c.version WHERE l.project_id = $1 AND l.note = n.number AND NOT (v.author = n.author AND v.at < n.updated + 3600000)) changed FROM notes n JOIN users u ON u.id = n.author WHERE n.project_id = $1 ORDER BY n.pinned DESC, n.updated DESC LIMIT 1000) x", &p))))
}
/// Counts that an agent was given these notes. It says which ones are worth keeping.
pub async fn was_read(db: &sqlx::PgPool, p: &str, titles: &[String]) { if !titles.is_empty() { let _ = sqlx::query("UPDATE notes SET reads = reads + 1, read_at = now_ms() WHERE project_id = $1 AND title = ANY($2)").bind(p).bind(titles).execute(db).await; } }
/// An agent asked, and nothing here had an answer. The same question in other words is counted once.
pub async fn no_answer(db: &sqlx::PgPool, p: &str, question: &str) {
    let mut words = crate::analyze::asked(question); words.sort(); words.dedup(); words.truncate(12);
    if words.len() < 2 || crate::code::find_key(question).is_some() { return; }
    let r = sqlx::query("INSERT INTO unanswered (project_id, words, question) VALUES ($1, $2, $3) ON CONFLICT (project_id, words) DO UPDATE SET times = unanswered.times + 1, last = now_ms()").bind(p).bind(words.join(" ")).bind(question.trim().chars().filter(|c| !c.is_control()).take(240).collect::<String>()).execute(db).await;
    if r.is_ok() { let _ = sqlx::query("DELETE FROM unanswered WHERE project_id = $1 AND id NOT IN (SELECT id FROM unanswered WHERE project_id = $1 ORDER BY last DESC LIMIT 300)").bind(p).execute(db).await; }
}
/// The questions nobody has answered yet. One that a newer note answers goes away by itself.
pub async fn unanswered(State(app): St, who: Caller, Path(p): Path<String>) -> Out {
    enter(&app, &who, &p, Role::Read, "notes").await?;
    let list = rows!(&app.db, "SELECT to_jsonb(x) FROM (SELECT id, question, times, first, last FROM unanswered WHERE project_id = $1 AND NOT closed ORDER BY times DESC, last DESC LIMIT 30) x", &p);
    let mut open = vec![];
    for q in list {
        let found = crate::graph::remembered(&app.db, &p, q["question"].as_str().unwrap_or(""), 3).await?;
        if found.iter().any(|n| n["state"] == "accepted") { run!(&app.db, "DELETE FROM unanswered WHERE id = $1", q["id"].as_i64()); } else { open.push(q); }
    }
    Ok(Json(json!(open)))
}
pub async fn not_needed(State(app): St, who: Caller, Path((p, id)): Path<(String, i64)>) -> Out {
    who.person()?;
    enter(&app, &who, &p, Role::Write, "notes").await?;
    run!(&app.db, "UPDATE unanswered SET closed = true WHERE project_id = $1 AND id = $2", &p, id);
    Ok(Json(json!({ "ok": true })))
}
pub async fn show(State(app): St, who: Caller, Path((p, n)): Path<(String, i32)>) -> Out {
    enter(&app, &who, &p, Role::Read, "notes").await?;
    let v = one!(&app.db, "SELECT to_jsonb(x) FROM (SELECT n.number, n.kind, n.title, n.body, n.edition, n.created, n.updated, n.state, n.pinned, n.review_by \"reviewBy\", n.review_by < now_ms() due, n.app, n.reads, n.read_at \"readAt\", (SELECT to_jsonb(y) FROM (SELECT x.title, x.body, x.kind, x.at, x.app, x.edition, xu.name author FROM note_proposals x JOIN users xu ON xu.id = x.author WHERE x.project_id = $1 AND x.note = $2) y) proposal, u.name author, u.robot, (SELECT jsonb_agg(DISTINCT c.path) FROM note_links l JOIN changes c ON c.project_id = $1 AND c.path = l.target AND c.version > n.fresh JOIN versions v ON v.project_id = $1 AND v.number = c.version WHERE l.project_id = $1 AND l.note = n.number AND NOT (v.author = n.author AND v.at < n.updated + 3600000)) changed, coalesce((SELECT jsonb_agg(l.target ORDER BY l.target) FROM note_links l WHERE l.project_id = $1 AND l.note = $2), '[]') links,
        coalesce((SELECT jsonb_agg(jsonb_build_object('number', b.number, 'title', b.title, 'kind', b.kind)) FROM note_links l JOIN notes b ON b.project_id = $1 AND b.number = l.note WHERE l.project_id = $1 AND lower(l.target) = lower(n.title) AND l.note <> $2), '[]') backlinks,
        (SELECT jsonb_agg(jsonb_build_object('edition', e.edition, 'at', e.at, 'author', eu.name, 'app', e.app) ORDER BY e.edition DESC) FROM note_editions e JOIN users eu ON eu.id = e.author WHERE e.project_id = $1 AND e.note = $2) editions
        FROM notes n JOIN users u ON u.id = n.author WHERE n.project_id = $1 AND n.number = $2) x", &p, n);
    let Some(mut v) = v else { return fail(404, "No such note.") };
    let to: Vec<String> = v["links"].as_array().into_iter().flatten().filter_map(|l| l.as_str()).map(str::to_string).collect();
    v["missing"] = json!(nowhere(&app.db, &p, &to).await?);
    Ok(Json(v))
}
pub async fn edition(State(app): St, who: Caller, Path((p, n, e)): Path<(String, i32, i32)>) -> Out {
    enter(&app, &who, &p, Role::Read, "notes").await?;
    match one!(&app.db, "SELECT to_jsonb(x) FROM (SELECT edition, title, body, at FROM note_editions WHERE project_id = $1 AND note = $2 AND edition = $3) x", &p, n, e) { Some(v) => Ok(Json(v)), None => fail(404, "No such edition.") }
}
/// The links that lead to nothing: no such note, file or request. Routes are left out, because not every way of writing one can be read from code.
async fn nowhere(db: impl sqlx::PgExecutor<'_>, p: &str, links: &[String]) -> Result<Vec<String>, Fail> {
    static ROUTE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[A-Z]+ /").unwrap());
    let ask: Vec<&String> = links.iter().filter(|l| !ROUTE.is_match(l)).collect();
    Ok(sqlx::query_scalar("SELECT l FROM unnest($2::text[]) l WHERE NOT EXISTS (SELECT 1 FROM notes WHERE project_id = $1 AND lower(title) = lower(l)) AND NOT (l ~ '^#[0-9]{1,9}$' AND EXISTS (SELECT 1 FROM requests WHERE project_id = $1 AND '#' || number = l)) AND NOT EXISTS (SELECT 1 FROM tree WHERE project_id = $1 AND (lower(path) = lower(l) OR lower(path) LIKE '%/' || replace(replace(replace(lower(l), '\\', '\\\\'), '%', '\\%'), '_', '\\_')))").bind(p).bind(ask).fetch_all(db).await?)
}
/// The name a person gave to the agent or computer that calls, so everyone can see what wrote something.
async fn app_of(app: &App, who: &Caller) -> Result<Option<String>, Fail> {
    Ok(match &who.token { Some(t) => sqlx::query_scalar("SELECT name FROM tokens WHERE id = $1").bind(&t.id).fetch_optional(&app.db).await?, None => None })
}
fn with(name: &str, app: &Option<String>) -> String { match app { Some(a) => format!("{name}'s AI ({a})"), None => name.to_string() } }

/// Saves a note. A decision that an agent writes or changes waits for a person, because every agent follows decisions. `edition` is the one being edited, so two people never silently overwrite each other.
pub async fn save(State(app): St, who: Caller, Path(p): Path<String>, Json(j): Json<Value>) -> Out {
    let room = enter(&app, &who, &p, Role::Write, "notes").await?;
    app.limit(format!("note {} {p}", who.user), 60.0, 40.0)?;
    let title = text(&j, "title", 160).replace(['[', ']', '|', '\n'], " ");
    let title = title.trim().to_string();
    let body = j["body"].as_str().unwrap_or("").replace('\0', "");
    if title.is_empty() { return fail(400, "A note needs a title."); }
    if body.len() > 200_000 { return fail(413, "This note is too long. Split it up and link the parts."); }
    if let Some(k) = code::find_key(&format!("{title}\n{body}")) { return fail(400, format!("This contains what looks like a real {k}, so it was not saved: every person and agent in the project reads notes. Keep it as a secret instead, with counterpart secret set. If it is in use, change it.")); }
    let kind = j["kind"].as_str().unwrap_or("note");
    if !["note", "decision", "handoff"].contains(&kind) { return fail(400, "A note is a note, decision or handoff."); }
    let by = app_of(&app, &who).await?;
    let missing = |to: Vec<String>| { let (db, p) = (app.db.clone(), p.clone()); async move { nowhere(&db, &p, &to).await } };
    let mut tx = app.db.begin().await?;
    let old: Option<(i32, String, String, String, bool)> = match j["number"].as_i64() {
        Some(n) => {
            let old = sqlx::query_as("SELECT edition, title, kind, state, pinned FROM notes WHERE project_id = $1 AND number = $2 FOR UPDATE").bind(&p).bind(n as i32).fetch_optional(&mut *tx).await?;
            if old.is_none() { return fail(404, "This note was deleted."); }
            old
        }
        None => None,
    };
    if let Some((edition, ..)) = &old { if j["edition"].as_i64() != Some((*edition).into()) { return fail(409, "Someone changed this note while you were editing. Reload it, then add your change."); } }
    // What every agent is given stays as a person left it. The agent's version waits beside it.
    if let (Some((edition, _, was, state, pinned)), false) = (&old, who.person) {
        if (was == "decision" && state == "accepted") || *pinned {
            let n = j["number"].as_i64().unwrap_or(0) as i32;
            run!(&mut *tx, "INSERT INTO note_proposals (project_id, note, title, body, kind, author, app, edition) VALUES ($1, $2, $3, $4, $5, $6, $7, $8) ON CONFLICT (project_id, note) DO UPDATE SET title = excluded.title, body = excluded.body, kind = excluded.kind, author = excluded.author, app = excluded.app, edition = excluded.edition, at = now_ms()", &p, n, &title, &body, kind, &who.user, &by, edition);
            audit(&mut *tx, &room.org, Some(&p), &who.user, "decision.proposed", &format!("{title}{}", by.as_ref().map_or(String::new(), |b| format!(" (with {b})")))).await?;
            announce(&mut *tx, &p, "notes").await?;
            tx.commit().await?;
            outside::tell(&app, &p, &with(&who.name, &by), "wants to change", &title, n);
            return Ok(Json(json!({ "number": n, "edition": edition, "state": "proposed", "waits": true, "missing": missing(links(&body)).await? })));
        }
    }
    let state = if kind != "decision" { "accepted" } else if !who.person { "proposed" } else { match j["state"].as_str() { Some(s @ ("proposed" | "retired")) => s, _ => "accepted" } };
    let (number, edition) = if let Some((edition, before, ..)) = &old {
        let n = j["number"].as_i64().unwrap_or(0) as i32;
        rewrite(&mut tx, &p, n, kind, &title, &body, &who.user, &by, state, before).await?;
        run!(&mut *tx, "DELETE FROM note_proposals WHERE project_id = $1 AND note = $2", &p, n);
        (n, edition + 1)
    } else {
        let n: i32 = sqlx::query_scalar("UPDATE projects SET next_note = next_note + 1 WHERE id = $1 RETURNING next_note - 1").bind(&p).fetch_one(&mut *tx).await?;
        match sqlx::query("INSERT INTO notes (project_id, number, kind, title, body, author, state, app) VALUES ($1, $2, $3, $4, $5, $6, $7, $8)").bind(&p).bind(n).bind(kind).bind(&title).bind(&body).bind(&who.user).bind(state).bind(&by).execute(&mut *tx).await { Err(e) if taken(&e) => return fail(409, "There is already a note with this title. Open it and add to it."), r => r? };
        (n, 1)
    };
    // Only a person can set the day on which a decision is looked at again.
    if who.person { if let Some(d) = j.get("reviewBy") { run!(&mut *tx, "UPDATE notes SET review_by = $3 WHERE project_id = $1 AND number = $2", &p, number, d.as_i64().filter(|_| kind == "decision")); } }
    settle(&mut tx, &p, number, edition, &title, &body, &who.user, &by).await?;
    let was = old.as_ref().is_some_and(|o| o.2 == "decision");
    let news = if state == "proposed" { "proposed" } else if !was { "made" } else if kind != "decision" { "took back" } else if state == "retired" { "retired" } else { "changed" };
    if kind == "decision" || was { audit(&mut *tx, &room.org, Some(&p), &who.user, &format!("decision.{}", if news == "took back" { "retired" } else { news }), &format!("{title}{}", by.as_ref().map_or(String::new(), |b| format!(" (with {b})")))).await?; }
    announce(&mut *tx, &p, "notes").await?;
    tx.commit().await?;
    if kind == "decision" || was { outside::tell(&app, &p, &with(&who.name, &by), news, &title, number); }
    Ok(Json(json!({ "number": number, "edition": edition, "state": state, "waits": state == "proposed" && !who.person, "missing": missing(links(&body)).await? })))
}
#[allow(clippy::too_many_arguments)]
async fn rewrite(tx: &mut sqlx::PgConnection, p: &str, n: i32, kind: &str, title: &str, body: &str, author: &str, by: &Option<String>, state: &str, before: &str) -> Result<(), Fail> {
    match sqlx::query("UPDATE notes SET kind = $3, title = $4, body = $5, author = $6, state = $7, app = $8, edition = edition + 1, updated = now_ms() WHERE project_id = $1 AND number = $2").bind(p).bind(n).bind(kind).bind(title).bind(body).bind(author).bind(state).bind(by).execute(&mut *tx).await { Err(e) if taken(&e) => return fail(409, "Another note already has this title."), r => r? };
    // Links to a renamed note keep working.
    if before != title {
        let linked: Vec<(i32, String)> = sqlx::query_as("SELECT n.number, n.body FROM note_links l JOIN notes n ON n.project_id = $1 AND n.number = l.note WHERE l.project_id = $1 AND lower(l.target) = lower($2) AND n.number <> $3 FOR UPDATE OF n").bind(p).bind(before).bind(n).fetch_all(&mut *tx).await?;
        for (other, text) in linked {
            let text = LINK.replace_all(&text, |c: &regex::Captures| if c[1].trim().to_lowercase() == before.to_lowercase() { c[0].replacen(&c[1], title, 1) } else { c[0].to_string() }).into_owned();
            run!(&mut *tx, "UPDATE notes SET body = $3 WHERE project_id = $1 AND number = $2", p, other, text);
            run!(&mut *tx, "INSERT INTO note_links (project_id, note, target) VALUES ($1, $2, $3) ON CONFLICT DO NOTHING", p, other, title);
            run!(&mut *tx, "DELETE FROM note_links WHERE project_id = $1 AND note = $2 AND lower(target) = lower($3) AND target <> $4", p, other, before, title);
        }
    }
    Ok(())
}
#[allow(clippy::too_many_arguments)]
async fn settle(tx: &mut sqlx::PgConnection, p: &str, n: i32, edition: i32, title: &str, body: &str, author: &str, by: &Option<String>) -> Result<(), Fail> {
    run!(&mut *tx, "INSERT INTO note_editions (project_id, note, edition, title, body, author, app) VALUES ($1, $2, $3, $4, $5, $6, $7)", p, n, edition, title, body, author, by);
    run!(&mut *tx, "DELETE FROM note_links WHERE project_id = $1 AND note = $2", p, n);
    run!(&mut *tx, "INSERT INTO note_links (project_id, note, target) SELECT $1, $2, t FROM unnest($3::text[]) t", p, n, links(body));
    run!(&mut *tx, "UPDATE notes SET fresh = coalesce((SELECT head FROM projects WHERE id = $1), 0) WHERE project_id = $1 AND number = $2", p, n);
    Ok(())
}
/// What only a person can say about a note: yes, no, no longer, look again later, show it first.
pub async fn act(State(app): St, who: Caller, Path((p, n, action)): Path<(String, i32, String)>, Json(j): Json<Value>) -> Out {
    who.person()?;
    let room = enter(&app, &who, &p, Role::Write, "notes").await?;
    let mut tx = app.db.begin().await?;
    let row: Option<(i32, String, String, String)> = sqlx::query_as("SELECT edition, title, kind, state FROM notes WHERE project_id = $1 AND number = $2 FOR UPDATE").bind(&p).bind(n).fetch_optional(&mut *tx).await?;
    let Some((edition, mut title, kind, state)) = row else { return fail(404, "This note was deleted.") };
    let mut news = None;
    match action.as_str() {
        // Someone looked at the files that changed, and the note is still right.
        "right" => { run!(&mut *tx, "UPDATE notes SET fresh = coalesce((SELECT head FROM projects WHERE id = $1), 0), review_by = CASE WHEN review_by < now_ms() THEN NULL ELSE review_by END WHERE project_id = $1 AND number = $2", &p, n); }
        "accept" => {
            let want: Option<(String, String, String, String, Option<String>, i32)> = sqlx::query_as("DELETE FROM note_proposals WHERE project_id = $1 AND note = $2 RETURNING title, body, kind, author, app, edition").bind(&p).bind(n).fetch_optional(&mut *tx).await?;
            if let Some((t, body, k, author, by, seen)) = want {
                if seen != edition { return fail(409, "The note was changed after this was proposed. Refuse it, or put the change in by hand."); }
                rewrite(&mut tx, &p, n, &k, &t, &body, &author, &by, "accepted", &title).await?;
                settle(&mut tx, &p, n, edition + 1, &t, &body, &author, &by).await?;
                title = t; news = Some(("accepted a change to", "decision.accepted"));
            } else {
                // What is accepted is what was read, not something that came in a moment ago.
                if j["edition"].as_i64().is_some_and(|e| e != i64::from(edition)) { return fail(409, "This note was changed a moment ago. Read it again."); }
                if state != "accepted" { run!(&mut *tx, "UPDATE notes SET state = 'accepted' WHERE project_id = $1 AND number = $2", &p, n); news = Some(("accepted", "decision.accepted")); }
            }
        }
        "refuse" => {
            if run!(&mut *tx, "DELETE FROM note_proposals WHERE project_id = $1 AND note = $2", &p, n) == 0 { run!(&mut *tx, "UPDATE notes SET state = 'retired' WHERE project_id = $1 AND number = $2 AND state = 'proposed'", &p, n); }
            news = Some(("refused", "decision.refused"));
        }
        "retire" if kind == "decision" => { run!(&mut *tx, "UPDATE notes SET state = 'retired', pinned = false WHERE project_id = $1 AND number = $2", &p, n); news = Some(("retired", "decision.retired")); }
        "pin" => { run!(&mut *tx, "UPDATE notes SET pinned = $3 WHERE project_id = $1 AND number = $2", &p, n, j["on"] == true); }
        "review" if kind == "decision" => { run!(&mut *tx, "UPDATE notes SET review_by = $3 WHERE project_id = $1 AND number = $2", &p, n, j["at"].as_i64()); }
        _ => return fail(404, "Unknown action."),
    }
    if let Some((_, a)) = news { audit(&mut *tx, &room.org, Some(&p), &who.user, a, &title).await?; }
    announce(&mut *tx, &p, "notes").await?;
    tx.commit().await?;
    if let Some((say, _)) = news { outside::tell(&app, &p, &who.name, say, &title, n); }
    Ok(Json(json!({ "ok": true })))
}
/// Saves what an agent learned. It is a plain note, never a decision: only people decide what everyone must follow. An existing note is never replaced.
pub async fn learn(tx: &mut sqlx::PgConnection, p: &str, author: &str, title: &str, body: &str, version: i32) -> Result<(), Fail> {
    let title = title.replace(['[', ']', '|', '\n'], " "); let title = title.trim();
    if title.is_empty() || one!(&mut *tx, "SELECT to_jsonb(true) FROM notes WHERE project_id = $1 AND lower(title) = lower($2)", p, title).is_some() { return Ok(()); }
    let n: i32 = sqlx::query_scalar("UPDATE projects SET next_note = next_note + 1 WHERE id = $1 RETURNING next_note - 1").bind(p).fetch_one(&mut *tx).await?;
    if run!(&mut *tx, "INSERT INTO notes (project_id, number, kind, title, body, author, fresh) VALUES ($1, $2, 'note', $3, $4, $5, $6) ON CONFLICT DO NOTHING", p, n, title, body, author, version) == 0 { return Ok(()); }
    run!(&mut *tx, "INSERT INTO note_editions (project_id, note, edition, title, body, author) VALUES ($1, $2, 1, $3, $4, $5)", p, n, title, body, author);
    run!(&mut *tx, "INSERT INTO note_links (project_id, note, target) SELECT $1, $2, t FROM unnest($3::text[]) t", p, n, links(body));
    Ok(announce(&mut *tx, p, "notes").await?)
}
pub async fn delete(State(app): St, who: Caller, Path((p, n)): Path<(String, i32)>) -> Out {
    who.person()?;
    let room = enter(&app, &who, &p, Role::Write, "notes").await?;
    let title: Option<String> = sqlx::query_scalar("DELETE FROM notes WHERE project_id = $1 AND number = $2 AND (author = $3 OR $4) RETURNING title").bind(&p).bind(n).bind(&who.user).bind(room.role == Role::Admin).fetch_optional(&app.db).await?;
    let Some(title) = title else { return fail(403, "Only the last person who edited this note, or a project admin, can delete it.") };
    audit(&app.db, &room.org, Some(&p), &who.user, "note.deleted", &title).await?;
    announce(&app.db, &p, "notes").await?;
    Ok(Json(json!({ "ok": true })))
}

// ---- secrets: the server keeps names, permissions, and values it cannot open ----
pub async fn secrets(db: &sqlx::PgPool, p: &str) -> Result<Vec<Value>, Fail> {
    Ok(rows!(db, "SELECT to_jsonb(x) FROM (SELECT s.name, s.owner, s.updated, coalesce((SELECT jsonb_agg(jsonb_build_object('member', g.user_id, 'granted', g.state = 'granted', 'computersMissing', (SELECT count(*) FROM tokens t WHERE t.project_id = $1 AND t.user_id = g.user_id AND t.kind = 'device' AND NOT EXISTS (SELECT 1 FROM sealed v WHERE v.project_id = $1 AND v.name = s.name AND v.device_id = t.id)))) FROM grants g WHERE g.project_id = $1 AND g.name = s.name), '[]') access FROM secrets s WHERE s.project_id = $1 ORDER BY s.name) x", p))
}
pub async fn list_secrets(State(app): St, who: Caller, Path(p): Path<String>) -> Out { enter(&app, &who, &p, Role::Read, "requests").await?; Ok(Json(json!(secrets(&app.db, &p).await?))) }
pub async fn my_secrets(State(app): St, who: Caller, Path(p): Path<String>) -> Out {
    enter(&app, &who, &p, Role::Write, "secrets").await?;
    Ok(Json(json!(rows!(&app.db, "SELECT jsonb_build_object('name', v.name, 'sealed', v.value) FROM sealed v JOIN grants g ON g.project_id = v.project_id AND g.name = v.name AND g.user_id = $3 AND g.state = 'granted' WHERE v.project_id = $1 AND v.device_id = $2", &p, who.device()?, &who.user))))
}
async fn store_sealed(tx: &mut sqlx::PgConnection, p: &str, name: &str, user: &str, sealed: &Value) -> Result<(), Fail> {
    let Some(map) = sealed.as_object().filter(|m| !m.is_empty()) else { return fail(400, "They have not connected a computer to this project yet.") };
    for (device, v) in map {
        let Some(v) = v.as_str().filter(|v| v.len() < 200_000) else { return fail(400, "That value is too long.") };
        let n = run!(&mut *tx, "INSERT INTO sealed (project_id, name, device_id, value) SELECT $1, $2, id, $4 FROM tokens WHERE id = $3 AND project_id = $1 AND user_id = $5 AND kind = 'device' ON CONFLICT (project_id, name, device_id) DO UPDATE SET value = excluded.value", p, name, device, v, user);
        if n == 0 { return fail(409, "Their computers changed. Try again."); }
    }
    run!(&mut *tx, "INSERT INTO grants (project_id, name, user_id, state) VALUES ($1, $2, $3, 'granted') ON CONFLICT (project_id, name, user_id) DO UPDATE SET state = 'granted'", p, name, user);
    Ok(())
}
pub async fn secret(State(app): St, who: Caller, Path((p, name, action)): Path<(String, String, String)>, Json(j): Json<Value>) -> Out {
    let room = enter(&app, &who, &p, Role::Write, if action == "ask" { "requests" } else { "secrets" }).await?;
    let mut tx = app.db.begin().await?;
    let owner: Option<String> = sqlx::query_scalar("SELECT owner FROM secrets WHERE project_id = $1 AND name = $2 FOR UPDATE").bind(&p).bind(&name).fetch_optional(&mut *tx).await?;
    let mine = owner.as_deref() == Some(&who.user);
    match action.as_str() {
        "set" => {
            static NAME: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[A-Z][A-Z0-9_]{0,99}$").unwrap());
            if !NAME.is_match(&name) { return fail(400, "Name secrets like STRIPE_KEY."); }
            if owner.is_some() && !mine { return fail(403, "This secret belongs to someone else."); }
            run!(&mut *tx, "INSERT INTO secrets (project_id, name, owner) VALUES ($1, $2, $3) ON CONFLICT (project_id, name) DO UPDATE SET updated = now_ms()", &p, &name, &who.user);
            // Older copies hold the previous value, so everyone else goes back to "asked".
            run!(&mut *tx, "UPDATE grants SET state = 'asked' WHERE project_id = $1 AND name = $2", &p, &name);
            run!(&mut *tx, "DELETE FROM sealed WHERE project_id = $1 AND name = $2", &p, &name);
            store_sealed(&mut tx, &p, &name, &who.user, &j["sealed"]).await?;
        }
        _ if owner.is_none() => return fail(404, format!("No secret called {name}.")),
        "ask" => { run!(&mut *tx, "INSERT INTO grants (project_id, name, user_id, state) VALUES ($1, $2, $3, 'asked') ON CONFLICT DO NOTHING", &p, &name, &who.user); }
        "grant" if mine => store_sealed(&mut tx, &p, &name, j["user"].as_str().unwrap_or(""), &j["sealed"]).await?,
        "revoke" if mine || (room.role == Role::Admin && who.person) => {
            let user = j["user"].as_str().unwrap_or("");
            run!(&mut *tx, "DELETE FROM grants WHERE project_id = $1 AND name = $2 AND user_id = $3", &p, &name, user);
            run!(&mut *tx, "DELETE FROM sealed v USING tokens t WHERE v.project_id = $1 AND v.name = $2 AND t.id = v.device_id AND t.user_id = $3", &p, &name, user);
        }
        "delete" if mine || (room.role == Role::Admin && who.person) => { run!(&mut *tx, "DELETE FROM secrets WHERE project_id = $1 AND name = $2", &p, &name); }
        "grant" | "revoke" | "delete" => return fail(403, "Only the secret's owner can do this."),
        _ => return fail(404, "Unknown action."),
    }
    audit(&mut *tx, &room.org, Some(&p), &who.user, &format!("secret.{action}"), &format!("{} {name}", j["user"].as_str().unwrap_or("")).trim().to_string()).await?;
    announce(&mut *tx, &p, "secrets").await?;
    tx.commit().await?;
    Ok(Json(json!({ "ok": true })))
}
