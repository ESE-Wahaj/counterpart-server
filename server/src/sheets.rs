//! Shared sheets: tables that people and agents fill in together. One of them can hold the project's test cases, which test runs answer.
//! Requests, test runs and problems are shown as sheets too, always as they are now, so nobody has to copy them by hand.
use crate::{base::*, code, notes, one, rows, run, vault};
use axum::{Json, extract::{Path, State}, http::header, response::{IntoResponse, Response}};
use serde_json::{Map, Value, json};
use std::collections::{BTreeMap, HashMap};

const TYPES: [&str; 8] = ["text", "long", "number", "choice", "check", "date", "person", "link"];
const ROWS: i64 = 5000;
fn s<'a>(v: &'a Value, k: &str) -> &'a str { v[k].as_str().unwrap_or("") }
fn bad<T>(m: impl Into<String>) -> Result<T, Fail> { fail(400, m) }

/// Sheets that are there from the start, made from what the project already knows.
const LIVE: [(&str, &str, &str); 3] = [("requests", "Requests", "Every request and command, and where it stands."), ("runs", "Test runs", "Every run of the test computers."), ("problems", "Problems found", "Everything a test run saw go wrong, and whether it is solved.")];
fn case_columns() -> Value { json!([{ "id": "c1", "name": "Case", "type": "text" }, { "id": "c2", "name": "Area", "type": "text" }, { "id": "c3", "name": "Steps", "type": "long" }, { "id": "c4", "name": "Expected", "type": "long" }, { "id": "c5", "name": "Priority", "type": "choice", "options": ["High", "Normal", "Low"] }, { "id": "c6", "name": "Belongs to", "type": "text" }]) }

/// Columns as they are kept: an id that never changes, so a new name loses nothing.
fn columns(given: &Value, old: &Value) -> Result<Value, Fail> {
    let Some(list) = given.as_array() else { return bad("A sheet needs columns.") };
    if list.is_empty() || list.len() > 40 { return bad("A sheet has between 1 and 40 columns."); }
    let known: Vec<&str> = old.as_array().into_iter().flatten().map(|c| s(c, "id")).collect();
    let mut next = 1 + known.iter().filter_map(|i| i[1..].parse::<u32>().ok()).max().unwrap_or(0);
    let (mut out, mut names) = (vec![], vec![]);
    for c in list {
        let c = if c.is_string() { json!({ "name": c }) } else { c.clone() };
        let name = text(&c, "name", 60).replace(['\n', '\r'], " "); if name.is_empty() { return bad("Every column needs a name."); }
        if names.contains(&name.to_lowercase()) { return bad(format!("There are two columns called \"{name}\".")); } names.push(name.to_lowercase());
        let kind = c["type"].as_str().unwrap_or("text"); if !TYPES.contains(&kind) { return bad(format!("A column is one of: {}.", TYPES.join(", "))); }
        // Someone who sends columns by name alone means the ones that are there.
        let id = match known.iter().find(|k| **k == s(&c, "id")).copied().or_else(|| old.as_array().into_iter().flatten().find(|o| s(&c, "id").is_empty() && s(o, "name").eq_ignore_ascii_case(&name)).map(|o| s(o, "id"))) { Some(k) => k.to_string(), None => { next += 1; format!("c{}", next - 1) } };
        let mut col = json!({ "id": id, "name": name, "type": kind });
        if kind == "choice" { let mut o: Vec<String> = vec![]; for x in c["options"].as_array().into_iter().flatten().filter_map(|x| x.as_str()).map(|x| x.trim().chars().take(60).collect::<String>()) { if !x.is_empty() && !o.contains(&x) && o.len() < 40 { o.push(x); } } col["options"] = json!(o); }
        out.push(col);
    }
    Ok(json!(out))
}
/// One cell in the form its column wants, or why it cannot be.
fn cell(col: &Value, v: &Value) -> Result<Value, String> {
    let name = s(col, "name"); let said = match v { Value::Null => String::new(), Value::String(t) => t.replace('\0', "").trim().to_string(), Value::Bool(b) => b.to_string(), Value::Number(n) => n.to_string(), _ => return Err(format!("\"{name}\" takes one value.")) };
    if said.is_empty() { return Ok(Value::Null); }
    if said.len() > 8000 { return Err(format!("\"{name}\" is too long. Put it in a note and link it.")); }
    Ok(match s(col, "type") {
        "number" => match said.replace(',', ".").parse::<f64>() { Ok(n) if n.is_finite() => if n.fract() == 0.0 && n.abs() < 9e15 { json!(n as i64) } else { json!(n) }, _ => return Err(format!("\"{name}\" takes a number, not \"{}\".", said.chars().take(40).collect::<String>())) },
        "check" => json!(["true", "yes", "1", "x", "done", "✓"].contains(&said.to_lowercase().as_str())),
        "date" => { let d: Vec<&str> = said.split('-').collect(); let n = |i: usize| d.get(i).and_then(|x| x.parse::<u32>().ok()).unwrap_or(0); if d.len() != 3 || d[0].len() != 4 || !(1..=12).contains(&n(1)) || !(1..=31).contains(&n(2)) { return Err(format!("\"{name}\" takes a date like 2026-12-29.")); } json!(format!("{}-{:02}-{:02}", d[0], n(1), n(2))) }
        "choice" => { let all: Vec<&str> = col["options"].as_array().into_iter().flatten().filter_map(|o| o.as_str()).collect(); match all.iter().find(|o| o.eq_ignore_ascii_case(&said)) { Some(o) => json!(o), None if all.is_empty() => json!(said), None => return Err(format!("\"{name}\" is one of: {}.", all.join(", "))) } }
        "link" => if (said.starts_with("https://") || said.starts_with("http://")) && !said.contains(char::is_whitespace) { json!(said) } else { return Err(format!("\"{name}\" takes a web address that starts with https://")) },
        "long" => json!(said),
        _ => json!(said.replace(['\n', '\r'], " ")),
    })
}
/// Cells by the name of their column, or its id. A name that is not there is an answer, not a silent loss.
fn cells(cols: &Value, given: &Value) -> Result<Map<String, Value>, String> {
    let mut out = Map::new(); let all = cols.as_array().unwrap();
    for (k, v) in given.as_object().ok_or("Send the cells of a row by the names of the columns.")? {
        let Some(c) = all.iter().find(|c| s(c, "id") == k || s(c, "name").eq_ignore_ascii_case(k.trim())) else { return Err(format!("There is no column \"{k}\". The columns are: {}.", all.iter().map(|c| s(c, "name")).collect::<Vec<_>>().join(", "))) };
        out.insert(s(c, "id").into(), cell(c, v)?);
    }
    Ok(out)
}

