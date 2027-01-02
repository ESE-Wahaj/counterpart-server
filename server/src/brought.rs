//! What comes in: an Obsidian vault, or changes made in a vault that Counterpart wrote. Folders, properties, other names, links and pictures stay as they were.
//! Nothing is ever deleted or silently replaced. A file knows its note and the edition it came from, so two changes are put together, and if that fails both are kept.
use crate::{base::*, code, notes, run, vault};
use axum::{Json, body::Bytes, extract::{Path, Query, State}, http::{HeaderMap, header}};
use regex::Regex;
use serde_json::{Value, json};
use std::{collections::{BTreeMap, HashMap, HashSet}, io::Read, sync::LazyLock};

pub type Files = BTreeMap<String, Vec<u8>>;
const NOTES: usize = 5000;
const EACH: usize = 20_000_000;
const ALL: usize = 150_000_000;
/// What Obsidian shows beside notes.
const SHOWN: &str = " avif bmp gif jpeg jpg png svg webp flac m4a mp3 ogg wav webm 3gp mkv mov mp4 ogv pdf base canvas ";
/// Properties we write. In a vault from somewhere else they are the person's own and stay.
const OWN: [&str; 6] = ["state", "by", "created", "updated", "counterpart", "title"];

/// The properties at the top of a note: each name with its lines, as they were written.
pub fn properties(front: &str) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = vec![];
    for l in front.lines() {
        let name = l.split_once(':').map(|x| x.0.trim_matches(['"', '\''])).filter(|k| !k.is_empty() && !l.starts_with([' ', '\t', '-', '#']));
        match (name, out.last_mut()) { (Some(k), _) => out.push((k.to_string(), l.to_string())), (None, Some(o)) => { o.1.push('\n'); o.1 += l; } (None, None) => {} }
    }
    out
}
fn plain(v: &str) -> String { let v = v.trim(); if v.starts_with('"') { serde_json::from_str(v).unwrap_or_else(|_| v.trim_matches('"').to_string()) } else if let Some(x) = v.strip_prefix('\'').and_then(|x| x.strip_suffix('\'')) { x.replace("''", "'") } else { v.to_string() } }
/// A list in any of the ways YAML allows for simple words.
fn listed(raw: &str) -> Vec<String> {
    let first = raw.lines().next().unwrap_or("").split_once(':').map_or("", |x| x.1).trim();
    if first.starts_with('[') { if let Ok(v) = serde_json::from_str::<Vec<String>>(first) { return v; } return first.trim_matches(['[', ']']).split(',').map(plain).filter(|x| !x.is_empty()).collect(); }
    if !first.is_empty() { return first.split(',').map(plain).filter(|x| !x.is_empty()).collect(); }
    raw.lines().skip(1).filter_map(|l| l.trim().strip_prefix('-')).map(plain).filter(|x| !x.is_empty()).collect()
}
struct Page { path: String, stem: String, dir: String, title: String, kind: Option<String>, tags: Vec<String>, aliases: Vec<String>, front: String, body: String, from: Option<(String, i32, i32)>, ours: bool }
fn page(path: &str, text: &str) -> Page {
    let text = text.trim_start_matches('\u{feff}').replace("\r\n", "\n");
    let (front, body) = match text.strip_prefix("---\n").and_then(|t| if t.starts_with("---") { Some(("", &t[3..])) } else { t.find("\n---").filter(|i| t[i + 4..].is_empty() || t[i + 4..].starts_with('\n')).map(|i| (&t[..i], &t[i + 4..])) }) { Some((f, b)) => (f.to_string(), b.to_string()), None => (String::new(), text.clone()) };
    let props = properties(&front); let get = |k: &str| props.iter().find(|x| x.0.eq_ignore_ascii_case(k)).map(|x| x.1.as_str()); let one = |k: &str| get(k).and_then(|r| r.split_once(':')).map(|x| plain(x.1)).unwrap_or_default();
    static FROM: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^([0-9a-f]{1,8})/(\d{1,9})@(\d{1,9})$").unwrap());
    let mark = one("counterpart"); let from = FROM.captures(&mark).map(|c| (c[1].to_string(), c[2].parse().unwrap_or(0), c[3].parse().unwrap_or(0)));
    let (dir, name) = path.rsplit_once('/').unwrap_or(("", path)); let stem = name[..name.len() - 3].to_string();
    let tags: Vec<String> = get("tags").or(get("tag")).map(listed).unwrap_or_default(); let old = !front.is_empty() && from.is_none() && tags.iter().any(|t| t == "request" || t == "code") && (get("request").is_some() || get("goal").is_some() || get("file").is_some());
    let known = |k: &str| ["note", "decision", "handoff"].contains(&k); let kind = Some(one("kind")).filter(|k| known(k));
    // Written by an earlier Counterpart, before files said which note they are.
    let was_ours = from.is_some() || (kind.is_some() && get("state").is_some() && get("by").is_some() && get("title").is_some());
    let said = one("title"); let title = if !said.is_empty() && (was_ours || from.is_some()) && (vault::file_name(&said) == stem || stem.starts_with(&format!("{} (", vault::file_name(&said)))) { said } else { stem.clone() };
    let keep: Vec<&str> = props.iter().filter(|(k, _)| { let k = k.to_lowercase(); !["tags", "tag", "aliases", "alias", "counterpart"].contains(&k.as_str()) && !(k == "kind" && kind.is_some()) && !(was_ours && OWN.contains(&k.as_str())) }).map(|x| x.1.as_str()).collect();
    let is_page = mark == "page" || old;
    Page { path: path.into(), stem, dir: dir.into(), tags: tags.into_iter().filter(|t| !(was_ours && known(t))).collect(), aliases: get("aliases").or(get("alias")).map(listed).unwrap_or_default().into_iter().filter(|a| !(was_ours && *a == title)).collect(), title, kind, front: keep.join("\n"), body: body.trim_matches('\n').trim_end().to_string(), from, ours: is_page }
}
fn code_free(text: &str, f: impl Fn(&str) -> String) -> String { let mut fence = false; text.split('\n').map(|l| { if l.trim_start().starts_with("```") { fence = !fence; return l.to_string(); } if fence { l.to_string() } else { f(l) } }).collect::<Vec<_>>().join("\n") }
fn unescape(t: &str) -> String { let b = t.as_bytes(); let (mut out, mut i) = (vec![], 0); while i < b.len() { if b[i] == b'%' && i + 2 < b.len() && let Ok(x) = u8::from_str_radix(&t.get(i + 1..i + 3).unwrap_or("zz"), 16) { out.push(x); i += 3; } else { out.push(b[i]); i += 1; } } String::from_utf8(out).unwrap_or_else(|_| t.into()) }

