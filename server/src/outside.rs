//! Calls to addresses that people typed in: a staging server, or a chat channel. They may never lead into our own network.
use crate::{base::*, mail, one, rows, run, timing};
use axum::{Json, extract::{Path, State}};
use reqwest::Url;
use serde_json::{Value, json};
use std::{net::IpAddr, time::Duration};

pub fn is_public(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(a) => { let o = a.octets(); !(a.is_private() || a.is_loopback() || a.is_link_local() || a.is_unspecified() || a.is_broadcast() || a.is_multicast() || a.is_documentation() || o[0] == 0 || o[0] >= 240 || (o[0] == 100 && (64..128).contains(&o[1])) || (o[0] == 192 && o[1] == 0 && o[2] == 0) || (o[0] == 198 && (18..20).contains(&o[1]))) }
        IpAddr::V6(a) => a.to_ipv4_mapped().map_or_else(|| (a.segments()[0] & 0xe000) == 0x2000 && a.segments()[0] != 0x2002 && !(a.segments()[0] == 0x2001 && a.segments()[1] == 0) , |v4| is_public(IpAddr::V4(v4))),
    }
}
/// Reads an address a person gave. Encrypted only, unless this server is allowed to call its own network.
pub fn address(app: &App, given: &str) -> Result<Url, Fail> {
    let u = Url::parse(given.trim()).map_err(|_| Fail(axum::http::StatusCode::BAD_REQUEST, "Give the whole address, such as https://staging.example.com".into()))?;
    if !(u.scheme() == "https" || (u.scheme() == "http" && app.set.call_private)) { return fail(400, "The address must start with https://"); }
    if u.host_str().is_none() || !u.username().is_empty() || u.password().is_some() || u.fragment().is_some() { return fail(400, "Give only the address, without a name, a password or a #."); }
    Ok(u)
}
/// A client that connects to exactly the addresses that were checked, and never follows a redirect elsewhere.
pub async fn client(app: &App, u: &Url, wait: u64) -> Result<reqwest::Client, Fail> {
    let host = u.host_str().unwrap_or("").to_string();
    let bare = host.trim_start_matches('[').trim_end_matches(']').to_string();
    let at: Vec<_> = tokio::net::lookup_host((bare.as_str(), u.port_or_known_default().unwrap_or(443))).await.map_err(|_| Fail(axum::http::StatusCode::BAD_REQUEST, format!("{host} was not found.")))?.collect();
    if at.is_empty() { return fail(400, format!("{host} was not found.")); }
    if !app.set.call_private && !at.iter().all(|a| is_public(a.ip())) { return fail(400, format!("{host} is inside a private network, so this server cannot reach it. Check it from a computer that can: counterpart promises check --url <address>")); }
    reqwest::Client::builder().resolve_to_addrs(&host, &at).redirect(reqwest::redirect::Policy::none()).no_proxy().user_agent("counterpart").timeout(Duration::from_secs(wait)).build().map_err(|_| Fail(axum::http::StatusCode::INTERNAL_SERVER_ERROR, "Could not prepare the call.".into()))
}

