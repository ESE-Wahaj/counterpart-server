//! Test computers: machines that test the project on the team's own side and send only the results here.
//! Each has an identity of its own, is missed when it falls silent, and can be asked to test one branch or pull request now.
use crate::{analyze, base::*, code, github, lab, one, ops, outside, rows, run, vault};
use axum::{Json, extract::{Path, State}, http::StatusCode};
use regex::Regex;
use serde_json::{Value, json};
use std::{collections::{HashMap, HashSet}, sync::LazyLock};

/// What the key of a test computer opens. No code, no requests, no secrets of the project.
const MAY: [&str; 2] = ["notes", "tests"];
pub const PLACES: [&str; 3] = ["staging", "production", "preview"];
/// Why something could not be tested, for the program and for people.
const CAUSES: [(&str, &str); 5] = [("no_browser", "no browser"), ("login_expired", "the login has expired"), ("needs_approval", "the agent needed a person's approval"), ("env_down", "the app could not be reached"), ("other", "another reason")];
fn cause_in_words(c: &str) -> &'static str { CAUSES.iter().find(|x| x.0 == c).map_or("no reason given", |x| x.1) }
const RUN: &str = "SELECT to_jsonb(x) FROM (SELECT r.number, r.state, r.branch, r.pull, r.sha, r.lane, r.partial, r.what, r.passed, r.failed, r.blocked, r.summary, r.url, r.said, r.app, r.created, r.started, r.finished, r.computer \"computerId\", c.name computer, a.name \"askedBy\", r.asked_with \"askedWith\", y.name \"approvedBy\", pu.url \"pullUrl\", pu.title \"pullTitle\",
    r.place, r.target_url \"targetUrl\", r.target_version \"targetVersion\", d.at \"deployAt\", d.version \"deployVersion\", r.cause, r.cause_said \"causeSaid\", r.only_keys \"only\", r.build, r.doing, r.kit, pl.kind plan, (SELECT array_agg(u.name ORDER BY u.name) FROM users u WHERE u.id = ANY(r.also)) also,
    CASE WHEN r.state = 'asked' THEN (SELECT count(*) FROM test_runs o WHERE o.computer = r.computer AND (o.state = 'running' OR o.state = 'asked' AND o.number <= r.number)) END position
    FROM test_runs r JOIN users c ON c.id = r.computer LEFT JOIN users a ON a.id = r.asked_by LEFT JOIN users y ON y.id = r.approved_by LEFT JOIN pulls pu ON pu.project_id = r.project_id AND pu.number = r.pull LEFT JOIN deploys d ON d.id = r.deploy LEFT JOIN test_plans pl ON pl.id = r.plan WHERE r.project_id = $1";

fn bad<T>(m: impl Into<String>) -> Result<T, Fail> { Err(Fail(StatusCode::BAD_REQUEST, m.into())) }
/// A branch name becomes part of a command on the test computer, so only plain names pass.
fn plain_name(b: &str) -> bool {
    static OK: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[A-Za-z0-9_][A-Za-z0-9._/+-]{0,199}$").unwrap());
    OK.is_match(b) && !b.contains("..") && !b.contains("//") && !b.ends_with(['/', '.']) && !b.ends_with(".lock")
}
/// The same problem in the next run, also when a number in its title is another one.
fn key(title: &str) -> String {
    static VARIES: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\d+").unwrap());
    static CASE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)^tc-\d+").unwrap());
    if let Some(c) = CASE.find(title.trim()) { return sha(c.as_str().to_lowercase())[..16].to_string(); }
    sha(VARIES.replace_all(&title.to_lowercase().split_whitespace().collect::<Vec<_>>().join(" "), "#").as_bytes())[..16].to_string()
}
/// A name for a problem that stays, whatever its title says: owner-portal/tills-pairing.
fn stable(k: &str) -> Option<String> {
    static OK: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[a-z0-9][a-z0-9._/-]{0,119}$").unwrap());
    let k = k.trim().to_lowercase(); OK.is_match(&k).then_some(k)
}
/// Whoever names an earlier problem may use its key or its title.
fn named(t: &str) -> Vec<String> { stable(t).into_iter().chain([key(t)]).collect() }

struct Place { branch: String, pull: Option<i32>, lane: String }
async fn place(db: &sqlx::PgPool, p: &str, j: &Value) -> Result<Place, Fail> {
    let branch = text(j, "branch", 201);
    let pull = match &j["pull"] { Value::Null => None, v => match v.as_i64() { Some(n @ 1..=2_000_000_000) => Some(n as i32), _ => return bad("pull is the number of a pull request.") } };
    if !branch.is_empty() && !plain_name(&branch) { return bad("That is not a plain branch name."); }
    let main: Option<String> = sqlx::query_scalar("SELECT branch FROM github WHERE project_id = $1").bind(p).fetch_optional(db).await?;
    let lane = match pull { Some(n) => format!("#{n}"), None if branch.is_empty() || main.as_deref().map_or(branch == "main" || branch == "master", |m| m == branch) => String::new(), None => branch.clone() };
    Ok(Place { branch, pull, lane })
}
/// A finished app that is tested, such as an APK. The test computer fetches it, never this server.
fn built(j: &Value) -> Result<Option<Value>, Fail> {
    let b = &j["build"];
    if b.is_null() { return Ok(None); }
    let b = if b.is_string() { json!({ "url": b }) } else { b.clone() };
    let (url, name, sum) = (link(&b, "url")?, text(&b, "name", 40), text(&b, "sha256", 64).to_lowercase());
    let host = reqwest::Url::parse(&url).ok().and_then(|u| u.host_str().map(str::to_string)).unwrap_or_default();
    if host.is_empty() || (!url.starts_with("https://") && !["127.0.0.1", "localhost"].contains(&host.as_str())) { return bad("A build needs an address that starts with https://, where the test computer can download the app."); }
    if !name.chars().all(|c| c.is_alphanumeric() || " ._-".contains(c)) { return bad("The name of an app is a short name, such as rider."); }
    if !sum.is_empty() && (sum.len() != 64 || !sum.chars().all(|c| c.is_ascii_hexdigit())) { return bad("sha256 is the fingerprint of the file, 64 signs long."); }
    if j["branch"].as_str().is_some_and(|b| !b.trim().is_empty()) || !j["pull"].is_null() { return bad("Give a build, or a branch or pull request, not both."); }
    if let Some(k) = code::find_key(&url) { return fail(400, format!("This address contains what looks like a real {k}. Everyone in the project can see it, so use a link without one.")); }
    Ok(Some(json!({ "url": url, "name": name, "sha256": sum })))
}
/// Where the app runs that is tested. Written as { place, url, version }, or only as the name of the place.
#[derive(Default, Clone)]
pub struct Target { pub place: String, pub url: String, pub version: String, pub deploy: Option<i64> }
pub fn target(j: &Value) -> Result<Target, Fail> {
    let t = &j["target"];
    if t.is_null() { return Ok(Target::default()); }
    let place = t.as_str().map_or_else(|| text(t, "place", 20), |s| s.trim().to_string()).to_lowercase();
    if !place.is_empty() && !PLACES.contains(&place.as_str()) { return bad("The place of a target is staging, production or preview."); }
    let version = match &t["version"] { Value::Number(n) => n.to_string(), _ => text(t, "version", 64) };
    if !version.chars().all(|c| c.is_ascii_alphanumeric() || "._+-".contains(c)) { return bad("The version of a target is a commit or a short name such as 1.4.2."); }
    Ok(Target { place, url: if t.is_object() { link(t, "url")? } else { String::new() }, version, deploy: None })
}
/// Fills in what the reported deployments know: which version was live there at that time, and since when.
pub async fn placed(db: impl sqlx::PgExecutor<'_>, p: &str, t: &mut Target, sha: &str, at: i64) -> Result<Option<String>, Fail> {
    if t.place.is_empty() { return Ok(None); }
    let want = if t.version.is_empty() { sha } else { &t.version };
    let row: Option<(i64, String, Option<i32>, String)> = sqlx::query_as("SELECT id, sha, version, url FROM deploys WHERE project_id = $1 AND state = 'live' AND (lower(place) = $2 OR starts_with(lower(place), $2 || ' ')) AND at <= $4 AND ($3 = '' OR (sha <> '' AND (starts_with(sha, lower($3)) OR starts_with(lower($3), sha))) OR version::text = $3) ORDER BY id DESC LIMIT 1").bind(p).bind(&t.place).bind(want).bind(at).fetch_optional(db).await?;
    let Some((id, commit, version, url)) = row else { return Ok(None) };
    t.deploy = Some(id);
    if t.version.is_empty() { t.version = if commit.is_empty() { version.map_or(String::new(), |v| v.to_string()) } else { commit.clone() }; }
    if t.url.is_empty() { t.url = url; }
    Ok(Some(commit).filter(|c| !c.is_empty()))
}
fn count(j: &Value, k: &str) -> Result<i32, Fail> { match &j[k] { Value::Null => Ok(0), v => match v.as_i64() { Some(n @ 0..=1_000_000) => Ok(n as i32), _ => bad(format!("{k} is a whole number.")) } } }
fn link(j: &Value, k: &str) -> Result<String, Fail> { let u = text(j, k, 500); if u.is_empty() || ((u.starts_with("https://") || u.starts_with("http://")) && !u.contains(char::is_whitespace)) { Ok(u) } else { bad(format!("{k} must start with https://")) } }
/// Reads "no_browser", or { code, text }. Words that are no code are kept as words.
fn cause(v: &Value) -> (String, String) {
    let (code, say) = match v { Value::String(s) => (s.trim().to_lowercase(), String::new()), Value::Object(_) => (text(v, "code", 40).to_lowercase(), text(v, "text", 300)), _ => return Default::default() };
    if code.is_empty() && say.is_empty() { return Default::default(); }
    if CAUSES.iter().any(|c| c.0 == code) { (code, code::hide_keys(&say)) } else { ("other".into(), code::hide_keys(&if say.is_empty() { v.as_str().unwrap_or(&code).trim().chars().take(300).collect() } else { say })) }
}

