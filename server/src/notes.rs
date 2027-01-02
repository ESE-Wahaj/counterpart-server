//! Shared memory: linked notes, decisions and handoffs that people and agents read and write. Also sealed secrets.
use crate::{asking, base::*, code, one, outside, rows, run};
use axum::{Json, extract::{Path, State}};
use regex::Regex;
use serde_json::{Value, json};
use std::sync::LazyLock;

static LINK: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\[\[([^\[\]|\n]{1,300})(?:\|[^\[\]\n]*)?\]\]").unwrap());
pub fn links(body: &str) -> Vec<String> {
    let mut v: Vec<String> = LINK.captures_iter(body).map(|c| target(c[1].trim()).to_string()).filter(|t| !t.is_empty()).collect();
    v.sort(); v.dedup(); v.truncate(200); v
}

/// [[Note#Heading]] and [[Note#^block]] lead to the note. [[#12]] and [[C# basics]] are names of their own.
pub fn target(link: &str) -> &str { match link.char_indices().find(|(i, c)| *c == '#' && *i > 0 && !link[..*i].ends_with(' ') && link[i + 1..].chars().next().is_some_and(|n| n != ' ')) { Some((i, _)) => &link[..i], None => link } }

pub async fn list(State(app): St, who: Caller, Path(p): Path<String>) -> Out {
    enter(&app, &who, &p, Role::Read, "notes").await?;
    Ok(Json(json!(rows!(&app.db, "SELECT to_jsonb(x) FROM (SELECT n.number, n.kind, n.title, n.folder, n.tags, n.aliases, left(n.body, 240) preview, n.edition, n.updated, n.state, n.pinned, n.review_by \"reviewBy\", n.review_by < now_ms() due, n.app, n.reads, n.read_at \"readAt\", n.created, EXISTS (SELECT 1 FROM note_proposals x WHERE x.project_id = $1 AND x.note = n.number) proposal, u.name author, u.robot, u.tester, (SELECT jsonb_agg(DISTINCT c.path) FROM note_links l JOIN changes c ON c.project_id = $1 AND c.path = l.target AND c.version > n.fresh JOIN versions v ON v.project_id = $1 AND v.number = c.version WHERE l.project_id = $1 AND l.note = n.number AND NOT (v.author = n.author AND v.at < n.updated + 3600000)) changed FROM notes n JOIN users u ON u.id = n.author WHERE n.project_id = $1 ORDER BY n.pinned DESC, n.updated DESC LIMIT 6000) x", &p))))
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
        // Only a clear answer closes a question.
        if found.iter().any(|n| n["state"] == "accepted" && n["score"].as_f64().unwrap_or(0.0) >= 0.45) { run!(&app.db, "DELETE FROM unanswered WHERE id = $1", q["id"].as_i64()); } else { open.push(q); }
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
    let v = one!(&app.db, "SELECT to_jsonb(x) FROM (SELECT n.number, n.kind, n.title, n.folder, n.tags, n.aliases, n.body, n.edition, n.created, n.updated, n.state, n.pinned, n.review_by \"reviewBy\", n.review_by < now_ms() due, n.app, n.reads, n.read_at \"readAt\", (SELECT to_jsonb(y) FROM (SELECT x.title, x.body, x.kind, x.at, x.app, x.edition, xu.name author FROM note_proposals x JOIN users xu ON xu.id = x.author WHERE x.project_id = $1 AND x.note = $2) y) proposal, u.name author, u.robot, u.tester, (SELECT jsonb_agg(DISTINCT c.path) FROM note_links l JOIN changes c ON c.project_id = $1 AND c.path = l.target AND c.version > n.fresh JOIN versions v ON v.project_id = $1 AND v.number = c.version WHERE l.project_id = $1 AND l.note = n.number AND NOT (v.author = n.author AND v.at < n.updated + 3600000)) changed, coalesce((SELECT jsonb_agg(l.target ORDER BY l.target) FROM note_links l WHERE l.project_id = $1 AND l.note = $2), '[]') links,
        coalesce((SELECT jsonb_agg(jsonb_build_object('number', b.number, 'title', b.title, 'kind', b.kind)) FROM note_links l JOIN notes b ON b.project_id = $1 AND b.number = l.note WHERE l.project_id = $1 AND (lower(l.target) = lower(n.title) OR lower(l.target) = ANY(SELECT lower(a) FROM unnest(n.aliases) a)) AND l.note <> $2), '[]') backlinks,
        (SELECT jsonb_agg(jsonb_build_object('edition', e.edition, 'at', e.at, 'author', eu.name, 'app', e.app) ORDER BY e.edition DESC) FROM note_editions e JOIN users eu ON eu.id = e.author WHERE e.project_id = $1 AND e.note = $2) editions
        FROM notes n JOIN users u ON u.id = n.author WHERE n.project_id = $1 AND n.number = $2) x", &p, n);
    let Some(mut v) = v else { return fail(404, "No such note.") };
    let to: Vec<String> = v["links"].as_array().into_iter().flatten().filter_map(|l| l.as_str()).map(str::to_string).collect();
    v["missing"] = json!(nowhere(&app.db, &p, &to).await?);
    if !v["app"].is_null() && who.person { v["asks"] = asking::lost(&app, &p, Some(n)).await?.into_iter().next().unwrap_or(Value::Null); }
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
    Ok(sqlx::query_scalar("SELECT l FROM unnest($2::text[]) l WHERE NOT EXISTS (SELECT 1 FROM notes WHERE project_id = $1 AND (lower(title) = lower(l) OR lower(l) = ANY(SELECT lower(a) FROM unnest(aliases) a))) AND NOT EXISTS (SELECT 1 FROM attachments WHERE project_id = $1 AND (lower(path) = lower(l) OR right(lower(path), length(l) + 1) = '/' || lower(l))) AND NOT (l ~ '^#[0-9]{1,9}$' AND EXISTS (SELECT 1 FROM requests WHERE project_id = $1 AND '#' || number = l)) AND NOT EXISTS (SELECT 1 FROM tree WHERE project_id = $1 AND (lower(path) = lower(l) OR lower(path) LIKE '%/' || replace(replace(replace(lower(l), '\\', '\\\\'), '%', '\\%'), '_', '\\_')))").bind(p).bind(ask).fetch_all(db).await?)
}
/// Who wrote something that came out of the vault folder on this computer. A person or an agent may have saved the file, so it counts as an agent's.
pub const FOLDER: &str = "the vault folder";
/// The name a person gave to the agent or computer that calls, so everyone can see what wrote something.
pub async fn app_of(app: &App, who: &Caller) -> Result<Option<String>, Fail> {
    if who.session == FOLDER { return Ok(Some(FOLDER.into())); }
    // A test computer writes under its own name already.
    Ok(match &who.token { Some(_) if who.machine() => None, Some(t) => sqlx::query_scalar("SELECT name FROM tokens WHERE id = $1").bind(&t.id).fetch_optional(&app.db).await?, None => None })
}
fn with(name: &str, app: &Option<String>) -> String { match app { Some(a) => format!("{name}'s AI ({a})"), None => name.to_string() } }

