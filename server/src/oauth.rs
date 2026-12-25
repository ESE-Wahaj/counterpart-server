//! Sign-in for AI apps (OAuth 2.1 with PKCE), so an agent connects by address and a person says yes in their browser.
use crate::{base::*, run, teams::SCOPES};
use axum::{Form, Json, extract::{Path, State}, http::{HeaderMap, StatusCode}, response::{IntoResponse, Response}};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{collections::HashMap, net::IpAddr, time::Duration};

const ACCESS_MS: i64 = 3_600_000;
const REFRESH_MS: i64 = 60 * 86_400_000;

pub async fn resource(State(app): St, path: Option<Path<String>>) -> Json<Value> {
    let at = path.map_or("/mcp".to_string(), |Path(p)| format!("/{}", p.trim_matches('/')));
    Json(json!({ "resource": format!("{}{at}", app.set.public_url), "authorization_servers": [app.set.public_url], "scopes_supported": ["code:read", "requests", "notes", "production"], "bearer_methods_supported": ["header"], "resource_name": "Counterpart", "resource_documentation": app.set.public_url }))
}
pub async fn server(State(app): St) -> Json<Value> {
    let u = &app.set.public_url;
    Json(json!({ "issuer": u, "authorization_endpoint": format!("{u}/oauth/authorize"), "token_endpoint": format!("{u}/oauth/token"), "registration_endpoint": format!("{u}/oauth/register"), "revocation_endpoint": format!("{u}/oauth/revoke"),
        "response_types_supported": ["code"], "grant_types_supported": ["authorization_code", "refresh_token"], "token_endpoint_auth_methods_supported": ["none"], "code_challenge_methods_supported": ["S256"], "scopes_supported": ["code:read", "requests", "notes", "production"],
        "client_id_metadata_document_supported": app.set.client_documents, "authorization_response_iss_parameter_supported": true }))
}
fn bad(code: &str, why: &str) -> Response { (StatusCode::BAD_REQUEST, Json(json!({ "error": code, "error_description": why }))).into_response() }

/// Only this computer, or an https address. Anything else could hand the sign-in to someone listening.
fn fine_redirect(u: &str) -> bool {
    reqwest::Url::parse(u).is_ok_and(|u| u.fragment().is_none() && u.username().is_empty() && match u.scheme() { "https" => u.host_str().is_some(), "http" => is_local(&u), _ => false })
}
fn is_local(u: &reqwest::Url) -> bool { matches!(u.host_str(), Some("localhost" | "127.0.0.1" | "[::1]")) }
/// Exactly as registered, except that a program on this computer may pick a free port (RFC 8252).
fn same_redirect(known: &str, got: &str) -> bool {
    if known == got { return true; }
    let (Ok(mut a), Ok(mut b)) = (reqwest::Url::parse(known), reqwest::Url::parse(got)) else { return false };
    if a.scheme() != "http" || b.scheme() != "http" || !is_local(&a) || !is_local(&b) { return false; }
    let _ = (a.set_port(None), b.set_port(None));
    a == b
}
pub async fn register(State(app): St, h: HeaderMap, Json(j): Json<Value>) -> Result<Response, Fail> {
    app.limit(format!("register {}", app.ip(&h)), 20.0, 10.0)?;
    let redirects: Vec<String> = j["redirect_uris"].as_array().into_iter().flatten().filter_map(|u| u.as_str()).map(str::to_string).collect();
    if redirects.is_empty() || redirects.len() > 10 || !redirects.iter().all(|u| u.len() < 2000 && fine_redirect(u)) { return Ok(bad("invalid_redirect_uri", "Give one to ten redirect addresses, on this computer or with https.")); }
    let (id, name) = (format!("app_{}", random(18)), match text(&j, "client_name", 80) { n if n.is_empty() => "An app".into(), n => n });
    run!(&app.db, "INSERT INTO oauth_clients (id, name, redirects) VALUES ($1, $2, $3)", &id, &name, &redirects);
    Ok((StatusCode::CREATED, Json(json!({ "client_id": id, "client_id_issued_at": now() / 1000, "client_name": name, "redirect_uris": redirects, "grant_types": ["authorization_code", "refresh_token"], "response_types": ["code"], "token_endpoint_auth_method": "none" }))).into_response())
}

