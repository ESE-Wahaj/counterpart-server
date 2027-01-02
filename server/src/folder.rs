//! The vault as a real folder, for the desktop app: written when something changes in Counterpart, read when somebody saves a file in it.
//! Only the server that runs inside the app on this computer does this, and only below the one folder the app gave it.
use crate::{base::*, brought::{self, Files, Way}, code, notes, run, vault};
use axum::{Json, extract::{Path as At, State}};
use serde_json::{Value, json};
use std::{collections::{BTreeMap, HashMap, HashSet}, fs, path::{Path, PathBuf}, sync::LazyLock, time::{Duration, SystemTime}};

/// Where vaults may be. Empty on every server that is not somebody's own app.
static HOME: LazyLock<Option<PathBuf>> = LazyLock::new(|| std::env::var("VAULT_HOME").ok().filter(|v| !v.is_empty()).map(PathBuf::from));
/// How long a file must rest before it is read. Editors save many times while somebody types.
static REST: LazyLock<Duration> = LazyLock::new(|| Duration::from_millis(std::env::var("VAULT_REST_MS").ok().and_then(|v| v.parse().ok()).unwrap_or(5000)));
const LIST: &str = ".counterpart/vault.json";
/// What was written or read last, by path: its content, and for a note which one and which edition.
#[derive(Clone, Default, PartialEq)]
struct Line { sha: String, mark: Option<(i32, i32)>, /* The person's text could not be taken over, so it is not written over either. */ theirs: bool }
type List = BTreeMap<String, Line>;
type Seen = HashMap<String, (SystemTime, u64, String)>;

fn load(dir: &Path, p: &str) -> Option<List> {
    let v: Value = serde_json::from_slice(&fs::read(dir.join(LIST)).ok()?).ok()?; if v["project"] != p { return None; }
    Some(v["files"].as_object()?.iter().map(|(f, l)| (f.clone(), Line { sha: l[0].as_str().unwrap_or("").into(), mark: l[1].as_i64().zip(l[2].as_i64()).map(|(a, b)| (a as i32, b as i32)), theirs: l[3] == true })).collect())
}
fn write(at: &Path, data: &[u8]) -> std::io::Result<()> { if let Some(d) = at.parent() { fs::create_dir_all(d)?; } let part = at.with_file_name(format!(".{}.part", &new_id()[..8])); fs::write(&part, data)?; fs::rename(&part, at).inspect_err(|_| { let _ = fs::remove_file(&part); }) }
fn save(dir: &Path, p: &str, l: &List) -> std::io::Result<()> { write(&dir.join(LIST), json!({ "project": p, "files": l.iter().map(|(f, l)| (f.clone(), json!([l.sha, l.mark.map(|m| m.0), l.mark.map(|m| m.1), l.theirs]))).collect::<serde_json::Map<_, _>>() }).to_string().as_bytes()) }
/// Every file of the vault. Links to other places are not followed, so nothing outside is ever read or written.
fn walk(dir: &Path, inside: &str, out: &mut Vec<(String, SystemTime, u64)>) -> std::io::Result<()> {
    for e in fs::read_dir(dir)? {
        let e = e?; let Ok(name) = e.file_name().into_string() else { continue }; if name.starts_with('.') { continue; }
        let kind = e.file_type()?; let rel = if inside.is_empty() { name } else { format!("{inside}/{name}") };
        if kind.is_dir() { walk(&e.path(), &rel, out)?; } else if kind.is_file() && let Ok(m) = e.metadata() { out.push((rel, m.modified().unwrap_or(SystemTime::UNIX_EPOCH), m.len())); }
        if out.len() > 60_000 { return Err(std::io::Error::other("There are more than 60,000 files in this folder.")); }
    }
    Ok(())
}
/// No part of the way may be a link that leads out of the vault.
fn straight(dir: &Path, rel: &str) -> bool { let mut at = dir.to_path_buf(); rel.split('/').all(|x| { at.push(x); fs::symlink_metadata(&at).map_or(true, |m| !m.file_type().is_symlink()) }) }

