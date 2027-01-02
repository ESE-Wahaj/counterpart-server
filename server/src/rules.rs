//! Standing rules: whose AI may have things built without waiting, whose must ask, and what is read by a person first.
use crate::{base::*, run};
use axum::{Json, extract::{Path, State}};
use serde_json::{Value, json};
use sqlx::PgConnection;
use std::collections::HashMap;

const DAY_MS: i64 = 86_400_000;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum Mode { Auto, Ask, Never }
impl Mode { pub fn word(self) -> &'static str { match self { Mode::Auto => "auto", Mode::Ask => "ask", Mode::Never => "never" } } }

#[derive(Clone, sqlx::FromRow)]
pub struct Rule { owner: String, who: String, mode: String, reading: String, paths: Vec<String>, per_day: i32, until: Option<i64>, set_by: String, kinds: Vec<String> }
impl Rule {
    fn mode(&self) -> Mode { match self.mode.as_str() { "auto" => Mode::Auto, "never" => Mode::Never, _ => Mode::Ask } }
}

/// What the rules say about one person's AI asking one builder.
#[derive(Debug, PartialEq)]
pub struct Say { pub mode: Mode, pub read_all: bool, pub paths: Vec<Vec<String>>, pub per_day: i32, pub by: Vec<String>, pub kinds: Vec<Vec<String>> }

/// The rule written for this person, or else the one for everyone. A rule that has ended no longer counts.
fn pick<'a>(all: &'a [Rule], owner: &str, who: &str, at: i64) -> Option<&'a Rule> {
    let live = |r: &&Rule| r.owner == owner && r.until.is_none_or(|u| u > at);
    all.iter().filter(live).find(|r| r.who == who).or_else(|| all.iter().filter(live).find(|r| r.who.is_empty()))
}
/// The project's rule and the builder's own rule both count, and the stricter one wins. Nobody can switch on somebody else's computer.
pub fn say(all: &[Rule], who: &str, builder: &str, robot: bool, reader: bool, at: i64) -> Say {
    let mut both = vec![pick(all, "", who, at)];
    if !robot { both.push(pick(all, builder, who, at)); }
    let mut mode = both.iter().map(|r| r.map_or(Mode::Ask, Rule::mode)).max().unwrap_or(Mode::Ask);
    // Someone who may only read can ask, but never set work going without a person.
    if reader && mode == Mode::Auto { mode = Mode::Ask; }
    let set: Vec<&Rule> = both.into_iter().flatten().collect();
    Say { mode, read_all: set.iter().any(|r| r.reading == "all"), paths: set.iter().filter(|r| !r.paths.is_empty()).map(|r| r.paths.clone()).collect(), per_day: set.iter().map(|r| r.per_day).min().unwrap_or(0), by: { let mut v: Vec<String> = set.iter().map(|r| r.set_by.clone()).collect(); v.dedup(); v }, kinds: set.iter().filter(|r| r.mode == "auto" && !r.kinds.is_empty()).map(|r| r.kinds.clone()).collect() }
}
fn inside(path: &str, folder: &str) -> bool { path == folder || path.strip_prefix(folder).is_some_and(|r| r.starts_with('/')) }
impl Say {
    /// Files among these that lie outside the folders a rule allows.
    pub fn outside<'a>(&self, files: impl Iterator<Item = &'a String>) -> Vec<&'a str> { files.filter(|f| self.paths.iter().any(|p| !p.iter().any(|d| inside(f, d)))).map(String::as_str).collect() }
}

pub async fn load(tx: &mut PgConnection, p: &str) -> Result<Vec<Rule>, Fail> { Ok(sqlx::query_as("SELECT owner, who, mode, reading, paths, per_day, until, set_by, kinds FROM rules WHERE project_id = $1").bind(p).fetch_all(tx).await?) }

