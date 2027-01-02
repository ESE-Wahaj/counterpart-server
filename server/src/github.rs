//! GitHub. Three states are compared: what both sides last agreed on, what GitHub has, and what Counterpart has.
//! Whatever changed on one side goes to the other. What changed on both is merged, or a person decides.
use crate::{base::*, code, one, ops, requests::{self, go, landed, log, must_hold}, rows, run, vault};
use axum::{Json, body::Bytes, extract::{Path, Query, State}, http::{HeaderMap, StatusCode}, response::{IntoResponse, Redirect, Response}};
use base64::{Engine, engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD}};
use serde_json::{Map, Value, json};
use std::{collections::{BTreeSet, HashMap, HashSet}, io::Read, sync::{LazyLock, Mutex}, time::Duration};

const VERSION: &str = "2026-03-10";
const SYNC: &str = "counterpart/sync";
const VAULT: &str = "counterpart-context";
const STATUS: &str = "Counterpart";

#[derive(sqlx::FromRow, Clone)]
struct Link { project_id: String, repo: String, branch: String, installation: Option<i64>, sealed: Option<Vec<u8>>, mode: String, vault: bool, main: Option<String>, head: Option<i32>, pull: Option<i32>, pull_tree: Option<String>, vault_seen: Option<String>, busy: i64 }
struct Gh { app: App, token: String, repo: String }
fn s<'a>(v: &'a Value, k: &str) -> &'a str { v[k].as_str().unwrap_or("") }
fn enc(t: &str) -> String { t.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-_.~/".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect() }
fn clean_repo(r: &str) -> Option<String> {
    let r = r.trim().trim_start_matches("https://github.com/").trim_end_matches('/').trim_end_matches(".git");
    let ok = |x: &str| !x.is_empty() && x != "." && x != ".." && x.len() <= 100 && x.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b));
    r.split_once('/').filter(|(a, b)| ok(a) && ok(b)).map(|(a, b)| format!("{a}/{b}"))
}
/// The name Git gives to content, so files can be compared without fetching them.
pub fn git_name(data: &[u8]) -> String {
    let mut c = ring::digest::Context::new(&ring::digest::SHA1_FOR_LEGACY_USE_ONLY);
    c.update(format!("blob {}\0", data.len()).as_bytes()); c.update(data);
    hex(c.finish().as_ref())
}

async fn http(app: &App, method: &str, url: &str, auth: &str, body: Option<&Value>) -> Result<(u16, Value), Fail> {
    let mut r = app.http.request(method.parse().unwrap(), url).header("accept", "application/vnd.github+json").header("x-github-api-version", VERSION);
    if !auth.is_empty() { r = r.bearer_auth(auth); }
    if let Some(b) = body { r = r.json(b); }
    let res = r.send().await.map_err(|_| Fail(StatusCode::BAD_GATEWAY, "GitHub cannot be reached right now.".into()))?;
    let (status, wait) = (res.status().as_u16(), res.headers().get("x-ratelimit-remaining").is_some_and(|v| v == "0"));
    if (status == 403 || status == 429) && wait { return fail(502, "GitHub asks us to slow down. Trying again later."); }
    let text = res.text().await.unwrap_or_default();
    Ok((status, serde_json::from_str(&text).unwrap_or(Value::Null)))
}
impl Gh {
    async fn send(&self, method: &str, path: &str, body: Option<&Value>) -> Result<(u16, Value), Fail> { http(&self.app, method, &format!("{}/repos/{}{path}", self.app.set.github_api, self.repo), &self.token, body).await }
    /// Fails with GitHub's own words, because they usually say what to change.
    async fn need(&self, what: &str, method: &str, path: &str, body: Option<&Value>) -> Result<Value, Fail> {
        let (status, v) = self.send(method, path, body).await?;
        if status < 300 { return Ok(v); }
        let more = v["errors"].as_array().and_then(|e| e.first()).map(|e| s(e, "message")).filter(|m| !m.is_empty()).map_or(String::new(), |m| format!(" ({m})"));
        fail(502, match status { 401 => "GitHub no longer accepts this connection. Connect it again.".into(), 403 => format!("GitHub does not allow us to {what}: {}{more}", s(&v, "message")), 404 => format!("GitHub could not {what}: not found, or not visible to this connection."), _ => format!("GitHub could not {what}: {}{more}", if s(&v, "message").is_empty() { status.to_string() } else { s(&v, "message").to_string() }) })
    }
    async fn raw(&self, path: &str) -> Result<Vec<u8>, Fail> {
        let r = self.app.http.get(format!("{}/repos/{}{path}", self.app.set.github_api, self.repo)).bearer_auth(&self.token).header("accept", "application/vnd.github.raw+json").header("x-github-api-version", VERSION).timeout(Duration::from_secs(300)).send().await.map_err(|_| Fail(StatusCode::BAD_GATEWAY, "GitHub cannot be reached right now.".into()))?;
        if !r.status().is_success() { return fail(502, format!("GitHub could not send the files ({}).", r.status().as_u16())); }
        let (mut out, mut r) = (vec![], r);
        while let Some(part) = r.chunk().await.map_err(|_| Fail(StatusCode::BAD_GATEWAY, "GitHub stopped sending. Trying again later.".into()))? { out.extend_from_slice(&part); if out.len() > 1_000_000_000 { return fail(413, "This repository is too large."); } }
        Ok(out)
    }
}