/// What each kind of live sheet shows. The first column opens the thing itself.
async fn live(app: &App, p: &str, which: &str) -> Result<Option<Value>, Fail> {
    let (db, col) = (&app.db, |id: &str, name: &str, kind: &str| json!({ "id": id, "name": name, "type": kind }));
    let (cols, rows) = match which {
        "requests" => (json!([col("title", "Request", "text"), col("state", "State", "choice"), col("from", "From", "person"), col("to", "To", "person"), col("need", "What is needed", "long"), col("version", "Version", "number"), col("created", "Asked", "date"), col("updated", "Last change", "date")]),
            rows!(db, "SELECT to_jsonb(x) FROM (SELECT r.number n, 'requests/' || r.number AS open, jsonb_build_object('title', '#' || r.number || ' ' || r.title, 'state', r.state, 'from', f.name, 'to', coalesce(t.name, 'Anyone'), 'need', left(r.need, 2000), 'version', r.version, 'created', r.created, 'updated', r.updated) cells FROM requests r JOIN users f ON f.id = r.requester LEFT JOIN users t ON t.id = r.assignee WHERE r.project_id = $1 AND NOT r.imported ORDER BY r.number DESC LIMIT 5000) x", p)),
        "runs" => (json!([col("run", "Run", "text"), col("result", "Result", "choice"), col("on", "Tested", "text"), col("passed", "Passed", "number"), col("failed", "Failed", "number"), col("blocked", "Blocked", "number"), col("commit", "Commit", "text"), col("by", "By", "person"), col("summary", "Summary", "long"), col("at", "When", "date")]),
            rows!(db, "SELECT to_jsonb(x) FROM (SELECT r.number n, 'tests/' || r.number AS open, jsonb_build_object('run', 'Run ' || r.number, 'result', CASE WHEN r.state <> 'done' THEN r.state WHEN r.failed > 0 THEN 'failed' WHEN r.blocked > 0 THEN 'blocked' ELSE 'passed' END, 'on', CASE WHEN r.lane = '' THEN 'Main branch' ELSE r.lane END, 'passed', r.passed, 'failed', r.failed, 'blocked', r.blocked, 'commit', left(r.sha, 7), 'by', u.name, 'summary', left(r.summary, 2000), 'at', coalesce(r.finished, r.created)) cells FROM test_runs r JOIN users u ON u.id = r.computer WHERE r.project_id = $1 ORDER BY r.number DESC LIMIT 5000) x", p)),
        "problems" => (json!([col("title", "Problem", "text"), col("state", "State", "choice"), col("area", "Area", "text"), col("detail", "What happened", "long"), col("files", "Files", "text"), col("on", "Seen on", "text"), col("times", "Runs", "number"), col("first", "First seen", "date"), col("last", "Last seen", "date"), col("solved", "Solved by", "person")]),
            rows!(db, "SELECT to_jsonb(x) FROM (SELECT DISTINCT ON (q.key, r.lane) q.run n, 'tests/' || q.run AS open, r.finished, jsonb_build_object('title', q.title, 'state', CASE WHEN q.solved IS NOT NULL THEN 'solved' WHEN q.blocked THEN 'blocked' ELSE 'failed' END, 'area', q.area, 'detail', left(q.detail, 2000), 'files', array_to_string(q.files, ', '), 'on', CASE WHEN r.lane = '' THEN 'Main branch' ELSE r.lane END, 'times', count(*) OVER w, 'first', min(r.finished) OVER w, 'last', r.finished, 'solved', s.name) cells FROM test_problems q JOIN test_runs r ON r.project_id = $1 AND r.number = q.run LEFT JOIN users s ON s.id = q.solved_by WHERE q.project_id = $1 WINDOW w AS (PARTITION BY q.key, r.lane) ORDER BY q.key, r.lane, r.finished DESC NULLS LAST) x ORDER BY x.finished DESC NULLS LAST LIMIT 5000", p)),
        _ => return Ok(None),
    };
    let about = LIVE.iter().find(|l| l.0 == which).unwrap();
    Ok(Some(json!({ "key": which, "live": true, "title": about.1, "about": about.2, "kind": "live", "columns": cols, "rows": rows })))
}