fn is_public(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(a) => { let o = a.octets(); !(a.is_private() || a.is_loopback() || a.is_link_local() || a.is_unspecified() || a.is_broadcast() || a.is_multicast() || a.is_documentation() || o[0] == 0 || o[0] >= 240 || (o[0] == 100 && (64..128).contains(&o[1])) || (o[0] == 192 && o[1] == 0 && o[2] == 0) || (o[0] == 198 && (18..20).contains(&o[1]))) }
        IpAddr::V6(a) => a.to_ipv4_mapped().map_or_else(|| (a.segments()[0] & 0xe000) == 0x2000 && a.segments()[0] != 0x2002 && !(a.segments()[0] == 0x2001 && a.segments()[1] == 0) , |v4| is_public(IpAddr::V4(v4))),
    }
}
/// Reads an app's own description from its https address. The address comes from a stranger, so it may never lead into our own network.
async fn document(app: &App, id: &str) -> Option<(String, Vec<String>)> {
    let u = reqwest::Url::parse(id).ok().filter(|u| u.scheme() == "https" && u.path() != "/" && u.username().is_empty() && u.fragment().is_none() && u.port().is_none())?;
    app.limit("client documents".into(), 60.0, 60.0).ok()?;
    let host = u.host_str()?.to_string();
    let at = tokio::net::lookup_host((host.as_str(), 443)).await.ok()?.collect::<Vec<_>>();
    if at.is_empty() || !at.iter().all(|a| is_public(a.ip())) { return None; }
    // Connects to exactly the addresses that were checked, and never follows a redirect elsewhere.
    let http = reqwest::Client::builder().resolve_to_addrs(&host, &at).redirect(reqwest::redirect::Policy::none()).no_proxy().timeout(Duration::from_secs(6)).build().ok()?;
    let mut res = http.get(u).header("accept", "application/json").send().await.ok().filter(|r| r.status() == 200)?;
    let mut body = vec![];
    while let Some(part) = res.chunk().await.ok()? { body.extend_from_slice(&part); if body.len() > 32_000 { return None; } }
    let j: Value = serde_json::from_slice(&body).ok()?;
    if j["client_id"].as_str() != Some(id) { return None; }
    let redirects = j["redirect_uris"].as_array()?.iter().filter_map(|u| u.as_str()).filter(|u| fine_redirect(u)).take(20).map(str::to_string).collect();
    Some((format!("{} ({host})", text(&j, "client_name", 60)), redirects))
}

