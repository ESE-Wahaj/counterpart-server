//! The vault: everything the team knows about the product, as linked Markdown that opens in Obsidian, and the part of it one task needs.
use crate::{analyze, base::*, code, graph, notes, one, ops, recall::{self, Of}, requests, rows};
use axum::{Json, extract::{Path, Query, State}, http::header, response::{IntoResponse, Response}};
use regex::Regex;
use serde_json::{Value, json};
use std::{collections::{BTreeMap, HashMap, HashSet}, io::Write, sync::LazyLock};

fn s<'a>(v: &'a Value, k: &str) -> &'a str { v[k].as_str().unwrap_or("") }
pub fn day(ms: &Value) -> String {
    // Days since 1970 to a calendar date (Howard Hinnant's method), so no date library is needed.
    let z = ms.as_i64().unwrap_or(0).div_euclid(86_400_000) + 719_468; let era = z.div_euclid(146_097); let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365; let doy = doe - (365 * yoe + yoe / 4 - yoe / 100); let mp = (5 * doy + 2) / 153;
    let (d, m) = (doy - (153 * mp + 2) / 5 + 1, if mp < 10 { mp + 3 } else { mp - 9 });
    format!("{:04}-{m:02}-{d:02}", yoe + era * 400 + i64::from(m <= 2))
}
/// A name that is safe as a file on every system.
pub fn file_name(t: &str) -> String {
    static BAD: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"[\\/:*?"<>|#^\[\]\x00-\x1f]+"#).unwrap());
    let n = BAD.replace_all(t, " "); let n = n.split_whitespace().collect::<Vec<_>>().join(" "); let n: String = n.trim_matches(['.', ' ']).chars().take(120).collect();
    if n.is_empty() { "Untitled".into() } else { n }
}
/// Where a note lives when nobody chose a folder for it, and where it lives when somebody did.
pub fn place(kind: &str, folder: &str) -> String { match folder { "" => match kind { "decision" => "Decisions", "handoff" => "Handoffs", _ => "Notes" }.into(), "." => String::new(), f => f.into() } }
/// Pages this server writes by itself. They are made new each time, so what stands in them is never read back.
pub const OURS: [&str; 7] = ["Home.md", "Promises.md", "Versions.md", "Production.md", "Routes and settings.md", "Tests.md", "How this vault works.md"];
/// Settings for Obsidian, for a vault that has none yet. What a person sets up themselves is never touched.
pub fn starters() -> [(&'static str, String); 2] {
    let colour = |q: &str, rgb: u32| json!({ "query": q, "color": { "a": 1, "rgb": rgb } });
    [(".obsidian/app.json", json!({ "newFileLocation": "folder", "newFileFolderPath": "Notes", "attachmentFolderPath": "Attachments", "alwaysUpdateLinks": true, "newLinkFormat": "shortest" }).to_string()),
     (".obsidian/graph.json", json!({ "colorGroups": [colour("path:Decisions", 0xf5b83d), colour("path:Notes", 0x7aa2ff), colour("path:Handoffs", 0xc792ea), colour("path:Requests", 0x4fd1c5), colour("path:Goals", 0xff8f6b), colour("path:Tests", 0x7ed68a), colour("path:Code", 0x6b7690)], "showArrow": true, "hideUnresolved": true }).to_string())]
}
/// Tables that Obsidian fills by itself from the pages (its Bases).
fn bases() -> [(&'static str, String); 5] {
    let base = |inside: &str, view: &str, columns: &[&str], group: &str| format!("filters:\n  and:\n    - file.inFolder(\"{inside}\")\n    - file.ext == \"md\"\nviews:\n  - type: table\n    name: \"{view}\"\n    order:\n{}\n    groupBy:\n      property: {group}\n      direction: ASC\n", columns.iter().map(|c| format!("      - {c}")).collect::<Vec<_>>().join("\n"));
    [("Tables/Requests.base", base("Requests", "Requests", &["file.name", "state", "from", "to", "created"], "state")), ("Tables/Goals.base", base("Goals", "Goals", &["file.name", "state", "from", "created"], "state")),
     ("Tables/Test cases.base", base("Tests/Cases", "Test cases", &["file.name", "area", "priority", "result", "tested"], "result")), ("Tables/Test runs.base", base("Tests/Runs", "Test runs", &["file.name", "result", "passed", "failed", "blocked", "branch", "commit", "tested"], "result")),
     ("Tables/Decisions.base", "filters:\n  and:\n    - kind == \"decision\"\nviews:\n  - type: table\n    name: \"Decisions\"\n    order:\n      - file.name\n      - state\n      - by\n      - updated\n    groupBy:\n      property: state\n      direction: ASC\n".into())]
}
/// The whole vault. Every link leads to a file that is really there.
pub async fn files(app: &App, p: &str) -> Result<BTreeMap<String, String>, Fail> {
    let db = &app.db;
    let mut tx = db.begin().await?;
    sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ READ ONLY").execute(&mut *tx).await?;
    let (name, about, head): (String, String, Option<i32>) = sqlx::query_as("SELECT name, about, head FROM projects WHERE id = $1").bind(p).fetch_one(&mut *tx).await?;
    let all = rows!(&mut *tx, "SELECT jsonb_build_object('number', n.number, 'kind', n.kind, 'state', n.state, 'title', n.title, 'body', n.body, 'folder', n.folder, 'front', n.front, 'tags', n.tags, 'aliases', n.aliases, 'edition', n.edition, 'by', u.name, 'created', n.created, 'updated', n.updated) FROM notes n JOIN users u ON u.id = n.author WHERE n.project_id = $1 ORDER BY n.number", p);
    let asks = rows!(&mut *tx, "SELECT jsonb_build_object('n', r.number, 'title', r.title, 'need', r.need, 'contract', r.contract, 'state', r.state, 'version', r.version, 'pull', r.pull_url, 'from', f.name, 'to', t.name, 'created', r.created, 'events', (SELECT jsonb_agg(jsonb_build_object('at', e.at, 'by', eu.name, 'text', left(e.text, 3000)) ORDER BY e.id) FROM request_events e LEFT JOIN users eu ON eu.id = e.actor WHERE e.project_id = $1 AND e.request = r.number), 'files', (SELECT jsonb_agg(path ORDER BY path) FROM (SELECT path FROM changes c WHERE c.project_id = $1 AND c.version = r.version ORDER BY path LIMIT 60) y)) FROM requests r JOIN users f ON f.id = r.requester LEFT JOIN users t ON t.id = r.assignee WHERE r.project_id = $1 ORDER BY r.number", p);
    let versions = rows!(&mut *tx, "SELECT jsonb_build_object('n', v.number, 'message', v.message, 'by', u.name, 'at', v.at, 'checks', v.checks, 'request', v.request) FROM versions v JOIN users u ON u.id = v.author WHERE v.project_id = $1 ORDER BY v.number DESC LIMIT 2000", p);
    let goals = rows!(&mut *tx, "SELECT jsonb_build_object('n', g.number, 'title', g.title, 'need', g.need, 'state', g.state, 'plan', g.plan->>'summary', 'by', u.name, 'created', g.created, 'parts', (SELECT jsonb_agg(jsonb_build_object('n', r.number, 'title', r.title, 'state', r.state) ORDER BY r.part) FROM requests r WHERE r.project_id = $1 AND r.goal = g.number)) FROM goals g JOIN users u ON u.id = g.creator WHERE g.project_id = $1 ORDER BY g.number", p);
    let people = rows!(&mut *tx, "SELECT jsonb_build_object('name', u.name, 'area', m.area, 'role', m.role) FROM project_members m JOIN users u ON u.id = m.user_id WHERE m.project_id = $1 ORDER BY m.joined", p);
    let code = rows!(&mut *tx, "SELECT jsonb_build_object('path', t.path, 'by', u.name, 'version', t.version, 'offers', (SELECT jsonb_agg(jsonb_build_object('kind', y.kind, 'name', y.name, 'line', y.line) ORDER BY y.line) FROM symbols y WHERE y.project_id = $1 AND y.path = t.path)) FROM tree t JOIN users u ON u.id = t.author WHERE t.project_id = $1 ORDER BY t.path LIMIT 20000", p);
    tx.commit().await?;
    let (uses, promises, prod) = (graph::file_links(db, p).await?, requests::promises(db, p).await?, ops::production_of(db, p).await?);

    // Where each kind of link leads, before anything is written.
    let mut to: HashMap<String, String> = HashMap::new();
    let mut taken: HashSet<String> = HashSet::new();
    let mut own = |folder: &str, title: &str, n: &Value| { let mut f = if folder.is_empty() { file_name(title) } else { format!("{folder}/{}", file_name(title)) }; if !taken.insert(f.to_lowercase()) { f = format!("{f} ({n})"); taken.insert(f.to_lowercase()); } f };
    for r in &asks { let f = own("Requests", &format!("{} {}", r["n"], s(r, "title")), &r["n"]); to.insert(format!("#{}", r["n"]), f); }
    for c in &code { let f = s(c, "path"); to.insert(f.to_lowercase(), format!("Code/{f}")); }
    for c in &code { let short = s(c, "path").rsplit('/').next().unwrap_or("").to_lowercase(); let full = format!("Code/{}", s(c, "path")); to.entry(short).or_insert(full); }
    let mut stems: HashMap<String, u32> = HashMap::new(); for f in to.values() { *stems.entry(f.rsplit('/').next().unwrap_or("").to_lowercase()).or_default() += 1; }
    let mut own_note = HashMap::new();
    for n in &all { let f = own(&place(s(n, "kind"), s(n, "folder")), s(n, "title"), &n["number"]); *stems.entry(f.rsplit('/').next().unwrap_or("").to_lowercase()).or_default() += 1; own_note.insert(n["number"].as_i64().unwrap_or(0), f.clone()); to.insert(s(n, "title").to_lowercase(), f); }
    for n in &all { for a in n["aliases"].as_array().into_iter().flatten().filter_map(|a| a.as_str()) { let f = own_note[&n["number"].as_i64().unwrap_or(0)].clone(); to.entry(a.to_lowercase()).or_insert(f); } }
    let link = |t: &str, label: &str| match to.get(&t.to_lowercase()) { Some(f) => format!("[[{f}|{label}]]"), None => label.to_string() };
    // A link that Obsidian understands as it stands stays as it was written. The others get the whole way to the file.
    let body = |t: &str| LINK.replace_all(t, |c: &regex::Captures| {
        if &c[1] == "!" { return c[0].to_string(); }
        let said = c[2].trim(); let name = notes::target(said); let rest = &said[name.len()..];
        match to.get(&name.to_lowercase()) { Some(f) if f.rsplit('/').next().is_some_and(|x| x.eq_ignore_ascii_case(name)) && stems.get(&name.to_lowercase()) == Some(&1) && !f.starts_with("Code/") => c[0].to_string(), Some(f) => format!("[[{f}{rest}|{}]]", c.get(3).map_or(said, |m| m.as_str())), None => c[0].to_string() }
    }).into_owned();
    let yaml = |v: &str| serde_json::to_string(v).unwrap();

    let mut out = BTreeMap::new();
    for n in &all {
        let path = &own_note[&n["number"].as_i64().unwrap_or(0)]; let stem = path.rsplit('/').next().unwrap_or(""); let front = s(n, "front");
        let theirs: HashSet<String> = crate::brought::properties(front).into_iter().map(|x| x.0.to_lowercase()).collect();
        let list = |k: &str, first: Option<&str>| { let mut v: Vec<&str> = first.into_iter().collect(); for x in n[k].as_array().into_iter().flatten().filter_map(|x| x.as_str()) { if !v.contains(&x) { v.push(x); } } v.iter().map(|x| yaml(x)).collect::<Vec<_>>().join(", ") };
        let mut t = String::from("---\n");
        for (k, v) in [("title", yaml(s(n, "title"))), ("kind", s(n, "kind").into()), ("state", s(n, "state").into()), ("by", yaml(s(n, "by"))), ("created", day(&n["created"])), ("updated", day(&n["updated"])), ("tags", format!("[{}]", list("tags", Some(s(n, "kind"))))), ("aliases", format!("[{}]", list("aliases", (stem != s(n, "title")).then_some(s(n, "title")))))] { if !theirs.contains(k) && v != "[]" { t += &format!("{k}: {v}\n"); } }
        // Which note this is, and which edition of it, so a change made in the file finds its way back.
        t += &format!("counterpart: \"{}/{}@{}\"\n", &p[..p.len().min(8)], n["number"], n["edition"]);
        if !front.trim().is_empty() { t += front.trim_end(); t.push('\n'); }
        out.insert(format!("{path}.md"), format!("{t}---\n\n{}\n", body(s(n, "body")).trim_end()));
    }
    for r in &asks {
        let mut t = format!("---\ncounterpart: page\nrequest: {}\nstate: {}\nfrom: {}\nto: {}\ncreated: {}\ntags: [request]\n---\n\n# {}\n\n{}\n", r["n"], s(r, "state"), yaml(s(r, "from")), yaml(r["to"].as_str().unwrap_or("anyone")), day(&r["created"]), s(r, "title"), body(s(r, "need")));
        if let Some(c) = r["contract"].as_array().filter(|c| !c.is_empty()) { t += &format!("\n## Must work exactly like this\n\n```json\n{}\n```\n", serde_json::to_string_pretty(c).unwrap()); }
        if let Some(f) = r["files"].as_array() { t += &format!("\n## Files it changed (version {})\n\n{}\n", r["version"], f.iter().filter_map(|f| f.as_str()).map(|f| format!("- {}", link(f, f))).collect::<Vec<_>>().join("\n")); }
        if let Some(u) = r["pull"].as_str() { t += &format!("\nPull request: {u}\n"); }
        t += "\n## What happened\n\n";
        for e in r["events"].as_array().into_iter().flatten() { let text = s(e, "text"); let (a, b) = text.split_once('\n').unwrap_or((text, "")); t += &format!("- **{}** ({}): {a}\n", s(e, "by"), day(&e["at"])); if !b.trim().is_empty() { t += &format!("\n  ```\n{}\n  ```\n", b.trim().replace("```", "'''").lines().map(|l| format!("  {l}")).collect::<Vec<_>>().join("\n")); } }
        out.insert(format!("{}.md", to[&format!("#{}", r["n"])]), t);
    }
    for g in &goals {
        let parts = g["parts"].as_array().into_iter().flatten().map(|r| format!("- {} ({})", link(&format!("#{}", r["n"]), s(r, "title")), s(r, "state"))).collect::<Vec<_>>().join("\n");
        out.insert(format!("Goals/{}.md", file_name(&format!("{} {}", g["n"], s(g, "title")))), format!("---\ncounterpart: page\ngoal: {}\nstate: {}\nfrom: {}\ncreated: {}\ntags: [request, goal]\n---\n\n# {}\n\n{}\n\n## The plan\n\n{}\n\n{parts}\n", g["n"], s(g, "state"), yaml(s(g, "by")), day(&g["created"]), s(g, "title"), body(s(g, "need")), body(s(g, "plan"))));
    }
    // One page for each file worth explaining: it offers something, is connected, or someone wrote about it.
    let mut near: HashMap<&str, (Vec<&str>, Vec<&str>)> = HashMap::new();
    for (a, b) in uses.iter() { near.entry(a).or_default().0.push(b); near.entry(b).or_default().1.push(a); }
    for c in &code {
        let (f, offers) = (s(c, "path"), c["offers"].as_array().cloned().unwrap_or_default());
        let mut t = format!("---\ncounterpart: page\nfile: {}\nlast changed by: {}\nversion: {}\ntags: [code]\n---\n\n`{f}`\n", yaml(f), yaml(s(c, "by")), c["version"]);
        if !offers.is_empty() { t += &format!("\n## What is in it\n\n{}\n", offers.iter().take(200).map(|o| format!("- {} `{}` (line {})", match s(o, "kind") { "route" => "route", "env" => "reads setting", _ => "code" }, s(o, "name"), o["line"])).collect::<Vec<_>>().join("\n")); }
        if let Some((u, b)) = near.get(f) { for (h, l) in [("Uses", u), ("Used by", b)] { if !l.is_empty() { t += &format!("\n## {h}\n\n{}\n", l.iter().map(|x| format!("- {}", link(x, x))).collect::<Vec<_>>().join("\n")); } } }
        out.insert(format!("Code/{f}.md"), t);
    }
    let list = |kind: &str| all.iter().filter(|n| s(n, "kind") == kind && s(n, "state") == "accepted").map(|n| format!("- {}", link(s(n, "title"), s(n, "title")))).collect::<Vec<_>>().join("\n");
    let or = |t: String, none: &str| if t.is_empty() { none.to_string() } else { t };
    out.insert("Home.md".into(), format!("# {name}\n\n{about}\n\nEverything this team knows about the product, written by people and their AI agents. Counterpart keeps it current.\n\nNewest version: {}\n\n## Start here\n\n- [[Promises]]: what must keep working\n- [[Production]]: what is live\n- [[Versions]]: every change and why it was made\n- [[Routes and settings]]\n- [[Tests]]: what was tested, and what is broken\n- [[How this vault works]]\n\n## Tables\n\n![[Requests.base]]\n\n## People\n\n{}\n\n## Decisions\n\n{}\n\n## Handoffs\n\n{}\n\n## Notes\n\n{}\n\n## Requests\n\n{}\n", head.unwrap_or(0),
        people.iter().map(|m| format!("- **{}** ({}){}", s(m, "name"), s(m, "role"), if s(m, "area").is_empty() { String::new() } else { format!(": {}", s(m, "area")) })).collect::<Vec<_>>().join("\n"), or(list("decision"), "None yet."), or(list("handoff"), "None yet."), or(list("note"), "None yet."), or(asks.iter().map(|r| format!("- {} ({})", link(&format!("#{}", r["n"]), &format!("#{} {}", r["n"], s(r, "title"))), s(r, "state"))).collect::<Vec<_>>().join("\n"), "None yet.")));
    out.insert("Promises.md".into(), format!("# Promises\n\nCalls a teammate relies on today. A change that breaks one is not shared.\n\n{}\n", or(promises.iter().map(|r| format!("## {}\n\nFrom {}\n\n{}", s(r, "title"), link(&format!("#{}", r["id"]), &format!("request #{}", r["id"])), r["contract"].as_array().into_iter().flatten().map(|c| format!("- `{} {}` answers {}", s(c, "method"), s(c, "path"), c["expect"]["status"])).collect::<Vec<_>>().join("\n"))).collect::<Vec<_>>().join("\n\n"), "None yet.")));
    out.insert("Versions.md".into(), format!("# Versions\n\n| Version | What | By | When | Checks |\n| --- | --- | --- | --- | --- |\n{}\n", versions.iter().map(|v| format!("| {} | {}{} | {} | {} | {} |", v["n"], s(v, "message").replace('|', "/"), v["request"].as_i64().map_or(String::new(), |n| format!(" (for request {n})")), s(v, "by"), day(&v["at"]), if s(v, "checks") == "passed" { "passed" } else { "not run" })).collect::<Vec<_>>().join("\n")));
    let symbols = |k: &str| code.iter().flat_map(|c| c["offers"].as_array().into_iter().flatten().filter(|o| s(o, "kind") == k).map(|o| format!("- `{}` in {}", s(o, "name"), link(s(c, "path"), s(c, "path")))).collect::<Vec<_>>()).collect::<Vec<_>>().join("\n");
    out.insert("Routes and settings.md".into(), format!("# Routes and settings\n\nRead from the code itself.\n\n## Routes\n\n{}\n\n## Settings it reads\n\n{}\n", or(symbols("route"), "None found."), or(symbols("env"), "None found.")));
    out.insert("Production.md".into(), format!("# Production\n\n## Live now\n\n{}\n\n## Open errors\n\n{}\n", or(prod["live"].as_array().into_iter().flatten().map(|d| format!("- **{}**: {}, since {}", s(d, "place"), d["version"].as_i64().map_or(format!("commit {}", s(d, "sha").chars().take(7).collect::<String>()), |v| format!("version {v}")), day(&d["at"]))).collect::<Vec<_>>().join("\n"), "Nothing reported yet."), or(prod["errors"].as_array().into_iter().flatten().map(|e| format!("- {} ({} times, last {})", s(e, "message").lines().next().unwrap_or(""), e["count"], day(&e["last"]))).collect::<Vec<_>>().join("\n"), "None.")));
    out.extend(crate::sheets::pages(app, p, file_name).await?);
    let broken = crate::testing::broken(db, p).await?;
    out.insert("Tests.md".into(), format!("# Tests\n\n## Broken now\n\n{}\n\n## Test cases\n\n![[Test cases.base]]\n\n## Runs\n\n![[Test runs.base]]\n", or(broken.iter().map(|q| format!("- **{}** in [[Run {}]]{}", s(q, "title"), q["run"], if s(q, "area").is_empty() { String::new() } else { format!(" ({})", s(q, "area")) })).collect::<Vec<_>>().join("\n"), "Nothing.")));
    out.insert("How this vault works.md".into(), GUIDE.into());
    for (f, t) in bases() { out.insert(f.into(), t); }
    // A person's own table or drawing goes back to where it came from, not over one of ours.
    Ok(out)
}
const GUIDE: &str = "# How this vault works\n\n| Folder | What is in it | Change it here? |\n| --- | --- | --- |\n| Notes, Decisions, Handoffs, and any folder of your own | The team's memory | Yes |\n| Attachments | Pictures and files that notes show | Yes |\n| Requests, Goals, Tests, Sheets | What was asked, planned and tested | No, in Counterpart |\n| Code | One page for each file: what is in it, what uses it | No, it is read from the code |\n| Tables | Lists that Obsidian fills from the pages | Make your own beside them |\n\n- A new file is a new note. A file in Decisions, or with `kind: decision`, is a decision, and waits until a person accepts it in Counterpart.\n- Leave the property `counterpart` as it is. It says which note a file is.\n- Two people changed the same note? Both changes are put together. If that is not possible, both texts are kept.\n- A deleted file comes back. Delete a note in Counterpart, so everyone sees it.\n";
/// A picture or another file that a note shows, by its path in the vault or by its name alone.
pub async fn attachment(State(app): St, who: Caller, Path((p, path)): Path<(String, String)>) -> Result<Response, Fail> {
    enter(&app, &who, &p, Role::Read, "notes").await?;
    let row: Option<(String, Vec<u8>)> = sqlx::query_as("SELECT path, hash FROM attachments WHERE project_id = $1 AND (lower(path) = lower($2) OR right(lower(path), length($2) + 1) = '/' || lower($2)) ORDER BY lower(path) = lower($2) DESC, length(path) LIMIT 1").bind(&p).bind(&path).fetch_optional(&app.db).await?;
    let Some((path, hash)) = row else { return fail(404, "There is no such file in the vault.") };
    let kind = match path.rsplit('.').next().unwrap_or("").to_lowercase().as_str() { "png" => "image/png", "jpg" | "jpeg" => "image/jpeg", "gif" => "image/gif", "webp" => "image/webp", "avif" => "image/avif", "bmp" => "image/bmp", "svg" => "image/svg+xml", _ => "application/octet-stream" };
    let name: String = path.rsplit('/').next().unwrap_or("file").chars().map(|c| if c.is_ascii() && !c.is_control() && !"\"\\".contains(c) { c } else { '_' }).collect();
    // A drawing can hold a script. On a page it is only a picture. Opened by itself it is downloaded, never run here.
    Ok(([(header::CONTENT_TYPE, kind.to_string()), (header::CACHE_CONTROL, "private, max-age=300".into()), (header::CONTENT_DISPOSITION, format!("{}; filename=\"{name}\"", if kind.ends_with("svg+xml") || kind.starts_with("app") { "attachment" } else { "inline" }))], code::read_blob(&app.db, &p, hash).await?).into_response())
}
pub async fn drop_attachment(State(app): St, who: Caller, Path((p, path)): Path<(String, String)>) -> Out {
    who.person()?; let room = enter(&app, &who, &p, Role::Write, "notes").await?;
    if crate::run!(&app.db, "DELETE FROM attachments WHERE project_id = $1 AND path = $2 AND (author = $3 OR $4)", &p, &path, &who.user, room.role == Role::Admin) == 0 { return fail(403, "Only the person who brought this file, or a project admin, can delete it."); }
    audit(&app.db, &room.org, Some(&p), &who.user, "file.deleted", &path).await?; announce(&app.db, &p, "notes").await?;
    Ok(Json(json!({ "ok": true })))
}
pub async fn attachments(State(app): St, who: Caller, Path(p): Path<String>) -> Out { enter(&app, &who, &p, Role::Read, "notes").await?; Ok(Json(json!(rows!(&app.db, "SELECT jsonb_build_object('path', path, 'size', size, 'hash', encode(hash, 'hex')) FROM attachments WHERE project_id = $1 ORDER BY path", &p)))) }
enum Kept { Plain(Vec<u8>), Packed(Vec<u8>) }
const WHOLE: i64 = 300_000_000;
/// What belongs to a project and is no vault: the code itself, sheets as tables, conversations, the team chat and the saved calls. Only what this person may see.
async fn beside(app: &App, who: &Caller, p: &str) -> Result<Vec<(String, Kept)>, Fail> {
    let size: i64 = sqlx::query_scalar("SELECT coalesce((SELECT sum(b.size) FROM tree t JOIN blobs b ON b.project_id = t.project_id AND b.hash = t.hash WHERE t.project_id = $1), 0)::bigint + coalesce((SELECT sum(bytes) FROM chats WHERE project_id = $1 AND (shared OR user_id = $2)), 0)::bigint").bind(p).bind(&who.user).fetch_one(&app.db).await?;
    if size > WHOLE { return fail(413, "This project is larger than 300 MB. Take the vault here, and get the code by linking an empty folder: counterpart link"); }
    let mut out: Vec<(String, Kept)> = vec![("Read me first.md".into(), Kept::Plain(WHOLE_GUIDE.into()))];
    let code: Vec<(String, Vec<u8>)> = sqlx::query_as("SELECT t.path, b.data FROM tree t JOIN blobs b ON b.project_id = t.project_id AND b.hash = t.hash WHERE t.project_id = $1 ORDER BY t.path").bind(p).fetch_all(&app.db).await?;
    out.extend(code.into_iter().map(|(f, d)| (format!("code/{f}"), Kept::Packed(d))));
    let sheets: Vec<(i32, String)> = sqlx::query_as("SELECT number, title FROM sheets WHERE project_id = $1 ORDER BY number").bind(p).fetch_all(&app.db).await?;
    for (n, title) in sheets { out.push((format!("sheets/{n} {}.csv", file_name(&title)), Kept::Plain(crate::sheets::table(&crate::sheets::read(app, who, p, &n.to_string()).await?).into_bytes()))); }
    let chats: Vec<(i32, String, String, String, i64)> = sqlx::query_as("SELECT c.number, c.title, c.agent, u.name, c.started FROM chats c JOIN users u ON u.id = c.user_id WHERE c.project_id = $1 AND (c.shared OR c.user_id = $2) ORDER BY c.number").bind(p).bind(&who.user).fetch_all(&app.db).await?;
    for (n, title, agent, by, at) in chats {
        let lines: Vec<(String, String)> = sqlx::query_as("SELECT who, text FROM chat_lines WHERE project_id = $1 AND chat = $2 ORDER BY n").bind(p).bind(n).fetch_all(&app.db).await?;
        let said = lines.iter().map(|(w, t)| match w.as_str() { "person" => format!("## {by}\n\n{t}\n"), "agent" => format!("## {agent}\n\n{t}\n"), _ => format!("> {}\n", t.replace('\n', "\n> ")) }).collect::<Vec<_>>().join("\n");
        out.push((format!("conversations/{n} {}.md", file_name(&title)), Kept::Plain(format!("# {title}\n\n{by} with {agent}, {}\n\n{said}", day(&json!(at))).into_bytes())));
    }
    let talk: Vec<(i64, Option<i64>, String, String, i64)> = sqlx::query_as("SELECT m.id, m.thread, u.name, m.body, m.at FROM messages m JOIN users u ON u.id = m.author WHERE m.project_id = $1 AND NOT m.gone ORDER BY coalesce(m.thread, m.id), m.id").bind(p).fetch_all(&app.db).await?;
    if !talk.is_empty() { out.push(("Team chat.md".into(), Kept::Plain(format!("# Team chat\n\n{}", talk.iter().map(|(id, thread, by, body, at)| { let t = format!("**{by}**, {} (message {id})\n\n{body}\n", day(&json!(at))); if thread.is_some() { format!("> {}\n", t.trim_end().replace('\n', "\n> ")) } else { t } }).collect::<Vec<_>>().join("\n")).into_bytes()))); }
    // Hidden values and keys never leave the server, so only the calls themselves are in it.
    let calls = rows!(&app.db, "SELECT to_jsonb(x) FROM (SELECT number, folder, title, about, method, path, headers, body, expect, take, auth FROM calls WHERE project_id = $1 ORDER BY lower(folder), number) x", p);
    if !calls.is_empty() { out.push(("calls.json".into(), Kept::Plain(serde_json::to_vec_pretty(&json!({ "calls": calls })).unwrap()))); }
    Ok(out)
}
const WHOLE_GUIDE: &str = "# Everything in this project\n\n| Folder or file | What is in it |\n| --- | --- |\n| vault | Notes, decisions, requests, goals, tests and sheets as linked Markdown. Open this folder in Obsidian |\n| code | The files of the newest version |\n| sheets | Each sheet as a table, for Excel and others |\n| conversations | Conversations with AI agents: yours, and those that were shared |\n| Team chat.md | What the team wrote |\n| calls.json | The saved API calls, without keys |\n\nKeys and secrets are not in it, and never leave Counterpart this way.\n\n## Put it into another project\n\n1. In Counterpart, open the other project, then **Notes**, **Vault**, **Choose a vault**.\n2. Choose this zip file. Notes, decisions and pictures are brought in, and you see first what would happen.\n3. For the code, link the folder `code` to the project. The page **First steps** shows how.\n";
/// Everything at once, to open in Obsidian or keep somewhere safe.
pub async fn download(State(app): St, who: Caller, Path(p): Path<String>, Query(q): Query<HashMap<String, String>>) -> Result<Response, Fail> {
    for scope in ["code:read", "requests", "notes", "production"] { enter(&app, &who, &p, Role::Read, scope).await?; }
    app.limit(format!("vault {}", who.user), 10.0, 6.0)?;
    let files = files(&app, &p).await?;
    if q.get("as").is_some_and(|a| a == "json") { return Ok(Json(json!(files)).into_response()); }
    let slug: String = sqlx::query_scalar("SELECT slug FROM projects WHERE id = $1").bind(&p).fetch_one(&app.db).await?;
    let whole = q.contains_key("all"); let folder = slug.clone(); let root = if whole { format!("{slug}/vault") } else { format!("{slug}-vault") };
    let beside = if whole { beside(&app, &who, &p).await? } else { vec![] };
    let held: Vec<(String, Vec<u8>)> = sqlx::query_as("SELECT a.path, b.data FROM attachments a JOIN blobs b ON b.project_id = $1 AND b.hash = a.hash WHERE a.project_id = $1 ORDER BY a.path").bind(&p).fetch_all(&app.db).await?;
    let data = tokio::task::spawn_blocking(move || -> Result<Vec<u8>, Box<dyn std::error::Error + Send + Sync>> {
        let mut z = zip::ZipWriter::new(std::io::Cursor::new(vec![]));
        let how = zip::write::SimpleFileOptions::default();
        for (path, text) in &files { z.start_file(format!("{root}/{path}"), how)?; z.write_all(text.as_bytes())?; }
        for (path, data) in held { if files.contains_key(&path) { continue; } z.start_file(format!("{root}/{path}"), how)?; z.write_all(&zstd::decode_all(&data[..])?)?; }
        for (path, text) in starters() { z.start_file(format!("{root}/{path}"), how)?; z.write_all(text.as_bytes())?; }
        for (path, data) in beside { z.start_file(format!("{folder}/{path}"), how)?; z.write_all(&match data { Kept::Plain(t) => t, Kept::Packed(d) => zstd::decode_all(&d[..])? })?; }
        Ok(z.finish()?.into_inner())
    }).await.ok().and_then(Result::ok).ok_or(Fail(500.try_into().unwrap(), "Could not pack the vault.".into()))?;
    Ok(([(header::CONTENT_TYPE, "application/zip".to_string()), (header::CONTENT_DISPOSITION, format!("attachment; filename=\"{slug}-{}.zip\"", if whole { "everything" } else { "vault" }))], data).into_response())
}

/// What an agent should know before it starts one task: the decisions, promises, code and history that touch it, and nothing else.
pub async fn context(app: &App, who: &Caller, p: &str, task: &str, wanted: &[String], room: usize) -> Result<Value, Fail> {
    enter(app, who, p, Role::Read, who.reads()).await?;
    let db = &app.db;
    let want = analyze::words(&task.chars().take(4000).collect::<String>());
    let (code_ok, notes_ok) = (who.may("code:read"), who.may("notes"));
    let found = if code_ok { graph::lookup(db, p, task, 10).await? } else { vec![] };
    let known: HashSet<String> = sqlx::query_scalar("SELECT path FROM tree WHERE project_id = $1 AND path = ANY($2)").bind(p).bind(wanted).fetch_all(db).await?.into_iter().collect();
    let mut files: Vec<String> = wanted.iter().filter(|f| known.contains(*f)).cloned().collect();
    for f in &found { let f = s(f, "file").to_string(); if files.len() < 12 && !files.contains(&f) { files.push(f); } }
    let links = graph::file_links(db, p).await?;
    let near: Vec<&String> = { let mut v: Vec<&String> = links.iter().filter_map(|(a, b)| if files.contains(a) && !files.contains(b) { Some(b) } else if files.contains(b) && !files.contains(a) { Some(a) } else { None }).collect(); v.sort(); v.dedup(); v.truncate(30); v };

    // Notes that link to these files count most, then ones that talk about the same things.
    let mut memory: Vec<(f64, Value)> = vec![];
    if notes_ok {
        let names: Vec<String> = files.iter().flat_map(|f| [f.to_lowercase(), f.rsplit('/').next().unwrap_or("").to_lowercase()]).collect();
        let hits: HashMap<i32, crate::meaning::Hit> = recall::ask(db, p, Of::Memory, task, 60, |d| d.id.starts_with("n:") && d.state == "accepted").await?.into_iter().filter_map(|(d, h)| Some((d.id[2..].parse().ok()?, h))).collect();
        let found: Vec<i32> = hits.keys().copied().collect();
        for mut n in rows!(db, "SELECT jsonb_build_object('number', n.number, 'title', n.title, 'kind', n.kind, 'body', left(n.body, 6000), 'long', length(n.body) > 6000, 'by', u.name, 'updated', n.updated, 'pinned', n.pinned, 'changed', (SELECT jsonb_agg(DISTINCT c.path) FROM note_links l JOIN changes c ON c.project_id = $1 AND c.path = l.target AND c.version > n.fresh JOIN versions v ON v.project_id = $1 AND v.number = c.version WHERE l.project_id = $1 AND l.note = n.number AND NOT (v.author = n.author AND v.at < n.updated + 3600000)), 'linked', EXISTS (SELECT 1 FROM note_links l WHERE l.project_id = $1 AND l.note = n.number AND lower(l.target) = ANY($2))) FROM notes n JOIN users u ON u.id = n.author WHERE n.project_id = $1 AND n.state = 'accepted' AND (n.pinned OR n.number = ANY($3) OR EXISTS (SELECT 1 FROM note_links l WHERE l.project_id = $1 AND l.note = n.number AND lower(l.target) = ANY($2))) ORDER BY n.updated DESC LIMIT 200", p, &names, &found) {
            let hit = n["number"].as_i64().and_then(|x| hits.get(&(x as i32)));
            let fit = hit.map_or(0.0, |h| f64::from(h.score) * 2.0) + if n["pinned"] == true { 1.0 } else { 0.0 } + if n["linked"] == true { 2.0 } else { 0.0 } + if s(&n, "kind") == "decision" { 0.3 } else { 0.0 };
            // Of a long note only the passages that answer. The rest is one call away.
            if let Some(h) = hit.filter(|_| s(&n, "body").len() > 1800) {
                let one = |head: &str, text: &str| if head.is_empty() { text.to_string() } else { format!("## {head}\n{text}") };
                n["body"] = json!(std::iter::once(one(&h.head, &h.passage)).chain(h.more.iter().map(|m| one(&m.0, &m.1))).collect::<Vec<_>>().join("\n\n[…]\n\n").lines().filter(|l| !l.starts_with(recall::UNSEEN)).collect::<Vec<_>>().join("\n").trim_end()); n["long"] = json!(true);
            }
            memory.push((fit, n));
        }
        memory.sort_by(|a, b| b.0.total_cmp(&a.0));
    }
    // The rules of the team, whether or not they share a word with the task. The one that matters most is often the one nobody thought of.
    let rules: Vec<(String, String, bool)> = if notes_ok { sqlx::query_as("SELECT title, left(body, 1200), coalesce(review_by < now_ms(), false) FROM notes WHERE project_id = $1 AND kind = 'decision' AND state = 'accepted' ORDER BY pinned DESC, updated DESC LIMIT 200").bind(p).fetch_all(db).await? } else { vec![] };
    // Earlier work on the same files or subject, with why it was done.
    let past = if !who.may("requests") { vec![] } else { rows!(db, "SELECT to_jsonb(x) FROM (SELECT r.number id, r.title, r.state, left(r.need, 700) need, r.version, EXISTS (SELECT 1 FROM changes c WHERE c.project_id = $1 AND c.version = r.version AND c.path = ANY($2)) same FROM requests r WHERE r.project_id = $1 AND r.state NOT IN ('declined','cancelled') AND NOT r.imported ORDER BY r.number DESC LIMIT 400) x", p, &files) };
    let near_past: HashMap<String, f64> = if who.may("requests") { recall::ask(db, p, Of::Memory, task, 20, |d| d.id.starts_with("r:")).await?.into_iter().map(|(d, h)| (d.id, f64::from(h.score))).collect() } else { HashMap::new() };
    let mut past: Vec<(f64, Value)> = past.into_iter().map(|r| (near_past.get(&format!("r:{}", r["id"])).map_or(0.0, |s| s * 2.0) + analyze::score(&want, s(&r, "title"), "", s(&r, "need"), false) + if r["same"] == true { 1.0 } else { 0.0 }, r)).filter(|r| r.0 >= 1.0).collect();
    past.sort_by(|a, b| b.0.total_cmp(&a.0)); past.truncate(6);
    let promises: Vec<Value> = requests::promises(db, p).await?.into_iter().map(|r| json!({ "id": r["id"], "title": r["title"], "calls": r["contract"].as_array().into_iter().flatten().map(|c| format!("{} {} -> {}", s(c, "method"), s(c, "path"), c["expect"]["status"])).collect::<Vec<_>>() })).collect();
    let changes = if code_ok { rows!(db, "SELECT to_jsonb(x) FROM (SELECT DISTINCT v.number version, v.message, u.name \"by\", v.request FROM changes c JOIN versions v ON v.project_id = $1 AND v.number = c.version JOIN users u ON u.id = v.author WHERE c.project_id = $1 AND c.path = ANY($2) ORDER BY v.number DESC LIMIT 12) x", p, &files) } else { vec![] };
    let busy = rows!(db, "SELECT jsonb_build_object('who', u.name, 'what', i.what, 'files', i.files) FROM intents i JOIN users u ON u.id = i.user_id WHERE i.project_id = $1 AND i.at > now_ms() - 3600000", p);
    let errors: Vec<Value> = if who.may("production") { ops::production_of(db, p).await?["errors"].as_array().into_iter().flatten().filter(|e| e["files"].as_array().into_iter().flatten().filter_map(|f| f.as_str()).any(|f| files.iter().any(|x| f.starts_with(&format!("{x}:")))) || analyze::score(&want, s(e, "message"), "", "", false) >= 1.4).take(5).map(|e| json!({ "message": e["message"], "files": e["files"], "count": e["count"], "request": e["request"] })).collect() } else { vec![] };
    // What the caller named counts as it is: a project that keeps notes only has no files of its own to compare with.
    let failing = crate::testing::near(app, p, task, &wanted.iter().chain(&files).cloned().collect::<Vec<_>>()).await?;
    let passed = crate::testing::passed_near(app, p, task, &wanted.iter().chain(&files).cloned().collect::<Vec<_>>()).await?;
    let frozen = crate::timing::frozen(db, p).await?;
    let (about, head) = sqlx::query_as::<_, (String, Option<i32>)>("SELECT about, head FROM projects WHERE id = $1").bind(p).fetch_one(db).await?;

    // Fill the space with what matters most first. What does not fit is named, so the agent can fetch it.
    let (mut left, mut told, mut more) = (room, vec![], vec![]);
    for (_, n) in memory { let size = s(&n, "body").len() + 100; if size <= left && told.len() < 12 { left -= size; told.push(json!({ "title": n["title"], "kind": n["kind"], "by": n["by"], "updated": day(&n["updated"]), "files_changed_since": n["changed"], "body": n["body"], "only_a_part": n["long"] == true })); } else if more.len() < 20 { more.push(n["title"].clone()); } }
    let given: HashSet<String> = told.iter().map(|n| s(n, "title").to_string()).collect();
    let mut space = 9000usize;
    let rules: Vec<Value> = rules.into_iter().filter(|r| !given.contains(&r.0)).map(|(title, body, due)| {
        let line = body.lines().map(str::trim).find(|l| !l.is_empty() && !l.starts_with('#')).unwrap_or("").chars().take(240).collect::<String>();
        let mut r = json!({ "title": title });
        if line.len() <= space { space -= line.len(); r["says"] = json!(line); }
        if due { r["to_be_reviewed"] = json!(true); }
        r
    }).collect();
    let mut code = vec![];
    for f in found { let size = s(&f, "snippet").len() + 80; if size <= left { left -= size; code.push(json!({ "name": f["name"], "file": f["file"], "line": f["line"], "owner": f["owner"], "code": f["snippet"] })); } }
    let mut out = json!({ "task": task, "about": about, "broken_on_last_test_run": failing, "version": head, "knowledge": told, "team_decisions": rules, "more_notes": more, "code": code, "files": files, "connected_files": near, "earlier_requests": past.into_iter().map(|(_, mut r)| { r.as_object_mut().unwrap().remove("same"); r }).collect::<Vec<_>>(), "recent_changes_here": changes, "must_keep_working": promises, "others_working_now": busy, "production_errors_here": errors });
    if !passed.is_empty() { out["last_passed"] = json!(passed); }
    if !frozen.is_empty() { out["frozen_now"] = json!(frozen); }
    Ok(out)
}
/// The accepted decisions as one text for AGENTS.md, so agents that are not connected follow them too.
pub async fn handbook(State(app): St, who: Caller, Path(p): Path<String>) -> Out {
    enter(&app, &who, &p, Role::Read, "notes").await?;
    let list: Vec<(String, String)> = sqlx::query_as("SELECT title, body FROM notes WHERE project_id = $1 AND kind = 'decision' AND state = 'accepted' ORDER BY pinned DESC, title LIMIT 200").bind(&p).fetch_all(&app.db).await?;
    let mut text = String::from("## Decisions of this team\n\nThese rules hold for people and AI agents. They come from the project's notes in Counterpart, so change them there.\n");
    // A title inside a decision goes below the decision's own title. A mark that looks like ours cannot end the block early.
    for (t, b) in &list { text += &format!("\n### {t}\n\n{}\n", b.replace("<!--", "< !--").lines().map(|l| if l.starts_with('#') { format!("###{l}") } else { l.to_string() }).collect::<Vec<_>>().join("\n").trim()); }
    Ok(Json(json!({ "text": text, "count": list.len() })))
}
pub async fn pack(State(app): St, who: Caller, Path(p): Path<String>, Query(q): Query<HashMap<String, String>>) -> Out {
    let files: Vec<String> = q.get("files").map_or(vec![], |f| f.split(',').filter(|f| code::shareable(f)).take(40).map(str::to_string).collect());
    Ok(Json(context(&app, &who, &p, q.get("task").map_or("", String::as_str), &files, q.get("room").and_then(|r| r.parse().ok()).unwrap_or(24_000).clamp(2000, 100_000)).await?))
}
/// One note by its title, whatever its number is.
pub async fn note_named(app: &App, who: Caller, p: &str, title: &str) -> Result<Option<Value>, Fail> {
    enter(app, &who, p, Role::Read, "notes").await?;
    let n: Option<i32> = sqlx::query_scalar("SELECT number FROM notes WHERE project_id = $1 AND lower(title) = lower($2)").bind(p).bind(title.trim()).fetch_optional(&app.db).await?;
    Ok(match n { Some(n) => Some(notes::show(State(app.clone()), who, Path((p.to_string(), n))).await?.0), None => None })
}
/// Whether this project is found under this address, also under a name the team had before.
pub async fn lives_at(db: &sqlx::PgPool, p: &str, org: &str, slug: &str) -> Result<bool, Fail> { Ok(sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM projects p JOIN orgs o ON o.id = p.org_id WHERE p.id = $1 AND p.slug = $3 AND (o.slug = $2 OR o.id = (SELECT org_id FROM org_names WHERE slug = $2)))").bind(p).bind(org).bind(slug).fetch_one(db).await?) }
pub async fn slugs(app: &App, p: &str) -> Result<String, Fail> { Ok(one!(&app.db, "SELECT to_jsonb(o.slug || '/' || p.slug) FROM projects p JOIN orgs o ON o.id = p.org_id WHERE p.id = $1", p).and_then(|v| v.as_str().map(str::to_string)).unwrap_or_default()) }

static LINK: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(!?)\[\[([^\[\]|\n]{1,300})(?:\|([^\[\]\n]*))?\]\]").unwrap());

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn dates_and_names_are_right() {
        assert_eq!(day(&json!(0)), "1970-01-01");
        assert_eq!(day(&json!(1_709_164_800_000i64)), "2024-02-29");
        assert_eq!(day(&json!(1_798_156_800_000i64)), "2026-12-25");
        assert_eq!(file_name("Why: use [Redis] / not \"Kafka\"?"), "Why use Redis not Kafka");
        assert_eq!(file_name("../.."), "Untitled");
    }
}