pub async fn list(State(app): St, who: Caller, Path(p): Path<String>) -> Out {
    enter(&app, &who, &p, Role::Read, "notes").await?;
    let mut out = rows!(&app.db, "SELECT to_jsonb(x) FROM (SELECT s.number, s.number::text key, s.title, s.about, s.kind, s.columns, s.updated, (SELECT count(*) FROM sheet_rows r WHERE r.project_id = $1 AND r.sheet = s.number) rows FROM sheets s WHERE s.project_id = $1 ORDER BY s.kind = 'cases' DESC, s.updated DESC) x", &p);
    let count = one!(&app.db, "SELECT jsonb_build_object('requests', (SELECT count(*) FROM requests WHERE project_id = $1 AND NOT imported), 'runs', (SELECT count(*) FROM test_runs WHERE project_id = $1), 'problems', (SELECT count(DISTINCT key) FROM test_problems WHERE project_id = $1))", &p).unwrap_or_default();
    if who.may("requests") { out.extend(LIVE.iter().map(|l| json!({ "key": l.0, "live": true, "title": l.1, "about": l.2, "kind": "live", "rows": count[l.0] }))); }
    Ok(Json(json!(out)))
}
/// One sheet with its rows, by number or by title.
pub async fn read(app: &App, who: &Caller, p: &str, which: &str) -> Result<Value, Fail> {
    enter(app, who, p, Role::Read, "notes").await?;
    let low = which.trim().to_lowercase();
    if let Some(l) = LIVE.iter().find(|l| l.0 == low || l.1.to_lowercase() == low) { enter(app, who, p, Role::Read, "requests").await?; return Ok(live(app, p, l.0).await?.unwrap()); }
    let Some(mut v) = one!(&app.db, "SELECT to_jsonb(x) FROM (SELECT s.number, s.number::text key, s.title, s.about, s.kind, s.columns, s.created, s.updated, u.name author, s.author \"authorId\" FROM sheets s JOIN users u ON u.id = s.author WHERE s.project_id = $1 AND (s.number::text = $2 OR lower(s.title) = $2 OR (s.kind = 'cases' AND $2 IN ('cases', 'test cases')))) x", p, &low) else { return fail(404, format!("There is no sheet \"{which}\".")) };
    v["rows"] = json!(rows!(&app.db, "SELECT to_jsonb(x) FROM (SELECT r.n, r.cells, r.edition, u.name author, r.app, r.created, r.updated FROM sheet_rows r JOIN users u ON u.id = r.author WHERE r.project_id = $1 AND r.sheet = $2 ORDER BY r.n) x", p, v["number"].as_i64().unwrap_or(0) as i32));
    if v["kind"] == "cases" {
        let last: HashMap<i64, Value> = rows!(&app.db, "SELECT DISTINCT ON (c.n) jsonb_build_object('n', c.n, 'result', c.result, 'run', c.run, 'at', r.finished, 'detail', left(c.detail, 1000)) FROM case_results c JOIN test_runs r ON r.project_id = $1 AND r.number = c.run WHERE c.project_id = $1 ORDER BY c.n, r.finished DESC NULLS LAST, c.run DESC", p).into_iter().map(|r| (r["n"].as_i64().unwrap_or(0), r)).collect();
        for r in v["rows"].as_array_mut().unwrap() { let n = r["n"].as_i64().unwrap_or(0); r["last"] = last.get(&n).cloned().unwrap_or(Value::Null); }
    }
    Ok(v)
}
pub async fn show(State(app): St, who: Caller, Path((p, which)): Path<(String, String)>) -> Out { Ok(Json(read(&app, &who, &p, &which).await?)) }