// ---- news about decisions ----
pub async fn show(State(app): St, who: Caller, Path(p): Path<String>) -> Out {
    who.person()?;
    enter(&app, &who, &p, Role::Admin, "").await?;
    let v = one!(&app.db, "SELECT jsonb_build_object('host', host, 'mail', mail, 'problem', problem, 'events', events) FROM alerts WHERE project_id = $1", &p).unwrap_or(json!({ "host": null, "mail": false, "problem": null, "events": {} }));
    Ok(Json(json!({ "host": v["host"], "mail": v["mail"], "problem": v["problem"], "events": v["events"], "canMail": mail::on() })))
}
/// `hook`: an address to use from now on, empty to stop. Left out, it stays as it is.
pub async fn set(State(app): St, who: Caller, Path(p): Path<String>, Json(j): Json<Value>) -> Out {
    who.person()?;
    let room = enter(&app, &who, &p, Role::Admin, "").await?;
    app.limit(format!("alerts {p}"), 10.0, 6.0)?;
    run!(&app.db, "INSERT INTO alerts (project_id) VALUES ($1) ON CONFLICT DO NOTHING", &p);
    if let Some(m) = j["mail"].as_bool() { run!(&app.db, "UPDATE alerts SET mail = $2 WHERE project_id = $1", &p, m); }
    if j["events"].is_object() {
        let (e, digest) = events(&app, &j["events"]).await?;
        run!(&app.db, "UPDATE alerts SET events = $2, digest_next = $3 WHERE project_id = $1", &p, &e, digest);
    }
    if let Some(h) = j["hook"].as_str() {
        if h.trim().is_empty() { run!(&app.db, "UPDATE alerts SET sealed = NULL, host = NULL, problem = NULL WHERE project_id = $1", &p); }
        else {
            let u = address(&app, h)?;
            // Tried at once, so a wrong address is noticed now and not on the day it matters.
            let r = client(&app, &u, 10).await?.post(u.clone()).json(&json!({ "text": "Counterpart will tell you here when a decision changes, or when a test computer goes quiet." })).send().await.map_err(|_| Fail(axum::http::StatusCode::BAD_REQUEST, "Nobody answered at that address.".into()))?;
            if !r.status().is_success() { return fail(400, format!("That address answered with an error ({}). Copy the webhook address again.", r.status().as_u16())); }
            run!(&app.db, "UPDATE alerts SET sealed = $2, host = $3, problem = NULL WHERE project_id = $1", &p, seal(&app.set.key, &format!("alerts {p}"), u.as_str().as_bytes())?, u.host_str());
        }
    }
    audit(&app.db, &room.org, Some(&p), &who.user, "alerts.set", "").await?;
    Ok(Json(json!({ "ok": true })))
}
// ---- news about tests and production ----
pub const EVENTS: [&str; 3] = ["test.new_failure", "test.works_again", "production.error_spike"];
/// What a person chose to hear: { on, areas, targets, mail, digest: { hour, tz } }. Answers with it, and with the time of the next digest.
async fn events(app: &App, j: &Value) -> Result<(Value, Option<i64>), Fail> {
    let list = |k: &str, n: usize| j[k].as_array().into_iter().flatten().filter_map(|x| x.as_str()).map(|x| x.trim().chars().take(80).collect::<String>()).filter(|x| !x.is_empty()).take(n).collect::<Vec<_>>();
    let (on, targets) = (list("on", 10), list("targets", 5));
    if let Some(e) = on.iter().find(|e| !EVENTS.contains(&e.as_str())) { return fail(400, format!("There is no event \"{e}\". There are: {}.", EVENTS.join(", "))); }
    if targets.iter().any(|t| !crate::testing::PLACES.contains(&t.as_str())) { return fail(400, "Targets are staging, production and preview."); }
    let (mut digest, mut next) = (Value::Null, None);
    if let Some(h) = j["digest"]["hour"].as_i64() {
        if !(0..24).contains(&h) { return fail(400, "The hour is a number from 0 to 23."); }
        let tz = timing::zone(&app.db, &text(&j["digest"], "tz", 60)).await?;
        next = timing::next(&app.db, &timing::cron(&format!("0 {h} * * *"))?, &tz).await?; digest = json!({ "hour": h, "tz": tz });
    }
    Ok((json!({ "on": on, "areas": list("areas", 30), "targets": targets, "mail": j["mail"] == true, "digest": digest }), next))
}
async fn wants(app: &App, p: &str) -> Result<Value, Fail> { Ok(one!(&app.db, "SELECT events FROM alerts WHERE project_id = $1", p).unwrap_or_default()) }
fn chosen(e: &Value, event: &str) -> bool { e["on"].as_array().is_some_and(|a| a.iter().any(|x| x == event)) }
fn passes(e: &Value, area: &str, target: &str) -> bool {
    let fits = |k: &str, v: &str| e[k].as_array().is_none_or(|a| a.is_empty() || a.iter().any(|x| x.as_str().is_some_and(|x| x.eq_ignore_ascii_case(v))));
    fits("areas", area) && fits("targets", target)
}
const WHY: &str = "You get this because an admin of the project switched it on, under Settings.";
/// A run ended. Only what is new is told: a problem that was open already is no news.
pub fn found(app: &App, p: &str, target: &str, fresh: &[&Value], again: &[&Value], run: i32) {
    if fresh.is_empty() && again.is_empty() { return; }
    let own = |l: &[&Value]| l.iter().map(|q| (*q).clone()).collect::<Vec<_>>();
    let (app, p, target, fresh, again) = (app.clone(), p.to_string(), target.to_string(), own(fresh), own(again));
    tokio::spawn(async move {
        let go = async {
            let e = wants(&app, &p).await?;
            for (event, list, one, many) in [("test.new_failure", &fresh, "A test began to fail", "tests began to fail"), ("test.works_again", &again, "A test works again", "tests work again")] {
                let mine: Vec<&Value> = list.iter().filter(|q| passes(&e, q["area"].as_str().unwrap_or(""), if target.is_empty() { q["target"].as_str().unwrap_or("") } else { &target })).collect();
                if !chosen(&e, event) || mine.is_empty() { continue; }
                let at = if target.is_empty() { String::new() } else { format!(" on {target}") };
                let subject = if mine.len() == 1 { one.to_string() } else { format!("{} {many}", mine.len()) };
                let names: Vec<String> = mine.iter().take(8).map(|q| { let a = q["area"].as_str().unwrap_or(""); format!("{}{}", if a.is_empty() { String::new() } else { format!("{a}: ") }, q["title"].as_str().unwrap_or("")) }).collect();
                let more = if mine.len() > 8 { format!(" And {} more.", mine.len() - 8) } else { String::new() };
                spread(&app, &p, News { subject: subject.clone(), say: format!("{subject}{at}."), lines: vec![format!("{}.{more}", names.join("; "))], page: format!("tests/{run}"), mail: e["mail"] == true, also: None, small: Some(WHY) }).await?;
            }
            Ok::<_, Fail>(())
        };
        if let Err(e) = go.await { tracing::warn!(why = e.1, "news about tests was not sent"); }
    });
}
/// Many errors at once, far more than on a usual day. Told once, and again only after a quiet hour.
pub async fn spike(app: &App, p: &str, message: &str) -> Result<(), Fail> {
    run!(&app.db, "INSERT INTO error_minutes (project_id, minute) VALUES ($1, now_ms() / 60000) ON CONFLICT (project_id, minute) DO UPDATE SET n = error_minutes.n + 1", p);
    let (lately, usual): (i64, i64) = sqlx::query_as("SELECT coalesce(sum(n) FILTER (WHERE minute > now_ms() / 60000 - 10), 0)::bigint, coalesce(sum(n) FILTER (WHERE minute <= now_ms() / 60000 - 10), 0)::bigint / 143 FROM error_minutes WHERE project_id = $1 AND minute > now_ms() / 60000 - 1440").bind(p).fetch_one(&app.db).await?;
    if lately < 20 || lately < usual * 4 { return Ok(()); }
    let e = wants(app, p).await?;
    if !chosen(&e, "production.error_spike") { return Ok(()); }
    let calm = run!(&app.db, "UPDATE alerts a SET spiked = now_ms() FROM alerts o WHERE o.project_id = a.project_id AND a.project_id = $1 AND coalesce(a.spiked, 0) < now_ms() - 3600000", p) > 0;
    if !calm { run!(&app.db, "UPDATE alerts SET spiked = now_ms() WHERE project_id = $1 AND spiked < now_ms() - 60000", p); return Ok(()); }
    news(app, p, News { subject: "Many errors at once".into(), say: format!("{lately} errors came in within 10 minutes. Usual is {usual}."), lines: vec![format!("The newest: {}", message.lines().next().unwrap_or("").chars().take(200).collect::<String>())], page: "production".into(), mail: e["mail"] == true, also: None, small: Some(WHY) });
    Ok(())
}
/// Once a day, what the test computers saw. Nothing is sent about a day without runs.
pub async fn digests(app: &App) -> Result<(), Fail> {
    let due: Vec<(String, Value)> = sqlx::query_as("SELECT project_id, events FROM alerts WHERE digest_next <= now_ms() LIMIT 100").fetch_all(&app.db).await?;
    for (p, e) in due {
        let next = match e["digest"]["hour"].as_i64() { Some(h) => timing::next(&app.db, &timing::cron(&format!("0 {h} * * *"))?, e["digest"]["tz"].as_str().unwrap_or("UTC")).await?, None => None };
        if run!(&app.db, "UPDATE alerts SET digest_next = $2 WHERE project_id = $1 AND digest_next <= now_ms()", &p, next) == 0 { continue; }
        let runs = rows!(&app.db, "SELECT jsonb_build_object('n', count(*), 'place', place, 'passed', coalesce(sum(passed), 0), 'failed', coalesce(sum(failed), 0), 'blocked', coalesce(sum(blocked), 0)) FROM test_runs WHERE project_id = $1 AND state = 'done' AND finished > now_ms() - 86400000 GROUP BY place ORDER BY place", &p);
        if runs.is_empty() { continue; }
        let broken: Vec<Value> = crate::testing::broken(&app.db, &p).await?.into_iter().filter(|q| q["lane"] == "" && passes(&e, q["area"].as_str().unwrap_or(""), q["target"].as_str().unwrap_or(""))).collect();
        let fresh = broken.iter().filter(|q| q["first"].as_i64().unwrap_or(0) > now() - 86_400_000).count();
        let total: i64 = runs.iter().filter_map(|r| r["n"].as_i64()).sum();
        let mut lines: Vec<String> = vec![format!("{} broken now, {fresh} of them since yesterday.", broken.len())];
        lines.extend(runs.iter().map(|r| format!("{}: {} runs, {} passed, {} failed, {} could not be tested.", match r["place"].as_str() { Some("") | None => "No place given", Some(x) => x }, r["n"], r["passed"], r["failed"], r["blocked"])));
        lines.extend(broken.iter().take(10).map(|q| format!("Broken: {}", q["title"].as_str().unwrap_or(""))));
        news(app, &p, News { subject: "Tests of the last day".into(), say: format!("{total} test runs in the last day."), lines, page: "tests".into(), mail: e["mail"] == true, also: None, small: Some(WHY) });
    }
    Ok(())
}
/// Tells the team that a decision changed. In the background: whether it arrives is never a reason to refuse what somebody did.
pub fn tell(app: &App, p: &str, who: &str, what: &str, title: &str, number: i32) {
    let (app, p, who, what, title) = (app.clone(), p.to_string(), who.to_string(), what.to_string(), title.to_string());
    tokio::spawn(async move { if let Err(e) = send(&app, &p, &who, &what, &title, number).await { tracing::warn!(why = e.1, "news about a decision was not sent"); } });
}
/// Something the whole team should hear of. `say` goes to the chat channel, if there is one. `mail` also sends it to the admins, and to `also`.
pub struct News { pub subject: String, pub say: String, pub lines: Vec<String>, pub page: String, pub mail: bool, pub also: Option<String>, pub small: Option<&'static str> }
pub fn news(app: &App, p: &str, n: News) {
    let (app, p) = (app.clone(), p.to_string());
    tokio::spawn(async move { if let Err(e) = spread(&app, &p, n).await { tracing::warn!(why = e.1, "news was not sent"); } });
}
async fn spread(app: &App, p: &str, n: News) -> Result<(), Fail> {
    let (sealed, project): (Option<Vec<u8>>, String) = sqlx::query_as("SELECT a.sealed, p.name FROM projects p LEFT JOIN alerts a ON a.project_id = p.id WHERE p.id = $1").bind(p).fetch_one(&app.db).await?;
    let url = format!("{}/{}/{}", app.set.public_url, crate::vault::slugs(app, p).await?, n.page);
    if let Some(s) = sealed { post(app, p, &s, &format!("{}: {} {}", plain(&project), plain(&n.say), n.lines.first().map_or(String::new(), |l| plain(l))), &url).await?; }
    if n.mail {
        let to: Vec<String> = sqlx::query_scalar("SELECT u.email FROM users u WHERE NOT u.robot AND u.paused IS NULL AND (u.id = $2 OR EXISTS (SELECT 1 FROM project_members m WHERE m.project_id = $1 AND m.user_id = u.id AND m.role = 'admin')) AND EXISTS (SELECT 1 FROM projects p JOIN org_members o ON o.org_id = p.org_id WHERE p.id = $1 AND o.user_id = u.id) LIMIT 5").bind(p).bind(&n.also).fetch_all(&app.db).await?;
        for to in to { mail::send(app, mail::Letter { to, subject: format!("{} in {}", n.subject, mail::named(&project)), title: n.subject.clone(), lines: std::iter::once(n.say.clone()).chain(n.lines.iter().cloned()).collect(), button: Some((if n.page == "production" { "Open production" } else { "Open the test page" }.into(), url.clone())), small: n.small.unwrap_or("You get this because you are an admin of the project. Switch it off on the Tests page, under the test computer.").into() }); }
    }
    Ok(())
}
/// These three signs start a link or a call to everybody in Slack.
fn plain(t: &str) -> String { t.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;") }
async fn post(app: &App, p: &str, sealed: &[u8], words: &str, url: &str) -> Result<(), Fail> {
    let u = Url::parse(&String::from_utf8_lossy(&unseal(&app.set.key, &format!("alerts {p}"), sealed)?)).map_err(|_| Fail(axum::http::StatusCode::BAD_REQUEST, "The address cannot be read.".into()))?;
    let r = client(app, &u, 10).await?.post(u).json(&json!({ "text": format!("{words}\n{url}") })).send().await;
    let problem = match r { Ok(r) if r.status().is_success() => None, Ok(r) => Some(format!("The last message was refused ({}).", r.status().as_u16())), Err(_) => Some("The last message did not arrive.".to_string()) };
    run!(&app.db, "UPDATE alerts SET problem = $2 WHERE project_id = $1", p, problem);
    Ok(())
}
async fn send(app: &App, p: &str, who: &str, what: &str, title: &str, number: i32) -> Result<(), Fail> {
    let row: Option<(Option<Vec<u8>>, bool, String)> = sqlx::query_as("SELECT a.sealed, a.mail, p.name FROM alerts a JOIN projects p ON p.id = a.project_id WHERE a.project_id = $1").bind(p).fetch_optional(&app.db).await?;
    let Some((sealed, by_mail, project)) = row else { return Ok(()) };
    if app.limit(format!("alert {p}"), 30.0, 10.0).is_err() { return Ok(()); }
    let url = format!("{}/{}/notes/{number}", app.set.public_url, crate::vault::slugs(app, p).await?);
    if let Some(s) = sealed { post(app, p, &s, &format!("{}: {} {what} the decision \"{}\"", plain(&project), plain(who), plain(title)), &url).await?; }
    if by_mail {
        let to: Vec<String> = sqlx::query_scalar("SELECT u.email FROM project_members m JOIN users u ON u.id = m.user_id WHERE m.project_id = $1 AND m.role = 'admin' AND NOT u.robot AND u.paused IS NULL LIMIT 5").bind(p).fetch_all(&app.db).await?;
        for to in to { mail::send(app, mail::Letter { to, subject: format!("A decision changed in {}", mail::named(&project)), title: "A decision changed".into(), lines: vec![format!("{} {what} a decision: {title}", mail::named(who))], button: Some(("Open it".into(), url.clone())), small: "You get this because an admin of the project switched it on, under Settings.".into() }); }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn our_own_network_is_never_called() {
        for ip in ["127.0.0.1", "10.1.2.3", "169.254.169.254", "192.168.1.1", "100.64.0.1", "0.0.0.0", "::1", "fd00::1", "fe80::1", "::ffff:10.0.0.1", "2002:7f00:1::"] { assert!(!is_public(ip.parse().unwrap()), "{ip}"); }
        let e = json!({ "on": ["test.new_failure"], "areas": ["checkout"], "targets": [] }); assert!(chosen(&e, "test.new_failure") && !chosen(&e, "test.works_again") && passes(&e, "Checkout", "staging") && !passes(&e, "Admin", "staging") && passes(&json!({}), "x", ""));
        for ip in ["1.1.1.1", "140.82.112.3", "2606:4700::1111"] { assert!(is_public(ip.parse().unwrap()), "{ip}"); }
    }
}