// ---- signing in to GitHub ----
#[derive(sqlx::FromRow)]
struct AppRow { client_id: String, sealed: Vec<u8> }
async fn the_app(app: &App) -> Result<Option<(AppRow, Value)>, Fail> {
    let Some(a) = sqlx::query_as::<_, AppRow>("SELECT client_id, sealed FROM github_app WHERE id = 1").fetch_optional(&app.db).await? else { return Ok(None) };
    let v = serde_json::from_slice(&unseal(&app.set.key, "github app", &a.sealed)?).unwrap_or(Value::Null);
    Ok(Some((a, v)))
}
fn jwt(id: &str, pem: &str) -> Option<String> {
    let der = STANDARD.decode(pem.lines().filter(|l| !l.starts_with("-----")).collect::<String>().replace(char::is_whitespace, "")).ok()?;
    let key = ring::signature::RsaKeyPair::from_der(&der).or_else(|_| ring::signature::RsaKeyPair::from_pkcs8(&der)).ok()?;
    let t = now() / 1000;
    let body = format!("{}.{}", URL_SAFE_NO_PAD.encode(r#"{"alg":"RS256","typ":"JWT"}"#), URL_SAFE_NO_PAD.encode(json!({ "iat": t - 60, "exp": t + 540, "iss": id }).to_string()));
    let mut sig = vec![0; key.public().modulus_len()];
    key.sign(&ring::signature::RSA_PKCS1_SHA256, &ring::rand::SystemRandom::new(), body.as_bytes(), &mut sig).ok()?;
    Some(format!("{body}.{}", URL_SAFE_NO_PAD.encode(sig)))
}
async fn token(app: &App, l: &Link) -> Result<String, Fail> {
    if let Some(t) = &l.sealed { return Ok(String::from_utf8_lossy(&unseal(&app.set.key, &format!("github {}", l.project_id), t)?).into_owned()); }
    let id = l.installation.unwrap_or(0);
    static KEPT: LazyLock<Mutex<HashMap<(i64, String), (String, i64)>>> = LazyLock::new(Default::default);
    let at = (id, l.repo.to_lowercase());
    if let Some((t, until)) = KEPT.lock().unwrap().get(&at) { if *until > now() { return Ok(t.clone()); } }
    let Some((a, v)) = the_app(app).await? else { return fail(409, "This server's GitHub App was removed. Connect GitHub again.") };
    let Some(j) = jwt(&a.client_id, s(&v, "pem")) else { return fail(500, "The GitHub App's key cannot be read.") };
    // Good for one repository and one hour only.
    let (status, r) = http(app, "POST", &format!("{}/app/installations/{id}/access_tokens", app.set.github_api), &j, Some(&json!({ "repositories": [l.repo.split('/').nth(1)] }))).await?;
    if status != 201 { return fail(502, format!("GitHub did not let the app in: {}", s(&r, "message"))); }
    let t = s(&r, "token").to_string();
    let mut kept = KEPT.lock().unwrap();
    kept.retain(|_, (_, until)| *until > now());
    kept.insert(at, (t.clone(), now() + 50 * 60_000));
    Ok(t)
}
async fn open(app: &App, l: &Link) -> Result<Gh, Fail> { Ok(Gh { app: app.clone(), token: token(app, l).await?, repo: l.repo.clone() }) }
async fn link_of(app: &App, p: &str) -> Result<Option<Link>, Fail> { Ok(sqlx::query_as("SELECT project_id, repo, branch, installation, sealed, mode, vault, main, head, pull, pull_tree, vault_seen, busy FROM github WHERE project_id = $1").bind(p).fetch_optional(&app.db).await?) }

// ---- files ----
struct There { git: String, mode: String }
type Trees = HashMap<String, There>;
/// The shareable files of one commit's tree. Everything else on GitHub is left exactly as it is.
async fn tree(gh: &Gh, sha: &str, skipped: &mut Vec<Value>) -> Result<Trees, Fail> {
    let v = gh.need("list the files", "GET", &format!("/git/trees/{sha}?recursive=1"), None).await?;
    if v["truncated"] == true { return fail(413, "This repository has too many files for GitHub to list at once (more than 100,000)."); }
    let (mut out, mut low) = (HashMap::new(), HashSet::new());
    for e in v["tree"].as_array().into_iter().flatten().filter(|e| s(e, "type") == "blob") {
        let (path, mode) = (s(e, "path"), s(e, "mode"));
        if !code::shareable(path) || !mode.starts_with("100") { continue; }
        if e["size"].as_u64().unwrap_or(0) as usize > code::MAX_BLOB { skipped.push(json!({ "path": path, "why": "larger than 25 MB" })); continue; }
        if !low.insert(path.to_lowercase()) { skipped.push(json!({ "path": path, "why": "another file has the same name in other capitals" })); continue; }
        out.insert(path.into(), There { git: s(e, "sha").into(), mode: mode.into() });
    }
    Ok(out)
}
struct Here { hash: Vec<u8>, git: String }
async fn ours(app: &App, p: &str) -> Result<HashMap<String, Here>, Fail> {
    loop {
        let rows: Vec<(Vec<u8>, Vec<u8>)> = sqlx::query_as("SELECT b.hash, b.data FROM blobs b WHERE b.project_id = $1 AND b.git IS NULL AND EXISTS (SELECT 1 FROM tree t WHERE t.project_id = $1 AND t.hash = b.hash) LIMIT 50").bind(p).fetch_all(&app.db).await?;
        if rows.is_empty() { break; }
        let (h, g): (Vec<_>, Vec<_>) = tokio::task::spawn_blocking(move || rows.into_iter().map(|(h, d)| (h, zstd::decode_all(&d[..]).map(|d| git_name(&d)).unwrap_or_default())).unzip()).await.unwrap();
        run!(&app.db, "UPDATE blobs b SET git = x.g FROM unnest($2::bytea[], $3::text[]) x(h, g) WHERE b.project_id = $1 AND b.hash = x.h", p, h, g);
    }
    Ok(sqlx::query_as::<_, (String, Vec<u8>, String)>("SELECT t.path, t.hash, b.git FROM tree t JOIN blobs b ON b.project_id = t.project_id AND b.hash = t.hash WHERE t.project_id = $1").bind(p).fetch_all(&app.db).await?.into_iter().map(|(p, hash, git)| (p, Here { hash, git })).collect())
}
async fn store(app: &App, p: &str, files: Vec<(String, Vec<u8>)>) -> Result<(), Fail> {
    for part in files.chunks(100) {
        let part = part.to_vec();
        let (mut h, mut n, mut d, mut g) = (vec![], vec![], vec![], vec![]);
        let done = tokio::task::spawn_blocking(move || part.into_iter().map(|(git, data)| (unhex_sha(&data), data.len() as i32, zstd::encode_all(&data[..], 3).unwrap_or_default(), git)).collect::<Vec<_>>()).await.unwrap();
        for (a, b, c, e) in done { h.push(a); n.push(b); d.push(c); g.push(e); }
        let size: i64 = d.iter().map(|x: &Vec<u8>| x.len() as i64).sum();
        let used: i64 = sqlx::query_scalar("SELECT bytes FROM projects WHERE id = $1").bind(p).fetch_one(&app.db).await?;
        app.room_for(used, size)?;
        let mut tx = app.db.begin().await?;
        let added: i64 = sqlx::query_scalar("WITH x AS (SELECT DISTINCT ON (h) h, n, d, g FROM unnest($2::bytea[], $3::int[], $4::bytea[], $5::text[]) AS x(h, n, d, g) ORDER BY h), i AS (INSERT INTO blobs (project_id, hash, size, data, git) SELECT $1, h, n, d, g FROM x ON CONFLICT (project_id, hash) DO UPDATE SET git = excluded.git RETURNING CASE WHEN xmax = 0 THEN length(data) ELSE 0 END n) SELECT coalesce(sum(n), 0)::bigint FROM i").bind(p).bind(h).bind(n).bind(d).bind(g).fetch_one(&mut *tx).await?;
        if added > 0 { run!(&mut *tx, "UPDATE projects SET bytes = bytes + $2 WHERE id = $1", p, added); }
        tx.commit().await?;
    }
    Ok(())
}
fn unhex_sha(d: &[u8]) -> Vec<u8> { code::unhex(&sha(d)).unwrap() }
/// Makes sure we hold these contents. Many at once come as one archive, because GitHub counts calls.
async fn fetch(gh: &Gh, p: &str, commit: &str, want: &[(String, String)]) -> Result<HashMap<String, Vec<u8>>, Fail> {
    let names: Vec<&String> = want.iter().map(|w| &w.1).collect();
    let have = |app: App, names: Vec<String>, p: String| async move { Ok::<HashMap<String, Vec<u8>>, Fail>(sqlx::query_as::<_, (String, Vec<u8>)>("SELECT git, hash FROM blobs WHERE project_id = $1 AND git = ANY($2)").bind(p).bind(names).fetch_all(&app.db).await?.into_iter().collect()) };
    let names: Vec<String> = names.into_iter().cloned().collect();
    let mut got = have(gh.app.clone(), names.clone(), p.into()).await?;
    let left = |got: &HashMap<String, Vec<u8>>| want.iter().filter(|w| !got.contains_key(&w.1)).cloned().collect::<Vec<_>>();
    if left(&got).len() > 40 {
        let data = gh.raw(&format!("/tarball/{commit}")).await?;
        let need: HashMap<String, String> = left(&got).into_iter().collect();
        let files = tokio::task::spawn_blocking(move || -> std::io::Result<Vec<(String, Vec<u8>)>> {
            let mut out = vec![];
            for e in tar::Archive::new(flate2::read::GzDecoder::new(&data[..])).entries()? {
                let mut e = e?;
                if !e.header().entry_type().is_file() || e.size() as usize > code::MAX_BLOB { continue; }
                let path = String::from_utf8_lossy(&e.path_bytes()).split_once('/').map(|x| x.1.to_string()).unwrap_or_default();
                let Some(git) = need.get(&path) else { continue };
                let mut d = Vec::with_capacity(e.size() as usize); e.read_to_end(&mut d)?;
                // An archive can differ from the real files (export rules). Those are fetched one by one below.
                if git_name(&d) == *git { out.push((git.clone(), d)); }
            }
            Ok(out)
        }).await.unwrap().map_err(|_| Fail(StatusCode::BAD_GATEWAY, "GitHub's archive could not be read.".into()))?;
        store(&gh.app, p, files).await?;
        got = have(gh.app.clone(), names.clone(), p.into()).await?;
    }
    let mut files = vec![];
    for (path, git) in left(&got) { let d = gh.raw(&format!("/git/blobs/{git}")).await?; if git_name(&d) != git { return fail(502, format!("{path} arrived damaged from GitHub.")); } files.push((git, d)); }
    if !files.is_empty() { store(&gh.app, p, files).await?; got = have(gh.app.clone(), names, p.into()).await?; }
    Ok(got)
}
async fn content(app: &App, p: &str, git: &str) -> Result<Option<Vec<u8>>, Fail> {
    let h: Option<Vec<u8>> = sqlx::query_scalar("SELECT hash FROM blobs WHERE project_id = $1 AND git = $2 LIMIT 1").bind(p).bind(git).fetch_optional(&app.db).await?;
    match h { Some(h) => Ok(code::read_blob(&app.db, p, h).await.ok()), None => Ok(None) }
}
/// Combines two edits of one file when they touch different lines. None means a person must decide.
fn combine(base: Option<Vec<u8>>, a: Option<Vec<u8>>, b: Option<Vec<u8>>) -> Option<Vec<u8>> {
    let text = |d: Option<Vec<u8>>| d.filter(|d| d.len() < 2_000_000 && !d.contains(&0)).and_then(|d| String::from_utf8(d).ok());
    diffy::merge(&text(base)?, &text(a)?, &text(b)?).ok().map(String::into_bytes)
}
/// A tree on GitHub with these files changed on top of `base`. None deletes a file.
async fn put_tree(gh: &Gh, base: Option<&str>, files: Vec<(String, String, Option<Vec<u8>>)>) -> Result<String, Fail> {
    let mut at = base.map(str::to_string);
    let (mut part, mut size, count) = (vec![], 0, files.len());
    for (i, (path, mode, data)) in files.into_iter().enumerate() {
        let mut e = json!({ "path": path, "mode": mode, "type": "blob" });
        match data {
            None => e["sha"] = Value::Null,
            Some(d) => match String::from_utf8(d) {
                Ok(t) if t.len() < 1_000_000 && !t.contains('\0') => { size += t.len(); e["content"] = json!(t); }
                r => { let d = r.map_or_else(|e| e.into_bytes(), String::into_bytes); e["sha"] = gh.need("save a file", "POST", "/git/blobs", Some(&json!({ "content": STANDARD.encode(d), "encoding": "base64" }))).await?["sha"].clone(); }
            },
        }
        part.push(e);
        if part.len() == 300 || size > 3_000_000 || i + 1 == count {
            let mut b = json!({ "tree": std::mem::take(&mut part) }); size = 0;
            if let Some(t) = &at { b["base_tree"] = json!(t); }
            at = Some(s(&gh.need("save the files", "POST", "/git/trees", Some(&b)).await?, "sha").to_string());
        }
    }
    at.ok_or(Fail(StatusCode::BAD_REQUEST, "There is nothing to send.".into()))
}
async fn commit(gh: &Gh, tree: &str, parents: &[&str], message: &str) -> Result<String, Fail> { Ok(s(&gh.need("save the change", "POST", "/git/commits", Some(&json!({ "message": message, "tree": tree, "parents": parents }))).await?, "sha").to_string()) }
/// Points one of our own branches at a commit. Only ever used for branches Counterpart made.
async fn set_branch(gh: &Gh, branch: &str, sha: &str) -> Result<(), Fail> {
    if gh.send("PATCH", &format!("/git/refs/heads/{}", enc(branch)), Some(&json!({ "sha": sha, "force": true }))).await?.0 < 300 { return Ok(()); }
    gh.need("make a branch", "POST", "/git/refs", Some(&json!({ "ref": format!("refs/heads/{branch}"), "sha": sha }))).await.map(|_| ())
}
async fn pull_request(gh: &Gh, branch: &str, into: &str, title: &str, body: &str) -> Result<(i32, String), Fail> {
    let owner = gh.repo.split('/').next().unwrap_or("");
    let open = gh.need("list pull requests", "GET", &format!("/pulls?state=open&head={}:{}&base={}", enc(owner), enc(branch), enc(into)), None).await?;
    let body = json!({ "title": title.chars().take(200).collect::<String>(), "body": body.chars().take(60_000).collect::<String>(), "head": branch, "base": into });
    let v = match open.as_array().and_then(|a| a.first()) { Some(p) => gh.need("update the pull request", "PATCH", &format!("/pulls/{}", p["number"]), Some(&json!({ "title": body["title"], "body": body["body"] }))).await?, None => gh.need("open a pull request", "POST", "/pulls", Some(&body)).await? };
    Ok((v["number"].as_i64().unwrap_or(0) as i32, s(&v, "html_url").to_string()))
}

// ---- keeping both sides the same ----
async fn github_robot(tx: &mut sqlx::PgConnection, p: &str) -> Result<String, Fail> {
    let id: Option<String> = sqlx::query_scalar("SELECT u.id FROM versions v JOIN users u ON u.id = v.author WHERE v.project_id = $1 AND u.robot AND u.name = 'GitHub' LIMIT 1").bind(p).fetch_optional(&mut *tx).await?;
    match id { Some(i) => Ok(i), None => ops::robot(tx, "GitHub").await }
}
async fn agree(tx: &mut sqlx::PgConnection, p: &str, list: &[(String, Option<String>)]) -> Result<(), Fail> {
    let (path, git): (Vec<_>, Vec<_>) = list.iter().cloned().unzip();
    run!(&mut *tx, "DELETE FROM github_base b USING unnest($2::text[], $3::text[]) x(path, git) WHERE b.project_id = $1 AND b.path = x.path AND x.git IS NULL", p, &path, &git);
    run!(&mut *tx, "INSERT INTO github_base (project_id, path, git) SELECT $1, path, git FROM unnest($2::text[], $3::text[]) x(path, git) WHERE git IS NOT NULL ON CONFLICT (project_id, path) DO UPDATE SET git = excluded.git", p, &path, &git);
    Ok(())
}
/// Brings both sides together once. Safe to repeat at any time: it always works from what is really there.
async fn reconcile(app: &App, l: &Link) -> Result<(&'static str, String), Fail> {
    let (p, gh, db) = (l.project_id.as_str(), open(app, l).await?, &app.db);
    // Before the branch is read: whatever is merged by now is then in it for certain.
    let merged = settle_pulls(&gh, l).await?;
    let (status, r) = gh.send("GET", &format!("/git/ref/heads/{}", enc(&l.branch)), None).await?;
    if status == 404 || status == 409 { return fail(409, format!("{} has no branch called {} yet. Make a first commit on GitHub, for example a README.", l.repo, l.branch)); }
    if status >= 300 { gh.need("read the branch", "GET", &format!("/git/ref/heads/{}", enc(&l.branch)), None).await?; }
    let main = s(&r["object"], "sha").to_string();
    let mut head: Option<i32> = sqlx::query_scalar("SELECT head FROM projects WHERE id = $1").bind(p).fetch_one(db).await?;
    let mut said: Option<(&'static str, String)> = None;
    if l.main.as_deref() != Some(&main) || l.head != head {
        let c = gh.need("read the newest commit", "GET", &format!("/git/commits/{main}"), None).await?;
        let mut skipped: Vec<Value> = vec![];
        let (root, theirs, mut mine) = (s(&c["tree"], "sha").to_string(), tree(&gh, s(&c["tree"], "sha"), &mut skipped).await?, ours(app, p).await?);
        let base: HashMap<String, String> = sqlx::query_as::<_, (String, String)>("SELECT path, git FROM github_base WHERE project_id = $1").bind(p).fetch_all(db).await?.into_iter().collect();
        let all: BTreeSet<&String> = theirs.keys().chain(mine.keys()).chain(base.keys()).collect();
        let (mut bring, mut send, mut same, mut both) = (vec![], vec![], vec![], vec![]);
        for path in all {
            let (t, o, b) = (theirs.get(path).map(|x| &x.git), mine.get(path).map(|x| &x.git), base.get(path));
            if skipped.iter().any(|x| s(x, "path") == path) { continue; }
            if t == o { if t != b { same.push((path.clone(), t.cloned())); } }
            else if o == b { bring.push((path.clone(), t.cloned())); }
            else if t == b { send.push(path.clone()); }
            else { both.push(path.clone()); }
        }
        let mut want: Vec<(String, String)> = bring.iter().filter_map(|(p, g)| Some((p.clone(), g.clone()?))).collect();
        want.extend(both.iter().filter_map(|p| Some((p.clone(), theirs.get(p)?.git.clone()))));
        let mut got = fetch(&gh, p, &main, &want).await?;
        let mut clash = vec![];
        for path in both {
            let done = match (base.get(&path), mine.get(&path), theirs.get(&path)) { (Some(b), Some(o), Some(t)) => combine(content(app, p, b).await?, content(app, p, &o.git).await?, content(app, p, &t.git).await?), _ => None };
            match done {
                Some(d) => { let git = git_name(&d); got.insert(git.clone(), unhex_sha(&d)); store(app, p, vec![(git.clone(), d)]).await?; same.push((path.clone(), theirs.get(&path).map(|t| t.git.clone()))); bring.push((path.clone(), Some(git))); send.push(path); }
                None => clash.push(path),
            }
        }
        // ---- GitHub to Counterpart ----
        let mut number = head;
        if !bring.is_empty() {
            let paths: Vec<String> = bring.iter().map(|b| b.0.clone()).collect();
            let hash: Vec<Option<Vec<u8>>> = bring.iter().map(|b| b.1.as_ref().and_then(|g| got.get(g).cloned())).collect();
            let (facts, refused) = code::read_facts(app, p, &paths, &hash).await?;
            for (f, k) in &refused { skipped.push(json!({ "path": f, "why": format!("seems to contain a real {k}, so it was not brought in") })); send.retain(|x| x != f); }
            let keep = |f: &String| !refused.iter().any(|(r, _)| r == f);
            let (paths, hash): (Vec<_>, Vec<_>) = paths.into_iter().zip(hash).filter(|(f, _)| keep(f)).unzip();
            let mut tx = db.begin().await?;
            let at: Option<i32> = sqlx::query_scalar("SELECT head FROM projects WHERE id = $1 FOR UPDATE").bind(p).fetch_one(&mut *tx).await?;
            // Someone shared meanwhile. Nothing is lost: the next round starts from what they shared.
            if at != head { return Ok(("again", String::new())); }
            if !paths.is_empty() {
                let n = head.unwrap_or(0) + 1;
                let (message, author, request) = match merged.first() {
                    Some(r) => (r.title.clone(), r.assignee.clone().unwrap_or_default(), Some(r.number)),
                    None => (format!("{} ({} on GitHub)", s(&c, "message").lines().next().unwrap_or("").chars().take(200).collect::<String>(), s(&c["author"], "name").chars().take(60).collect::<String>()), github_robot(&mut tx, p).await?, None),
                };
                code::write_version(&mut tx, p, n, &code::New { author: &author, message: &message, checks: if request.is_some() { "passed" } else { "none" }, request }, &paths, &hash, facts).await?;
                let done: Vec<(String, Option<String>)> = bring.iter().filter(|(f, _)| keep(f) && !same.iter().any(|(x, _)| x == f)).cloned().collect();
                agree(&mut tx, p, &done).await?;
                number = Some(n);
            }
            tx.commit().await?;
            if number != head { mine = ours(app, p).await?; }
        }
        if !same.is_empty() { agree(&mut *db.acquire().await?, p, &same).await?; }
        // ---- Counterpart to GitHub ----
        send.retain(|f| { let hidden = f.starts_with(".github/workflows/"); if hidden { skipped.push(json!({ "path": f, "why": "GitHub's own workflows can only be changed on GitHub" })); } !hidden });
        let (mut pull, mut pull_tree, mut now_main) = (l.pull, l.pull_tree.clone(), main.clone());
        if send.is_empty() {
            if let Some(n) = l.pull { if s(&gh.send("GET", &format!("/pulls/{n}"), None).await?.1, "state") == "open" { gh.send("PATCH", &format!("/pulls/{n}"), Some(&json!({ "state": "closed" }))).await?; } }
            (pull, pull_tree) = (None, None);
        } else {
            let mut files = vec![];
            for f in &send { let d = match mine.get(f) { Some(h) => Some(code::read_blob(db, p, h.hash.clone()).await?), None => None }; files.push((f.clone(), theirs.get(f).map_or("100644".into(), |t| t.mode.clone()), d)); }
            let built = put_tree(&gh, Some(&root), files).await?;
            let why: Vec<(i32, String, String)> = sqlx::query_as("SELECT DISTINCT v.number, v.message, u.name FROM changes c JOIN versions v ON v.project_id = $1 AND v.number = c.version JOIN users u ON u.id = v.author WHERE c.project_id = $1 AND c.path = ANY($2) AND v.number > $3 AND u.name <> 'GitHub' ORDER BY v.number DESC LIMIT 30").bind(p).bind(&send).bind(if l.mode == "push" { l.head.unwrap_or(0) } else { 0 }).fetch_all(db).await?;
            let title = match &why[..] { [(_, m, _)] => m.clone(), [(_, m, _), ..] => format!("{m}, and {} more from Counterpart", why.len() - 1), [] => "Changes from Counterpart".into() };
            let list = why.iter().map(|(n, m, u)| format!("- Version {n}: {m} ({u})")).collect::<Vec<_>>().join("\n");
            if l.mode == "push" {
                let sha = commit(&gh, &built, &[&main], &format!("{title}\n\n{list}")).await?;
                // Never forced: if someone pushed meanwhile, GitHub refuses and the next round starts from their work.
                gh.need("push. If the branch is protected, use pull requests instead", "PATCH", &format!("/git/refs/heads/{}", enc(&l.branch)), Some(&json!({ "sha": sha, "force": false }))).await?;
                let done: Vec<_> = send.iter().map(|f| (f.clone(), mine.get(f).map(|h| h.git.clone()))).collect();
                agree(&mut *db.acquire().await?, p, &done).await?;
                now_main = sha; send.clear();
            } else if l.pull_tree.as_deref() != Some(&built) {
                let sha = commit(&gh, &built, &[&main], &title).await?;
                set_branch(&gh, SYNC, &sha).await?;
                let (n, _) = pull_request(&gh, SYNC, &l.branch, &title, &format!("Work the team shared in Counterpart that is not on `{}` yet. Every version was checked before it was shared.\n\n{list}\n\nThis pull request updates itself. Merge it when you want these changes on GitHub.\n\n{}/{}", l.branch, app.set.public_url, vault::slugs(app, p).await?)).await?;
                (pull, pull_tree) = (Some(n), Some(built));
            }
        }
        head = number;
        if let Some(n) = number.filter(|_| send.is_empty() || !bring.is_empty()) { run!(db, "INSERT INTO commits (project_id, sha, version) VALUES ($1, $2, $3) ON CONFLICT DO NOTHING", p, &now_main, n); run!(db, "UPDATE deploys SET version = $3 WHERE project_id = $1 AND version IS NULL AND sha <> '' AND $2 LIKE sha || '%'", p, &now_main, n); }
        // While files wait for a decision, this commit is not finished, so it is looked at again after the person decides.
        run!(db, "UPDATE github SET main = $2, head = $3, pull = $4, pull_tree = $5, conflicts = $6, skipped = $7 WHERE project_id = $1", p, &now_main, head, pull, &pull_tree, json!(clash), json!(skipped));
        if !clash.is_empty() { said = Some(("conflict", format!("{} changed here and on GitHub in the same lines. Pick which one to keep.", if clash.len() == 1 { clash[0].clone() } else { format!("{} files", clash.len()) }))); }
        else if let Some(n) = pull { said = Some(("ok", format!("Pull request #{n} holds what GitHub does not have yet."))); }
    } else {
        let left: Value = sqlx::query_scalar("SELECT conflicts FROM github WHERE project_id = $1").bind(p).fetch_one(db).await?;
        if left.as_array().is_some_and(|a| !a.is_empty()) { said = Some(("conflict", "Some files changed here and on GitHub in the same lines. Pick which one to keep.".into())); }
        else if let Some(n) = l.pull { said = Some(("ok", format!("Pull request #{n} holds what GitHub does not have yet."))); }
    }
    for r in merged {
        let mut tx = db.begin().await?;
        if requests::get(&mut tx, p, r.number).await?.state == "proposed" { landed(&mut tx, p, &r, r.assignee.as_deref().unwrap_or(""), head.unwrap_or(0), &format!("Pull request #{} was merged on GitHub.", r.pull.unwrap_or(0))).await?; announce(&mut *tx, p, "requests").await?; }
        tx.commit().await?;
    }
    watch_pulls(&gh, l, &main).await?;
    if l.installation.is_none() || !app.set.secure { watch_deploys(&gh, p).await?; }
    if l.vault { mirror(&gh, l).await?; }
    Ok(said.unwrap_or(("ok", "Both sides have the same code.".into())))
}
/// What became of the pull requests that commands opened. Returns the ones that were merged.
async fn settle_pulls(gh: &Gh, l: &Link) -> Result<Vec<requests::Row>, Fail> {
    let (p, db) = (&l.project_id, &gh.app.db);
    let mut out = vec![];
    let open: Vec<i32> = sqlx::query_scalar("SELECT number FROM requests WHERE project_id = $1 AND state = 'proposed' ORDER BY number LIMIT 50").bind(p).fetch_all(db).await?;
    for n in open {
        let r = requests::get(&mut *db.acquire().await?, p, n).await?;
        let (status, v) = gh.send("GET", &format!("/pulls/{}", r.pull.unwrap_or(0)), None).await?;
        if status >= 300 || s(&v, "state") == "open" { continue; }
        if v["merged"] == true { out.push(r); continue; }
        let mut tx = db.begin().await?;
        if requests::get(&mut tx, p, n).await?.state == "proposed" { go(&mut tx, p, n, "rejected").await?; log(&mut tx, p, n, r.assignee.as_deref().unwrap_or(""), "rejected", &format!("Pull request #{} was closed on GitHub without merging it.", r.pull.unwrap_or(0))).await?; announce(&mut *tx, p, "requests").await?; }
        tx.commit().await?;
    }
    Ok(out)
}
/// Lines up every open pull request to be tested against the promises, by whoever opened it.
async fn watch_pulls(gh: &Gh, l: &Link, main: &str) -> Result<(), Fail> {
    let (p, db) = (&l.project_id, &gh.app.db);
    let agent: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM agents WHERE project_id = $1)").bind(p).fetch_one(db).await?;
    let list = gh.need("list pull requests", "GET", &format!("/pulls?state=open&base={}&per_page=50&sort=updated&direction=desc", enc(&l.branch)), None).await?;
    let list = list.as_array().cloned().unwrap_or_default();
    let open: Vec<i32> = list.iter().filter_map(|x| x["number"].as_i64()).map(|n| n as i32).collect();
    let mut news = run!(db, "UPDATE pulls SET open = false WHERE project_id = $1 AND open AND number <> ALL($2)", p, &open) > 0;
    let known: HashMap<i32, String> = sqlx::query_as::<_, (i32, String)>("SELECT number, head FROM pulls WHERE project_id = $1 AND open AND checks <> 'later'").bind(p).fetch_all(db).await?.into_iter().collect();
    for x in list {
        let (n, tip) = (x["number"].as_i64().unwrap_or(0) as i32, s(&x["head"], "sha").to_string());
        // Tested again when the pull request changes, or main moves under it.
        let mark = format!("{tip} {main}");
        if known.get(&n) == Some(&mark) { continue; }
        // Code from strangers' copies of the repository is never run here.
        let own = s(&x["head"]["repo"], "full_name").eq_ignore_ascii_case(&l.repo);
        // Which files it touches, so teammates and their agents hear about it before they start on the same ones.
        let files: Vec<String> = match gh.send("GET", &format!("/pulls/{n}/files?per_page=100"), None).await { Ok((200, v)) => v.as_array().into_iter().flatten().filter_map(|f| f["filename"].as_str()).filter(|f| f.len() < 500).map(str::to_string).collect(), _ => vec![] };
        let (mut checks, mut detail, mut changes, mut base) = ("none", "", Value::Null, None::<i32>);
        if !own { (checks, detail) = ("skipped", "This comes from a copy of the repository, so its code is not run here."); }
        else if agent {
            let one = gh.need("read a pull request", "GET", &format!("/pulls/{n}"), None).await?;
            match one["mergeable"].as_bool() {
                None => checks = "later", // GitHub is still working out whether it fits
                Some(false) => (checks, detail) = ("skipped", "It does not fit on top of the main branch yet. Settle that on GitHub first."),
                Some(true) => {
                    // What main would hold after merging, which is what matters.
                    let c = gh.need("read a pull request", "GET", &format!("/git/commits/{}", s(&one, "merge_commit_sha")), None).await?;
                    let (after, mine) = (tree(gh, s(&c["tree"], "sha"), &mut vec![]).await?, ours(&gh.app, p).await?);
                    let now: HashMap<String, String> = sqlx::query_as::<_, (String, String)>("SELECT path, git FROM github_base WHERE project_id = $1").bind(p).fetch_all(db).await?.into_iter().collect();
                    let diff: Vec<(String, Option<String>)> = after.iter().filter(|(f, t)| now.get(*f) != Some(&t.git) && mine.get(*f).map(|h| &h.git) != Some(&t.git)).map(|(f, t)| (f.clone(), Some(t.git.clone()))).chain(now.keys().filter(|f| !after.contains_key(*f) && mine.contains_key(*f)).map(|f| (f.clone(), None))).collect();
                    let want: Vec<(String, String)> = diff.iter().filter_map(|(f, g)| Some((f.clone(), g.clone()?))).collect();
                    let got = fetch(gh, p, s(&one, "merge_commit_sha"), &want).await?;
                    changes = Value::Object(diff.into_iter().map(|(f, g)| (f, g.and_then(|g| got.get(&g).map(|h| json!(hex(h)))).unwrap_or(Value::Null))).collect::<Map<_, _>>());
                    base = sqlx::query_scalar("SELECT head FROM projects WHERE id = $1").bind(p).fetch_one(db).await?;
                    checks = "waiting";
                }
            }
        }
        run!(db, "INSERT INTO pulls (project_id, number, title, author, url, head, checks, detail, base, changes, files) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11) ON CONFLICT (project_id, number) DO UPDATE SET title = excluded.title, files = excluded.files, url = excluded.url, head = excluded.head, open = true, checks = excluded.checks, detail = excluded.detail, base = excluded.base, changes = excluded.changes, attempt = NULL, lease = NULL, updated = now_ms()", p, n, text(&x, "title", 300), text(&x["user"], "login", 100), s(&x, "html_url"), &mark, checks, detail, base, changes, files);
        news = true;
        if checks == "waiting" { say_status(gh, &tip, "pending", "Waiting to be tested against what teammates rely on").await; announce(db, p, "requests").await?; }
    }
    if news { announce(db, p, "github").await?; }
    Ok(())
}
async fn say_status(gh: &Gh, sha: &str, state: &str, text: &str) {
    if let Err(e) = gh.need("report the result", "POST", &format!("/statuses/{sha}"), Some(&json!({ "state": state, "context": STATUS, "description": text.chars().take(138).collect::<String>(), "target_url": gh.app.set.public_url }))).await { tracing::warn!(error = %e.1, "status"); }
}
/// The result of a test run at the commit it tested, one line for each test computer. In the background: whether GitHub answers is no reason to refuse a result.
pub fn testing(app: &App, p: &str, run: i32) { let (app, p) = (app.clone(), p.to_string()); tokio::spawn(async move { if let Err(e) = say_run(&app, &p, run).await { tracing::warn!(why = e.1, "a test run was not shown on GitHub"); } }); }
pub fn tested(app: &App, p: &str, run: i32) { testing(app, p, run); issues_soon(app, p); }
async fn say_run(app: &App, p: &str, n: i32) -> Result<(), Fail> {
    let Some(l) = link_of(app, p).await? else { return Ok(()) };
    let row: Option<(String, String, Option<i32>, i32, i32, i32, String)> = sqlx::query_as("SELECT r.state, CASE WHEN r.sha <> '' THEN r.sha ELSE coalesce(split_part(u.head, ' ', 1), '') END, r.pull, r.passed, r.failed, r.blocked, c.name FROM test_runs r JOIN users c ON c.id = r.computer LEFT JOIN pulls u ON u.project_id = r.project_id AND u.number = r.pull WHERE r.project_id = $1 AND r.number = $2").bind(p).bind(n).fetch_optional(&app.db).await?;
    let Some((state, sha, _, passed, failed, blocked, name)) = row else { return Ok(()) };
    if sha.is_empty() { return Ok(()); }
    let gh = open(app, &l).await?;
    let full = if sha.len() == 40 { sha } else { let (status, c) = gh.send("GET", &format!("/commits/{}", enc(&sha)), None).await?; if status >= 300 { return Ok(()); } s(&c, "sha").to_string() };
    let (mark, words) = match state.as_str() {
        "asked" | "waiting" => ("pending", "Waits for the test computer".to_string()), "running" => ("pending", "Being tested".into()), "cancelled" => ("error", "Cancelled".into()), "lost" => ("error", "Ended without a result".into()),
        _ if failed > 0 => ("failure", format!("{failed} failed, {passed} passed{}", if blocked > 0 { format!(", {blocked} could not be tested") } else { String::new() })),
        _ if blocked > passed => ("error", format!("{blocked} could not be tested")), _ => ("success", format!("{passed} passed{}", if blocked > 0 { format!(", {blocked} could not be tested") } else { String::new() })),
    };
    let url = format!("{}/{}/tests/{n}", app.set.public_url, vault::slugs(app, p).await?);
    let context = format!("counterpart/{}", slug(&name));
    let (status, v) = gh.send("POST", &format!("/statuses/{full}"), Some(&json!({ "state": mark, "context": context, "description": words.chars().take(138).collect::<String>(), "target_url": url }))).await?;
    // A test computer may name a commit that is not on GitHub. That is no fault.
    if status >= 300 && status != 422 && status != 404 { return fail(502, format!("GitHub answered {status}: {}", s(&v, "message"))); }
    Ok(())
}
/// Checks at once that this connection may write issues, so an admin hears it now and not after the first failure.
pub async fn may_open_issues(app: &App, p: &str) -> Result<(), Fail> {
    let Some(l) = link_of(app, p).await? else { return fail(409, "Connect GitHub first, on the GitHub page.") };
    let gh = open(app, &l).await?;
    match gh.send("POST", "/labels", Some(&json!({ "name": "counterpart", "color": "ffc94d", "description": "Found by a test computer" }))).await? {
        (s, _) if s < 300 || s == 422 => Ok(()),
        (403 | 404, _) => fail(409, "GitHub does not let Counterpart write issues in this repository yet. In GitHub, open the settings of the Counterpart app, give it Issues: read and write, and accept the change. Then try again."),
        (status, v) => fail(502, format!("GitHub answered {status}: {}", s(&v, "message"))),
    }
}
/// Nobody is called by name through a test result, and no other issue is linked by accident.
fn quiet(t: &str) -> String { t.replace('@', "@\u{200b}").replace('#', "#\u{200b}") }
pub fn issues_soon(app: &App, p: &str) { let (app, p) = (app.clone(), p.to_string()); tokio::spawn(async move { if let Err(e) = issues(&app, &p).await { tracing::warn!(why = e.1, "issues were not brought up to date"); } }); }
/// One issue for each problem on the main branch: opened when it is broken, closed when it works again, opened again if it comes back.
async fn issues(app: &App, p: &str) -> Result<(), Fail> {
    if !sqlx::query_scalar::<_, bool>("SELECT coalesce(tests->>'issues', '') = 'true' FROM projects WHERE id = $1").bind(p).fetch_optional(&app.db).await?.unwrap_or(false) { return Ok(()); }
    let Some(l) = link_of(app, p).await? else { return Ok(()) };
    // One at a time for each project, over all servers, so nothing is opened twice.
    let mut turn = app.db.begin().await?;
    if !sqlx::query_scalar::<_, bool>("SELECT pg_try_advisory_xact_lock(hashtextextended('issues ' || $1, 0))").bind(p).fetch_one(&mut *turn).await? { tokio::time::sleep(Duration::from_secs(5)).await; run!(&mut *turn, "SELECT pg_advisory_xact_lock(hashtextextended('issues ' || $1, 0))", p); }
    let (gh, base) = (open(app, &l).await?, format!("{}/{}/tests", app.set.public_url, vault::slugs(app, p).await?));
    let all: Vec<Value> = crate::testing::broken_all(&app.db, p).await?.into_iter().filter(|q| q["lane"] == "").collect();
    let have: HashMap<(String, String), (i32, bool)> = sqlx::query_as::<_, (String, String, i32, bool)>("SELECT place, key, issue, open FROM test_issues WHERE project_id = $1").bind(p).fetch_all(&app.db).await?.into_iter().map(|(a, b, n, o)| ((a, b), (n, o))).collect();
    let mut left = 20;
    for q in all.iter().filter(|q| q["unsure"] != true) {
        if left == 0 { break; }
        let (place, k) = (s(q, "target").to_string(), s(q, "key").to_string());
        match have.get(&(place.clone(), k.clone())) {
            Some((_, true)) => continue,
            Some((n, false)) => {
                gh.need("open an issue again", "PATCH", &format!("/issues/{n}"), Some(&json!({ "state": "open" }))).await?;
                gh.need("comment on an issue", "POST", &format!("/issues/{n}/comments"), Some(&json!({ "body": format!("It is broken again. [Test run {}]({base}/{})", q["run"], q["run"]) }))).await?;
                run!(&app.db, "UPDATE test_issues SET open = true WHERE project_id = $1 AND place = $2 AND key = $3", p, &place, &k);
            }
            None => {
                let version = s(&q["since"], "version");
                let body = format!("{}\n\n| | |\n|---|---|\n| Where | {} |\n| First failing version | {} |\n| Found by | {} |\n| Key | `{k}` |\n\n[Test run {}, with its pictures and logs]({base}/{})\n\nCounterpart closes this issue when the problem works again on the same target.", quiet(&s(q, "detail").chars().take(4000).collect::<String>()), if place.is_empty() { "the main branch" } else { &place }, if version.is_empty() { "not said" } else { version }, quiet(s(q, "computer")), q["run"], q["run"]);
                let mut labels = vec!["counterpart".to_string()]; if !s(q, "area").is_empty() { labels.push(s(q, "area").chars().filter(|c| *c != ',').take(50).collect()); }
                let v = gh.need("open an issue", "POST", "/issues", Some(&json!({ "title": quiet(s(q, "title")), "body": body, "labels": labels }))).await?;
                run!(&app.db, "INSERT INTO test_issues (project_id, place, key, issue, url) VALUES ($1, $2, $3, $4, $5) ON CONFLICT (project_id, place, key) DO UPDATE SET issue = excluded.issue, url = excluded.url, open = true", p, &place, &k, v["number"].as_i64().unwrap_or(0) as i32, text(&v, "html_url", 300));
            }
        }
        left -= 1;
    }
    for ((place, k), (n, open)) in &have {
        // One that fails now and then stays open: nobody knows yet.
        if left == 0 || !open || all.iter().any(|q| s(q, "target") == place && s(q, "key") == k) { continue; }
        gh.need("comment on an issue", "POST", &format!("/issues/{n}/comments"), Some(&json!({ "body": format!("It works again{}. [All tests]({base})", if place.is_empty() { String::new() } else { format!(" on {place}") }) }))).await?;
        gh.need("close an issue", "PATCH", &format!("/issues/{n}"), Some(&json!({ "state": "closed", "state_reason": "completed" }))).await?;
        run!(&app.db, "UPDATE test_issues SET open = false WHERE project_id = $1 AND place = $2 AND key = $3", p, place, k);
        left -= 1;
    }
    turn.commit().await?;
    announce(&app.db, p, "tests").await?;
    Ok(())
}
/// Without webhooks, asks GitHub what was deployed.
async fn watch_deploys(gh: &Gh, p: &str) -> Result<(), Fail> {
    let (status, list) = gh.send("GET", "/deployments?per_page=5", None).await?;
    if status >= 300 { return Ok(()); } // a token without this permission still syncs code
    for d in list.as_array().into_iter().flatten().rev() {
        let id = d["id"].to_string();
        let done: Option<String> = sqlx::query_scalar("SELECT state FROM deploys WHERE project_id = $1 AND outside = $2").bind(p).bind(&id).fetch_optional(&gh.app.db).await?;
        if done.is_some_and(|x| x != "running") { continue; }
        let (_, st) = gh.send("GET", &format!("/deployments/{id}/statuses?per_page=1"), None).await?;
        let st = st.as_array().and_then(|a| a.first()).cloned().unwrap_or(json!({ "state": "pending" }));
        saw_deploy(&gh.app, p, d, &st).await?;
    }
    Ok(())
}
async fn saw_deploy(app: &App, p: &str, d: &Value, st: &Value) -> Result<(), Fail> {
    let state = match s(st, "state") { "success" => "live", "failure" | "error" => "failed", "inactive" => return Ok(()), _ => "running" };
    ops::deployed(&app.db, p, ops::Deploy { place: &text(d, "environment", 60), sha: s(d, "sha"), version: None, state, url: s(st, "environment_url"), outside: Some(d["id"].to_string()) }).await
}
/// Keeps a readable copy of the vault on its own branch, so the context outlives this server.
async fn mirror(gh: &Gh, l: &Link) -> Result<(), Fail> {
    let files = vault::files(&gh.app, &l.project_id).await?;
    let seen = sha(files.iter().map(|(a, b)| format!("{a}\0{b}\0")).collect::<String>());
    if l.vault_seen.as_deref() == Some(&seen) { return Ok(()); }
    let (status, old) = gh.send("GET", &format!("/git/ref/heads/{VAULT}"), None).await?;
    let tree = put_tree(gh, None, files.into_iter().map(|(p, t)| (p, "100644".into(), Some(t.into_bytes()))).collect()).await?;
    let last = s(&old["object"], "sha").to_string();
    let sha = commit(gh, &tree, &if status < 300 { vec![last.as_str()] } else { vec![] }, "Update the team's context").await?;
    set_branch(gh, VAULT, &sha).await?;
    run!(&gh.app.db, "UPDATE github SET vault_seen = $2 WHERE project_id = $1", &l.project_id, seen);
    Ok(())
}
/// Keeps saying that this project is being synced. Returns only when somebody else took over, or when it could not say so in time.
async fn keep_turn(app: &App, p: &str, turn: &mut i64) {
    let mut last = std::time::Instant::now();
    loop {
        tokio::time::sleep(Duration::from_secs(15)).await;
        match sqlx::query_scalar::<_, i64>("UPDATE github SET busy = now_ms() + 60000 WHERE project_id = $1 AND busy = $2 RETURNING busy").bind(p).bind(*turn).fetch_optional(&app.db).await {
            Ok(Some(b)) => { *turn = b; last = std::time::Instant::now(); }
            Ok(None) => return,
            Err(_) if last.elapsed() > Duration::from_secs(45) => return,
            Err(_) => {}
        }
    }
}
/// Runs on every server. Each project is handled by one at a time, and a server that stops loses its turn.
pub async fn work(app: App) {
    loop {
        tokio::time::sleep(Duration::from_millis(700)).await;
        let due: Vec<Link> = sqlx::query_as("UPDATE github SET due = now_ms() + 600000, busy = now_ms() + 60000 WHERE project_id IN (SELECT project_id FROM github WHERE due <= now_ms() AND busy <= now_ms() AND NOT EXISTS (SELECT 1 FROM projects WHERE id = project_id AND paused IS NOT NULL) ORDER BY due LIMIT 4 FOR UPDATE SKIP LOCKED) RETURNING project_id, repo, branch, installation, sealed, mode, vault, main, head, pull, pull_tree, vault_seen, busy").fetch_all(&app.db).await.unwrap_or_default();
        for l in due {
            let app = app.clone();
            tokio::spawn(async move {
                let mut turn = l.busy;
                let (state, detail) = tokio::select! {
                    r = reconcile(&app, &l) => r.unwrap_or_else(|e| ("error", e.1)),
                    _ = keep_turn(&app, &l.project_id, &mut turn) => { tracing::warn!(project = %l.project_id, "another server took over the GitHub sync"); return; }
                };
                // With webhooks GitHub calls us, so asking is only a safety net.
                let next = match state { "again" => 0, "error" => 60_000, _ if l.installation.is_some() && app.set.secure => 300_000, _ => 20_000 };
                let old: Option<(String, String)> = sqlx::query_as("SELECT state, detail FROM github WHERE project_id = $1").bind(&l.project_id).fetch_optional(&app.db).await.ok().flatten();
                // If something was shared during this round, the turn was already reset to now. That stays.
                let _ = sqlx::query("UPDATE github SET state = CASE WHEN $2 = 'again' THEN state ELSE $2 END, detail = CASE WHEN $2 = 'again' THEN detail ELSE $3 END, checked = now_ms(), busy = 0, due = CASE WHEN due <= now_ms() THEN due ELSE now_ms() + $4 END WHERE project_id = $1 AND busy >= $5").bind(&l.project_id).bind(state).bind(&detail).bind(next as i64).bind(turn).execute(&app.db).await;
                if state == "error" { tracing::warn!(project = %l.project_id, detail, "github"); }
                if old != Some((state.into(), detail)) { let _ = announce(&app.db, &l.project_id, "github").await; }
            });
        }
    }
}
/// GitHub calls this when something happens. Only calls signed with our own secret count.
pub async fn webhook(State(app): St, h: HeaderMap, body: Bytes) -> Result<Response, Fail> {
    app.limit(format!("webhook {}", app.ip(&h)), 600.0, 1200.0)?;
    let Some((_, keys)) = the_app(&app).await? else { return fail(404, "Not found.") };
    let given = h.get("x-hub-signature-256").and_then(|v| v.to_str().ok()).and_then(|v| v.strip_prefix("sha256=")).and_then(code::unhex).unwrap_or_default();
    let secret = s(&keys, "webhook_secret");
    if secret.is_empty() || ring::hmac::verify(&ring::hmac::Key::new(ring::hmac::HMAC_SHA256, secret.as_bytes()), &body, &given).is_err() { return fail(401, "The signature is wrong."); }
    let j: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
    let (repo, inst) = (s(&j["repository"], "full_name").to_lowercase(), j["installation"]["id"].as_i64().unwrap_or(0));
    match h.get("x-github-event").and_then(|v| v.to_str().ok()).unwrap_or("") {
        "push" | "pull_request" => { run!(&app.db, "UPDATE github SET due = 0 WHERE lower(repo) = $1 AND installation = $2", repo, inst); }
        "deployment_status" => for p in sqlx::query_scalar::<_, String>("SELECT project_id FROM github WHERE lower(repo) = $1 AND installation = $2").bind(repo).bind(inst).fetch_all(&app.db).await? { saw_deploy(&app, &p, &j["deployment"], &j["deployment_status"]).await?; },
        _ => {}
    }
    Ok(StatusCode::NO_CONTENT.into_response())
}

// ---- a finished command becomes a pull request ----
pub async fn propose(State(app): St, who: Caller, Path((p, n)): Path<(String, i32)>, Json(j): Json<Value>) -> Out {
    enter(&app, &who, &p, Role::Write, "requests").await?;
    who.device()?;
    let attempt = s(&j, "attempt").to_string();
    let r = must_hold(&mut *app.db.acquire().await?, &p, n, &who, &attempt).await?;
    let Some(l) = link_of(&app, &p).await?.filter(|_| r.robot) else { return fail(409, "GitHub is not connected any more. Approve this again to share it here instead.") };
    let gh = open(&app, &l).await?;
    let (base, changes, summary): (i32, Value, String) = sqlx::query_as("SELECT base, changes, summary FROM drafts WHERE project_id = $1 AND request = $2").bind(&p).bind(n).fetch_one(&app.db).await?;
    let main = s(&gh.need("read the branch", "GET", &format!("/git/ref/heads/{}", enc(&l.branch)), None).await?["object"], "sha").to_string();
    let c = gh.need("read the newest commit", "GET", &format!("/git/commits/{main}"), None).await?;
    let root = s(&c["tree"], "sha").to_string();
    let theirs = tree(&gh, &root, &mut vec![]).await?;
    let mut files = vec![];
    for (path, h) in changes.as_object().into_iter().flatten() {
        let data = match h.as_str().and_then(code::unhex) { Some(h) => Some(code::read_blob(&app.db, &p, h).await?), None => None };
        let was: Option<Option<Vec<u8>>> = sqlx::query_scalar("SELECT hash FROM changes WHERE project_id = $1 AND path = $2 AND version <= $3 ORDER BY version DESC LIMIT 1").bind(&p).bind(path).bind(base).fetch_optional(&app.db).await?;
        let was = match was.flatten() { Some(h) => Some(code::read_blob(&app.db, &p, h).await?), None => None };
        let (t, w, d) = (theirs.get(path), was.as_deref().map(git_name), data.as_deref().map(git_name));
        if t.map(|t| &t.git) == d.as_ref() { continue; }
        let data = if t.map(|t| &t.git) == w.as_ref() { data } else {
            // GitHub has a different start than the agent had, so only the agent's own edits are carried over.
            let other = match t { Some(t) => { fetch(&gh, &p, &main, &[(path.clone(), t.git.clone())]).await?; content(&app, &p, &t.git).await? } None => None };
            match combine(was, data, other) { Some(d) => Some(d), None => return fail(409, format!("{path} is different on GitHub in the same lines. Merge the open Counterpart pull request first, then approve this again.")) }
        };
        files.push((path.clone(), t.map_or("100644".into(), |t| t.mode.clone()), data));
    }
    if files.is_empty() { return fail(409, "GitHub already has the same change."); }
    let branch = format!("counterpart/{n}-{}", slug(&r.title));
    let sha = commit(&gh, &put_tree(&gh, Some(&root), files).await?, &[&main], &format!("{}\n\nCounterpart request #{n}", r.title)).await?;
    set_branch(&gh, &branch, &sha).await?;
    let calls = r.contract.as_array().into_iter().flatten().map(|c| format!("- `{} {}` answers {}", s(c, "method"), s(c, "path"), c["expect"]["status"])).collect::<Vec<_>>().join("\n");
    let quote = |t: &str| t.lines().map(|l| format!("> {l}")).collect::<Vec<_>>().join("\n");
    let body = format!("{summary}\n\n### What was asked\n\n{}\n{}\n### Checked before this was opened\n\n```\n{}\n```\n\n{}/{}/requests/{n}", quote(&r.need), if calls.is_empty() { String::new() } else { format!("\n### Must work\n\n{calls}\n") }, s(&j, "evidence").replace("```", "'''").chars().take(6000).collect::<String>(), app.set.public_url, vault::slugs(&app, &p).await?);
    let (number, url) = pull_request(&gh, &branch, &l.branch, &r.title, &body).await?;
    let mut tx = app.db.begin().await?;
    must_hold(&mut tx, &p, n, &who, &attempt).await?;
    go(&mut tx, &p, n, "proposed").await?;
    run!(&mut *tx, "UPDATE requests SET pull = $3, pull_url = $4 WHERE project_id = $1 AND number = $2", &p, n, number, &url);
    run!(&mut *tx, "UPDATE github SET due = 0 WHERE project_id = $1", &p);
    log(&mut tx, &p, n, &who.user, "proposed", &format!("Works. Pull request #{number} is ready to merge.\n{}", s(&j, "evidence"))).await?;
    announce(&mut *tx, &p, "requests").await?;
    tx.commit().await?;
    Ok(Json(json!({ "pull": number, "url": url })))
}
pub async fn merge(State(app): St, who: Caller, Path((p, n)): Path<(String, i32)>) -> Out {
    who.person()?;
    let room = enter(&app, &who, &p, Role::Write, "").await?;
    let Some(l) = link_of(&app, &p).await? else { return fail(409, "GitHub is not connected.") };
    let (head, checks): (String, String) = sqlx::query_as("SELECT head, checks FROM pulls WHERE project_id = $1 AND number = $2 AND open").bind(&p).bind(n).fetch_optional(&app.db).await?.ok_or(Fail(StatusCode::NOT_FOUND, "That pull request is not open.".into()))?;
    if checks == "failed" { return fail(409, "It breaks something a teammate relies on or fails the checks. Fix it first, or merge it on GitHub if you are sure."); }
    // Names the exact commit that was looked at, so nothing newer slips in.
    open(&app, &l).await?.need("merge this", "PUT", &format!("/pulls/{n}/merge"), Some(&json!({ "sha": head.split(' ').next() }))).await?;
    run!(&app.db, "UPDATE github SET due = 0 WHERE project_id = $1", &p);
    audit(&app.db, &room.org, Some(&p), &who.user, "github.merged", &format!("#{n}")).await?;
    Ok(Json(json!({ "ok": true })))
}
/// The server agent takes the next pull request to test.
pub async fn next_check(State(app): St, who: Caller, Path(p): Path<String>) -> Out {
    enter(&app, &who, &p, Role::Write, "code:write").await?;
    who.device()?;
    let v = one!(&app.db, "UPDATE pulls SET checks = 'running', attempt = $3, lease = now_ms() + 90000 WHERE project_id = $1 AND EXISTS (SELECT 1 FROM agents WHERE project_id = $1 AND user_id = $2) AND number = (SELECT number FROM pulls WHERE project_id = $1 AND open AND (checks = 'waiting' OR (checks = 'running' AND lease < now_ms())) ORDER BY updated LIMIT 1 FOR UPDATE SKIP LOCKED) RETURNING jsonb_build_object('number', number, 'title', title, 'base', base, 'changes', changes, 'attempt', attempt)", &p, &who.user, random(18));
    if v.is_some() { announce(&app.db, &p, "github").await?; }
    Ok(Json(v.unwrap_or(Value::Null)))
}
pub async fn checked(State(app): St, who: Caller, Path((p, n)): Path<(String, i32)>, Json(j): Json<Value>) -> Out {
    enter(&app, &who, &p, Role::Write, "code:write").await?;
    who.device()?;
    let attempt = s(&j, "attempt");
    if j["ok"].is_null() { if run!(&app.db, "UPDATE pulls SET lease = now_ms() + 90000 WHERE project_id = $1 AND number = $2 AND attempt = $3 AND checks = 'running'", &p, n, attempt) == 0 { return fail(409, "This check is no longer needed."); } return Ok(Json(json!({ "ok": true }))); }
    let ok = j["ok"] == true;
    let head: Option<String> = sqlx::query_scalar("UPDATE pulls SET checks = $4, detail = $5, attempt = NULL, lease = NULL, updated = now_ms() WHERE project_id = $1 AND number = $2 AND attempt = $3 RETURNING head").bind(&p).bind(n).bind(attempt).bind(if ok { "passed" } else { "failed" }).bind(text(&j, "detail", 8000)).fetch_optional(&app.db).await?;
    let Some(head) = head else { return fail(409, "This check is no longer needed.") };
    announce(&app.db, &p, "github").await?;
    if let Some(l) = link_of(&app, &p).await? {
        let why = s(&j, "detail").lines().find(|l| l.starts_with('✗')).map_or("The checks failed".to_string(), |l| l.trim_start_matches(['✗', ' ']).to_string());
        say_status(&open(&app, &l).await?, head.split(' ').next().unwrap_or(""), if ok { "success" } else { "failure" }, if ok { "Everything teammates rely on still works" } else { &why }).await;
    }
    Ok(Json(json!({ "ok": true })))
}

// ---- connecting ----
pub async fn show(State(app): St, who: Caller, Path(p): Path<String>) -> Out {
    enter(&app, &who, &p, Role::Read, "code:read").await?;
    let link = one!(&app.db, "SELECT jsonb_build_object('repo', repo, 'branch', branch, 'mode', mode, 'vault', vault, 'state', state, 'detail', detail, 'conflicts', conflicts, 'skipped', skipped, 'checked', checked, 'pull', pull, 'byApp', installation IS NOT NULL) FROM github WHERE project_id = $1", &p);
    let pulls = rows!(&app.db, "SELECT to_jsonb(x) FROM (SELECT number, title, author, url, checks, detail, updated, (SELECT r.number FROM requests r WHERE r.project_id = $1 AND r.pull = pulls.number LIMIT 1) request FROM pulls WHERE project_id = $1 AND open ORDER BY number DESC) x", &p);
    let made: Option<(String, String)> = sqlx::query_as("SELECT name, slug FROM github_app WHERE id = 1").fetch_optional(&app.db).await?;
    let web = &app.set.github_web;
    Ok(Json(json!({ "link": link, "pulls": pulls, "ready": app.set.key.is_some(), "web": web, "app": made.map(|(n, s)| json!({ "name": n, "install": format!("{web}/apps/{s}/installations/new") })), "canMakeApp": who.person && runs_server(&app, &who).await? })))
}
/// The person who set the server up. Only they decide which GitHub App it uses.
async fn runs_server(app: &App, who: &Caller) -> Result<bool, Fail> { Ok(sqlx::query_scalar::<_, String>("SELECT id FROM users WHERE NOT robot ORDER BY created, id LIMIT 1").fetch_optional(&app.db).await?.as_deref() == Some(&who.user)) }
async fn visit(app: &App, who: &Caller, p: Option<&str>) -> Result<String, Fail> {
    let state = random(24);
    run!(&app.db, "DELETE FROM github_visits WHERE expires < now_ms()");
    run!(&app.db, "INSERT INTO github_visits (hash, project_id, user_id, expires) VALUES ($1, $2, $3, $4)", sha(&state), p, &who.user, now() + 3_600_000);
    Ok(state)
}
/// Everything GitHub needs to make this server its own App, so nobody copies keys by hand.
pub async fn make_app(State(app): St, who: Caller, Json(j): Json<Value>) -> Out {
    who.person()?;
    if !runs_server(&app, &who).await? { return fail(403, "Only the person who set up this server can do this."); }
    seal(&app.set.key, "test", b"")?;
    let (u, org) = (&app.set.public_url, text(&j, "org", 100));
    if !org.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-') { return fail(400, "That is not a GitHub organisation's name."); }
    let mut m = json!({ "name": format!("Counterpart {}", &new_id()[..6]), "url": u, "redirect_url": format!("{u}/github/made"), "callback_urls": [format!("{u}/github/back")], "public": false, "default_permissions": { "contents": "write", "pull_requests": "write", "statuses": "write", "deployments": "read", "issues": "write", "metadata": "read" }, "default_events": ["push", "pull_request", "deployment_status"] });
    // GitHub refuses addresses it cannot reach. Without webhooks, this server asks GitHub instead.
    if app.set.secure { m["hook_attributes"] = json!({ "url": format!("{u}/github/webhook"), "active": true }); } else { m.as_object_mut().unwrap().remove("default_events"); }
    let state = visit(&app, &who, None).await?;
    let web = &app.set.github_web;
    Ok(Json(json!({ "to": if org.is_empty() { format!("{web}/settings/apps/new?state={state}") } else { format!("{web}/organizations/{org}/settings/apps/new?state={state}") }, "manifest": m.to_string() })))
}
async fn back(app: &App, who: &Caller, q: &HashMap<String, String>) -> Result<Option<String>, Fail> {
    who.person()?;
    let row: Option<Option<String>> = sqlx::query_scalar("SELECT project_id FROM github_visits WHERE hash = $1 AND user_id = $2 AND expires > now_ms() AND repos IS NULL").bind(sha(q.get("state").map_or("", String::as_str))).bind(&who.user).fetch_optional(&app.db).await?;
    row.ok_or(Fail(StatusCode::BAD_REQUEST, "This visit to GitHub was not started here, or took too long. Start again.".into()))
}
pub async fn made(State(app): St, who: Caller, Query(q): Query<HashMap<String, String>>) -> Result<Redirect, Fail> {
    back(&app, &who, &q).await?;
    if !runs_server(&app, &who).await? { return fail(403, "Only the person who set up this server can do this."); }
    let code = q.get("code").filter(|c| c.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_".contains(&b))).cloned().unwrap_or_default();
    let (status, v) = http(&app, "POST", &format!("{}/app-manifests/{code}/conversions", app.set.github_api), "", None).await?;
    if status != 201 { return fail(502, format!("GitHub did not finish making the app: {}", s(&v, "message"))); }
    let keys = json!({ "pem": v["pem"], "webhook_secret": v["webhook_secret"], "client_secret": v["client_secret"] });
    run!(&app.db, "INSERT INTO github_app (id, app_id, slug, name, client_id, sealed) VALUES (1, $1, $2, $3, $4, $5) ON CONFLICT (id) DO UPDATE SET app_id = excluded.app_id, slug = excluded.slug, name = excluded.name, client_id = excluded.client_id, sealed = excluded.sealed", v["id"].as_i64().unwrap_or(0), s(&v, "slug"), s(&v, "name"), s(&v, "client_id"), seal(&app.set.key, "github app", keys.to_string().as_bytes())?);
    Ok(Redirect::to("/?github=ready"))
}
/// Sends the person to GitHub to say who they are, so they can only connect repositories they themselves may change.
pub async fn sign_in(State(app): St, who: Caller, Path(p): Path<String>) -> Out {
    who.person()?;
    enter(&app, &who, &p, Role::Admin, "").await?;
    let Some((a, _)) = the_app(&app).await? else { return fail(409, "This server has no GitHub App yet.") };
    let state = visit(&app, &who, Some(&p)).await?;
    Ok(Json(json!({ "to": format!("{}/login/oauth/authorize?client_id={}&state={state}&redirect_uri={}", app.set.github_web, enc(&a.client_id), enc(&format!("{}/github/back", app.set.public_url)).replace('/', "%2F")) })))
}
pub async fn returned(State(app): St, who: Caller, Query(q): Query<HashMap<String, String>>) -> Result<Redirect, Fail> {
    let Some(p) = back(&app, &who, &q).await? else { return fail(400, "Start again from the project's GitHub page.") };
    let Some((a, keys)) = the_app(&app).await? else { return fail(409, "This server has no GitHub App yet.") };
    let (_, t) = http(&app, "POST", &format!("{}/login/oauth/access_token", app.set.github_web), "", Some(&json!({ "client_id": a.client_id, "client_secret": keys["client_secret"], "code": q.get("code") }))).await?;
    let t = s(&t, "access_token").to_string();
    if t.is_empty() { return fail(502, "GitHub did not confirm who you are. Start again."); }
    // Used now, for this question only, and then forgotten.
    let mut repos = vec![];
    let (_, all) = http(&app, "GET", &format!("{}/user/installations?per_page=100", app.set.github_api), &t, None).await?;
    for i in all["installations"].as_array().into_iter().flatten() {
        for page in 1..=5 {
            let (_, r) = http(&app, "GET", &format!("{}/user/installations/{}/repositories?per_page=100&page={page}", app.set.github_api, i["id"]), &t, None).await?;
            let list = r["repositories"].as_array().cloned().unwrap_or_default(); let more = list.len() == 100;
            repos.extend(list.into_iter().filter(|r| r["permissions"]["push"] == true).map(|r| json!({ "repo": r["full_name"], "branch": r["default_branch"], "installation": i["id"] })));
            if !more { break; }
        }
    }
    let seen = random(24);
    run!(&app.db, "DELETE FROM github_visits WHERE hash = $1", sha(q.get("state").map_or("", String::as_str)));
    run!(&app.db, "INSERT INTO github_visits (hash, project_id, user_id, repos, expires) VALUES ($1, $2, $3, $4, $5)", sha(&seen), &p, &who.user, json!(repos), now() + 1_800_000);
    Ok(Redirect::to(&format!("/{}/github?pick={seen}", vault::slugs(&app, &p).await?)))
}
pub async fn choices(State(app): St, who: Caller, Path((p, pick)): Path<(String, String)>) -> Out {
    who.person()?;
    enter(&app, &who, &p, Role::Admin, "").await?;
    match one!(&app.db, "SELECT repos FROM github_visits WHERE hash = $1 AND project_id = $2 AND user_id = $3 AND expires > now_ms() AND repos IS NOT NULL", sha(pick), &p, &who.user) { Some(v) => Ok(Json(v)), None => fail(404, "That list has expired. Sign in to GitHub again.") }
}
pub async fn connect(State(app): St, who: Caller, Path(p): Path<String>, Json(j): Json<Value>) -> Out {
    who.person()?;
    let room = enter(&app, &who, &p, Role::Admin, "").await?;
    let Some(repo) = clean_repo(s(&j, "repo")) else { return fail(400, "Write the repository as owner/name.") };
    let mode = if s(&j, "mode") == "push" { "push" } else { "pull" };
    let (mut installation, mut sealed) = (None, None);
    let mut l = Link { project_id: p.clone(), repo: repo.clone(), branch: text(&j, "branch", 200), installation: None, sealed: None, mode: mode.into(), vault: false, main: None, head: None, pull: None, pull_tree: None, vault_seen: None, busy: 0 };
    if let Some(pick) = j["pick"].as_str() {
        let list = choices(State(app.clone()), who.clone(), Path((p.clone(), pick.into()))).await?.0;
        installation = list.as_array().into_iter().flatten().find(|r| s(r, "repo").eq_ignore_ascii_case(&repo)).and_then(|r| r["installation"].as_i64());
        if installation.is_none() { return fail(403, "Pick a repository from the list."); }
        l.installation = installation;
    } else {
        let token = text(&j, "token", 400);
        if token.is_empty() { return fail(400, "Paste a GitHub token."); }
        sealed = Some(seal(&app.set.key, &format!("github {p}"), token.as_bytes())?);
        l.sealed = sealed.clone();
    }
    let info = open(&app, &l).await?.need("open this repository", "GET", "", None).await?;
    if l.installation.is_none() && info["permissions"]["push"] != true { return fail(403, "This token can read the repository but not change it. Give it \"Contents: read and write\" and \"Pull requests: read and write\"."); }
    let branch = if l.branch.is_empty() { s(&info, "default_branch").to_string() } else { l.branch };
    let mut tx = app.db.begin().await?;
    run!(&mut *tx, "DELETE FROM github WHERE project_id = $1", &p);
    run!(&mut *tx, "DELETE FROM pulls WHERE project_id = $1", &p);
    run!(&mut *tx, "INSERT INTO github (project_id, repo, branch, installation, sealed, mode, vault, detail) VALUES ($1, $2, $3, $4, $5, $6, $7, 'Bringing the code in.')", &p, s(&info, "full_name"), &branch, installation, sealed, mode, j["vault"] == true);
    audit(&mut *tx, &room.org, Some(&p), &who.user, "github.connected", &repo).await?;
    announce(&mut *tx, &p, "github").await?;
    tx.commit().await?;
    Ok(Json(json!({ "ok": true, "private": info["private"] })))
}
pub async fn act(State(app): St, who: Caller, Path((p, action)): Path<(String, String)>, Json(j): Json<Value>) -> Out {
    who.person()?;
    let room = enter(&app, &who, &p, if action == "sync" || action == "settle" { Role::Write } else { Role::Admin }, "").await?;
    let Some(l) = link_of(&app, &p).await? else { return fail(409, "GitHub is not connected.") };
    match action.as_str() {
        "sync" => { run!(&app.db, "UPDATE github SET due = 0, main = NULL WHERE project_id = $1", &p); }
        "set" => {
            let mode = if s(&j, "mode") == "push" { "push" } else { "pull" };
            run!(&app.db, "UPDATE github SET mode = $2, vault = $3, main = NULL, pull_tree = NULL, vault_seen = NULL, due = 0 WHERE project_id = $1", &p, mode, j["vault"] == true);
        }
        // Making the last agreed state equal to the side that loses means only the other side has news.
        "settle" => {
            let mine = s(&j, "keep") == "counterpart";
            let waiting: Value = sqlx::query_scalar("SELECT conflicts FROM github WHERE project_id = $1").bind(&p).fetch_one(&app.db).await?;
            let files: Vec<String> = waiting.as_array().into_iter().flatten().filter_map(|f| f.as_str()).filter(|f| j["file"].is_null() || j["file"] == *f).map(str::to_string).collect();
            let Some(main) = &l.main else { return fail(409, "Still looking at GitHub. Try again in a moment.") };
            let gh = open(&app, &l).await?;
            let list: HashMap<String, String> = if mine { let c = gh.need("read the commit", "GET", &format!("/git/commits/{main}"), None).await?; tree(&gh, s(&c["tree"], "sha"), &mut vec![]).await?.into_iter().map(|(f, t)| (f, t.git)).collect() } else { ours(&app, &p).await?.into_iter().map(|(f, h)| (f, h.git)).collect() };
            let mut tx = app.db.begin().await?;
            agree(&mut tx, &p, &files.iter().map(|f| (f.clone(), list.get(f).cloned())).collect::<Vec<_>>()).await?;
            run!(&mut *tx, "UPDATE github SET main = NULL, due = 0, conflicts = '[]' WHERE project_id = $1", &p);
            tx.commit().await?;
        }
        "disconnect" => { run!(&app.db, "DELETE FROM github WHERE project_id = $1", &p); run!(&app.db, "DELETE FROM pulls WHERE project_id = $1", &p); audit(&app.db, &room.org, Some(&p), &who.user, "github.disconnected", &l.repo).await?; }
        _ => return fail(404, "Unknown action."),
    }
    announce(&app.db, &p, "github").await?;
    Ok(Json(json!({ "ok": true })))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn speaks_gits_language() {
        assert_eq!(git_name(b"hello\n"), "ce013625030ba8dba906f756967f9e9ca394464a");
        assert_eq!(git_name(b""), "e69de29bb2d1d6434b8b29ae775ad8c2e48c5391");
        // GitHub's own published example.
        let k = ring::hmac::Key::new(ring::hmac::HMAC_SHA256, b"It's a Secret to Everybody");
        assert_eq!(hex(ring::hmac::sign(&k, b"Hello, World!").as_ref()), "757107ea0eb2509fc211221cce984b8a37570b6d7586c22c46f4379c8b043e17");
    }
    #[test]
    fn merges_apart_and_stops_together() {
        let b = |t: &str| Some(t.as_bytes().to_vec());
        let base = "a\nb\nc\nd\ne\nf\ng\n";
        assert_eq!(combine(b(base), b("A\nb\nc\nd\ne\nf\ng\n"), b("a\nb\nc\nd\ne\nf\nG\n")), b("A\nb\nc\nd\ne\nf\nG\n"));
        assert_eq!(combine(b(base), b("a\nX\nc\nd\ne\nf\ng\n"), b("a\nY\nc\nd\ne\nf\ng\n")), None);
        assert_eq!(combine(Some(vec![0, 1]), Some(vec![0, 2]), Some(vec![0, 1])), None);
    }
    #[test]
    fn repository_names_cannot_wander() {
        assert_eq!(clean_repo("https://github.com/a/b.git").as_deref(), Some("a/b"));
        for x in ["a", "a/b/c", "../b", "a/..", "a/b?x=1", "a b/c", ""] { assert_eq!(clean_repo(x), None, "{x}"); }
    }
    #[test]
    fn credentials_open_only_with_the_key_and_in_their_place() {
        let k = Some([7u8; 32]);
        let x = seal(&k, "github p1", b"secret").unwrap();
        assert!(!x.windows(6).any(|w| w == b"secret"));
        assert_eq!(unseal(&k, "github p1", &x).unwrap(), b"secret");
        assert!(unseal(&k, "github p2", &x).is_err() && unseal(&Some([8u8; 32]), "github p1", &x).is_err() && unseal(&None, "github p1", &x).is_err());
    }
}