/// Creates a sheet, or changes its name, its words or its columns.
pub async fn set(app: &App, who: &Caller, p: &str, number: Option<i32>, j: &Value) -> Result<i32, Fail> {
    let room = enter(app, who, p, Role::Write, "notes").await?;
    if who.machine() && number.is_some() { return fail(403, "A test computer adds rows. It does not change how a sheet is built."); }
    let cases = j["kind"] == "cases"; let about = j["about"].as_str().map(|_| text(j, "about", 600));
    let mut tx = app.db.begin().await?;
    let old: Option<(String, Value, String)> = match number { Some(n) => match sqlx::query_as("SELECT title, columns, kind FROM sheets WHERE project_id = $1 AND number = $2 FOR UPDATE").bind(p).bind(n).fetch_optional(&mut *tx).await? { Some(o) => Some(o), None => return fail(404, "This sheet was deleted.") }, None => None };
    let title = if j["title"].is_null() { old.as_ref().map(|o| o.0.clone()).unwrap_or(if cases { "Test cases".into() } else { String::new() }) } else { text(j, "title", 100).replace(['[', ']', '|', '\n'], " ").trim().to_string() };
    if title.is_empty() { return bad("Give the sheet a name."); }
    if LIVE.iter().any(|l| l.1.eq_ignore_ascii_case(&title) || l.0.eq_ignore_ascii_case(&title)) || title.bytes().all(|b| b.is_ascii_digit()) { return fail(409, "This name is taken by a sheet that fills itself. Choose another one."); }
    let cols = match (&old, j["columns"].is_array()) { (Some(o), true) => columns(&j["columns"], &o.1)?, (Some(o), false) => o.1.clone(), (None, true) => columns(&j["columns"], &json!([]))?, (None, false) if cases => case_columns(), _ => return bad("A sheet needs columns.") };
    // The runs of the test computers look for these.
    if (cases || old.as_ref().is_some_and(|o| o.2 == "cases")) && s(&cols[0], "id") != "c1" { return bad("The first column of the test cases is the name of the case, and stays first."); }
    if let Some(k) = code::find_key(&format!("{title}\n{}\n{cols}", about.as_deref().unwrap_or(""))) { return bad(format!("This contains what looks like a real {k}. Leave it out.")); }
    let n = if let Some(n) = number { n } else {
        if sqlx::query_scalar::<_, i64>("SELECT count(*) FROM sheets WHERE project_id = $1").bind(p).fetch_one(&mut *tx).await? >= 100 { return fail(413, "A project has at most 100 sheets."); }
        sqlx::query_scalar("UPDATE projects SET next_sheet = next_sheet + 1 WHERE id = $1 RETURNING next_sheet - 1").bind(p).fetch_one(&mut *tx).await?
    };
    match sqlx::query("INSERT INTO sheets (project_id, number, title, about, kind, columns, author) VALUES ($1, $2, $3, coalesce($4, ''), $5, $6, $7) ON CONFLICT (project_id, number) DO UPDATE SET title = excluded.title, about = coalesce($4, sheets.about), columns = excluded.columns, updated = now_ms()").bind(p).bind(n).bind(&title).bind(&about).bind(if cases { "cases" } else { "plain" }).bind(&cols).bind(&who.user).execute(&mut *tx).await { Err(e) if taken(&e) => return fail(409, if cases && old.is_none() { "This project has a sheet for test cases already." } else { "There is already a sheet with this name." }), r => r? };
    if old.is_none() { audit(&mut *tx, &room.org, Some(p), &who.user, "sheet.made", &title).await?; }
    announce(&mut *tx, p, "sheets").await?; tx.commit().await?;
    Ok(n)
}
pub async fn create(State(app): St, who: Caller, Path(p): Path<String>, Json(j): Json<Value>) -> Out { app.limit(format!("sheet {}", who.user), 20.0, 10.0)?; Ok(Json(json!({ "number": set(&app, &who, &p, None, &j).await? }))) }
pub async fn change(State(app): St, who: Caller, Path((p, n)): Path<(String, String)>, Json(j): Json<Value>) -> Out { Ok(Json(json!({ "number": set(&app, &who, &p, Some(own(&n)?), &j).await? }))) }
fn own(n: &str) -> Result<i32, Fail> { n.parse().or_else(|_| fail(409, "This sheet fills itself, so it cannot be changed by hand.")) }
pub async fn delete(State(app): St, who: Caller, Path((p, n)): Path<(String, String)>) -> Out {
    who.person()?; let room = enter(&app, &who, &p, Role::Write, "notes").await?;
    let t: Option<String> = sqlx::query_scalar("DELETE FROM sheets WHERE project_id = $1 AND number = $2 AND (author = $3 OR $4) RETURNING title").bind(&p).bind(own(&n)?).bind(&who.user).bind(room.role == Role::Admin).fetch_optional(&app.db).await?;
    let Some(t) = t else { return fail(403, "Only the person who made this sheet, or a project admin, can delete it.") };
    audit(&app.db, &room.org, Some(&p), &who.user, "sheet.deleted", &t).await?; announce(&app.db, &p, "sheets").await?;
    Ok(Json(json!({ "ok": true })))
}