struct Ask { client: String, name: String, redirect: String, challenge: String, state: String, scopes: Vec<String>, place: Option<(String, String)> }
/// Checks everything before a person sees it. Until the redirect address is proven, nothing is sent there.
async fn check(app: &App, q: &Value) -> Result<Ask, Fail> {
    let get = |k: &str| q[k].as_str().unwrap_or("").to_string();
    let (client, redirect) = (get("client_id"), get("redirect_uri"));
    let known: Option<(String, Vec<String>)> = if client.starts_with("https://") && app.set.client_documents { document(app, &client).await } else { sqlx::query_as("SELECT name, redirects FROM oauth_clients WHERE id = $1").bind(&client).fetch_optional(&app.db).await? };
    let Some((name, redirects)) = known else { return fail(400, "This app is not known here. Remove the connection in your agent and add it again.") };
    if !redirects.iter().any(|r| same_redirect(r, &redirect)) { return fail(400, "This app asked to send your sign-in to an address it did not register, so it was stopped."); }
    if get("response_type") != "code" || get("code_challenge").len() != 43 || get("code_challenge_method") != "S256" { return fail(400, "This app uses an old, unsafe way to sign in (it needs PKCE with S256)."); }
    let base = format!("{}/mcp", app.set.public_url);
    let place = match q["resource"].as_str() {
        None | Some("") => None,
        Some(r) => { let rest = r.strip_prefix(&base).filter(|x| x.is_empty() || x.starts_with('/')).ok_or(Fail(StatusCode::BAD_REQUEST, "This app asked for access to a different server.".into()))?; rest.trim_matches('/').split_once('/').map(|(a, b)| (a.to_string(), b.to_string())) }
    };
    let asked: Vec<String> = get("scope").split_whitespace().filter(|s| SCOPES.contains(s) && *s != "secrets").map(str::to_string).collect();
    Ok(Ask { client, name, redirect, challenge: get("code_challenge"), state: get("state"), scopes: if asked.is_empty() { ["code:read", "requests", "notes", "production"].map(str::to_string).to_vec() } else { asked }, place })
}
/// What the consent page shows.
pub async fn ask(State(app): St, who: Caller, Json(q): Json<Value>) -> Out {
    who.person()?;
    let a = check(&app, &q).await?;
    Ok(Json(json!({ "name": a.name, "scopes": a.scopes, "to": reqwest::Url::parse(&a.redirect).ok().and_then(|u| u.host_str().map(str::to_string)), "org": a.place.as_ref().map(|p| &p.0), "project": a.place.as_ref().map(|p| &p.1) })))
}
pub async fn answer(State(app): St, who: Caller, Json(q): Json<Value>) -> Out {
    who.person()?;
    let a = check(&app, &q["request"]).await?;
    let mut to = reqwest::Url::parse(&a.redirect).unwrap();
    if q["allow"] == true {
        let project = q["project"].as_str().unwrap_or("");
        let scopes: Vec<String> = q["scopes"].as_array().into_iter().flatten().filter_map(|s| s.as_str()).filter(|s| a.scopes.iter().any(|x| x == s)).map(str::to_string).collect();
        if scopes.is_empty() { return fail(400, "Allow at least one thing, or refuse."); }
        let room = enter(&app, &who, project, if scopes.iter().any(|s| s == "code:write") { Role::Write } else { Role::Read }, "").await?;
        if let Some((o, p)) = &a.place { if !crate::vault::lives_at(&app.db, project, o, p).await? { return fail(400, "The app asked for a different project."); } }
        let code = random(32);
        run!(&app.db, "DELETE FROM oauth_codes WHERE expires < now_ms()");
        run!(&app.db, "INSERT INTO oauth_codes VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)", sha(&code), &a.client, &a.name, &a.redirect, &a.challenge, &who.user, project, &scopes, now() + 120_000);
        audit(&app.db, &room.org, Some(project), &who.user, "app.connected", &format!("{}: {}", a.name, scopes.join(", "))).await?;
        to.query_pairs_mut().append_pair("code", &code);
    } else { to.query_pairs_mut().append_pair("error", "access_denied"); }
    if !a.state.is_empty() { to.query_pairs_mut().append_pair("state", &a.state); }
    to.query_pairs_mut().append_pair("iss", &app.set.public_url);
    Ok(Json(json!({ "to": to.as_str() })))
}