/// What the last 30 runs of one lane and place saw of one problem.
#[derive(Default)]
struct Past { marks: Vec<Value>, flaky: bool, in_a_row: usize, since: Value }
struct Step { run: i32, at: i64, version: String, deploy: Option<i64>, result: &'static str }
fn judge(steps: &[Step]) -> Past {
    let sure: Vec<&Step> = steps.iter().filter(|s| ["failed", "passed"].contains(&s.result)).collect();
    // The same version gave both answers, and nothing was released between them.
    let flaky = sure.iter().enumerate().any(|(i, a)| a.result == "failed" && !a.version.is_empty() && sure[i + 1..].iter().take_while(|b| b.version == a.version && b.deploy == a.deploy).any(|b| b.result == "passed"));
    let row: Vec<&&Step> = sure.iter().rev().take_while(|s| s.result == "failed").collect();
    let since = row.last().map_or(Value::Null, |s| json!({ "run": s.run, "at": s.at, "version": s.version }));
    Past { marks: steps.iter().map(|s| json!({ "run": s.run, "at": s.at, "version": s.version, "result": s.result })).collect(), flaky, in_a_row: row.len(), since }
}
type Spot = (String, String, String);
async fn past(db: &sqlx::PgPool, p: &str, keys: &[String]) -> Result<HashMap<Spot, Past>, Fail> {
    if keys.is_empty() { return Ok(HashMap::new()); }
    type Row = (i32, String, String, bool, String, String, Option<i64>, i64, bool, Vec<String>);
    let runs: Vec<Row> = sqlx::query_as("SELECT number, lane, place, partial, sha, target_version, deploy, finished, passed + failed > 0, worked FROM (SELECT *, row_number() OVER (PARTITION BY lane, place ORDER BY finished DESC, number DESC) nth FROM test_runs WHERE project_id = $1 AND state = 'done') x WHERE nth <= 30 ORDER BY finished, number").bind(p).fetch_all(db).await?;
    let ids: Vec<i32> = runs.iter().map(|r| r.0).collect();
    let mut saw: HashMap<(i32, &str), bool> = HashMap::new();
    let rows: Vec<(i32, String, bool)> = sqlx::query_as("SELECT run, key, bool_and(blocked) FROM test_problems WHERE project_id = $1 AND run = ANY($2) AND key = ANY($3) GROUP BY run, key").bind(p).bind(&ids).bind(keys).fetch_all(db).await?;
    for (run, k, b) in &rows { saw.insert((*run, k.as_str()), *b); }
    let mut out: HashMap<Spot, Vec<Step>> = HashMap::new();
    for k in keys.iter().collect::<HashSet<_>>() {
        for (run, lane, place, partial, sha, version, deploy, at, tested, worked) in &runs {
            let result = match saw.get(&(*run, k.as_str())) { Some(true) => "blocked", Some(false) => "failed", None if worked.contains(k) || (!partial && *tested) => "passed", None => "untested" };
            out.entry((lane.clone(), place.clone(), k.clone())).or_default().push(Step { run: *run, at: *at, version: if version.is_empty() { sha.clone() } else { version.clone() }, deploy: *deploy, result });
        }
    }
    Ok(out.into_iter().map(|(k, v)| (k, judge(&v))).collect())
}
/// What is broken now, for each computer, branch and place: what the last whole run found, and what smaller runs found since.
/// A run that could not test something says nothing about it, so an older failure there stays. Other branches count for a week, because nobody says when one is gone.
/// One that fails and passes on the same version comes with `unsure`, until it failed twice in a row.
pub async fn broken_all(db: &sqlx::PgPool, p: &str) -> Result<Vec<Value>, Fail> {
    let mut all = rows!(db, "WITH done AS (SELECT * FROM (SELECT r.*, row_number() OVER (PARTITION BY r.computer, r.lane, r.place ORDER BY r.finished DESC) nth FROM test_runs r JOIN testers t ON t.user_id = r.computer WHERE r.project_id = $1 AND r.state = 'done' AND (r.lane = '' OR r.finished > now_ms() - 604800000)) x WHERE nth <= 100)
        SELECT to_jsonb(x) FROM (SELECT DISTINCT ON (d.lane, d.place, q.key) q.run, q.place, q.key, q.title, left(q.detail, 1500) detail, q.area, q.files, q.blocked, q.link, q.note, n.title \"noteTitle\", d.lane, d.build, d.place target, d.target_version \"targetVersion\", d.sha, d.finished, u.name computer, (SELECT i.url FROM test_issues i WHERE i.project_id = $1 AND i.place = d.place AND i.key = q.key AND d.lane = '') \"issueUrl\",
            (SELECT min(r2.finished) FROM test_problems q2 JOIN test_runs r2 ON r2.project_id = $1 AND r2.number = q2.run AND r2.state = 'done' WHERE q2.project_id = $1 AND q2.key = q.key AND r2.lane = d.lane AND r2.place = d.place AND q2.solved IS NULL AND NOT q2.blocked) first
            FROM done d JOIN test_problems q ON q.project_id = $1 AND q.run = d.number JOIN users u ON u.id = d.computer LEFT JOIN notes n ON n.project_id = $1 AND n.number = q.note
            WHERE q.solved IS NULL AND NOT q.blocked AND NOT EXISTS (SELECT 1 FROM done w WHERE w.computer = d.computer AND w.lane = d.lane AND (w.place = d.place OR d.place = '') AND NOT w.partial AND w.passed + w.failed > 0 AND w.finished > d.finished
                AND NOT EXISTS (SELECT 1 FROM test_problems b WHERE b.project_id = $1 AND b.run = w.number AND b.blocked AND (b.key = q.key OR (b.area <> '' AND lower(b.area) = lower(q.area)))))
            ORDER BY d.lane, d.place, q.key, d.finished DESC) x ORDER BY x.lane <> '', x.finished DESC, x.place LIMIT 400", p);
    let s = |q: &Value, k: &str| q[k].as_str().unwrap_or("").to_string();
    let keys: Vec<String> = all.iter().map(|q| s(q, "key")).collect();
    let past = past(db, p, &keys).await?;
    for q in &mut all {
        let Some(h) = past.get(&(s(q, "lane"), s(q, "target"), s(q, "key"))) else { continue };
        q["flaky"] = json!(h.flaky); q["since"] = h.since.clone(); q["history"] = json!(h.marks);
        if let Some(at) = h.since["at"].as_i64() { q["first"] = json!(at); }
        if h.flaky && h.in_a_row < 2 { q["unsure"] = json!(true); }
    }
    Ok(all)
}
/// Only what counts: without the flaky ones that failed once.
pub async fn broken(db: &sqlx::PgPool, p: &str) -> Result<Vec<Value>, Fail> { Ok(broken_all(db, p).await?.into_iter().filter(|q| q["unsure"] != true).collect()) }
/// What the newest run of each computer and place could not test, by the reason.
async fn untested(db: &sqlx::PgPool, p: &str) -> Result<Vec<Value>, Fail> {
    let runs = rows!(db, "SELECT to_jsonb(x) FROM (SELECT DISTINCT ON (r.computer, r.place) r.number run, r.place target, r.blocked, r.cause, r.cause_said said, r.finished, u.name computer, (SELECT coalesce(jsonb_agg(jsonb_build_object('title', q.title, 'area', q.area, 'cause', q.cause)), '[]') FROM test_problems q WHERE q.project_id = $1 AND q.run = r.number AND q.blocked AND q.solved IS NULL) items FROM test_runs r JOIN testers t ON t.user_id = r.computer JOIN users u ON u.id = r.computer WHERE r.project_id = $1 AND r.state = 'done' AND r.lane = '' ORDER BY r.computer, r.place, r.finished DESC) x WHERE x.blocked > 0", p);
    let mut out = vec![];
    for r in runs {
        let mut by: HashMap<String, (i64, Vec<Value>)> = HashMap::new(); let own = r["cause"].as_str().unwrap_or("").to_string();
        let items = r["items"].as_array().cloned().unwrap_or_default();
        for i in &items { let c = i["cause"].as_str().filter(|c| !c.is_empty()).unwrap_or(&own).to_string(); let e = by.entry(c).or_default(); e.0 += 1; if e.1.len() < 40 { e.1.push(json!({ "title": i["title"], "area": i["area"] })); } }
        // The computer counted more than it named. Those have the reason of the whole run.
        let rest = r["blocked"].as_i64().unwrap_or(0) - items.len() as i64; if rest > 0 { by.entry(own.clone()).or_default().0 += rest; }
        for (c, (n, items)) in by { out.push(json!({ "run": r["run"], "target": r["target"], "computer": r["computer"], "at": r["finished"], "cause": c, "words": cause_in_words(&c), "said": if c == own { r["said"].clone() } else { json!("") }, "count": n, "items": items })); }
    }
    out.sort_by_key(|x| std::cmp::Reverse(x["count"].as_i64()));
    Ok(out)
}
fn same_place(f: &str, w: &str) -> bool { let (f, w) = (f.trim_matches('/'), w.trim_matches('/')); !f.is_empty() && !w.is_empty() && (f == w || w.strip_prefix(f).is_some_and(|r| r.starts_with('/')) || f.strip_prefix(w).is_some_and(|r| r.starts_with('/'))) }
/// Whether an area of the app belongs to this piece of work.
fn about(area: &str, task: &[String], files: &[String]) -> bool {
    let area = analyze::asked(area);
    if area.is_empty() { return false; }
    // The area may be named only in the path of the file.
    (!task.is_empty() && analyze::fits(&area, &task.join(" "), "") >= 1.5) || files.iter().any(|f| { let w = analyze::words(f); area.iter().all(|a| w.contains(a)) })
}
/// Whether a problem belongs to this piece of work: the same file or folder, the same area, or the same words.
fn touches(q: &Value, task: &[String], files: &[String]) -> bool {
    let s = |k: &str| q[k].as_str().unwrap_or("");
    if q["files"].as_array().into_iter().flatten().filter_map(|f| f.as_str()).any(|f| { let f = f.split(':').next().unwrap_or(""); files.iter().any(|w| same_place(f, w)) }) { return true; }
    about(s("area"), task, files) || analyze::fits(task, &format!("{} {}", s("title"), s("area")), s("detail")) >= 0.9
}
/// For agents, before they change something: what the last test run saw go wrong there.
pub async fn near(app: &App, p: &str, task: &str, files: &[String]) -> Result<Vec<Value>, Fail> {
    let all = broken(&app.db, p).await?;
    if all.is_empty() { return Ok(vec![]); }
    let (want, base) = (analyze::asked(task), format!("{}/{}/tests", app.set.public_url, vault::slugs(app, p).await?));
    Ok(all.iter().filter(|q| touches(q, &want, files)).take(8).map(|q| told(q, &base)).collect())
}
/// And when the parts of the app that this work is about last passed, and where.
pub async fn passed_near(app: &App, p: &str, task: &str, files: &[String]) -> Result<Vec<Value>, Fail> {
    let want = analyze::asked(task);
    Ok(lab::coverage(&app.db, p).await?.into_iter().filter(|a| about(a["area"].as_str().unwrap_or(""), &want, files)).take(12).map(|a| {
        let mut v = json!({ "area": a["area"], "last_passed": if a["passedAt"].is_null() { json!("never") } else { json!({ "target": spot(&a["passedPlace"]), "version": a["passedVersion"], "age": age(a["passedAt"].as_i64().unwrap_or(0)) }) }, "last_result": a["result"] });
        if a["role"] != "" { v["as"] = a["role"].clone(); }
        v
    }).collect())
}
fn spot(place: &Value) -> Value { match place.as_str() { Some("") | None => json!("not said"), Some(p) => json!(p) } }
fn age(at: i64) -> String { let m = (now() - at).max(0) / 60_000; if m < 90 { format!("{m} minutes") } else if m < 2880 { format!("{} hours", m / 60) } else { format!("{} days", m / 1440) } }
fn told(q: &Value, base: &str) -> Value {
    let mut v = json!({ "problem": q["title"], "key": q["key"], "what_happened": q["detail"].as_str().unwrap_or("").chars().take(700).collect::<String>(), "area": q["area"], "files": q["files"], "on": match q["lane"].as_str() { Some("") | None => "the main branch", Some(l) => l }, "tested_by": q["computer"], "commit": q["sha"], "seen_since": day(&q["first"]), "open_it": format!("{base}/{}", q["run"]) });
    if q["target"].as_str().is_some_and(|t| !t.is_empty()) { v["target"] = q["target"].clone(); v["version"] = q["targetVersion"].clone(); }
    if q["since"]["version"].as_str().is_some_and(|t| !t.is_empty()) { v["first_failing_version"] = q["since"]["version"].clone(); }
    if q["flaky"] == true { v["flaky"] = json!("It has both failed and passed on the same version"); }
    if !q["noteTitle"].is_null() { v["note"] = q["noteTitle"].clone(); }
    if !q["issueUrl"].is_null() { v["issue"] = q["issueUrl"].clone(); }
    v
}
fn day(ms: &Value) -> String { vault::day(ms) }

pub async fn list(State(app): St, who: Caller, Path(p): Path<String>) -> Out {
    enter(&app, &who, &p, Role::Read, who.reads()).await?;
    let db = &app.db;
    let runs = rows!(db, &format!("{RUN} ORDER BY r.state IN ('waiting','asked','running') DESC, coalesce(r.finished, r.created) DESC LIMIT 100) x"), &p);
    let computers = rows!(db, "SELECT to_jsonb(x) FROM (SELECT t.id, t.user_id \"user\", u.name, t.hours, t.mail, t.agents_ask \"agentsAsk\", t.agents, t.ready, t.ready_at \"readyAt\", t.created, t.wrote, t.quiet, k.used seen, coalesce(k.used > now_ms() - 150000, false) online, k.n > 0 connected, k.lock \"publicKey\", (SELECT coalesce(jsonb_agg(jsonb_build_object('name', s.name, 'at', s.at, 'by', b.name) ORDER BY s.name), '[]') FROM tester_secrets s JOIN users b ON b.id = s.set_by WHERE s.tester = t.id) logins FROM testers t JOIN users u ON u.id = t.user_id LEFT JOIN LATERAL (SELECT max(used) used, count(*) n, max(public_key) lock FROM tokens WHERE user_id = t.user_id AND project_id = $1) k ON true WHERE t.project_id = $1 ORDER BY t.created) x", &p);
    let set = one!(db, "SELECT tests FROM projects WHERE id = $1", &p).unwrap_or_default();
    Ok(Json(json!({ "runs": runs, "computers": computers, "broken": broken_all(db, &p).await?, "untested": untested(db, &p).await?, "areas": lab::coverage(db, &p).await?, "plans": lab::plans(db, &p).await?, "kits": lab::kits(db, &p).await?, "settings": { "files": set["files"] != false, "issues": set["issues"] == true, "github": one!(db, "SELECT to_jsonb(repo) FROM github WHERE project_id = $1", &p) }, "canMail": crate::mail::on() })))
}
pub async fn show(State(app): St, who: Caller, Path((p, n)): Path<(String, i32)>) -> Out {
    enter(&app, &who, &p, Role::Read, who.reads()).await?;
    let db = &app.db;
    let Some(mut r) = one!(db, &format!("{RUN} AND r.number = $2) x"), &p, n) else { return fail(404, format!("There is no test run {n}.")) };
    r["cases"] = json!(rows!(db, "SELECT jsonb_build_object('n', c.n, 'result', c.result, 'detail', c.detail, 'title', (SELECT r.cells->>'c1' FROM sheet_rows r JOIN sheets s ON s.project_id = $1 AND s.number = r.sheet AND s.kind = 'cases' WHERE r.project_id = $1 AND r.n = c.n)) FROM case_results c WHERE c.project_id = $1 AND c.run = $2 ORDER BY c.result = 'passed', c.n", &p, n));
    r["areas"] = json!(rows!(db, "SELECT jsonb_build_object('area', area, 'role', role, 'passed', passed, 'failed', failed, 'blocked', blocked) FROM test_areas WHERE project_id = $1 AND run = $2 ORDER BY area, role", &p, n));
    r["problems"] = json!(rows!(db, "SELECT to_jsonb(x) FROM (SELECT q.place, q.key, q.title, q.detail, q.area, q.files, q.blocked, q.cause, q.link, q.note, n.title \"noteTitle\", q.solved, s.name \"solvedBy\", (SELECT coalesce(jsonb_agg(jsonb_build_object('id', f.id, 'name', f.name, 'kind', f.kind, 'size', f.size) ORDER BY f.kind = 'text/plain', f.name), '[]') FROM test_files f WHERE f.project_id = $1 AND f.run = $2 AND f.problem = q.place) attachments, (SELECT i.url FROM test_issues i WHERE i.project_id = $1 AND i.place = r.place AND i.key = q.key AND r.lane = '') \"issueUrl\", (SELECT count(*) FROM test_problems q2 JOIN test_runs r2 ON r2.project_id = $1 AND r2.number = q2.run AND r2.state = 'done' AND r2.lane = r.lane AND r2.place = r.place WHERE q2.project_id = $1 AND q2.key = q.key AND NOT q2.blocked AND r2.finished < r.finished) before FROM test_problems q JOIN test_runs r ON r.project_id = $1 AND r.number = q.run LEFT JOIN notes n ON n.project_id = $1 AND n.number = q.note LEFT JOIN users s ON s.id = q.solved_by WHERE q.project_id = $1 AND q.run = $2 ORDER BY q.blocked, q.place) x", &p, n));
    let keys: Vec<String> = r["problems"].as_array().into_iter().flatten().filter(|q| q["blocked"] != true).filter_map(|q| q["key"].as_str()).map(str::to_string).collect();
    let (lane, place) = (r["lane"].as_str().unwrap_or("").to_string(), r["place"].as_str().unwrap_or("").to_string());
    let past = past(db, &p, &keys).await?;
    for q in r["problems"].as_array_mut().into_iter().flatten() { if let Some(h) = past.get(&(lane.clone(), place.clone(), q["key"].as_str().unwrap_or("").to_string())) { q["history"] = json!(h.marks); q["flaky"] = json!(h.flaky); q["since"] = h.since.clone(); } }
    r["causeWords"] = json!(cause_in_words(r["cause"].as_str().unwrap_or("")));
    // Titles instead of keys, for people who read what a run was asked to look at again.
    r["onlyTitles"] = json!(titles(db, &p, r["only"].as_array().into_iter().flatten().filter_map(|k| k.as_str()).map(str::to_string).collect()).await?);
    // Only a whole run can say that something works again. What it could not test, it does not count.
    r["fixed"] = json!(sqlx::query_scalar::<_, String>("WITH me AS (SELECT * FROM test_runs WHERE project_id = $1 AND number = $2 AND state = 'done'), was AS (SELECT r.number FROM test_runs r, me WHERE NOT me.partial AND me.passed + me.failed > 0 AND r.project_id = $1 AND r.state = 'done' AND NOT r.partial AND r.passed + r.failed > 0 AND r.lane = me.lane AND r.place = me.place AND r.computer = me.computer AND r.finished < me.finished ORDER BY r.finished DESC LIMIT 1)
        SELECT title FROM (SELECT DISTINCT ON (key) key, title FROM (SELECT q.key, q.title, q.run FROM test_problems q, was WHERE q.project_id = $1 AND q.run = was.number AND NOT q.blocked UNION ALL SELECT q.key, q.title, q.run FROM test_problems q JOIN test_runs r ON r.project_id = $1 AND r.number = q.run, me WHERE me.partial AND q.project_id = $1 AND q.key = ANY(me.worked) AND NOT q.blocked AND q.run < me.number AND q.solved = me.finished) a ORDER BY key, run DESC) q WHERE NOT EXISTS (SELECT 1 FROM test_problems n WHERE n.project_id = $1 AND n.run = $2 AND (n.key = q.key)) ORDER BY title").bind(&p).bind(n).fetch_all(db).await?);
    Ok(Json(r))
}
async fn titles(db: &sqlx::PgPool, p: &str, keys: Vec<String>) -> Result<Vec<String>, Fail> {
    if keys.is_empty() { return Ok(vec![]); }
    let known: HashMap<String, String> = sqlx::query_as::<_, (String, String)>("SELECT DISTINCT ON (key) key, title FROM test_problems WHERE project_id = $1 AND key = ANY($2) ORDER BY key, run DESC").bind(p).bind(&keys).fetch_all(db).await?.into_iter().collect();
    Ok(keys.into_iter().map(|k| known.get(&k).cloned().unwrap_or(k)).collect())
}

struct Seen { key: String, title: String, detail: String, area: String, files: Vec<String>, blocked: bool, cause: String, link: String, note: Option<i32> }
/// A result. With `run` it answers a run somebody asked for, without it it is one the computer started by itself.
pub async fn report(State(app): St, who: Caller, Path(p): Path<String>, Json(j): Json<Value>) -> Out {
    if !who.machine() { return fail(403, "Only a test computer reports test runs. An admin adds one on the Tests page."); }
    enter(&app, &who, &p, Role::Write, "tests").await?;
    app.limit(format!("test {}", who.user), 30.0, 10.0)?;
    let (passed, failed, blocked) = (count(&j, "passed")?, count(&j, "failed")?, count(&j, "blocked")?);
    let answers = j["cases"].as_array().map_or(&[][..], |a| a);
    if answers.len() > 2000 { return fail(413, "Send at most 2000 cases in one run."); }
    for a in answers { if !["passed", "failed", "blocked"].contains(&a["result"].as_str().unwrap_or("")) || a["case"].is_null() { return fail(400, "Each of the cases needs case, such as TC-3, and result: passed, failed or blocked."); } }
    // Whoever names every case need not count them too.
    let counted = |k: &str, n: i32| if j[k].is_null() { answers.iter().filter(|a| a["result"] == k).count() as i32 } else { n };
    let (passed, failed, blocked) = (counted("passed", passed), counted("failed", failed), counted("blocked", blocked));
    if answers.is_empty() && ["passed", "failed", "blocked"].iter().all(|k| j[*k].is_null()) { return fail(400, "Say how many tests passed, failed and were blocked."); }
    let (mut commit, say, url) = (text(&j, "commit", 64).to_lowercase(), code::hide_keys(&text(&j, "summary", 8000)), link(&j, "url")?);
    if !commit.is_empty() && !(commit.len() >= 7 && commit.bytes().all(|b| b.is_ascii_hexdigit())) { return fail(400, "commit is the id of a Git commit, at least 7 characters."); }
    let mut goal = target(&j)?;
    let (mut why, why_said) = cause(&j["blocked_cause"]);
    let given = j["problems"].as_array().map_or(&[][..], |a| a);
    if given.len() > 300 { return fail(413, "Send at most 300 problems in one run."); }
    let (mut seen, mut lost): (Vec<Seen>, Vec<String>) = (vec![], vec![]);
    for q in given {
        let q = if q.is_string() { json!({ "title": q }) } else { q.clone() };
        let title = code::hide_keys(&text(&q, "title", 200).replace(['\n', '\r'], " "));
        if title.is_empty() { return fail(400, "Every problem needs a title."); }
        let k = match text(&q, "key", 200) { k if k.is_empty() => key(&title), k => match stable(&k) { Some(k) => k, None => return fail(400, format!("\"{k}\" is no key. Use small letters, digits and - . _ /, such as checkout/pay-button.")) } };
        let named = text(&q, "note", 160);
        let note: Option<i32> = if named.is_empty() { None } else { sqlx::query_scalar("SELECT number FROM notes WHERE project_id = $1 AND lower(title) = lower($2)").bind(&p).bind(&named).fetch_optional(&app.db).await? };
        if !named.is_empty() && note.is_none() { lost.push(named); }
        seen.push(Seen { key: k, title, detail: code::hide_keys(&text(&q, "detail", 6000)), area: text(&q, "area", 80), files: q["files"].as_array().into_iter().flatten().filter_map(|f| f.as_str()).map(|f| f.trim().replace('\\', "/")).filter(|f| !f.is_empty() && f.len() <= 300 && !f.contains(char::is_control)).take(40).collect(), blocked: q["blocked"] == true, cause: cause(if q["cause"].is_null() { &q["blocked_cause"] } else { &q["cause"] }).0, link: link(&q, "link")?, note });
    }
    let agent = text(&j, "agent", 40);
    let mut at = place(&app.db, &p, &j).await?;
    let began = j["minutes"].as_i64().map(|m| now() - m.clamp(0, 10_080) * 60_000);
    let was = broken(&app.db, &p).await?;
    let mut tx = app.db.begin().await?;
    let (mut only, mut start): (Vec<String>, i64) = (vec![], began.unwrap_or_else(now));
    let number = if let Some(n) = j["run"].as_i64() {
        type Row = (String, String, String, Option<i32>, String, Vec<String>, String, String, String, Option<i64>);
        let row: Option<Row> = sqlx::query_as("SELECT state, lane, branch, pull, what, only_keys, place, target_url, target_version, started FROM test_runs WHERE project_id = $1 AND number = $2 AND computer = $3 FOR UPDATE").bind(&p).bind(n as i32).bind(&who.user).fetch_optional(&mut *tx).await?;
        let Some((state, lane, branch, pull, what, keys, spot, to, version, started)) = row else { return fail(404, format!("Test run {n} was not given to this computer.")) };
        if state == "done" { return fail(409, format!("Test run {n} already has its result.")); }
        if state == "waiting" { return fail(409, format!("Nobody has approved test run {n} yet.")); }
        // It tests what it was asked to test. Only what the asker left open can be filled in.
        if !spot.is_empty() { if !goal.place.is_empty() && goal.place != spot { return fail(400, format!("Test run {n} is about {spot}, not {}.", goal.place)); } goal.place = spot; if goal.url.is_empty() { goal.url = to; } if goal.version.is_empty() { goal.version = version; } }
        at = Place { branch, pull, lane }; only = keys; start = started.unwrap_or(start);
        run!(&mut *tx, "UPDATE test_runs SET state = 'done', said = '', doing = NULL, partial = $4, passed = $5, failed = $6, blocked = $7, summary = $8, url = $9, app = $10, sha = CASE WHEN $3 = '' THEN sha ELSE $3 END, started = coalesce(started, $11, now_ms()), finished = now_ms() WHERE project_id = $1 AND number = $2", &p, n as i32, &commit, j["partial"].as_bool().unwrap_or(!what.is_empty() || !only.is_empty()) || !only.is_empty(), passed, failed, blocked, &say, &url, &agent, began);
        n as i32
    } else {
        let n: i32 = sqlx::query_scalar("UPDATE projects SET next_run = next_run + 1 WHERE id = $1 RETURNING next_run - 1").bind(&p).fetch_one(&mut *tx).await?;
        run!(&mut *tx, "INSERT INTO test_runs (project_id, number, state, computer, app, branch, pull, sha, lane, partial, passed, failed, blocked, summary, url, started, finished) VALUES ($1, $2, 'done', $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, now_ms())", &p, n, &who.user, &agent, &at.branch, at.pull, &commit, &at.lane, j["partial"] == true, passed, failed, blocked, &say, &url, began);
        n
    };
    // Which version was live there when the run began. A minute of grace, because two clocks are never quite the same.
    if let Some(c) = placed(&mut *tx, &p, &mut goal, &commit, start + 60_000).await? { if commit.is_empty() && at.lane.is_empty() { commit = c; } }
    let mut unknown = vec![];
    let mut worked: Vec<String> = j["works_again"].as_array().into_iter().flatten().filter_map(|t| t.as_str()).take(300).flat_map(named).collect();
    let mut areas = lab::areas(&j)?;
    let counts = areas.is_empty();
    for a in answers {
        let Some((n, title, area)) = crate::sheets::case_of(&mut tx, &p, &a["case"]).await? else { unknown.push(a["case"].clone()); continue };
        let (result, detail) = (a["result"].as_str().unwrap_or(""), code::hide_keys(&text(a, "detail", 6000)));
        run!(&mut *tx, "INSERT INTO case_results (project_id, n, run, result, detail) VALUES ($1, $2, $3, $4, $5) ON CONFLICT (project_id, n, run) DO UPDATE SET result = excluded.result, detail = excluded.detail", &p, n, number, result, &detail);
        let area: String = area.trim().chars().take(80).collect();
        if counts && !area.is_empty() { areas.add(&area, "", result, 1); }
        // A case that failed is a problem like any other, so the next agent hears of it. Not twice, if it was named as one already.
        let name: String = format!("TC-{n} {title}").chars().take(200).collect();
        if result == "passed" { worked.push(key(&name)); }
        else if seen.len() < 300 && !seen.iter().any(|q| q.key == key(&title) || q.title.split([' ', ':']).next().is_some_and(|w| w.eq_ignore_ascii_case(&format!("TC-{n}")))) { seen.push(Seen { key: key(&name), title: name, detail, area, files: vec![], blocked: result == "blocked", cause: String::new(), link: String::new(), note: None }); }
    }
    // Whoever was asked for certain problems only, tested as many, and does not name one, saw it working.
    if !only.is_empty() && blocked == 0 && passed > 0 && passed + failed >= only.len() as i32 { worked.extend(only.iter().filter(|k| !seen.iter().any(|q| &q.key == *k)).cloned()); }
    // One reason for most of it is the reason of the run.
    if why.is_empty() && blocked > 0 {
        let mut by: HashMap<&str, i32> = HashMap::new(); for q in seen.iter().filter(|q| q.blocked && !q.cause.is_empty()) { *by.entry(&q.cause).or_default() += 1; }
        if let Some((c, n)) = by.into_iter().max_by_key(|x| x.1) { if n * 2 > blocked { why = c.to_string(); } }
    }
    for (i, q) in seen.iter().enumerate() {
        areas.saw(&q.area, q.blocked);
        run!(&mut *tx, "INSERT INTO test_problems (project_id, run, place, key, title, detail, area, files, blocked, link, note, cause) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12)", &p, number, i as i32 + 1, &q.key, &q.title, &q.detail, &q.area, &q.files, q.blocked, &q.link, q.note, &q.cause);
    }
    worked.retain(|k| !seen.iter().any(|q| &q.key == k)); worked.sort(); worked.dedup(); worked.truncate(2600);
    run!(&mut *tx, "UPDATE test_runs SET place = $3, target_url = $4, target_version = $5, deploy = $6, cause = $7, cause_said = $8, worked = $9, sha = CASE WHEN $10 = '' THEN sha ELSE $10 END WHERE project_id = $1 AND number = $2", &p, number, &goal.place, &goal.url, &goal.version, goal.deploy, if blocked > 0 { why.as_str() } else { "" }, if blocked > 0 { why_said.as_str() } else { "" }, &worked, &commit);
    areas.keep(&mut tx, &p, number).await?;
    // A run of one part cannot clear the rest, so it names what it saw working again. On that place only.
    let cleared = if worked.is_empty() { 0 } else { run!(&mut *tx, "UPDATE test_problems q SET solved = (SELECT finished FROM test_runs WHERE project_id = $1 AND number = $3), solved_by = $5 FROM test_runs r WHERE r.project_id = $1 AND r.number = q.run AND r.lane = $4 AND (r.place = $6 OR r.place = '') AND q.project_id = $1 AND q.key = ANY($2) AND q.run <> $3 AND q.solved IS NULL AND NOT q.blocked", &p, &worked, number, &at.lane, &who.user, &goal.place) };
    announce(&mut *tx, &p, "tests").await?;
    tx.commit().await?;
    wrote(&app, &p, &who).await?;
    let is = broken(&app.db, &p).await?;
    let id = |q: &Value| (q["lane"].as_str().unwrap_or("").to_string(), q["target"].as_str().unwrap_or("").to_string(), q["key"].as_str().unwrap_or("").to_string());
    let (old, new): (HashSet<Spot>, HashSet<Spot>) = (was.iter().map(id).collect(), is.iter().map(id).collect());
    // An older run that named no place counts as the same one, so naming it for the first time is no news.
    let knew = |q: &Value| { let (l, t, k) = id(q); old.contains(&(l.clone(), t, k.clone())) || old.contains(&(l, String::new(), k)) };
    let fresh: Vec<&Value> = is.iter().filter(|q| q["run"] == number && !knew(q)).collect();
    let again: Vec<&Value> = was.iter().filter(|q| { let (l, t, k) = id(q); !new.contains(&(l.clone(), t, k.clone())) && !new.contains(&(l, goal.place.clone(), k)) }).collect();
    let unsure: Vec<String> = seen.iter().filter(|q| !q.blocked && !new.contains(&(at.lane.clone(), goal.place.clone(), q.key.clone()))).map(|q| q.title.clone()).collect();
    let base = format!("{}/{}/tests", app.set.public_url, vault::slugs(&app, &p).await?);
    if at.lane.is_empty() { outside::found(&app, &p, &goal.place, &fresh, &again, number); }
    github::tested(&app, &p, number);
    let mut out = json!({ "number": number, "result": if failed > 0 { "failed" } else if blocked > 0 { "blocked" } else { "passed" }, "new_problems": fresh.iter().map(|q| q["title"].clone()).collect::<Vec<_>>(), "url": format!("{base}/{number}") });
    if blocked > 0 { out["not_tested"] = json!(format!("{blocked} could not be tested: {}", cause_in_words(&why))); }
    if !again.is_empty() { out["works_again"] = json!(again.iter().map(|q| q["title"].clone()).collect::<Vec<_>>()); }
    if !unsure.is_empty() { out["flaky"] = json!(unsure); }
    if cleared > 0 { out["cleared"] = json!(cleared); }
    if !lost.is_empty() { out["notes_not_found"] = json!(lost); }
    if !unknown.is_empty() { out["cases_not_found"] = json!(unknown); }
    if given.iter().any(|q| q["attachments"].as_array().is_some_and(|a| !a.is_empty())) { out["attachments"] = json!(if lab::keeps_files(&app.db, &p).await? { "Files are sent by the program: counterpart tester report <file.json>, or counterpart tester attach <run> <key> <file>." } else { "This project keeps no files of test runs." }); }
    Ok(Json(out))
}

pub struct Order<'a> { pub computer: &'a str, pub state: &'a str, pub branch: &'a str, pub pull: Option<i32>, pub lane: &'a str, pub build: Option<&'a Value>, pub sha: &'a str, pub what: &'a str, pub only: &'a [String], pub target: &'a Target, pub by: Option<&'a str>, pub with: Option<&'a str>, pub plan: Option<&'a str>, pub said: &'a str }
/// Puts a run in line. The same thing asked twice is tested once, and both who asked get the result.
pub async fn line_up(tx: &mut sqlx::PgConnection, p: &str, o: Order<'_>) -> Result<(i32, String, bool), Fail> {
    run!(&mut *tx, "SELECT 1 FROM projects WHERE id = $1 FOR UPDATE", p);
    let same: Option<(i32, String)> = if o.state == "lost" { None } else { sqlx::query_as("SELECT number, state FROM test_runs WHERE project_id = $1 AND computer = $2 AND lane = $3 AND what = $4 AND only_keys = $6 AND place = $7 AND build IS NOT DISTINCT FROM $10 AND ((target_version = $8 AND (state = 'asked' OR state = $5 OR (state = 'running' AND $8 <> ''))) OR (place <> '' AND state = $5 AND started IS NULL AND plan IS NOT NULL AND plan = $9)) ORDER BY number LIMIT 1").bind(p).bind(o.computer).bind(o.lane).bind(o.what).bind(o.state).bind(o.only).bind(&o.target.place).bind(&o.target.version).bind(o.plan).bind(o.build).fetch_optional(&mut *tx).await? };
    if let Some((n, s)) = same {
        run!(&mut *tx, "UPDATE test_runs SET also = CASE WHEN $3::text IS NULL OR $3 = ANY(also) OR asked_by IS NOT DISTINCT FROM $3 THEN also ELSE also || $3 END, target_version = $4, target_url = $5, deploy = $6 WHERE project_id = $1 AND number = $2", p, n, o.by, &o.target.version, &o.target.url, o.target.deploy);
        return Ok((n, s, true));
    }
    if o.state != "lost" && sqlx::query_scalar::<_, i64>("SELECT count(*) FROM test_runs WHERE project_id = $1 AND state IN ('waiting','asked')").bind(p).fetch_one(&mut *tx).await? >= 20 { return fail(429, "20 test runs are in line already. Cancel some first."); }
    let n: i32 = sqlx::query_scalar("UPDATE projects SET next_run = next_run + 1 WHERE id = $1 RETURNING next_run - 1").bind(p).fetch_one(&mut *tx).await?;
    run!(&mut *tx, "INSERT INTO test_runs (project_id, number, state, computer, branch, pull, sha, lane, partial, what, asked_by, asked_with, place, target_url, target_version, deploy, only_keys, plan, said, build, finished) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16, $17, $18, $19, $20, CASE WHEN $3 = 'lost' THEN now_ms() END)", p, n, o.state, o.computer, o.branch, o.pull, o.sha, o.lane, !o.what.is_empty() || !o.only.is_empty(), o.what, o.by, o.with, &o.target.place, &o.target.url, &o.target.version, o.target.deploy, o.only, o.plan, o.said, o.build);
    Ok((n, o.state.to_string(), false))
}
/// Somebody wants something tested now: a branch, a pull request, or the app where it runs. An agent's wish waits for a person, unless an admin allowed it for that place.
pub async fn ask(State(app): St, who: Caller, Path(p): Path<String>, Json(j): Json<Value>) -> Out {
    let room = enter(&app, &who, &p, Role::Write, "requests").await?;
    app.limit(format!("ask test {} {p}", who.user), 20.0, 5.0)?;
    let build = built(&j)?;
    let (mut at, what, computer, mut goal) = (place(&app.db, &p, &j).await?, text(&j, "what", 2000), text(&j, "computer", 60), target(&j)?);
    if let Some(k) = code::find_key(&what) { return fail(400, format!("This contains what looks like a real {k}. Leave it out.")); }
    // Each app keeps a history of its own, apart from the code and from other apps.
    if let Some(b) = &build { at.lane = format!("app {}", b["name"].as_str().unwrap_or("")).trim_end().into(); }
    let mut only: Vec<String> = vec![];
    for k in j["only"].as_array().into_iter().flatten().filter_map(|k| k.as_str()).take(100) {
        let names = named(k);
        // By its key, or by the title it has now.
        let k: Option<String> = sqlx::query_scalar("SELECT key FROM test_problems WHERE project_id = $1 AND (key = ANY($2) OR key = $3 OR lower(title) = lower($3)) ORDER BY run DESC LIMIT 1").bind(&p).bind(&names).bind(k.trim()).fetch_optional(&app.db).await?;
        match k { Some(k) if !only.contains(&k) => only.push(k), Some(_) => {} None => return fail(404, format!("No test run has seen a problem called \"{}\".", names[0])) }
    }
    only.sort();
    placed(&app.db, &p, &mut goal, "", now()).await?;
    // Running code of a branch and using a running app are two different permissions, and some runs need both.
    let need: Vec<&str> = if goal.place.is_empty() { vec!["code"] } else if at.lane.is_empty() { vec![goal.place.as_str()] } else { vec![goal.place.as_str(), "code"] };
    // The one named, or one that may start at once, or the one that was seen last.
    let pick: Option<(String, String, bool, Option<Value>)> = sqlx::query_as("SELECT t.user_id, u.name, t.agents @> $4, t.ready FROM testers t JOIN users u ON u.id = t.user_id WHERE t.project_id = $1 AND ($2 = '' OR lower(u.name) = lower($2) OR t.id = $2) ORDER BY (t.agents @> $4 AND $3) DESC, (SELECT max(used) FROM tokens k WHERE k.user_id = t.user_id) DESC NULLS LAST, t.created LIMIT 1").bind(&p).bind(&computer).bind(!who.person).bind(&need).fetch_optional(&app.db).await?;
    let Some((computer, name, free, ready)) = pick else { return if computer.is_empty() { fail(409, "This project has no test computer yet. An admin adds one on the Tests page.") } else { fail(404, format!("There is no test computer called \"{computer}\".")) } };
    if let Some(why) = ready.as_ref().and_then(|r| lab::unfit(r, &goal.place)) { return fail(409, format!("{name} cannot do this now: {why}")); }
    let with: Option<String> = match &who.token { Some(t) => sqlx::query_scalar("SELECT name FROM tokens WHERE id = $1").bind(&t.id).fetch_optional(&app.db).await?, None => None };
    let head: Option<String> = match at.pull { Some(n) => sqlx::query_scalar("SELECT head FROM pulls WHERE project_id = $1 AND number = $2").bind(&p).bind(n).fetch_optional(&app.db).await?, None => None };
    let head = head.unwrap_or_default().split(' ').next().unwrap_or("").to_string();
    let mut tx = app.db.begin().await?;
    let (n, state, already) = line_up(&mut tx, &p, Order { computer: &computer, build: build.as_ref(), state: if who.person || (free && build.is_none()) { "asked" } else { "waiting" }, branch: &at.branch, pull: at.pull, lane: &at.lane, sha: &head, what: &what, only: &only, target: &goal, by: Some(&who.user), with: with.as_deref(), plan: None, said: "" }).await?;
    if !already { audit(&mut *tx, &room.org, Some(&p), &who.user, "tests.asked", &format!("{n}, {}", if !goal.place.is_empty() { &goal.place } else if at.lane.is_empty() { "the main branch" } else { &at.lane })).await?; }
    announce(&mut *tx, &p, "tests").await?;
    tx.commit().await?;
    let line: i64 = sqlx::query_scalar("SELECT count(*) FROM test_runs WHERE computer = $1 AND (state = 'running' OR state = 'asked') AND number < $2").bind(&computer).bind(n).fetch_one(&app.db).await?;
    if state == "running" || state == "asked" { github::testing(&app, &p, n); }
    let mut out = json!({ "number": n, "state": state, "computer": name, "url": format!("{}/{}/tests/{n}", app.set.public_url, vault::slugs(&app, &p).await?) });
    if already { out["already"] = json!(true); }
    if state == "asked" { out["ahead_of_it"] = json!(line); }
    if !goal.place.is_empty() { out["target"] = json!({ "place": goal.place, "url": goal.url, "version": goal.version }); }
    Ok(Json(out))
}
/// The next run that waits for this computer. Holds the line for up to `wait` seconds, so it starts at once.
/// `idle` comes from the program on that computer: whatever it had taken before has no one working on it any more.
pub async fn next(State(app): St, who: Caller, Path(p): Path<String>, Json(j): Json<Value>) -> Out {
    if !who.machine() { return fail(403, "Only a test computer takes test runs."); }
    enter(&app, &who, &p, Role::Write, "tests").await?;
    if j["idle"] == true && run!(&app.db, "UPDATE test_runs SET state = 'lost', finished = now_ms(), doing = NULL, said = 'The test computer started again before it had a result.' WHERE project_id = $1 AND computer = $2 AND state = 'running'", &p, &who.user) > 0 { announce(&app.db, &p, "tests").await?; }
    let (minutes, end) = (j["minutes"].as_i64().unwrap_or(360).clamp(1, 1440), std::time::Instant::now() + std::time::Duration::from_secs(j["wait"].as_u64().unwrap_or(0).min(45)));
    loop {
        // The one run is chosen first, on its own. Inside the join, Postgres may choose again for each row it looks at, and take several.
        // kit: which version of the shared scripts it starts with, if this computer uses them.
        let got = one!(&app.db, "WITH n AS MATERIALIZED (SELECT number FROM test_runs WHERE project_id = $1 AND computer = $2 AND state = 'asked' ORDER BY number LIMIT 1 FOR UPDATE SKIP LOCKED) UPDATE test_runs r SET state = 'running', started = now_ms(), due = now_ms() + ($3::bigint + 15) * 60000, kit = CASE WHEN $4 THEN (SELECT version FROM test_kits WHERE project_id = $1 AND state = 'on') END FROM n WHERE r.project_id = $1 AND r.number = n.number RETURNING jsonb_build_object('run', r.number, 'branch', r.branch, 'pull', r.pull, 'commit', r.sha, 'what', r.what, 'only', r.only_keys, 'target', CASE WHEN r.place <> '' THEN jsonb_build_object('place', r.place, 'url', r.target_url, 'version', r.target_version) END, 'build', r.build, 'kit', r.kit, 'asked_by', (SELECT name FROM users WHERE id = r.asked_by))", &p, &who.user, minutes, j["kit"] == true);
        if let Some(mut v) = got {
            let only: Vec<String> = v["only"].as_array().into_iter().flatten().filter_map(|k| k.as_str()).map(str::to_string).collect();
            if !only.is_empty() { v["only_titles"] = json!(titles(&app.db, &p, only).await?); }
            announce(&app.db, &p, "tests").await?;
            github::testing(&app, &p, v["run"].as_i64().unwrap_or(0) as i32);
            return Ok(Json(v));
        }
        if std::time::Instant::now() >= end { return Ok(Json(json!({ "run": null }))); }
        tokio::time::sleep(std::time::Duration::from_secs(1)).await;
    }
}
pub async fn act(State(app): St, who: Caller, Path((p, n, action)): Path<(String, i32, String)>, Json(j): Json<Value>) -> Out {
    if action == "lost" || action == "doing" {
        // The computer could not do it, or says how far it is. Only its own words, never the output of a command, because that could hold code.
        if !who.machine() { return fail(403, "Only the test computer can say this."); }
        enter(&app, &who, &p, Role::Write, "tests").await?;
        let done = if action == "lost" { run!(&app.db, "UPDATE test_runs SET state = 'lost', finished = now_ms(), doing = NULL, said = $4 WHERE project_id = $1 AND number = $2 AND computer = $3 AND state = 'running'", &p, n, &who.user, code::hide_keys(&text(&j, "why", 300))) }
            else { run!(&app.db, "UPDATE test_runs SET doing = $4 WHERE project_id = $1 AND number = $2 AND computer = $3 AND state = 'running'", &p, n, &who.user, json!({ "done": count(&j, "done")?, "total": count(&j, "total")?, "text": code::hide_keys(&text(&j, "text", 200)), "at": now() })) };
        if done > 0 { announce(&app.db, &p, "tests").await?; if action == "lost" { github::tested(&app, &p, n); } }
        return Ok(Json(json!({ "ok": true })));
    }
    who.person()?;
    let room = enter(&app, &who, &p, Role::Write, "").await?;
    let done = match action.as_str() {
        "approve" => run!(&app.db, "UPDATE test_runs SET state = 'asked', approved_by = $3 WHERE project_id = $1 AND number = $2 AND state = 'waiting'", &p, n, &who.user),
        "cancel" => run!(&app.db, "UPDATE test_runs SET state = 'cancelled', finished = now_ms(), doing = NULL, said = $3 WHERE project_id = $1 AND number = $2 AND state IN ('waiting','asked','running')", &p, n, format!("Cancelled by {}.", who.name)),
        // For good on this branch and place, or until a later run sees it again. What could not be tested was never broken, so it cannot be solved.
        "solved" => run!(&app.db, "UPDATE test_problems q SET solved = now_ms(), solved_by = $4 FROM test_runs r, test_runs me WHERE me.project_id = $1 AND me.number = $2 AND r.project_id = $1 AND r.number = q.run AND r.lane = me.lane AND r.place = me.place AND q.project_id = $1 AND q.key = $3 AND q.solved IS NULL AND NOT q.blocked", &p, n, text(&j, "key", 120), &who.user),
        _ => return fail(404, "Unknown action."),
    };
    if done == 0 { return fail(409, "This changed in the meantime. Look again."); }
    if action != "solved" { audit(&app.db, &room.org, Some(&p), &who.user, if action == "approve" { "tests.approved" } else { "tests.cancelled" }, &n.to_string()).await?; }
    announce(&app.db, &p, "tests").await?;
    github::tested(&app, &p, n);
    Ok(Json(json!({ "ok": true })))
}

// ---- the computers ----
async fn free_name(app: &App, p: &str, name: &str, but: &str) -> Result<(), Fail> {
    if name.is_empty() { return fail(400, "Give the test computer a name."); }
    // A person's name on a machine would mislead everyone who reads what it wrote.
    if sqlx::query_scalar::<_, bool>("SELECT EXISTS (SELECT 1 FROM project_members m JOIN users u ON u.id = m.user_id WHERE m.project_id = $1 AND lower(u.name) = lower($2) AND u.id <> $3)").bind(p).bind(name).bind(but).fetch_one(&app.db).await? { return fail(409, "Somebody in this project already has that name."); }
    Ok(())
}
fn hours(j: &Value) -> Result<i32, Fail> { match &j["hours"] { Value::Null => Ok(26), v => match v.as_i64() { Some(h @ 0..=720) => Ok(h as i32), _ => bad("Choose between 1 and 720 hours, or 0 for never.") } } }
/// Where agents may start a run without a person: 'code' for branches and pull requests, and places by their name. The older yes or no means all but production.
fn agents(j: &Value) -> Result<Vec<String>, Fail> {
    if let Some(a) = j["agents"].as_array() {
        let mut out: Vec<String> = a.iter().filter_map(|x| x.as_str()).map(str::to_string).collect(); out.sort(); out.dedup();
        return if out.iter().all(|x| x == "code" || PLACES.contains(&x.as_str())) { Ok(out) } else { bad("Agents may be allowed code, staging, preview and production.") };
    }
    Ok(if j["agentsAsk"] == true { ["code", "staging", "preview"].map(str::to_string).to_vec() } else { vec![] })
}
async fn new_key(tx: &mut sqlx::PgConnection, p: &str, user: &str, name: &str) -> Result<String, Fail> {
    let token = format!("cpa_{}", random(32));
    run!(&mut *tx, "DELETE FROM tokens WHERE project_id = $1 AND user_id = $2", p, user);
    run!(&mut *tx, "INSERT INTO tokens (id, hash, kind, user_id, project_id, name, scopes) VALUES ($1, $2, 'machine', $3, $4, $5, $6)", new_id(), sha(&token), user, p, name, MAY.map(str::to_string).to_vec());
    Ok(token)
}
pub async fn add(State(app): St, who: Caller, Path(p): Path<String>, Json(j): Json<Value>) -> Out {
    who.person()?;
    let room = enter(&app, &who, &p, Role::Admin, "").await?;
    let (name, hours, agents) = (text(&j, "name", 40), hours(&j)?, agents(&j)?);
    free_name(&app, &p, &name, "").await?;
    let mut tx = app.db.begin().await?;
    run!(&mut *tx, "SELECT 1 FROM projects WHERE id = $1 FOR UPDATE", &p);
    if sqlx::query_scalar::<_, i64>("SELECT count(*) FROM testers WHERE project_id = $1").bind(&p).fetch_one(&mut *tx).await? >= 10 { return fail(409, "A project can have 10 test computers."); }
    let (id, user) = (new_id(), ops::robot(&mut tx, &name).await?);
    run!(&mut *tx, "UPDATE users SET tester = true WHERE id = $1", &user);
    // It may only read here. Its key adds notes and results to that, see enter().
    run!(&mut *tx, "INSERT INTO project_members (project_id, user_id, role, area) VALUES ($1, $2, 'read', 'Tests the project')", &p, &user);
    run!(&mut *tx, "INSERT INTO testers (id, project_id, user_id, hours, mail, agents, agents_ask, created_by) VALUES ($1, $2, $3, $4, $5, $6, 'code' = ANY($6), $7)", &id, &p, &user, hours, j["mail"] != false, &agents, &who.user);
    let token = new_key(&mut tx, &p, &user, &name).await?;
    audit(&mut *tx, &room.org, Some(&p), &who.user, "tester.added", &name).await?;
    announce(&mut *tx, &p, "people").await?;
    announce(&mut *tx, &p, "tests").await?;
    tx.commit().await?;
    Ok(Json(json!({ "id": id, "token": token })))
}
pub async fn mine(app: &App, p: &str, id: &str) -> Result<(String, String), Fail> {
    match sqlx::query_as("SELECT t.user_id, u.name FROM testers t JOIN users u ON u.id = t.user_id WHERE t.project_id = $1 AND t.id = $2").bind(p).bind(id).fetch_optional(&app.db).await? { Some(r) => Ok(r), None => fail(404, "That test computer was removed.") }
}
pub async fn change(State(app): St, who: Caller, Path((p, id)): Path<(String, String)>, Json(j): Json<Value>) -> Out {
    who.person()?;
    let room = enter(&app, &who, &p, Role::Admin, "").await?;
    let ((user, was), name, hours, agents) = (mine(&app, &p, &id).await?, text(&j, "name", 40), hours(&j)?, agents(&j)?);
    free_name(&app, &p, &name, &user).await?;
    let mut tx = app.db.begin().await?;
    run!(&mut *tx, "UPDATE users SET name = $2 WHERE id = $1", &user, &name);
    run!(&mut *tx, "UPDATE tokens SET name = $2 WHERE user_id = $1", &user, &name);
    run!(&mut *tx, "UPDATE testers SET quiet = CASE WHEN hours = $2 THEN quiet END, hours = $2, mail = $3, agents = $4, agents_ask = 'code' = ANY($4) WHERE id = $1", &id, hours, j["mail"] != false, &agents);
    audit(&mut *tx, &room.org, Some(&p), &who.user, "tester.changed", &if was == name { name } else { format!("{was}, now {name}") }).await?;
    announce(&mut *tx, &p, "people").await?;
    announce(&mut *tx, &p, "tests").await?;
    tx.commit().await?;
    Ok(Json(json!({ "ok": true })))
}
pub async fn rekey(State(app): St, who: Caller, Path((p, id)): Path<(String, String)>) -> Out {
    who.person()?;
    let room = enter(&app, &who, &p, Role::Admin, "").await?;
    let (user, name) = mine(&app, &p, &id).await?;
    let mut tx = app.db.begin().await?;
    let token = new_key(&mut tx, &p, &user, &name).await?;
    audit(&mut *tx, &room.org, Some(&p), &who.user, "tester.key", &name).await?;
    tx.commit().await?;
    Ok(Json(json!({ "token": token })))
}
/// Its key stops at once. What it wrote stays, under its name.
pub async fn remove(State(app): St, who: Caller, Path((p, id)): Path<(String, String)>) -> Out {
    who.person()?;
    let room = enter(&app, &who, &p, Role::Admin, "").await?;
    let (user, name) = mine(&app, &p, &id).await?;
    let mut tx = app.db.begin().await?;
    for q in ["DELETE FROM tokens WHERE project_id = $1 AND user_id = $2", "DELETE FROM project_members WHERE project_id = $1 AND user_id = $2", "DELETE FROM testers WHERE project_id = $1 AND user_id = $2", "UPDATE test_runs SET state = 'cancelled', finished = now_ms(), said = 'The test computer was removed.' WHERE project_id = $1 AND computer = $2 AND state IN ('waiting','asked','running')"] { run!(&mut *tx, q, &p, &user); }
    audit(&mut *tx, &room.org, Some(&p), &who.user, "tester.removed", &name).await?;
    announce(&mut *tx, &p, "people").await?;
    announce(&mut *tx, &p, "tests").await?;
    tx.commit().await?;
    Ok(Json(json!({ "ok": true })))
}

// ---- the heartbeat ----
/// A test computer wrote a note or a result, so it is alive. Being connected is not enough: a stuck one is connected too.
pub async fn wrote(app: &App, p: &str, who: &Caller) -> Result<(), Fail> {
    if !who.machine() { return Ok(()); }
    let row: Option<(Option<i64>, bool)> = sqlx::query_as("WITH old AS (SELECT id, quiet FROM testers WHERE project_id = $1 AND user_id = $2 FOR UPDATE) UPDATE testers t SET wrote = now_ms(), quiet = NULL FROM old WHERE t.id = old.id RETURNING old.quiet, t.mail").bind(p).bind(&who.user).fetch_optional(&app.db).await?;
    announce(&app.db, p, "tests").await?;
    if let Some((Some(_), mail)) = row { outside::news(app, p, outside::News { subject: format!("{} is back", crate::mail::named(&who.name)), say: format!("The test computer \"{}\" writes again.", who.name), lines: vec![], page: "tests".into(), mail, also: None, small: None }); }
    Ok(())
}
pub async fn sweep(app: &App) -> Result<(), Fail> {
    // One statement marks and returns them, so with several servers only one tells the team.
    let late: Vec<(String, String, String, i32, bool, Option<i64>, Option<i64>)> = sqlx::query_as("UPDATE testers t SET quiet = now_ms() FROM users u WHERE u.id = t.user_id AND t.hours > 0 AND t.quiet IS NULL AND coalesce(t.wrote, t.created) < now_ms() - t.hours * 3600000::bigint AND NOT EXISTS (SELECT 1 FROM test_plans pl WHERE pl.tester = t.id AND pl.kind = 'time') RETURNING t.project_id, u.name, t.created_by, t.hours, t.mail, t.wrote, (SELECT max(used) FROM tokens k WHERE k.user_id = t.user_id)").fetch_all(&app.db).await?;
    for (p, name, by, hours, mail, wrote, seen) in late {
        let still = seen.is_some_and(|s| s > now() - 600_000);
        let lines = vec![if still { "It is still connected to Counterpart. So it is on, but what it runs may be stuck.".into() } else { "Counterpart has not heard from it either. It may be switched off, or have no internet.".to_string() }, "You hear about this once. The next message comes when it writes again.".into()];
        let say = if wrote.is_some() { format!("The test computer \"{name}\" has not written anything for {hours} hours.") } else { format!("The test computer \"{name}\" was added {hours} hours ago and has not written anything yet.") };
        announce(&app.db, &p, "tests").await?;
        outside::news(app, &p, outside::News { subject: format!("{} has gone quiet", crate::mail::named(&name)), say, lines, page: "tests".into(), mail, also: Some(by), small: None });
    }
    let stuck: Vec<String> = sqlx::query_scalar("UPDATE test_runs SET state = 'lost', finished = now_ms(), doing = NULL, said = 'The test computer never sent a result.' WHERE state = 'running' AND due < now_ms() RETURNING project_id").fetch_all(&app.db).await?;
    for p in stuck { announce(&app.db, &p, "tests").await?; }
    lab::sweep(app).await
}

// ---- for agents ----
/// One line for the start of an agent's work: how the last whole run on the main branch ended.
pub async fn last(db: &sqlx::PgPool, p: &str) -> Result<Value, Fail> {
    let Some(mut v) = one!(db, "SELECT jsonb_build_object('number', r.number, 'at', to_char(to_timestamp(r.finished / 1000.0) AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), 'by', u.name, 'commit', r.sha, 'passed', r.passed, 'failed', r.failed, 'blocked', r.blocked, 'target', r.place, 'version', r.target_version, 'cause', r.cause) FROM test_runs r JOIN users u ON u.id = r.computer WHERE r.project_id = $1 AND r.state = 'done' AND r.lane = '' AND NOT r.partial ORDER BY r.finished DESC LIMIT 1", p) else { return Ok(Value::Null) };
    if v["blocked"].as_i64() > Some(0) { v["not_tested"] = json!(cause_in_words(v["cause"].as_str().unwrap_or(""))); }
    let o = v.as_object_mut().unwrap(); o.remove("cause"); if o["target"] == "" { o.remove("target"); o.remove("version"); }
    Ok(v)
}
/// Whether a run is mostly about what could not be tested. Then it says nothing about the app.
fn could_not(r: &Value) -> bool { let n = |k: &str| r[k].as_i64().unwrap_or(0); n("failed") == 0 && n("blocked") > n("passed") }
fn outcome(r: &Value) -> String { match r["state"].as_str().unwrap_or("") { "waiting" => "waits for a person to approve it", "asked" => "in line", "running" => "running", "lost" => "ended without a result", "cancelled" => "cancelled", _ if r["failed"].as_i64() > Some(0) => "failed", _ if could_not(r) => return format!("could not test: {}", cause_in_words(r["cause"].as_str().unwrap_or(""))), _ if r["blocked"].as_i64() > Some(0) => "passed, but some could not be tested", _ => "passed" }.into() }
fn short(r: &Value) -> Value {
    let mut v = json!({ "run": r["number"], "result": outcome(r), "on": match r["lane"].as_str() { Some("") | None => "the main branch", Some(l) => l }, "commit": r["sha"], "passed": r["passed"], "failed": r["failed"], "blocked": r["blocked"], "only_a_part": r["partial"], "by": r["computer"], "when": day(if r["finished"].is_null() { &r["created"] } else { &r["finished"] }) });
    if r["place"].as_str().is_some_and(|t| !t.is_empty()) { v["target"] = json!({ "place": r["place"], "url": r["targetUrl"], "version": r["targetVersion"] }); if let (Some(d), Some(at)) = (r["deployAt"].as_i64(), r["started"].as_i64().or(r["finished"].as_i64())) { v["target"]["minutes_after_deploy"] = json!((at - d).max(0) / 60_000); } }
    if !r["position"].is_null() { v["place_in_line"] = r["position"].clone(); }
    if !r["doing"].is_null() { v["doing"] = r["doing"].clone(); }
    v
}
/// What the tool test_runs answers: one run in full, or the newest ones and what is broken now. The totals come first, because a long answer may be cut. Fields go out by the alphabet, hence the name.
pub async fn tell(app: &App, who: Caller, p: &str, id: Option<i64>, wait: u64, a: &Value) -> Result<Value, Fail> {
    let base = format!("{}/{}/tests", app.set.public_url, vault::slugs(app, p).await?);
    let Some(n) = id else {
        let v = list(State(app.clone()), who, Path(p.into())).await?.0;
        let (area, limit) = (text(a, "area", 80).to_lowercase(), a["limit"].as_u64().unwrap_or(20).clamp(1, 100) as usize);
        let here = |q: &&Value| area.is_empty() || q["area"].as_str().unwrap_or("").to_lowercase().contains(&area);
        let all: Vec<&Value> = v["broken"].as_array().into_iter().flatten().filter(here).collect();
        let (sure, unsure): (Vec<&Value>, Vec<&Value>) = all.into_iter().partition(|q| q["unsure"] != true);
        let stuck: Vec<Value> = v["untested"].as_array().into_iter().flatten().map(|g| json!({ "cause": g["cause"], "in_words": g["words"], "said": g["said"], "count": g["count"], "target": spot(&g["target"]), "run": g["run"] })).collect();
        let mut out = json!({ "at_a_glance": { "broken": sure.len(), "flaky": unsure.len(), "not_tested": stuck.iter().filter_map(|g| g["count"].as_i64()).sum::<i64>() } });
        match a["group_by"].as_str() {
            Some("cause") => out["not_tested_by_cause"] = json!(v["untested"]),
            Some("area") => { let mut by: std::collections::BTreeMap<String, Vec<Value>> = Default::default(); for q in &sure { by.entry(match q["area"].as_str() { Some("") | None => "no area".into(), Some(a) => a.to_string() }).or_default().push(json!({ "problem": q["title"], "key": q["key"], "target": spot(&q["target"]), "seen_since": day(&q["first"]) })); }
                out["broken_by_area"] = json!(by.into_iter().map(|(a, q)| json!({ "area": a, "count": q.len(), "problems": q.into_iter().take(limit).collect::<Vec<_>>() })).collect::<Vec<_>>()); }
            _ => { out["broken_now"] = json!(sure.iter().take(limit.max(if a["limit"].is_null() { 40 } else { 0 })).map(|q| told(q, &base)).collect::<Vec<_>>()); if !unsure.is_empty() { out["flaky_not_counted"] = json!(unsure.iter().take(limit).map(|q| json!({ "problem": q["title"], "key": q["key"] })).collect::<Vec<_>>()); } if !stuck.is_empty() { out["not_tested"] = json!(stuck); } }
        }
        out["broken_in_total"] = json!(sure.len());
        out["runs"] = json!(v["runs"].as_array().into_iter().flatten().take(limit).map(short).collect::<Vec<_>>());
        out["test_computers"] = json!(v["computers"].as_array().into_iter().flatten().map(|c| json!({ "name": c["name"], "connected_now": c["online"], "can": c["ready"], "last_wrote": if c["wrote"].is_null() { Value::Null } else { json!(day(&c["wrote"])) }, "quiet_for_too_long": !c["quiet"].is_null() })).collect::<Vec<_>>());
        out["open_it"] = json!(base);
        return Ok(out);
    };
    let end = std::time::Instant::now() + std::time::Duration::from_secs(wait.min(50));
    loop {
        let r = show(State(app.clone()), who.clone(), Path((p.into(), n as i32))).await?.0;
        if !["waiting", "asked", "running"].contains(&r["state"].as_str().unwrap_or("")) || std::time::Instant::now() >= end {
            let mut v = short(&r);
            for (k, x) in [("asked_for", &r["what"]), ("summary", &r["summary"]), ("why_no_result", &r["said"]), ("cause", &r["cause"]), ("cause_said", &r["causeSaid"])] { if x.as_str().is_some_and(|s| !s.is_empty()) { v[k] = x.clone(); } }
            if r["only"].as_array().is_some_and(|o| !o.is_empty()) { v["asked_only_for"] = r["onlyTitles"].clone(); }
            let logs: HashMap<i32, String> = sqlx::query_as::<_, (i32, Vec<u8>)>("SELECT DISTINCT ON (problem) problem, data FROM test_files WHERE project_id = $1 AND run = $2 AND kind = 'text/plain' ORDER BY problem, name").bind(p).bind(n as i32).fetch_all(&app.db).await?.into_iter().map(|(q, d)| (q, String::from_utf8_lossy(&d[d.len().saturating_sub(1500)..]).into_owned())).collect();
            v["problems"] = json!(r["problems"].as_array().into_iter().flatten().map(|q| {
                let mut x = json!({ "problem": q["title"], "key": q["key"], "what_happened": q["detail"], "area": q["area"], "files": q["files"], "blocked": q["blocked"], "new": q["before"] == 0, "solved_since": !q["solved"].is_null(), "note": q["noteTitle"], "link": q["link"] });
                if q["blocked"] == true { x["cause"] = if q["cause"] == "" { r["cause"].clone() } else { q["cause"].clone() }; }
                if q["flaky"] == true { x["flaky"] = json!(true); }
                if !q["issueUrl"].is_null() { x["issue"] = q["issueUrl"].clone(); }
                if q["attachments"].as_array().is_some_and(|a| !a.is_empty()) { x["attachments"] = json!(q["attachments"].as_array().unwrap().iter().map(|f| f["name"].clone()).collect::<Vec<_>>()); }
                if let Some(l) = logs.get(&(q["place"].as_i64().unwrap_or(0) as i32)) { x["end_of_log"] = json!(l); }
                x
            }).collect::<Vec<_>>());
            v["works_again"] = r["fixed"].clone(); v["open_it"] = json!(format!("{base}/{n}"));
            return Ok(v);
        }
        tokio::time::sleep(std::time::Duration::from_secs(1)).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_branch_name_can_never_become_a_command() {
        for b in ["main", "feature/checkout-2", "release_1.4", "dependabot/npm/a+b"] { assert!(plain_name(b), "{b}"); }
        for b in ["-rf", "--upload-pack=x", "a b", "a;b", "$(x)", "a..b", "a`b", "%PATH%", "a&b", "a\"b", "x/", "", "a.lock", "/a"] { assert!(!plain_name(b), "{b}"); }
    }
    #[test]
    fn one_problem_is_known_again_and_found_where_it_matters() {
        assert_eq!(key("Checkout  fails after 3 tries"), key("checkout fails after 12 tries"));
        assert_ne!(key("Checkout fails"), key("Login fails"));
        assert_eq!(stable(" Owner-Portal/tills-pairing ").as_deref(), Some("owner-portal/tills-pairing")); assert!(stable("Pay button fails").is_none() && stable("/x").is_none());
        let q = json!({ "title": "Pay button does nothing", "area": "Checkout", "detail": "Clicked as a customer. Nothing happened.", "files": ["web/src/checkout/pay.tsx:41"] });
        let hit = |t: &str, f: &[&str]| touches(&q, &analyze::asked(t), &f.iter().map(|f| f.to_string()).collect::<Vec<_>>());
        assert!(hit("make the checkout page faster", &[]));
        assert!(hit("tidy up", &["web/src/checkout"]) && hit("tidy up", &["web/src/checkout/pay.tsx"]) && hit("", &["app/checkout/form.tsx"]));
        assert!(!hit("change the colour of the profile page", &["web/src/profile.tsx"]) && !hit("", &[]) && !hit("", &["web/src/check"]));
    }
    #[test]
    fn flaky_means_both_answers_from_one_version() {
        let step = |run: i32, version: &str, result: &'static str| Step { run, at: i64::from(run), version: version.into(), deploy: None, result };
        let h = judge(&[step(1, "a", "passed"), step(2, "b", "failed"), step(3, "b", "blocked"), step(4, "b", "passed"), step(5, "c", "failed")]);
        assert!(h.flaky); assert_eq!(h.in_a_row, 1); assert_eq!(h.since["version"], "c"); assert_eq!(h.marks.len(), 5);
        let h = judge(&[step(1, "a", "failed"), step(2, "b", "passed"), step(3, "c", "failed"), step(4, "c", "untested"), step(5, "d", "failed")]);
        assert!(!h.flaky, "another version may well fix it"); assert_eq!((h.in_a_row, h.since["run"].as_i64()), (2, Some(3)));
        assert!(!judge(&[step(1, "", "failed"), step(2, "", "passed")]).flaky, "nobody said which version");
    }
    #[test]
    fn a_reason_is_a_code_or_words() {
        assert_eq!(cause(&json!("no_browser")).0, "no_browser"); assert_eq!(cause(&json!({ "code": "env_down", "text": "502" })), ("env_down".into(), "502".into()));
        assert_eq!(cause(&json!("The till was offline")), ("other".into(), "The till was offline".into())); assert_eq!(cause(&Value::Null).0, "");
        assert!(target(&json!({ "target": "staging" })).is_ok_and(|t| t.place == "staging")); assert!(target(&json!({ "target": { "place": "moon" } })).is_err() && target(&json!({ "target": { "place": "staging", "url": "javascript:x" } })).is_err());
    }
}