/// Adds and changes rows, all or none. A row with a number changes only the cells it names. With an edition it is refused when someone was faster.
pub async fn write(app: &App, who: &Caller, p: &str, sheet: i32, given: &[Value]) -> Result<Vec<Value>, Fail> {
    enter(app, who, p, Role::Write, "notes").await?;
    app.limit(format!("rows {} {p}", who.user), 60.0, 60.0)?;
    if given.is_empty() { return bad("Send at least one row."); } if given.len() > 1000 { return fail(413, "Send at most 1000 rows at once."); }
    let by = notes::app_of(app, who).await?;
    let mut tx = app.db.begin().await?;
    let row: Option<(Value, i32, String)> = sqlx::query_as("SELECT columns, next_row, kind FROM sheets WHERE project_id = $1 AND number = $2 FOR UPDATE").bind(p).bind(sheet).fetch_optional(&mut *tx).await?;
    let Some((cols, mut next, kind)) = row else { return fail(404, "There is no such sheet.") };
    let have: i64 = sqlx::query_scalar("SELECT count(*) FROM sheet_rows WHERE project_id = $1 AND sheet = $2").bind(p).bind(sheet).fetch_one(&mut *tx).await?;
    if have + given.iter().filter(|r| r["row"].is_null()).count() as i64 > ROWS { return fail(413, format!("A sheet has at most {ROWS} rows. Start another one.")); }
    let mut out = vec![];
    for (i, r) in given.iter().enumerate() {
        let at = |m: String| Fail(axum::http::StatusCode::BAD_REQUEST, if given.len() > 1 { format!("Row {} of what you sent: {m} Nothing was saved.", i + 1) } else { m });
        let new = cells(&cols, if r["cells"].is_object() { &r["cells"] } else { return Err(at("Send the cells of a row by the names of the columns.".into())) }).map_err(at)?;
        if let Some(k) = code::find_key(&Value::Object(new.clone()).to_string()) { return Err(at(format!("This contains what looks like a real {k}. Everyone in the project reads sheets, so leave it out."))); }
        let n = if let Some(n) = r["row"].as_i64() {
            let old: Option<(Value, i32, String)> = sqlx::query_as("SELECT cells, edition, author FROM sheet_rows WHERE project_id = $1 AND sheet = $2 AND n = $3 FOR UPDATE").bind(p).bind(sheet).bind(n as i32).fetch_optional(&mut *tx).await?;
            let Some((old, edition, author)) = old else { return fail(404, format!("There is no row {n} any more.")) };
            if who.machine() && author != who.user { return fail(403, "A test computer changes only the rows it wrote."); }
            if r["edition"].as_i64().is_some_and(|e| e != i64::from(edition)) { return fail(409, format!("Someone changed row {n} a moment ago. Look at it again.")); }
            let mut all = old.as_object().cloned().unwrap_or_default(); for (k, v) in new { if v.is_null() { all.remove(&k); } else { all.insert(k, v); } }
            if Value::Object(all.clone()) != old {
                run!(&mut *tx, "INSERT INTO sheet_changes (project_id, sheet, n, author, app, was) VALUES ($1, $2, $3, $4, $5, $6)", p, sheet, n as i32, &who.user, &by, &old);
                run!(&mut *tx, "UPDATE sheet_rows SET cells = $4, edition = edition + 1, author = $5, app = $6, updated = now_ms() WHERE project_id = $1 AND sheet = $2 AND n = $3", p, sheet, n as i32, Value::Object(all), &who.user, &by);
            }
            n as i32
        } else {
            let new: Map<String, Value> = new.into_iter().filter(|x| !x.1.is_null()).collect();
            if new.is_empty() { return Err(at("This row is empty.".into())); }
            if kind == "cases" && !new.contains_key("c1") { return Err(at("A test case needs a name.".into())); }
            run!(&mut *tx, "INSERT INTO sheet_rows (project_id, sheet, n, cells, author, app) VALUES ($1, $2, $3, $4, $5, $6)", p, sheet, next, Value::Object(new), &who.user, &by); next += 1; next - 1
        };
        out.push(json!({ "row": n }));
    }
    run!(&mut *tx, "UPDATE sheets SET next_row = $3, updated = now_ms() WHERE project_id = $1 AND number = $2", p, sheet, next);
    announce(&mut *tx, p, "sheets").await?; tx.commit().await?;
    crate::testing::wrote(app, p, who).await?;
    Ok(out)
}
pub async fn put_rows(State(app): St, who: Caller, Path((p, n)): Path<(String, String)>, Json(j): Json<Value>) -> Out { let sheet = own(&n)?; Ok(Json(json!({ "rows": write(&app, &who, &p, sheet, j["rows"].as_array().map_or(&[][..], |a| a)).await? }))) }
/// What a row was before, and for a test case every result it had.
pub async fn row(State(app): St, who: Caller, Path((p, sheet, n)): Path<(String, i32, i32)>) -> Out {
    enter(&app, &who, &p, Role::Read, "notes").await?;
    Ok(Json(json!({ "changes": rows!(&app.db, "SELECT to_jsonb(x) FROM (SELECT c.id, c.at, u.name author, c.app, c.was FROM sheet_changes c JOIN users u ON u.id = c.author WHERE c.project_id = $1 AND c.sheet = $2 AND c.n = $3 ORDER BY c.id DESC LIMIT 100) x", &p, sheet, n),
        "results": rows!(&app.db, "SELECT to_jsonb(x) FROM (SELECT c.run, c.result, c.detail, r.finished at, r.sha, CASE WHEN r.lane = '' THEN 'Main branch' ELSE r.lane END \"on\", u.name computer FROM case_results c JOIN test_runs r ON r.project_id = $1 AND r.number = c.run JOIN users u ON u.id = r.computer JOIN sheets s ON s.project_id = $1 AND s.number = $2 AND s.kind = 'cases' WHERE c.project_id = $1 AND c.n = $3 ORDER BY c.run DESC LIMIT 100) x", &p, sheet, n) })))
}
/// Rows are only deleted by a person. What they held stays in the history of the sheet.
pub async fn drop_row(State(app): St, who: Caller, Path((p, sheet, n)): Path<(String, i32, i32)>) -> Out {
    who.person()?; enter(&app, &who, &p, Role::Write, "notes").await?;
    let mut tx = app.db.begin().await?;
    let was: Option<Value> = sqlx::query_scalar("DELETE FROM sheet_rows WHERE project_id = $1 AND sheet = $2 AND n = $3 RETURNING cells").bind(&p).bind(sheet).bind(n).fetch_optional(&mut *tx).await?;
    let Some(was) = was else { return fail(404, "This row is gone already.") };
    run!(&mut *tx, "INSERT INTO sheet_changes (project_id, sheet, n, author, was) VALUES ($1, $2, $3, $4, $5)", &p, sheet, n, &who.user, was);
    run!(&mut *tx, "UPDATE sheets SET updated = now_ms() WHERE project_id = $1 AND number = $2", &p, sheet);
    announce(&mut *tx, &p, "sheets").await?; tx.commit().await?;
    Ok(Json(json!({ "ok": true })))
}

