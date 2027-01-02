//! Keeps the search index of each project in memory. It is made from the database when somebody asks, so it can never disagree with it or need a backup.
use crate::{base::*, code, meaning::{Doc, Hit, Index}};
use std::{collections::HashMap, sync::{Arc, LazyLock, Mutex}, time::Instant};

/// Memory is what people write: notes, requests, problems, sheets, and texts in the repository. Code is what the code itself offers.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub enum Of { Memory, Code }
struct Kept { stamp: String, index: Arc<Index>, took: u128, used: Instant, renewing: bool }
type Key = (String, Of);
static KEPT: LazyLock<Mutex<HashMap<Key, Kept>>> = LazyLock::new(Default::default);
/// One build at a time for each project, however many ask.
static BUSY: LazyLock<Mutex<HashMap<Key, Arc<tokio::sync::Mutex<()>>>>> = LazyLock::new(Default::default);
/// Passages in memory for all projects together, about 1 KB each.
const ROOM: usize = 100_000;

/// Changes whenever something that is searched does. One short query.
pub async fn stamp(db: &sqlx::PgPool, p: &str, of: Of) -> Result<String, Fail> {
    let sql = match of {
        Of::Code => "SELECT coalesce(head, 0)::text FROM projects WHERE id = $1",
        Of::Memory => "SELECT concat_ws(' ', p.head, (SELECT concat(count(*), '.', sum(edition), '.', max(updated), '.', count(*) FILTER (WHERE state = 'accepted'), '.', count(*) FILTER (WHERE state = 'retired')) FROM notes WHERE project_id = $1), (SELECT concat(count(*), '.', max(updated)) FROM requests WHERE project_id = $1), p.next_run, (SELECT concat(count(*), '.', sum(edition), '.', max(updated)) FROM sheet_rows WHERE project_id = $1), (SELECT max(updated) FROM sheets WHERE project_id = $1)) FROM projects p WHERE p.id = $1",
    };
    Ok(sqlx::query_scalar::<_, String>(sql).bind(p).fetch_optional(db).await?.unwrap_or_default())
}
async fn read(db: &sqlx::PgPool, p: &str, of: Of) -> Result<Vec<Doc>, Fail> {
    if of == Of::Code {
        let all: Vec<(String, String, String, i32, String)> = sqlx::query_as("SELECT kind, name, path, line, snippet FROM symbols WHERE project_id = $1 AND kind <> 'env' ORDER BY path, line LIMIT 20000").bind(p).fetch_all(db).await?;
        return Ok(all.into_iter().map(|(kind, name, path, line, text)| Doc { id: path.clone(), title: name, kind, text: format!("{path}\n{text}"), line, whole: true, ..Doc::default() }).collect());
    }
    let mut out: Vec<Doc> = sqlx::query_as::<_, (i32, String, String, String, String, Vec<String>, Vec<String>, String)>("SELECT number, kind, state, title, body, tags, aliases, folder FROM notes WHERE project_id = $1 ORDER BY number LIMIT 20000").bind(p).fetch_all(db).await?.into_iter()
        .map(|(n, kind, state, title, body, tags, aliases, folder)| { let more = [tags.join(" "), aliases.join(" "), folder.replace(['/', '.'], " ")].join(" "); let text = if more.trim().is_empty() { body } else { format!("{body}\n\n{UNSEEN}{}", more.trim()) }; Doc { id: format!("n:{n}"), kind, state, title, text, line: 1, ..Doc::default() } }).collect();
    out.extend(sqlx::query_as::<_, (i32, String, String, String)>("SELECT number, title, left(need, 6000), state FROM requests WHERE project_id = $1 ORDER BY number DESC LIMIT 5000").bind(p).fetch_all(db).await?.into_iter().map(|(n, title, text, state)| Doc { id: format!("r:{n}"), kind: "request".into(), title, text, state, line: 1, ..Doc::default() }));
    out.extend(sqlx::query_as::<_, (i32, String, String, String)>("SELECT DISTINCT ON (q.key) q.run, q.title, left(q.detail, 3000), q.area FROM test_problems q WHERE q.project_id = $1 ORDER BY q.key, q.run DESC LIMIT 2000").bind(p).fetch_all(db).await?.into_iter().map(|(n, title, text, area)| Doc { id: format!("t:{n}"), kind: "problem".into(), title, text: format!("{text}\n{area}"), line: 1, whole: true, ..Doc::default() }));
    out.extend(sqlx::query_as::<_, (i32, i32, String, String, String, bool)>("SELECT r.sheet, r.n, s.title, coalesce(r.cells->>(s.columns->0->>'id'), ''), (SELECT string_agg(left(v.value, 1500), E'\\n') FROM jsonb_each_text(r.cells) v), s.kind = 'cases' FROM sheet_rows r JOIN sheets s ON s.project_id = $1 AND s.number = r.sheet WHERE r.project_id = $1 ORDER BY r.updated DESC LIMIT 20000").bind(p).fetch_all(db).await?.into_iter()
        .map(|(s, n, sheet, name, text, case)| Doc { id: format!("s:{s}.{n}"), kind: if case { "case" } else { "row" }.into(), title: if case { format!("TC-{n} {name}") } else if name.is_empty() { format!("{sheet}, row {n}") } else { name }, text: format!("{text}\n{sheet}"), line: 1, whole: true, ..Doc::default() }));
    // What stands in the repository as text: a readme, a guide, a change log.
    let texts: Vec<(String, Vec<u8>)> = sqlx::query_as("SELECT t.path, t.hash FROM tree t JOIN blobs b ON b.project_id = $1 AND b.hash = t.hash WHERE t.project_id = $1 AND t.path ~* '\\.(md|mdx|txt|rst|adoc)$' AND b.size < 200000 ORDER BY length(t.path) LIMIT 300").bind(p).fetch_all(db).await?;
    for (path, h) in texts { let Ok(b) = code::read_blob(db, p, h).await else { continue }; out.push(Doc { id: format!("f:{path}"), kind: "file".into(), title: path, text: String::from_utf8_lossy(&b).into_owned(), line: 1, ..Doc::default() }); }
    Ok(out)
}
async fn renew(db: &sqlx::PgPool, p: &str, of: Of, now: String) -> Result<Arc<Index>, Fail> {
    let (docs, began) = (read(db, p, of).await?, Instant::now());
    let index = Arc::new(tokio::task::spawn_blocking(move || Index::build(docs)).await.map_err(|_| Fail(500.try_into().unwrap(), "The search could not be prepared.".into()))?);
    let mut kept = KEPT.lock().unwrap();
    kept.insert((p.into(), of), Kept { stamp: now, index: index.clone(), took: began.elapsed().as_millis(), used: Instant::now(), renewing: false });
    while kept.len() > 1 && kept.values().map(|k| k.index.passages()).sum::<usize>() > ROOM { let Some(old) = kept.iter().min_by_key(|k| k.1.used).map(|k| k.0.clone()) else { break }; kept.remove(&old); }
    Ok(index)
}
/// The index as it is now. In a very large project the last one answers while the new one is made, so nobody waits.
pub async fn index(db: &sqlx::PgPool, p: &str, of: Of) -> Result<Arc<Index>, Fail> {
    let (key, now) = ((p.to_string(), of), stamp(db, p, of).await?);
    let ready = |slow: bool| { let mut kept = KEPT.lock().unwrap(); let k = kept.get_mut(&key)?; k.used = Instant::now(); if k.stamp == now { return Some(k.index.clone()); } if !slow || k.took < 400 { return None; }
        if !std::mem::replace(&mut k.renewing, true) { let (db, key, now) = (db.clone(), key.clone(), now.clone()); tokio::spawn(async move { if renew(&db, &key.0, key.1, now).await.is_err() { if let Some(k) = KEPT.lock().unwrap().get_mut(&key) { k.renewing = false; } } }); }
        Some(k.index.clone()) };
    if let Some(i) = ready(true) { return Ok(i); }
    let turn = { let mut b = BUSY.lock().unwrap(); if b.len() > 1000 { b.retain(|_, l| Arc::strong_count(l) > 1); } b.entry(key.clone()).or_default().clone() };
    let _turn = turn.lock().await;
    if let Some(i) = ready(false) { return Ok(i); }
    renew(db, p, of, now).await
}
/// What answers a question, best first. `may` keeps out what the caller has no permission for.
pub async fn ask(db: &sqlx::PgPool, p: &str, of: Of, question: &str, most: usize, may: impl Fn(&Doc) -> bool + Send + 'static) -> Result<Vec<(Doc, Hit)>, Fail> {
    let (index, question) = (index(db, p, of).await?, question.to_string());
    tokio::task::spawn_blocking(move || index.search(&question, most, may).into_iter().map(|h| { let d = &index.docs[h.doc]; (Doc { text: String::new(), ..d.clone() }, h) }).collect()).await.map_err(|_| Fail(500.try_into().unwrap(), "The search stopped.".into()))
}
/// The part of a passage that says most about the question, for one line on a screen.
/// Stands before words that are searched but are not part of the text: tags, other names, the folder.
pub const UNSEEN: char = '\u{1}';
pub fn glimpse(h: &Hit, question: &str) -> String {
    let want: std::collections::HashSet<String> = crate::meaning::terms(question).into_iter().collect();
    let line = h.passage.lines().map(|l| l.trim().trim_start_matches(['#', '-', '*', '>', ' '])).filter(|l| !l.is_empty() && !l.starts_with("```") && !l.starts_with(UNSEEN)).max_by_key(|l| (crate::meaning::terms(l).iter().filter(|w| want.contains(*w)).count(), std::cmp::Reverse(l.len().max(60)))).unwrap_or("");
    let short: String = line.chars().take(180).collect(); let short = if short.len() < line.len() { format!("{short}…") } else { short };
    if h.head.is_empty() { short } else { format!("{}: {short}", h.head.rsplit(" > ").next().unwrap_or("")) }
}