/// One round: read what a person changed, then write what is new here. Answers whether something still has to rest.
async fn round(app: &App, p: &str, user: &str, dir: &Path, seen: &mut Seen, due: bool) -> Result<(bool, Option<Value>), Fail> {
    let trouble = |e: std::io::Error| Fail(500.try_into().unwrap(), format!("The folder could not be used: {e}"));
    let mut list = load(dir, p).ok_or(Fail(409.try_into().unwrap(), "The folder was removed or belongs to another project, so it is no longer kept up to date.".into()))?; let before = list.clone();
    let mut now = vec![]; walk(dir, "", &mut now).map_err(trouble)?;
    let (mut resting, mut news) = (false, Files::new());
    for (f, at, size) in &now {
        let sum = match seen.get(f) { Some((a, s, sum)) if a == at && s == size => sum.clone(), _ => { let Ok(d) = fs::read(dir.join(f)) else { resting = true; continue }; let sum = sha(&d); seen.insert(f.clone(), (*at, *size, sum.clone())); sum } };
        if list.get(f).is_some_and(|l| l.sha == sum) { continue; }
        if at.elapsed().is_ok_and(|e| e < *REST) { resting = true; continue; }
        if let Ok(d) = fs::read(dir.join(f)) { news.insert(f.clone(), d); }
    }
    seen.retain(|f, _| now.iter().any(|n| n.0 == *f));
    let mut said = None;
    if !news.is_empty() {
        let name: String = sqlx::query_scalar("SELECT name FROM users WHERE id = $1").bind(user).fetch_one(&app.db).await?;
        let who = Caller { user: user.into(), name, person: false, session: notes::FOLDER.into(), token: None };
        let sums: HashMap<String, String> = news.iter().map(|(f, d)| (f.clone(), sha(d))).collect();
        let marks = list.iter().filter_map(|(f, l)| Some((f.clone(), l.mark?))).collect();
        let r = brought::take(app, &who, p, news, Way { dry: false, follows: true, all: Some(now.iter().map(|n| n.0.clone()).collect()), marks }).await?;
        let refused: HashSet<&str> = r["skipped"].as_array().into_iter().flatten().filter_map(|s| s["file"].as_str()).collect();
        for (f, sum) in sums { let mark = r["marks"][&f].as_array().map(|m| (m[0].as_i64().unwrap_or(0) as i32, m[1].as_i64().unwrap_or(0) as i32)); list.insert(f.clone(), Line { sha: sum, mark, theirs: refused.contains(f.as_str()) }); }
        said = Some(r);
    }
    if due || said.is_some() || !dir.join("Home.md").exists() {
        let mut want: Vec<(String, Option<String>, Vec<u8>)> = vault::files(app, p).await?.into_iter().map(|(f, t)| (f, None, t.into_bytes())).collect();
        let texts: HashSet<String> = want.iter().map(|w| w.0.to_lowercase()).collect();
        for (f, h) in sqlx::query_as::<_, (String, Vec<u8>)>("SELECT path, hash FROM attachments WHERE project_id = $1").bind(p).fetch_all(&app.db).await? { if !texts.contains(&f.to_lowercase()) { want.push((f, Some(hex(&h)), h)); } }
        let names: HashSet<String> = want.iter().map(|w| w.0.clone()).collect();
        let on_disk = |f: &str| fs::read(dir.join(f)).ok().map(|d| sha(&d));
        // A note that got another name or place leaves nothing behind, as long as nobody changed the old file.
        for (f, l) in list.clone() { if names.contains(&f) || l.theirs { continue; } let is = on_disk(&f); if is.as_ref() == Some(&l.sha) && straight(dir, &f) { let _ = fs::remove_file(dir.join(&f)); let mut d = PathBuf::from(&f); while d.pop() && !d.as_os_str().is_empty() { if fs::remove_dir(dir.join(&d)).is_err() { break; } } } if is.is_none() || is.as_ref() == Some(&l.sha) { list.remove(&f); seen.remove(&f); } }
        for (f, held, data) in want {
            if !code::shareable(&f) || !straight(dir, &f) { continue; }
            let sum = held.clone().unwrap_or_else(|| sha(&data)); let old = list.get(&f);
            if old.is_some_and(|l| l.theirs) { continue; }
            let is = on_disk(&f); if is.as_ref() == Some(&sum) { list.insert(f, Line { sha: sum, mark: mark(&data), theirs: false }); continue; }
            // Somebody is writing in it right now. The next round reads it first.
            if is.is_some() && is.as_ref() != old.map(|l| &l.sha) { resting = true; continue; }
            // Just saved by a person: the text is the same, only our lines at the top are older. That can wait until they stop typing.
            if is.is_some() && old.and_then(|l| l.mark).is_some() && fs::metadata(dir.join(&f)).and_then(|m| m.modified()).is_ok_and(|m| m.elapsed().is_ok_and(|e| e < *REST * 4)) && before.get(&f).map(|l| &l.sha) != old.map(|l| &l.sha) { resting = true; continue; }
            let data = if held.is_some() { code::read_blob(&app.db, p, data).await? } else { data };
            if write(&dir.join(&f), &data).is_err() { resting = true; continue; } // open in a program that locks it
            list.insert(f, Line { sha: sum, mark: mark(&data), theirs: false });
        }
        for (f, t) in vault::starters() { if !dir.join(".obsidian").join(f.rsplit('/').next().unwrap()).exists() && before.is_empty() { let _ = write(&dir.join(f), t.as_bytes()); } }
    }
    if list != before { save(dir, p, &list).map_err(trouble)?; }
    Ok((resting, said))
}
fn mark(data: &[u8]) -> Option<(i32, i32)> { let head = std::str::from_utf8(&data[..data.len().min(3000)]).unwrap_or_default(); let l = head.lines().find_map(|l| l.strip_prefix("counterpart: \""))?; let (n, e) = l.trim_end_matches('"').split_once('/')?.1.split_once('@')?; Some((n.parse().ok()?, e.parse().ok()?)) }