// ---- CSV, for Excel, LibreOffice and Google Sheets ----
fn said(c: &Value, v: &Value) -> String { match v { Value::Null => String::new(), Value::String(t) => t.clone(), Value::Bool(b) => if *b { "yes" } else { "no" }.into(), v if c["type"] == "date" => vault::day(v), v => v.to_string() } }
fn quote(t: &str) -> String {
    // A cell that starts like a formula would be run by a spreadsheet program.
    let t = if t.starts_with(['=', '+', '-', '@', '\t', '\r']) && t.parse::<f64>().is_err() { format!("'{t}") } else { t.to_string() };
    if t.contains(['"', ',', ';', '\n', '\r']) { format!("\"{}\"", t.replace('"', "\"\"")) } else { t }
}
pub async fn csv(State(app): St, who: Caller, Path((p, which)): Path<(String, String)>) -> Result<Response, Fail> {
    let v = read(&app, &who, &p, &which).await?; let name = slug(s(&v, "title"));
    Ok(([(header::CONTENT_TYPE, "text/csv; charset=utf-8".to_string()), (header::CONTENT_DISPOSITION, format!("attachment; filename=\"{name}.csv\""))], table(&v)).into_response())
}
/// A sheet as text for Excel and others.
pub fn table(v: &Value) -> String {
    let (cols, cases) = (v["columns"].as_array().unwrap(), v["kind"] == "cases");
    let mut lines = vec![(if cases { vec!["Number".to_string()] } else { vec![] }).into_iter().chain(cols.iter().map(|c| quote(s(c, "name")))).chain(if cases { vec!["Last result".to_string()] } else { vec![] }).collect::<Vec<_>>().join(",")];
    for r in v["rows"].as_array().unwrap() { lines.push((if cases { vec![format!("TC-{}", r["n"])] } else { vec![] }).into_iter().chain(cols.iter().map(|c| quote(&said(c, &r["cells"][s(c, "id")])))).chain(if cases { vec![s(&r["last"], "result").to_string()] } else { vec![] }).collect::<Vec<_>>().join(",")); }
    // The mark at the start tells Excel that this is UTF-8.
    format!("\u{feff}{}\r\n", lines.join("\r\n"))
}
/// Reads CSV with commas, semicolons or tabs, whichever the first line uses.
fn parse(text: &str) -> Vec<Vec<String>> {
    let text = text.trim_start_matches('\u{feff}'); let first = text.lines().next().unwrap_or("");
    let by = [',', ';', '\t'].into_iter().max_by_key(|c| first.matches(*c).count()).unwrap();
    let (mut out, mut row, mut cell, mut quoted) = (vec![], vec![], String::new(), false); let mut it = text.chars().peekable();
    while let Some(c) = it.next() {
        if quoted { if c == '"' { if it.peek() == Some(&'"') { cell.push('"'); it.next(); } else { quoted = false; } } else { cell.push(c); } continue; }
        match c { '"' if cell.is_empty() => quoted = true, c if c == by => row.push(std::mem::take(&mut cell)), '\r' => {} '\n' => { row.push(std::mem::take(&mut cell)); out.push(std::mem::take(&mut row)); } c => cell.push(c) }
    }
    if !cell.is_empty() || !row.is_empty() { row.push(cell); out.push(row); }
    out.retain(|r| r.iter().any(|c| !c.trim().is_empty())); out
}
/// A new sheet out of a CSV file, or more rows for one that is there.
pub async fn bring(State(app): St, who: Caller, Path(p): Path<String>, Json(j): Json<Value>) -> Out {
    let table = parse(j["csv"].as_str().unwrap_or("")); if table.len() < 2 { return bad("The file needs a first line with the names of the columns, and rows below it."); }
    if table.len() - 1 > ROWS as usize { return fail(413, format!("A sheet has at most {ROWS} rows.")); }
    let head: Vec<String> = table[0].iter().map(|h| h.trim().to_string()).collect();
    let (sheet, new) = match j["sheet"].as_i64() { Some(n) => (n as i32, false), None => (set(&app, &who, &p, None, &json!({ "title": j["title"], "about": j["about"], "columns": head.iter().enumerate().map(|(i, h)| json!({ "name": if h.is_empty() { format!("Column {}", i + 1) } else { h.clone() }, "type": if table.iter().skip(1).any(|r| r.get(i).is_some_and(|c| c.contains('\n') || c.len() > 120)) { "long" } else { "text" } })).collect::<Vec<_>>() })).await?, true) };
    let cols: Value = sqlx::query_scalar("SELECT columns FROM sheets WHERE project_id = $1 AND number = $2").bind(&p).bind(sheet).fetch_optional(&app.db).await?.ok_or(Fail(axum::http::StatusCode::NOT_FOUND, "There is no such sheet.".into()))?;
    let at = |i: usize| if new { cols.get(i).cloned() } else { cols.as_array().unwrap().iter().find(|c| s(c, "name").eq_ignore_ascii_case(head.get(i).map_or("", String::as_str))).cloned() };
    let left: Vec<&String> = if new { vec![] } else { head.iter().enumerate().filter(|(i, h)| at(*i).is_none() && !["number", "last result"].contains(&h.to_lowercase().as_str())).map(|x| x.1).collect() };
    let rows: Vec<Value> = table[1..].iter().map(|r| json!({ "cells": r.iter().enumerate().filter_map(|(i, v)| Some((s(&at(i)?, "id").to_string(), json!(v.strip_prefix('\'').filter(|x| x.starts_with(['=', '+', '-', '@'])).unwrap_or(v))))).collect::<Map<_, _>>() })).collect();
    let mut n = 0; for part in rows.chunks(1000) { match write(&app, &who, &p, sheet, part).await { Ok(v) => n += v.len(), Err(e) => { if new { run!(&app.db, "DELETE FROM sheets WHERE project_id = $1 AND number = $2", &p, sheet); } return Err(e); } } }
    Ok(Json(json!({ "number": sheet, "rows": n, "columns_not_found": left })))
}