/// One name for the path of a vault that came as a zip with everything in one folder.
fn unwrapped(files: Files) -> Files {
    let first = files.keys().next().and_then(|f| f.split_once('/')).map(|x| format!("{}/", x.0)); let Some(top) = first else { return files };
    // Only when that folder is the vault itself, not a folder inside one.
    if files.keys().all(|f| f.starts_with(&top)) && !["Notes/", "Decisions/", "Handoffs/"].contains(&top.as_str()) { files.into_iter().map(|(f, d)| (f[top.len()..].to_string(), d)).collect() } else { files }
}
pub struct Way { pub dry: bool, /* The files come from a vault that follows this project, so a newer picture takes the place of the old one. */ pub follows: bool, /* Every path in the vault, when only what changed is sent. */ pub all: Option<HashSet<String>>, /* Which note and edition a file was when it was last written or read. It is newer than what the file says itself. */ pub marks: HashMap<String, (i32, i32)> }

struct Had { number: i32, edition: i32, title: String, body: String, folder: String, front: String, tags: Vec<String>, aliases: Vec<String>, kind: String, state: String }
/// Brings files in. The answer says of each what became of it.
pub async fn take(app: &App, who: &Caller, p: &str, files: Files, way: Way) -> Result<Value, Fail> {
    let room = enter(app, who, p, Role::Write, "notes").await?;
    let db = &app.db; let mine = &p[..p.len().min(8)];
    let (mut skipped, mut added, mut changed, mut together, mut both, mut kept, mut waiting, mut brought, mut same) = (Vec::<Value>::new(), vec![], vec![], vec![], vec![], vec![], vec![], vec![], 0);
    let mut skip = |f: &str, why: &str| if skipped.len() < 500 { skipped.push(json!({ "file": f, "why": why })) };
    let (mut pages, mut held): (Vec<Page>, Vec<(String, Vec<u8>)>) = (vec![], vec![]);
    let made: HashSet<String> = vault::OURS.iter().map(|f| f.to_lowercase()).collect(); let own_vault = files.contains_key("Home.md") && files.contains_key("Promises.md");
    let everything: HashSet<String> = way.all.clone().unwrap_or_else(|| files.keys().cloned().collect());
    for (f, data) in files {
        // Settings, the bin and hidden folders are the person's own.
        if f.split('/').any(|x| x.starts_with('.')) { continue; }
        if !code::shareable(&f) { skip(&f, "Its name does not work on every system."); continue; }
        let end = f.rsplit('.').next().unwrap_or("").to_lowercase();
        if end == "md" && f.len() > 3 {
            let Ok(text) = String::from_utf8(data) else { skip(&f, "It is not text."); continue };
            let mut g = page(&f, &text); if let Some((n, e)) = way.marks.get(&f) { g.from = Some((mine.into(), *n, *e)); }
            if g.ours || (made.contains(&f.to_lowercase()) && (own_vault || g.front.is_empty() && g.from.is_none() && everything.contains("Promises.md"))) { continue; }
            if g.body.len() > 200_000 { skip(&f, "It is longer than 200,000 characters. Split it up."); continue; }
            if let Some(k) = code::find_key(&text) { skip(&f, &format!("It contains what looks like a real {k}. Everyone in the project reads notes.")); continue; }
            pages.push(g);
        } else if f.starts_with("Tables/") && end == "base" && ["Requests", "Goals", "Test cases", "Test runs", "Decisions"].iter().any(|n| f == format!("Tables/{n}.base")) {}
        else if f.contains('.') && SHOWN.contains(&format!(" {end} ")) { if data.len() > EACH { skip(&f, "It is larger than 20 MB."); } else { held.push((f, data)); } }
        else { skip(&f, "Only notes, pictures, sound, video, PDF, canvas and base files belong in a vault."); }
    }
    if pages.len() > NOTES { return fail(413, format!("Bring in at most {NOTES} notes at once.")); }

    let had: Vec<Had> = sqlx::query_as::<_, (i32, i32, String, String, String, String, Vec<String>, Vec<String>, String, String)>("SELECT number, edition, title, body, folder, front, tags, aliases, kind, state FROM notes WHERE project_id = $1").bind(p).fetch_all(db).await?.into_iter().map(|(number, edition, title, body, folder, front, tags, aliases, kind, state)| Had { number, edition, title, body, folder, front, tags, aliases, kind, state }).collect();
    let by_number: HashMap<i32, &Had> = had.iter().map(|h| (h.number, h)).collect();
    // The folder as a note keeps it: '' for the usual one of its kind.
    let folder_of = |g: &Page| if ["Notes", "Decisions", "Handoffs"].contains(&g.dir.as_str()) { String::new() } else if g.dir.is_empty() { ".".into() } else { g.dir.clone() };
    let kind_of = |g: &Page| g.kind.clone().unwrap_or_else(|| match g.dir.split('/').next().unwrap_or("") { "Decisions" => "decision", "Handoffs" => "handoff", _ => "note" }.into());
    let place_of = |h: &Had| { let d = vault::place(&h.kind, &h.folder); if d.is_empty() { vault::file_name(&h.title) } else { format!("{d}/{}", vault::file_name(&h.title)) } };

    // First who is who. A copied file carries the mark of the first, so the one at the expected place keeps it.
    let mut who_is: Vec<Option<i32>> = vec![None; pages.len()]; let mut used: HashSet<i32> = HashSet::new();
    let mut order: Vec<usize> = (0..pages.len()).collect(); order.sort_by_key(|i| { let g = &pages[*i]; !g.from.as_ref().and_then(|f| by_number.get(&f.1)).is_some_and(|h| place_of(h).eq_ignore_ascii_case(&g.path[..g.path.len() - 3])) });
    for i in order { let g = &pages[i]; if let Some((from, n, _)) = &g.from { if from == mine && by_number.contains_key(n) && used.insert(*n) { who_is[i] = Some(*n); continue; } }
        // Brought in before from the same place, under this name or one that was still free.
        if let Some(h) = had.iter().find(|h| !used.contains(&h.number) && ((h.folder == folder_of(g) && (h.title.eq_ignore_ascii_case(&g.title) || h.aliases.contains(&g.stem))) || (g.from.is_none() && h.title.eq_ignore_ascii_case(&g.title)))) { used.insert(h.number); who_is[i] = Some(h.number); } }
    // Then what each is called. Titles are unique in a project, so a second one says where it is from.
    let mut taken: HashSet<String> = had.iter().map(|h| h.title.to_lowercase()).collect(); let mut called: Vec<String> = vec![String::new(); pages.len()];
    for (i, g) in pages.iter_mut().enumerate() {
        let clean = |t: &str| t.replace(['[', ']', '|', '\n'], " ").split_whitespace().collect::<Vec<_>>().join(" ").chars().take(150).collect::<String>(); let want = clean(&g.title);
        if let Some(h) = who_is[i].map(|n| by_number[&n]) { called[i] = if g.from.is_some() && !h.title.eq_ignore_ascii_case(&want) && vault::file_name(&h.title) != g.stem && !g.stem.starts_with(&format!("{} (", vault::file_name(&h.title))) && !taken.contains(&want.to_lowercase()) { want } else { h.title.clone() }; }
        else {
            let near = g.dir.rsplit('/').next().filter(|d| !d.is_empty()).unwrap_or("2"); let mut t = want.clone(); let mut n = 2;
            while taken.contains(&t.to_lowercase()) { t = if n == 2 { format!("{want} ({})", clean(near)) } else { format!("{want} ({} {n})", clean(near)) }; n += 1; }
            if t != want && !g.aliases.contains(&g.stem) { g.aliases.push(g.stem.clone()); } called[i] = t;
        }
        taken.insert(called[i].to_lowercase());
    }
    // Then where every link leads: by its whole path, or by the name of the file.
    let mut leads: HashMap<String, String> = HashMap::new(); let mut twice: HashSet<String> = HashSet::new();
    for h in &had { let at = place_of(h).to_lowercase(); if let Some(stem) = at.rsplit('/').next().filter(|s| *s != h.title.to_lowercase()) { leads.entry(stem.into()).or_insert(h.title.clone()); } leads.insert(at, h.title.clone()); }
    for (i, g) in pages.iter().enumerate() { let (path, stem) = (g.path[..g.path.len() - 3].to_lowercase(), g.stem.to_lowercase()); leads.insert(path, called[i].clone()); if !twice.insert(stem.clone()) { continue; } leads.insert(stem, called[i].clone()); }
    static LINK: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(!?)\[\[([^\[\]|\n]{1,300})(?:\|([^\[\]\n]*))?\]\]").unwrap());
    static MARKDOWN: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(!?)\[([^\[\]\n]*)\]\(<?([^)<>\n:]+?\.md)>?(#[^)\n]*)?\)").unwrap());
    static ASKED: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^Requests/(\d+) ").unwrap());
    let find = |dir: &str, to: &str| { let t = to.trim().trim_start_matches("./").trim_end_matches(".md").to_lowercase(); let beside = if dir.is_empty() { t.clone() } else { format!("{}/{t}", dir.to_lowercase()) }; leads.get(&beside).or_else(|| leads.get(&t)).cloned() };
    let links = |dir: &str, text: &str| code_free(text, |l| {
        let l = MARKDOWN.replace_all(l, |c: &regex::Captures| { let to = unescape(&c[3]); match find(dir, &to).filter(|_| c[1].is_empty()) { Some(t) => { let rest = c.get(4).map_or("", |m| m.as_str()); if t == c[2] && rest.is_empty() { format!("[[{t}]]") } else { format!("[[{t}{}|{}]]", unescape(rest), &c[2]) } } None => c[0].to_string() } });
        LINK.replace_all(&l, |c: &regex::Captures| {
            let said = c[2].trim(); let (name, rest) = match said.find('#').filter(|i| *i > 0 && notes::target(said).len() == *i) { Some(i) => said.split_at(i), None => (said, "") }; let label = c.get(3).map(|m| m.as_str());
            let show = |t: &str| match label { Some(l) if l != t => format!("{}[[{t}{rest}|{l}]]", &c[1]), _ => format!("{}[[{t}{rest}]]", &c[1]) };
            if let Some(n) = ASKED.captures(name) { return show(&format!("#{}", &n[1])); } if let Some(f) = name.strip_prefix("Code/") { return show(f); }
            // A link to somebody else's words, such as ![[picture.png]], or to a page of ours, stays.
            match find(dir, name) { Some(t) if t.eq_ignore_ascii_case(name) => match label { Some(l) if l == name && !rest.is_empty() => c[0].to_string(), Some(l) if l == name => format!("{}[[{name}]]", &c[1]), _ => c[0].to_string() }, Some(t) => match label { None => format!("{}[[{t}{rest}|{}]]", &c[1], name.rsplit('/').next().unwrap_or(name)), _ => show(&t) }, None => c[0].to_string() }
        }).into_owned()
    });

    let mut fresh: Vec<(String, String, Value)> = vec![];
    for (i, g) in pages.iter().enumerate() {
        let (body, folder, title) = (links(&g.dir, &g.body), folder_of(g), &called[i]); let kind = kind_of(g);
        if notes::folder(&json!({ "folder": folder })).is_err() { skip(&g.path, "This folder is filled by Counterpart itself. Move the note to another one."); continue; }
        let mut j = json!({ "title": title, "body": body, "kind": kind, "folder": folder, "tags": g.tags, "aliases": g.aliases, "front": g.front, "quiet": true });
        let Some(h) = who_is[i].map(|n| by_number[&n]) else { if kind == "decision" && !who.person { waiting.push(title.clone()); } fresh.push((g.path.clone(), title.clone(), j)); continue; };
        let tidy = |t: &str| t.replace("\r\n", "\n").trim_matches('\n').trim_end().to_string(); let theirs = tidy(&h.body);
        if tidy(&body) == theirs && title == &h.title && folder == h.folder && kind == h.kind && g.front == h.front && g.tags == h.tags && g.aliases == h.aliases { same += 1; continue; }
        // Without a mark nobody knows which of the two is newer, so the note that is there stays.
        let Some((_, _, edition)) = &g.from else { if tidy(&body) == theirs { same += 1; } else { kept.push(title.clone()); } continue };
        if *edition != h.edition {
            let base: Option<String> = sqlx::query_scalar("SELECT body FROM note_editions WHERE project_id = $1 AND note = $2 AND edition = $3").bind(p).bind(h.number).bind(edition).fetch_optional(db).await?;
            let base = base.map(|b| tidy(&b)); let new = tidy(&body);
            if base.as_ref() == Some(&new) || new == theirs { same += 1; continue; } // only older, not changed
            match base.and_then(|b| diffy::merge(&format!("{b}\n"), &format!("{theirs}\n"), &format!("{new}\n")).ok()) {
                Some(m) => { j["body"] = json!(m.trim_end()); j["title"] = json!(h.title); together.push(title.clone()); }
                None => { let mut t = format!("{} (another version)", h.title.chars().take(130).collect::<String>()); let mut n = 2; while taken.contains(&t.to_lowercase()) { t = format!("{} (another version {n})", h.title.chars().take(130).collect::<String>()); n += 1; } taken.insert(t.to_lowercase());
                    j["title"] = json!(t); j["kind"] = json!("note"); j["aliases"] = json!([]); both.push(t.clone()); fresh.push((g.path.clone(), t, j)); continue; }
            }
        } else { changed.push(title.clone()); }
        if (h.kind == "decision" && h.state == "accepted" || kind == "decision") && !who.person { waiting.push(title.clone()); }
        if way.dry { continue; }
        // A state a person gave stays: a retired decision does not come back because its text was corrected.
        j["state"] = json!(h.state); j["number"] = json!(h.number); j["edition"] = json!(h.edition);
        if let Err(e) = notes::put(app, who, p, &j).await { skip(&g.path, &e.1); }
    }
    let decisions: Vec<&String> = fresh.iter().filter(|f| f.2["kind"] == "decision").map(|f| &f.1).collect(); let decisions = json!(decisions);
    for (_, t, _) in &fresh { if !both.contains(t) { added.push(t.clone()); } }
    if !way.dry {
        let by = notes::app_of(app, who).await?;
        for part in fresh.chunks(200) { let mut tx = db.begin().await?; for (_, title, j) in part { notes::fresh(&mut tx, p, who, &by, title, j).await?; } announce(&mut *tx, p, "notes").await?; tx.commit().await?; }
    }
    // Files that notes show. The same content is stored once.
    let there: HashMap<String, Vec<u8>> = sqlx::query_as::<_, (String, Vec<u8>)>("SELECT lower(path), hash FROM attachments WHERE project_id = $1").bind(p).fetch_all(db).await?.into_iter().collect();
    for (f, data) in held {
        let hash = code::unhex(&sha(&data)).unwrap(); if there.get(&f.to_lowercase()) == Some(&hash) { same += 1; continue; }
        // Another picture with the same path stays, unless this vault is the project's own.
        if there.contains_key(&f.to_lowercase()) && (!way.follows || who.machine()) { kept.push(f.clone()); continue; }
        brought.push(f.clone()); if way.dry { continue; }
        let size = data.len() as i32; let packed = tokio::task::spawn_blocking(move || zstd::encode_all(&data[..], 3)).await.ok().and_then(Result::ok).ok_or(Fail(500.try_into().unwrap(), "Could not store the file.".into()))?;
        let used: i64 = sqlx::query_scalar("SELECT bytes FROM projects WHERE id = $1").bind(p).fetch_one(db).await?; app.room_for(used, packed.len() as i64)?;
        let stored = packed.len() as i64; let mut tx = db.begin().await?;
        if run!(&mut *tx, "INSERT INTO blobs (project_id, hash, size, data) VALUES ($1, $2, $3, $4) ON CONFLICT DO NOTHING", p, &hash, size, packed) > 0 { run!(&mut *tx, "UPDATE projects SET bytes = bytes + $2 WHERE id = $1", p, stored); }
        run!(&mut *tx, "INSERT INTO attachments (project_id, path, hash, size, author) VALUES ($1, $2, $3, $4, $5) ON CONFLICT (project_id, lower(path)) DO UPDATE SET hash = excluded.hash, size = excluded.size, author = excluded.author, at = now_ms()", p, &f, &hash, size, &who.user);
        tx.commit().await?;
    }
    // Which note each file is now, for whoever keeps the files.
    let after: HashMap<String, (i32, i32)> = if way.dry { HashMap::new() } else { sqlx::query_as::<_, (String, i32, i32)>("SELECT lower(title), number, edition FROM notes WHERE project_id = $1").bind(p).fetch_all(db).await?.into_iter().map(|(t, n, e)| (t, (n, e))).collect() };
    let marks: HashMap<&String, Value> = pages.iter().enumerate().filter_map(|(i, g)| Some((&g.path, { let (n, e) = who_is[i].and_then(|n| after.values().find(|x| x.0 == n)).or_else(|| after.get(&called[i].to_lowercase()))?; json!([n, e]) }))).collect();
    if !way.dry && added.len() + changed.len() + together.len() + both.len() + brought.len() > 0 {
        audit(db, &room.org, Some(p), &who.user, "vault.brought", &format!("{} new, {} changed, {} files", added.len() + both.len(), changed.len() + together.len(), brought.len())).await?; announce(db, p, "notes").await?;
        crate::testing::wrote(app, p, who).await?;
    }
    Ok(json!({ "added": added, "changed": changed, "put_together": together, "both_kept": both, "left_alone": kept, "wait_for_a_person": waiting, "decisions": decisions, "files": brought, "same": same, "skipped": skipped, "marks": marks, "dry": way.dry }))
}
/// A zip of a vault, or {files: {path: text}} from a program. With ?dry=1 it only says what would happen.
pub async fn bring(State(app): St, who: Caller, Path(p): Path<String>, Query(q): Query<HashMap<String, String>>, h: HeaderMap, body: Bytes) -> Out {
    enter(&app, &who, &p, Role::Write, "notes").await?;
    app.limit(format!("bring {} {p}", who.user), 20.0, 10.0)?;
    let zipped = h.get(header::CONTENT_TYPE).and_then(|v| v.to_str().ok()).is_some_and(|v| v.contains("zip")) || body.starts_with(b"PK");
    let (files, all) = if zipped {
        let files = tokio::task::spawn_blocking(move || open(&body)).await.map_err(|_| Fail(400.try_into().unwrap(), "This zip file could not be read.".into()))??;
        (if q.get("as").is_some_and(|a| a == "is") { files } else { unwrapped(files) }, None)
    } else {
        let j: Value = serde_json::from_slice(&body).map_err(|_| Fail(400.try_into().unwrap(), "Send a zip file, or files as JSON.".into()))?;
        (j["files"].as_object().into_iter().flatten().filter_map(|(f, t)| Some((f.replace('\\', "/"), t.as_str()?.as_bytes().to_vec()))).collect(), j["all"].as_array().map(|a| a.iter().filter_map(|f| f.as_str()).map(str::to_string).collect()))
    };
    if files.is_empty() { return fail(400, "There is nothing in it."); }
    Ok(Json(take(&app, &who, &p, files, Way { dry: q.contains_key("dry"), follows: q.contains_key("follows"), all, marks: HashMap::new() }).await?))
}
/// Unpacks within limits, so a small file cannot become an enormous one.
fn open(data: &[u8]) -> Result<Files, Fail> {
    let wrong = |_| Fail(400.try_into().unwrap(), "This is not a zip file, or it is damaged.".into());
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(data)).map_err(wrong)?; let (mut out, mut all) = (Files::new(), 0);
    if z.len() > 50_000 { return fail(413, "This zip file has more than 50,000 files."); }
    // "Everything in a project" holds more than a vault. Only its vault is taken.
    let only = z.file_names().filter_map(|n| n.ok()).find_map(|n| n.strip_suffix("/Read me first.md").map(|r| format!("{r}/vault/"))).filter(|v| z.index_for_name(&format!("{v}Home.md")).is_some());
    for i in 0..z.len() {
        let f = z.by_index(i).map_err(wrong)?; if f.is_dir() { continue; }
        let name = f.name().map_err(wrong)?.replace('\\', "/"); if name.split('/').any(|x| x.starts_with('.') || x == "__MACOSX") || only.as_ref().is_some_and(|v| !name.starts_with(v.as_str())) { continue; }
        let name = match &only { Some(v) => name[v.len()..].to_string(), None => name };
        let mut d = vec![]; f.take(EACH as u64 + 1).read_to_end(&mut d).map_err(|_| Fail(400.try_into().unwrap(), format!("\"{name}\" in this zip file is damaged.")))?;
        all += d.len(); if all > ALL { return fail(413, "This vault is larger than 150 MB."); }
        out.insert(name, d);
    }
    Ok(out)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_page_from_obsidian_keeps_what_is_the_persons_own() {
        let g = page("Projects/Alpha/Ideas.md", "---\r\ntags:\r\n  - plan\r\n  - \"big one\"\r\naliases: [Thoughts, 'It''s mine']\r\ncreated: 2020-01-01\r\nrelated: \"[[Home base]]\"\r\ncssclasses:\r\n  - wide\r\n---\r\n\r\n# Ideas\r\nSell hats\r\n");
        assert_eq!((g.title.as_str(), g.dir.as_str(), g.kind.clone(), g.from.is_none(), g.ours), ("Ideas", "Projects/Alpha", None, true, false));
        assert_eq!(g.tags, ["plan", "big one"]); assert_eq!(g.aliases, ["Thoughts", "It's mine"]); assert_eq!(g.front, "created: 2020-01-01\nrelated: \"[[Home base]]\"\ncssclasses:\n  - wide"); assert_eq!(g.body, "# Ideas\nSell hats");
    }
    #[test]
    fn a_page_we_wrote_finds_its_note_again() {
        let g = page("Decisions/Why tokens.md", "---\ntitle: \"Why: tokens?\"\nkind: decision\nstate: accepted\nby: \"Ali\"\ncreated: 2026-01-01\nupdated: 2026-01-01\ntags: [\"decision\", \"auth\"]\naliases: [\"Why: tokens?\"]\ncounterpart: \"ab12cd34/7@3\"\nmood: good\n---\n\nBecause.\n");
        assert_eq!((g.title.as_str(), g.kind.as_deref(), g.from), ("Why: tokens?", Some("decision"), Some(("ab12cd34".into(), 7, 3)))); assert_eq!((g.tags, g.aliases, g.front.as_str(), g.body.as_str()), (vec!["auth".to_string()], vec![], "mood: good", "Because."));
        assert_eq!(page("Decisions/New name.md", "---\ntitle: \"Why: tokens?\"\ncounterpart: \"ab/7@3\"\n---\nx").title, "New name", "a renamed file is a renamed note");
        assert!(page("Requests/1 First.md", "---\ncounterpart: page\nrequest: 1\n---\n").ours); assert!(!page("a.md", "---\ntags: [request]\n---\n").ours); assert_eq!(page("a.md", "---\nno end").body, "---\nno end");
    }
    #[test]
    fn only_a_folder_around_everything_is_taken_off() {
        let f = |n: &[&str]| unwrapped(n.iter().map(|x| (x.to_string(), vec![])).collect()).into_keys().collect::<Vec<_>>();
        assert_eq!(f(&["My vault/a.md", "My vault/b/c.md"]), ["a.md", "b/c.md"]); assert_eq!(f(&["a.md", "b/c.md"]), ["a.md", "b/c.md"]); assert_eq!(f(&["Notes/a.md", "Notes/b.md"]), ["Notes/a.md", "Notes/b.md"]);
    }
}