/// Keeps every folder up to date for as long as the app runs.
pub async fn keep(app: App) {
    if HOME.is_none() { return; }
    let (mut seen, mut last): (HashMap<String, Seen>, HashMap<String, String>) = Default::default();
    loop {
        tokio::time::sleep(Duration::from_millis(1500)).await;
        let Ok(all) = sqlx::query_as::<_, (String, String, String)>("SELECT project_id, user_id, path FROM vault_folders").fetch_all(&app.db).await else { continue };
        seen.retain(|p, _| all.iter().any(|a| a.0 == *p)); last.retain(|p, _| all.iter().any(|a| a.0 == *p));
        for (p, user, path) in all {
            let stamp = crate::recall::stamp(&app.db, &p, crate::recall::Of::Memory).await.unwrap_or_default(); let due = last.get(&p) != Some(&stamp);
            match round(&app, &p, &user, Path::new(&path), seen.entry(p.clone()).or_default(), due).await {
                Ok((resting, r)) => {
                    if resting { last.remove(&p); } else { last.insert(p.clone(), stamp); }
                    let words = r.map(|r| { let n = |k: &str| r[k].as_array().map_or(0, Vec::len); [(n("added"), "new"), (n("changed") + n("put_together"), "changed"), (n("both_kept"), "kept twice, because two people changed the same lines"), (n("files"), "files"), (n("skipped"), "not taken over")].iter().filter(|x| x.0 > 0).map(|(n, w)| format!("{n} {w}")).chain(r["skipped"].as_array().into_iter().flatten().take(3).map(|s| format!("{}: {}", s["file"].as_str().unwrap_or(""), s["why"].as_str().unwrap_or("")))).collect::<Vec<_>>().join(". ") }).filter(|w| !w.is_empty());
                    let _ = sqlx::query("UPDATE vault_folders SET at = CASE WHEN $3 OR $2 IS NOT NULL THEN now_ms() ELSE at END, said = coalesce($2, said) WHERE project_id = $1").bind(&p).bind(words).bind(due).execute(&app.db).await;
                }
                Err(e) => { let _ = sqlx::query("UPDATE vault_folders SET said = $2 WHERE project_id = $1").bind(&p).bind(&e.1).execute(&app.db).await; tokio::time::sleep(Duration::from_secs(5)).await; }
            }
        }
    }
}
pub async fn show(State(app): St, who: Caller, At(p): At<String>) -> Out {
    who.person()?; enter(&app, &who, &p, Role::Read, "").await?;
    let row: Option<(String, Option<i64>, String)> = if HOME.is_some() { sqlx::query_as("SELECT path, at, said FROM vault_folders WHERE project_id = $1").bind(&p).fetch_optional(&app.db).await? } else { None };
    Ok(Json(json!({ "can": HOME.is_some(), "path": row.as_ref().map(|r| &r.0), "at": row.as_ref().and_then(|r| r.1), "said": row.as_ref().map(|r| &r.2) })))
}
/// Switches the folder on or off. Off leaves the files where they are.
pub async fn set(State(app): St, who: Caller, At(p): At<String>, Json(j): Json<Value>) -> Out {
    who.person()?; enter(&app, &who, &p, Role::Write, "").await?;
    let Some(home) = HOME.as_ref() else { return fail(409, "Only the Counterpart app on your own computer can keep a folder. Elsewhere use: counterpart vault sync <folder>") };
    if j["on"] == false { run!(&app.db, "DELETE FROM vault_folders WHERE project_id = $1", &p); return show(State(app), who, At(p)).await; }
    if sqlx::query_scalar::<_, bool>("SELECT EXISTS (SELECT 1 FROM vault_folders WHERE project_id = $1)").bind(&p).fetch_one(&app.db).await? { return show(State(app), who, At(p)).await; }
    let (team, name): (String, String) = sqlx::query_as("SELECT o.name, p.name FROM projects p JOIN orgs o ON o.id = p.org_id WHERE p.id = $1").bind(&p).fetch_one(&app.db).await?;
    let base = home.join(vault::file_name(&team)); let mut dir = base.join(vault::file_name(&name)); let mut n = 2;
    // Never into a folder that holds something else.
    while dir.exists() && load(&dir, &p).is_none() && fs::read_dir(&dir).map_or(true, |mut d| d.next().is_some()) { dir = base.join(format!("{} ({n})", vault::file_name(&name))); n += 1; if n > 50 { return fail(409, "There is no free folder with this name."); } }
    let trouble = |e: std::io::Error| Fail(500.try_into().unwrap(), format!("The folder could not be made: {e}"));
    fs::create_dir_all(&dir).map_err(trouble)?; if load(&dir, &p).is_none() { save(&dir, &p, &List::new()).map_err(trouble)?; }
    run!(&app.db, "INSERT INTO vault_folders (project_id, user_id, path) VALUES ($1, $2, $3) ON CONFLICT (project_id) DO NOTHING", &p, &who.user, dir.to_string_lossy());
    // The first time everything is there when the answer comes, so the folder can be opened at once.
    let end = std::time::Instant::now() + Duration::from_secs(40);
    while std::time::Instant::now() < end { if sqlx::query_scalar::<_, Option<i64>>("SELECT at FROM vault_folders WHERE project_id = $1").bind(&p).fetch_optional(&app.db).await?.flatten().is_some() { break; } tokio::time::sleep(Duration::from_millis(200)).await; }
    show(State(app), who, At(p)).await
}