// ---- test cases ----
/// Finds the case a test computer means: 3, "TC-3" or its name.
pub async fn case_of(tx: &mut sqlx::PgConnection, p: &str, said: &Value) -> Result<Option<(i32, String, String)>, Fail> {
    let t = match said { Value::Number(n) => n.to_string(), Value::String(t) => t.trim().to_string(), _ => return Ok(None) };
    let n: i32 = t.to_uppercase().trim_start_matches("TC-").split([' ', ':']).next().and_then(|n| n.parse().ok()).unwrap_or(-1);
    Ok(sqlx::query_as("SELECT r.n, coalesce(r.cells->>'c1', ''), coalesce(r.cells->>'c2', '') FROM sheet_rows r JOIN sheets s ON s.project_id = $1 AND s.number = r.sheet AND s.kind = 'cases' WHERE r.project_id = $1 AND (r.n = $2 OR lower(r.cells->>'c1') = lower($3)) ORDER BY r.n = $2 DESC LIMIT 1").bind(p).bind(n).bind(&t).fetch_optional(&mut *tx).await?)
}
/// Test cases, runs and sheets as pages of the vault.
pub async fn pages(app: &App, p: &str, name: impl Fn(&str) -> String) -> Result<BTreeMap<String, String>, Fail> {
    let (mut out, yaml) = (BTreeMap::new(), |v: &str| serde_json::to_string(v).unwrap());
    let all: Vec<(i32, String, String, String, Value)> = sqlx::query_as("SELECT number, title, about, kind, columns FROM sheets WHERE project_id = $1 ORDER BY number").bind(p).fetch_all(&app.db).await?;
    for (number, title, about, kind, cols) in &all {
        let rows: Vec<(i32, Value)> = sqlx::query_as("SELECT n, cells FROM sheet_rows WHERE project_id = $1 AND sheet = $2 ORDER BY n").bind(p).bind(number).fetch_all(&app.db).await?;
        let cols = cols.as_array().unwrap();
        if kind == "cases" {
            let results: Vec<(i32, i32, String, i64, String)> = sqlx::query_as("SELECT c.n, c.run, c.result, coalesce(r.finished, r.created), c.detail FROM case_results c JOIN test_runs r ON r.project_id = $1 AND r.number = c.run WHERE c.project_id = $1 ORDER BY c.run DESC").bind(p).fetch_all(&app.db).await?;
            for (n, cells) in rows {
                let mine: Vec<_> = results.iter().filter(|r| r.0 == n).collect(); let get = |id: &str| cells[id].as_str().unwrap_or("");
                let mut t = format!("---\ncounterpart: page\ncase: TC-{n}\narea: {}\npriority: {}\nresult: {}\ntested: {}\ntags: [test-case]\n---\n\n# TC-{n} {}\n", yaml(get("c2")), yaml(get("c5")), mine.first().map_or("not tested", |r| r.2.as_str()), mine.first().map_or("\"\"".into(), |r| vault::day(&json!(r.3))), get("c1"));
                for c in cols.iter().skip(1) { let v = said(c, &cells[s(c, "id")]); if !v.is_empty() && !["c2", "c5"].contains(&s(c, "id")) { t += &format!("\n## {}\n\n{v}\n", s(c, "name")); } }
                if !mine.is_empty() { t += &format!("\n## Results\n\n{}\n", mine.iter().take(50).map(|r| format!("- {}: {} in [[Run {}]]{}", vault::day(&json!(r.3)), r.2, r.1, if r.4.is_empty() { String::new() } else { format!(". {}", r.4.lines().next().unwrap_or("")) })).collect::<Vec<_>>().join("\n")); }
                out.insert(format!("Tests/Cases/{}.md", name(&format!("TC-{n} {}", get("c1")))), t);
            }
        } else {
            let line = |v: Vec<String>| format!("| {} |", v.iter().map(|x| x.replace('|', "\\|").replace('\n', "<br>")).collect::<Vec<_>>().join(" | "));
            out.insert(format!("Sheets/{}.md", name(title)), format!("---\ncounterpart: page\ntags: [sheet]\n---\n\n# {title}\n\n{about}\n\n{}\n{}\n{}\n", line(cols.iter().map(|c| s(c, "name").to_string()).collect()), line(cols.iter().map(|_| "---".to_string()).collect()), rows.iter().map(|(_, r)| line(cols.iter().map(|c| said(c, &r[s(c, "id")])).collect())).collect::<Vec<_>>().join("\n")));
        }
    }
    for r in rows!(&app.db, "SELECT jsonb_build_object('n', r.number, 'sha', left(r.sha, 7), 'lane', r.lane, 'passed', r.passed, 'failed', r.failed, 'blocked', r.blocked, 'summary', r.summary, 'at', r.finished, 'by', u.name, 'problems', (SELECT jsonb_agg(jsonb_build_object('title', q.title, 'detail', q.detail, 'area', q.area, 'blocked', q.blocked, 'solved', q.solved IS NOT NULL) ORDER BY q.place) FROM test_problems q WHERE q.project_id = $1 AND q.run = r.number)) FROM test_runs r JOIN users u ON u.id = r.computer WHERE r.project_id = $1 AND r.state = 'done' ORDER BY r.number DESC LIMIT 1000", p) {
        let result = if r["failed"].as_i64() > Some(0) { "failed" } else if r["blocked"].as_i64() > Some(0) { "blocked" } else { "passed" };
        let problems = r["problems"].as_array().into_iter().flatten().map(|q| format!("### {}\n\n{}{}{}", s(q, "title"), if q["solved"] == true { "Solved. " } else if q["blocked"] == true { "Could not be tested. " } else { "" }, if s(q, "area").is_empty() { String::new() } else { format!("Area: {}\n\n", s(q, "area")) }, s(q, "detail"))).collect::<Vec<_>>().join("\n\n");
        out.insert(format!("Tests/Runs/Run {}.md", r["n"]), format!("---\ncounterpart: page\nrun: {}\nresult: {result}\npassed: {}\nfailed: {}\nblocked: {}\ncommit: {}\nbranch: {}\nby: {}\ntested: {}\ntags: [test-run]\n---\n\n# Run {}\n\n{}\n{}", r["n"], r["passed"], r["failed"], r["blocked"], yaml(s(&r, "sha")), yaml(if s(&r, "lane").is_empty() { "main" } else { s(&r, "lane") }), yaml(s(&r, "by")), vault::day(&r["at"]), r["n"], s(&r, "summary"), if problems.is_empty() { String::new() } else { format!("\n## Problems\n\n{problems}\n") }));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cells_take_the_form_of_their_column_and_say_what_is_wrong() {
        let cols = columns(&json!(["Name", { "name": "Count", "type": "number" }, { "name": "Level", "type": "choice", "options": ["High", "Low"] }, { "name": "Done", "type": "check" }, { "name": "Day", "type": "date" }]), &json!([])).unwrap();
        let c = cells(&cols, &json!({ "name": " Pay ", "COUNT": "1,5", "level": "high", "Done": "yes", "Day": "2026-1-5" })).unwrap();
        assert_eq!(Value::Object(c), json!({ "c1": "Pay", "c2": 1.5, "c3": "High", "c4": true, "c5": "2026-01-05" }));
        assert!(cells(&cols, &json!({ "Level": "Medium" })).unwrap_err().contains("High, Low")); assert!(cells(&cols, &json!({ "Nam": "x" })).unwrap_err().contains("The columns are"));
        assert!(cells(&cols, &json!({ "Count": "many" })).is_err()); assert!(cells(&cols, &json!({ "Day": "tomorrow" })).is_err());
        // A new name keeps the id, a new column gets one that was never used.
        let after = columns(&json!([{ "id": "c1", "name": "Title" }, { "name": "Count", "type": "number" }, "Extra"]), &cols).unwrap();
        assert_eq!(after.as_array().unwrap().iter().map(|c| s(c, "id")).collect::<Vec<_>>(), ["c1", "c2", "c6"]);
        assert!(columns(&json!(["A", "a"]), &json!([])).is_err());
    }
    #[test]
    fn csv_comes_back_as_it_was_and_never_as_a_formula() {
        assert_eq!(parse("\u{feff}a;b\r\n\"x;\"\"1\"\"\";\"two\nlines\"\n;\n"), vec![vec!["a", "b"], vec!["x;\"1\"", "two\nlines"]]);
        assert_eq!(quote("=HYPERLINK(1)"), "'=HYPERLINK(1)"); assert_eq!(quote("-5"), "-5"); assert_eq!(quote("a \"b\", c"), "\"a \"\"b\"\", c\"");
    }
}