/// Saves a note. A decision that an agent writes or changes waits for a person, because every agent follows decisions. `edition` is the one being edited, so two people never silently overwrite each other.
pub async fn save(State(app): St, who: Caller, Path(p): Path<String>, Json(j): Json<Value>) -> Out {
    app.limit(format!("note {} {p}", who.user), 60.0, 40.0)?;
    // Only what an agent writes as a note is looked at, never files that come out of a vault folder.
    if j["agent"] == true && j["asks_nobody"] != true {
        let fresh = j["number"].is_null();
        if let Some(say) = asking::instead(&app, &who, &p, if fresh { j["title"].as_str().unwrap_or("") } else { "" }, j["new_text"].as_str().or(j["body"].as_str()).unwrap_or(""), j["kind"].as_str().unwrap_or("note")).await? { return fail(422, say); }
    }
    Ok(Json(put(&app, &who, &p, &j).await?))
}
/// A folder inside the vault, the way Obsidian writes it. '' is the usual place for the kind of note, '.' is the top.
pub fn folder(j: &Value) -> Result<Option<String>, Fail> {
    let Some(f) = j["folder"].as_str() else { return Ok(None) };
    let f = f.replace('\\', "/"); let f = f.split('/').map(str::trim).filter(|x| !x.is_empty()).collect::<Vec<_>>().join("/");
    if f.is_empty() || f == "." { return Ok(Some(f)); }
    if !code::shareable(&f) || f.len() > 200 || f.split('/').any(|x| x.starts_with('.')) || ["requests", "goals", "code", "tests", "sheets", "tables"].contains(&f.split('/').next().unwrap_or("").to_lowercase().as_str()) { return fail(400, "That is not a folder notes can be in. Requests, Goals, Code, Tests, Sheets and Tables are filled by Counterpart itself."); }
    Ok(Some(f))
}
fn names(j: &Value, k: &str, most: usize) -> Option<Vec<String>> { j[k].as_array().map(|a| { let mut v: Vec<String> = vec![]; for t in a.iter().filter_map(|t| t.as_str()).map(|t| t.trim().trim_start_matches('#').chars().filter(|c| !c.is_control() && !"[]|,\"".contains(*c)).take(100).collect::<String>()).filter(|t| !t.is_empty()) { if v.len() < most && !v.iter().any(|x| x.eq_ignore_ascii_case(&t)) { v.push(t); } } v }) }
pub async fn put(app: &App, who: &Caller, p: &str, j: &Value) -> Result<Value, Fail> {
    let (app, who, p) = (app.clone(), who.clone(), p.to_string());
    let room = enter(&app, &who, &p, Role::Write, "notes").await?;
    let (folder, tags, aliases, front) = (folder(j)?, names(j, "tags", 40), names(j, "aliases", 20), j["front"].as_str().map(|f| f.replace('\0', "")));
    if front.as_ref().is_some_and(|f| f.len() > 20_000) { return fail(413, "This note has too many properties."); }
    let title = text(&j, "title", 160).replace(['[', ']', '|', '\n'], " ");
    let title = title.trim().to_string();
    let body = j["body"].as_str().unwrap_or("").replace('\0', "");
    if title.is_empty() { return fail(400, "A note needs a title."); }
    if body.len() > 200_000 { return fail(413, "This note is too long. Split it up and link the parts."); }
    if let Some(k) = code::find_key(&format!("{title}\n{body}\n{}", front.as_deref().unwrap_or(""))) { return fail(400, format!("This contains what looks like a real {k}, so it was not saved: every person and agent in the project reads notes. Keep it as a secret instead, with counterpart secret set. If it is in use, change it.")); }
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
    if old.is_some() && who.machine() && !sqlx::query_scalar::<_, bool>("SELECT EXISTS (SELECT 1 FROM notes WHERE project_id = $1 AND number = $2 AND author = $3) OR EXISTS (SELECT 1 FROM note_editions WHERE project_id = $1 AND note = $2 AND author = $3)").bind(&p).bind(j["number"].as_i64().unwrap_or(0) as i32).bind(&who.user).fetch_one(&mut *tx).await? { return fail(403, "A test computer changes only its own notes. Write a new one with another title."); }
    // What every agent is given stays as a person left it. The agent's version waits beside it.
    if let (Some((edition, _, was, state, pinned)), false) = (&old, who.person) {
        if (was == "decision" && state == "accepted") || *pinned {
            let n = j["number"].as_i64().unwrap_or(0) as i32;
            run!(&mut *tx, "INSERT INTO note_proposals (project_id, note, title, body, kind, author, app, edition) VALUES ($1, $2, $3, $4, $5, $6, $7, $8) ON CONFLICT (project_id, note) DO UPDATE SET title = excluded.title, body = excluded.body, kind = excluded.kind, author = excluded.author, app = excluded.app, edition = excluded.edition, at = now_ms()", &p, n, &title, &body, kind, &who.user, &by, edition);
            audit(&mut *tx, &room.org, Some(&p), &who.user, "decision.proposed", &format!("{title}{}", by.as_ref().map_or(String::new(), |b| format!(" (with {b})")))).await?;
            announce(&mut *tx, &p, "notes").await?;
            tx.commit().await?;
            outside::tell(&app, &p, &with(&who.name, &by), "wants to change", &title, n);
            return Ok(json!({ "number": n, "edition": edition, "state": "proposed", "waits": true, "missing": missing(links(&body)).await? }));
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
    run!(&mut *tx, "UPDATE notes SET folder = coalesce($3, folder), tags = coalesce($4, tags), aliases = coalesce($5, aliases), front = coalesce($6, front) WHERE project_id = $1 AND number = $2", &p, number, &folder, &tags, &aliases, &front);
    // Only a person can set the day on which a decision is looked at again.
    if who.person { if let Some(d) = j.get("reviewBy") { run!(&mut *tx, "UPDATE notes SET review_by = $3 WHERE project_id = $1 AND number = $2", &p, number, d.as_i64().filter(|_| kind == "decision")); } }
    settle(&mut tx, &p, number, edition, &title, &body, &who.user, &by).await?;
    let was = old.as_ref().is_some_and(|o| o.2 == "decision");
    let news = if state == "proposed" { "proposed" } else if !was { "made" } else if kind != "decision" { "took back" } else if state == "retired" { "retired" } else { "changed" };
    if kind == "decision" || was { audit(&mut *tx, &room.org, Some(&p), &who.user, &format!("decision.{}", if news == "took back" { "retired" } else { news }), &format!("{title}{}", by.as_ref().map_or(String::new(), |b| format!(" (with {b})")))).await?; }
    announce(&mut *tx, &p, "notes").await?;
    tx.commit().await?;
    crate::testing::wrote(&app, &p, &who).await?;
    // Many at once are told as one, by whoever brings them in.
    if (kind == "decision" || was) && j["quiet"] != true { outside::tell(&app, &p, &with(&who.name, &by), news, &title, number); }
    Ok(json!({ "number": number, "edition": edition, "state": state, "waits": state == "proposed" && !who.person, "missing": missing(links(&body)).await? }))
}
#[allow(clippy::too_many_arguments)]
async fn rewrite(tx: &mut sqlx::PgConnection, p: &str, n: i32, kind: &str, title: &str, body: &str, author: &str, by: &Option<String>, state: &str, before: &str) -> Result<(), Fail> {
    match sqlx::query("UPDATE notes SET kind = $3, title = $4, body = $5, author = $6, state = $7, app = $8, edition = edition + 1, updated = now_ms() WHERE project_id = $1 AND number = $2").bind(p).bind(n).bind(kind).bind(title).bind(body).bind(author).bind(state).bind(by).execute(&mut *tx).await { Err(e) if taken(&e) => return fail(409, "Another note already has this title."), r => r? };
    // Links to a renamed note keep working.
    if before != title {
        let linked: Vec<(i32, String)> = sqlx::query_as("SELECT n.number, n.body FROM note_links l JOIN notes n ON n.project_id = $1 AND n.number = l.note WHERE l.project_id = $1 AND lower(l.target) = lower($2) AND n.number <> $3 FOR UPDATE OF n").bind(p).bind(before).bind(n).fetch_all(&mut *tx).await?;
        for (other, text) in linked {
            let text = LINK.replace_all(&text, |c: &regex::Captures| if target(c[1].trim()).to_lowercase() == before.to_lowercase() { c[0].replacen(target(c[1].trim()), title, 1) } else { c[0].to_string() }).into_owned();
            run!(&mut *tx, "UPDATE notes SET body = $3 WHERE project_id = $1 AND number = $2", p, other, text);
            run!(&mut *tx, "INSERT INTO note_links (project_id, note, target) VALUES ($1, $2, $3) ON CONFLICT DO NOTHING", p, other, title);
            run!(&mut *tx, "DELETE FROM note_links WHERE project_id = $1 AND note = $2 AND lower(target) = lower($3) AND target <> $4", p, other, before, title);
        }
    }
    Ok(())
}
/// One new note of many that come in together. The caller has checked its title, its size and what is in it.
pub async fn fresh(tx: &mut sqlx::PgConnection, p: &str, who: &Caller, by: &Option<String>, title: &str, j: &Value) -> Result<(), Fail> {
    let (kind, body) = (j["kind"].as_str().unwrap_or("note"), j["body"].as_str().unwrap_or("").replace('\0', ""));
    let n: i32 = sqlx::query_scalar("UPDATE projects SET next_note = next_note + 1 WHERE id = $1 RETURNING next_note - 1").bind(p).fetch_one(&mut *tx).await?;
    let state = if kind == "decision" && !who.person { "proposed" } else { "accepted" };
    if run!(&mut *tx, "INSERT INTO notes (project_id, number, kind, title, body, author, state, app, folder, tags, aliases, front) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12) ON CONFLICT DO NOTHING", p, n, kind, title, &body, &who.user, state, by, folder(j)?.unwrap_or_default(), names(j, "tags", 40).unwrap_or_default(), names(j, "aliases", 20).unwrap_or_default(), j["front"].as_str().unwrap_or("").replace('\0', "")) == 0 { return Ok(()); }
    settle(tx, p, n, 1, title, &body, &who.user, by).await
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

