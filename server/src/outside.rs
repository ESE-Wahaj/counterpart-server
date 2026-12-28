//! Calls to addresses that people typed in: a staging server, or a chat channel. They may never lead into our own network.
use crate::{base::*, mail, one, run};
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
    let v = one!(&app.db, "SELECT jsonb_build_object('host', host, 'mail', mail, 'problem', problem) FROM alerts WHERE project_id = $1", &p).unwrap_or(json!({ "host": null, "mail": false, "problem": null }));
    Ok(Json(json!({ "host": v["host"], "mail": v["mail"], "problem": v["problem"], "canMail": mail::on() })))
}
/// `hook`: an address to use from now on, empty to stop. Left out, it stays as it is.
pub async fn set(State(app): St, who: Caller, Path(p): Path<String>, Json(j): Json<Value>) -> Out {
    who.person()?;
    let room = enter(&app, &who, &p, Role::Admin, "").await?;
    app.limit(format!("alerts {p}"), 10.0, 6.0)?;
    run!(&app.db, "INSERT INTO alerts (project_id) VALUES ($1) ON CONFLICT DO NOTHING", &p);
    if let Some(m) = j["mail"].as_bool() { run!(&app.db, "UPDATE alerts SET mail = $2 WHERE project_id = $1", &p, m); }
    if let Some(h) = j["hook"].as_str() {
        if h.trim().is_empty() { run!(&app.db, "UPDATE alerts SET sealed = NULL, host = NULL, problem = NULL WHERE project_id = $1", &p); }
        else {
            let u = address(&app, h)?;
            // Tried at once, so a wrong address is noticed now and not on the day it matters.
            let r = client(&app, &u, 10).await?.post(u.clone()).json(&json!({ "text": "Counterpart will tell you here when a decision changes." })).send().await.map_err(|_| Fail(axum::http::StatusCode::BAD_REQUEST, "Nobody answered at that address.".into()))?;
            if !r.status().is_success() { return fail(400, format!("That address answered with an error ({}). Copy the webhook address again.", r.status().as_u16())); }
            run!(&app.db, "UPDATE alerts SET sealed = $2, host = $3, problem = NULL WHERE project_id = $1", &p, seal(&app.set.key, &format!("alerts {p}"), u.as_str().as_bytes())?, u.host_str());
        }
    }
    audit(&app.db, &room.org, Some(&p), &who.user, "alerts.set", "").await?;
    Ok(Json(json!({ "ok": true })))
}
/// Tells the team that a decision changed. In the background: whether it arrives is never a reason to refuse what somebody did.
pub fn tell(app: &App, p: &str, who: &str, what: &str, title: &str, number: i32) {
    let (app, p, who, what, title) = (app.clone(), p.to_string(), who.to_string(), what.to_string(), title.to_string());
    tokio::spawn(async move { if let Err(e) = send(&app, &p, &who, &what, &title, number).await { tracing::warn!(why = e.1, "news about a decision was not sent"); } });
}
async fn send(app: &App, p: &str, who: &str, what: &str, title: &str, number: i32) -> Result<(), Fail> {
    let row: Option<(Option<Vec<u8>>, bool, String)> = sqlx::query_as("SELECT a.sealed, a.mail, p.name FROM alerts a JOIN projects p ON p.id = a.project_id WHERE a.project_id = $1").bind(p).fetch_optional(&app.db).await?;
    let Some((sealed, by_mail, project)) = row else { return Ok(()) };
    if app.limit(format!("alert {p}"), 30.0, 10.0).is_err() { return Ok(()); }
    let url = format!("{}/{}/notes/{number}", app.set.public_url, crate::vault::slugs(app, p).await?);
    if let Some(s) = sealed {
        let u = Url::parse(&String::from_utf8_lossy(&unseal(&app.set.key, &format!("alerts {p}"), &s)?)).map_err(|_| Fail(axum::http::StatusCode::BAD_REQUEST, "The address cannot be read.".into()))?;
        // These three signs start a link or a call to everybody in Slack.
        let plain = |t: &str| t.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
        let r = client(app, &u, 10).await?.post(u).json(&json!({ "text": format!("{}: {} {what} the decision \"{}\"\n{url}", plain(&project), plain(who), plain(title)) })).send().await;
        let problem = match r { Ok(r) if r.status().is_success() => None, Ok(r) => Some(format!("The last message was refused ({}).", r.status().as_u16())), Err(_) => Some("The last message did not arrive.".to_string()) };
        run!(&app.db, "UPDATE alerts SET problem = $2 WHERE project_id = $1", p, problem);
    }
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
        for ip in ["1.1.1.1", "140.82.112.3", "2606:4700::1111"] { assert!(is_public(ip.parse().unwrap()), "{ip}"); }
    }
}