pub enum Answer { Yes(String), Wait(Option<&'static str>), No }
/// Decides, and counts the yes. The caller holds the project's row, so two requests at once cannot both take the last place.
pub async fn decide(tx: &mut PgConnection, p: &str, who: &Caller, role: Role, builder: &str, robot: bool, kind: &str) -> Result<Answer, Fail> {
    let s = say(&load(tx, p).await?, &who.user, builder, robot, role == Role::Read, now());
    match s.mode {
        // A person who asks in the app is never refused by a rule about their AI.
        Mode::Never if !who.person => return Ok(Answer::No),
        Mode::Auto if s.kinds.iter().any(|k| !k.iter().any(|x| x == kind)) => return Ok(Answer::Wait(Some("The rule allows only some kinds of requests, and this is another one, so a person decides."))),
        Mode::Auto => {}
        _ => return Ok(Answer::Wait(None)),
    }
    let used: i64 = sqlx::query_scalar("SELECT count(*) FROM rule_uses WHERE project_id = $1 AND who = $2 AND at > $3").bind(p).bind(&who.user).bind(now() - DAY_MS).fetch_one(&mut *tx).await?;
    if used >= s.per_day as i64 { return Ok(Answer::Wait(Some("Today's limit for approvals by rule is used up, so a person decides."))); }
    run!(&mut *tx, "INSERT INTO rule_uses (project_id, who) VALUES ($1, $2)", p, &who.user);
    let names: Vec<String> = sqlx::query_scalar("SELECT name FROM users WHERE id = ANY($1) ORDER BY name").bind(&s.by).fetch_all(&mut *tx).await?;
    Ok(Answer::Yes(format!("Approved by a standing rule, set by {}. {} of {} today.", if names.is_empty() { "an admin".into() } else { names.join(" and ") }, used + 1, s.per_day)))
}

/// Checks a rule someone wrote, wherever it came from.
pub fn clean(j: &Value) -> Result<Value, Fail> {
    let (mode, reading) = (j["mode"].as_str().unwrap_or("ask"), j["reading"].as_str().unwrap_or("risky"));
    if !["auto", "ask", "never"].contains(&mode) { return fail(400, "Pick auto, ask or never."); }
    if !["risky", "all"].contains(&reading) { return fail(400, "Pick what a person reads: risky or all."); }
    let mut paths = vec![];
    for x in j["paths"].as_array().into_iter().flatten().filter_map(|x| x.as_str()) {
        let x = x.trim().replace('\\', "/"); let x = x.trim_start_matches("./").trim_matches('/');
        if x.is_empty() { continue; }
        if x.len() > 300 || x.contains(['*', '\0']) || x.split('/').any(|s| s == ".." || s == "." || s.is_empty()) { return fail(400, format!("\"{x}\" is not a folder in the project. Write it like src/api.")); }
        paths.push(x.to_string());
    }
    if paths.len() > 50 { return fail(400, "A rule can name at most 50 folders."); }
    let per_day = j["perDay"].as_i64().unwrap_or(10);
    if !(1..=500).contains(&per_day) { return fail(400, "Pick between 1 and 500 a day."); }
    let days = j["days"].as_i64().filter(|d| *d > 0).map(|d| d.min(365));
    let kinds: Vec<&str> = j["kinds"].as_array().into_iter().flatten().filter_map(|k| k.as_str()).collect();
    if kinds.iter().any(|k| !["change", "api", "bug", "question", "tests"].contains(k)) { return fail(400, "Pick kinds of requests: change, api, bug, question or tests."); }
    Ok(json!({ "kinds": kinds, "mode": mode, "reading": reading, "paths": paths, "perDay": per_day, "days": days }))
}
/// Takes only what `clean` returned.
pub async fn put(tx: &mut PgConnection, p: &str, owner: &str, who: &str, r: &Value, by: &str) -> Result<(), Fail> {
    let paths: Vec<String> = r["paths"].as_array().into_iter().flatten().filter_map(|x| x.as_str()).map(str::to_string).collect();
    run!(&mut *tx, "INSERT INTO rules (project_id, owner, who, mode, reading, paths, per_day, until, set_by, kinds) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10) ON CONFLICT (project_id, owner, who) DO UPDATE SET mode = excluded.mode, reading = excluded.reading, paths = excluded.paths, per_day = excluded.per_day, until = excluded.until, set_by = excluded.set_by, kinds = excluded.kinds, at = now_ms()", p, owner, who, r["mode"].as_str(), r["reading"].as_str(), paths, r["perDay"].as_i64().unwrap_or(10) as i32, r["days"].as_i64().map(|d| now() + d * DAY_MS), by, r["kinds"].as_array().into_iter().flatten().filter_map(|x| x.as_str()).map(str::to_string).collect::<Vec<_>>());
    Ok(())
}

pub async fn list(State(app): St, who: Caller, Path(p): Path<String>) -> Out {
    enter(&app, &who, &p, Role::Read, "requests").await?;
    let mut db = app.db.acquire().await?;
    let all = load(&mut db, &p).await?;
    let people: Vec<(String, bool, String)> = sqlx::query_as("SELECT u.id, u.robot, m.role FROM project_members m JOIN users u ON u.id = m.user_id WHERE m.project_id = $1 ORDER BY m.joined, u.id").bind(&p).fetch_all(&mut *db).await?;
    let admins: Vec<String> = sqlx::query_scalar("SELECT o.user_id FROM org_members o JOIN projects p ON p.org_id = o.org_id WHERE p.id = $1 AND o.role IN ('owner','admin')").bind(&p).fetch_all(&mut *db).await?;
    let used: HashMap<String, i64> = sqlx::query_as("SELECT who, count(*) FROM rule_uses WHERE project_id = $1 AND at > $2 GROUP BY 1").bind(&p).bind(now() - DAY_MS).fetch_all(&mut *db).await?.into_iter().collect();
    let reader = |id: &String, role: &str| role == "read" && !admins.contains(id);
    let mut grid = vec![];
    for (a, robot, role) in people.iter().filter(|x| !x.1) { for (b, bot, can) in people.iter().filter(|x| &x.0 != a && !(x.2 == "read")) {
        let s = say(&all, a, b, *bot, reader(a, role), now());
        let _ = (robot, can);
        grid.push(json!({ "from": a, "to": b, "mode": s.mode.word(), "readAll": s.read_all, "limited": !s.paths.is_empty(), "perDay": s.per_day }));
    } }
    Ok(Json(json!({ "used": used, "grid": grid, "rules": all.iter().map(|r| json!({ "owner": r.owner, "who": r.who, "mode": r.mode, "reading": r.reading, "paths": r.paths, "kinds": r.kinds, "perDay": r.per_day, "until": r.until, "ended": r.until.is_some_and(|u| u <= now()), "setBy": r.set_by })).collect::<Vec<_>>() })))
}
pub async fn set(State(app): St, who: Caller, Path(p): Path<String>, Json(j): Json<Value>) -> Out {
    who.person()?;
    let own = j["owner"] == "me";
    let room = enter(&app, &who, &p, if own { Role::Write } else { Role::Admin }, "").await?;
    let (owner, about) = (if own { who.user.as_str() } else { "" }, text(&j, "who", 60));
    if own && about == who.user { return fail(400, "Your own AI already builds on your computer."); }
    let mut tx = app.db.begin().await?;
    if !about.is_empty() && !sqlx::query_scalar::<_, bool>("SELECT EXISTS (SELECT 1 FROM project_members m JOIN users u ON u.id = m.user_id WHERE m.project_id = $1 AND m.user_id = $2 AND NOT u.robot)").bind(&p).bind(&about).fetch_one(&mut *tx).await? { return fail(404, "They are not in this project."); }
    let what = if j["remove"] == true { run!(&mut *tx, "DELETE FROM rules WHERE project_id = $1 AND owner = $2 AND who = $3", &p, owner, &about); "removed".to_string() }
        else { let r = clean(&j)?; put(&mut tx, &p, owner, &about, &r, &who.user).await?; r["mode"].as_str().unwrap_or("").to_string() };
    audit(&mut *tx, &room.org, Some(&p), &who.user, if own { "rule.own" } else { "rule.set" }, &format!("{} {what}", if about.is_empty() { "everyone" } else { &about })).await?;
    announce(&mut *tx, &p, "people").await?;
    tx.commit().await?;
    Ok(Json(json!({ "ok": true })))
}
#[cfg(test)]
mod tests {
    use super::*;
    fn rule(owner: &str, who: &str, mode: &str) -> Rule { Rule { owner: owner.into(), who: who.into(), mode: mode.into(), reading: "risky".into(), paths: vec![], per_day: 10, until: None, set_by: "boss".into(), kinds: vec![] } }
    #[test]
    fn without_rules_a_person_is_asked() { assert_eq!(say(&[], "sara", "ali", false, false, 1).mode, Mode::Ask); assert_eq!(say(&[], "sara", "bot", true, false, 1).mode, Mode::Ask); }
    #[test]
    fn the_stricter_rule_wins() {
        let mut all = vec![rule("", "", "auto")];
        assert_eq!(say(&all, "sara", "bot", true, false, 1).mode, Mode::Auto);
        assert_eq!(say(&all, "sara", "ali", false, false, 1).mode, Mode::Ask, "the project cannot switch on Ali's computer");
        all.push(rule("ali", "sara", "auto"));
        assert_eq!(say(&all, "sara", "ali", false, false, 1).mode, Mode::Auto);
        assert_eq!(say(&all, "omar", "ali", false, false, 1).mode, Mode::Ask, "only Sara was allowed");
        all.push(rule("", "sara", "never"));
        assert_eq!(say(&all, "sara", "ali", false, false, 1).mode, Mode::Never);
        assert_eq!(say(&[rule("ali", "", "auto")], "sara", "ali", false, false, 1).mode, Mode::Ask, "and Ali cannot go past the project");
    }
    #[test]
    fn a_rule_ends_and_readers_always_wait() {
        let mut r = rule("", "sara", "auto"); r.until = Some(100);
        assert_eq!(say(&[r.clone()], "sara", "bot", true, false, 99).mode, Mode::Auto);
        assert_eq!(say(&[r], "sara", "bot", true, false, 100).mode, Mode::Ask);
        assert_eq!(say(&[rule("", "", "auto")], "sara", "bot", true, true, 1).mode, Mode::Ask);
    }
    #[test]
    fn folders_are_whole_names_and_both_rules_must_agree() {
        let (mut a, mut b) = (rule("", "sara", "auto"), rule("ali", "sara", "auto")); a.paths = vec!["src/api".into(), "docs".into()]; b.paths = vec!["src".into()]; b.reading = "all".into(); b.per_day = 3;
        let s = say(&[a, b], "sara", "ali", false, false, 1);
        let f = ["src/api/x.ts", "src/api", "src/apix/y.ts", "docs/a.md", "x"].map(String::from);
        assert_eq!(s.outside(f.iter()), ["src/apix/y.ts", "docs/a.md", "x"]);
        assert!(s.read_all); assert_eq!(s.per_day, 3);
    }
    #[test]
    fn a_written_rule_is_checked() {
        assert_eq!(clean(&json!({ "mode": "auto", "paths": ["./src/api/", "docs\\x", " "] })).unwrap()["paths"], json!(["src/api", "docs/x"]));
        for bad in [json!({ "mode": "yes" }), json!({ "mode": "auto", "paths": ["../x"] }), json!({ "mode": "auto", "paths": ["src/*"] }), json!({ "mode": "auto", "perDay": 0 }), json!({ "reading": "none" })] { assert!(clean(&bad).is_err(), "{bad}"); }
    }
}