fn issued(access: &str, refresh: &str, scopes: &[String]) -> Response { ([("cache-control", "no-store")], Json(json!({ "access_token": access, "token_type": "Bearer", "expires_in": ACCESS_MS / 1000, "refresh_token": refresh, "scope": scopes.join(" ") }))).into_response() }
pub async fn token(State(app): St, h: HeaderMap, Form(f): Form<HashMap<String, String>>) -> Result<Response, Fail> {
    app.limit(format!("token {}", app.ip(&h)), 60.0, 60.0)?;
    let get = |k: &str| f.get(k).map_or("", String::as_str);
    let (access, refresh) = (format!("cpa_{}", random(32)), format!("cpr_{}", random(32)));
    match get("grant_type") {
        "authorization_code" => {
            // Deleted as it is read, so a code works once even if two calls arrive together.
            let row: Option<(String, String, String, String, String, String, Vec<String>)> = sqlx::query_as("DELETE FROM oauth_codes WHERE hash = $1 AND expires > now_ms() RETURNING client, client_name, redirect, challenge, user_id, project_id, scopes").bind(sha(get("code"))).fetch_optional(&app.db).await?;
            let Some((client, name, redirect, challenge, user, project, scopes)) = row else { return Ok(bad("invalid_grant", "This code was already used or has expired.")) };
            if client != get("client_id") || redirect != get("redirect_uri") || URL_SAFE_NO_PAD.encode(Sha256::digest(get("code_verifier"))) != challenge { return Ok(bad("invalid_grant", "This code belongs to a different sign-in.")); }
            run!(&app.db, "INSERT INTO tokens (id, hash, kind, user_id, project_id, name, scopes, expires, client, refresh, refresh_until) VALUES ($1, $2, 'access', $3, $4, $5, $6, $7, $8, $9, $10)", new_id(), sha(&access), user, &project, name, &scopes, now() + ACCESS_MS, client, sha(&refresh), now() + REFRESH_MS);
            announce(&app.db, &project, "people").await?;
            Ok(issued(&access, &refresh, &scopes))
        }
        "refresh_token" => {
            let scopes: Option<Vec<String>> = sqlx::query_scalar("UPDATE tokens SET hash = $3, refresh = $4, expires = $5, refresh_until = $6 WHERE refresh = $1 AND client = $2 AND refresh_until > now_ms() RETURNING scopes").bind(sha(get("refresh_token"))).bind(get("client_id")).bind(sha(&access)).bind(sha(&refresh)).bind(now() + ACCESS_MS).bind(now() + REFRESH_MS).fetch_optional(&app.db).await?;
            Ok(match scopes { Some(s) => issued(&access, &refresh, &s), None => bad("invalid_grant", "This sign-in has ended. Connect again.") })
        }
        _ => Ok(bad("unsupported_grant_type", "Use authorization_code or refresh_token.")),
    }
}
pub async fn revoke(State(app): St, Form(f): Form<HashMap<String, String>>) -> Out {
    let t = f.get("token").map_or("", String::as_str);
    run!(&app.db, "DELETE FROM tokens WHERE client IS NOT NULL AND (refresh = $1 OR hash = $1)", sha(t));
    Ok(Json(json!({})))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sign_in_answers_go_only_where_they_should() {
        assert!(fine_redirect("http://localhost:3118/callback") && fine_redirect("https://claude.ai/api/mcp/auth_callback"));
        assert!(!fine_redirect("http://evil.example/callback") && !fine_redirect("javascript:alert(1)") && !fine_redirect("https://a@b.example/x") && !fine_redirect("http://localhost.evil.example/"));
        assert!(same_redirect("http://localhost/callback", "http://localhost:51234/callback"));
        assert!(!same_redirect("http://localhost/callback", "http://localhost:1/other") && !same_redirect("https://a.example/cb", "https://a.example:444/cb") && !same_redirect("http://localhost/callback", "http://127.0.0.1/callback"));
    }
    #[test]
    fn app_descriptions_are_never_fetched_from_inside_our_network() {
        for ip in ["127.0.0.1", "10.1.2.3", "169.254.169.254", "192.168.1.1", "100.64.0.1", "0.0.0.0", "::1", "fd00::1", "fe80::1", "::ffff:10.0.0.1", "2002:7f00:1::"] { assert!(!is_public(ip.parse().unwrap()), "{ip}"); }
        for ip in ["1.1.1.1", "140.82.112.3", "2606:4700::1111"] { assert!(is_public(ip.parse().unwrap()), "{ip}"); }
    }
}
