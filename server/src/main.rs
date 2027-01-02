//! Counterpart server. Holds no state of its own beyond caches, so any number can run behind one address.
mod admin; mod analyze;
mod asking; mod lab; mod numbers; mod timing; mod auth; mod chats; mod code; mod base; mod brought; mod calls; mod crew; mod first; mod folder; mod handover; mod github; mod goals; mod graph; mod hooks; mod identity; mod invites; mod leaving; mod licences; mod mail; mod mcp; mod meaning; mod notes; mod oauth; mod ops; mod outside; mod recall; mod staging; mod requests; mod rules; mod second; mod sheets; mod signin; mod whole; #[cfg(feature = "sell")] mod pay; #[cfg(feature = "sell")] mod sell; mod talk; mod teams; mod testing; mod vault;
use crate::base::*;
use axum::{Json, Router, extract::{ConnectInfo, DefaultBodyLimit, Path, State}, http::{HeaderName, HeaderValue, StatusCode, header}, response::{IntoResponse, Redirect, Response, Sse, sse::{Event, KeepAlive}}, routing::{any, delete, get, post, put}};
use futures_util::{Stream, StreamExt};
use serde_json::{Value, json};
use sqlx::postgres::{PgListener, PgPoolOptions};
use std::{convert::Infallible, net::SocketAddr, path::PathBuf, sync::Arc, time::Duration};
use tokio::sync::broadcast;
use tower_http::{compression::CompressionLayer, services::ServeDir, set_header::SetResponseHeaderLayer};

/// Live updates for one project. Carries only what changed, never content.
async fn events(State(app): St, who: Caller, Path(p): Path<String>) -> Result<Sse<impl Stream<Item = Result<Event, Infallible>>>, Fail> {
    enter(&app, &who, &p, Role::Read, "requests").await?;
    let rx = { let mut live = app.live.write().unwrap(); live.entry(p.clone()).or_insert_with(|| broadcast::channel(64).0).subscribe() };
    let first = futures_util::stream::iter([Ok(Event::default().data("hello"))]);
    // Someone who falls behind is told to refresh everything rather than missing an update.
    let rest = tokio_stream::wrappers::BroadcastStream::new(rx).map(|m| Ok(Event::default().data(m.unwrap_or_else(|_| "hello".into()))));
    // Ends now and then so a removed teammate or token cannot keep listening.
    let end = tokio::time::sleep(Duration::from_secs(600));
    Ok(Sse::new(first.chain(rest).take_until(end)).keep_alive(KeepAlive::new().interval(Duration::from_secs(20))))
}
async fn listen(app: App) {
    loop {
        let run = async {
            let mut l = PgListener::connect_with(&app.db).await?;
            l.listen("counterpart").await?;
            for tx in app.live.read().unwrap().values() { let _ = tx.send("hello".into()); } // anything missed while disconnected
            loop {
                // None means the connection dropped and came back, so updates may have been missed.
                match l.try_recv().await? {
                    Some(n) => if let Some((p, what)) = n.payload().split_once(' ') {
                        if p == "server" { let _ = admin::load(&app).await; for tx in app.live.read().unwrap().values() { let _ = tx.send("hello".into()); } continue; }
                        let live = app.live.read().unwrap();
                        if let Some(tx) = live.get(p) { let _ = tx.send(what.into()); }
                        if let Some(tx) = live.get("*") { let _ = tx.send(n.payload().into()); }
                    },
                    None => for tx in app.live.read().unwrap().values() { let _ = tx.send("hello".into()); },
                }
            }
            #[allow(unreachable_code)]
            Ok::<(), sqlx::Error>(())
        };
        if let Err(e) = run.await { tracing::warn!(error = %e, "live updates interrupted"); }
        tokio::time::sleep(Duration::from_secs(1)).await;
    }
}
async fn tidy(app: App) {
    loop {
        tokio::time::sleep(Duration::from_secs(10)).await;
        let _ = admin::load(&app).await; // in case a change was missed while disconnected
        if app.set.server_bytes > 0 { if let Ok(n) = sqlx::query_scalar::<_, i64>("SELECT pg_database_size(current_database())").fetch_one(&app.db).await { app.stored.store(n, std::sync::atomic::Ordering::Relaxed); } }
        app.live.write().unwrap().retain(|_, tx| tx.receiver_count() > 0);
        if let Err(e) = goals::sweep(&app.db).await { tracing::warn!(error = %e.1, "sweep"); }
        if let Err(e) = testing::sweep(&app).await { tracing::warn!(error = %e.1, "sweep"); }
        if let Err(e) = crew::sweep(&app).await { tracing::warn!(error = %e.1, "sweep"); }
        if let Err(e) = whole::sweep(&app).await { tracing::warn!(error = %e.1, "sweep"); }
        if let Err(e) = talk::sweep(&app).await { tracing::warn!(error = %e.1, "sweep"); }
        if let Err(e) = requests::sweep(&app.db).await { tracing::warn!(error = %e.1, "sweep"); }
        for sql in ["DELETE FROM sessions WHERE expires < now_ms()", "DELETE FROM tokens WHERE greatest(expires, refresh_until) < now_ms()", "DELETE FROM reset_links WHERE expires < now_ms()", "DELETE FROM app_passes WHERE expires < now_ms()", "DELETE FROM half_ins WHERE expires < now_ms()", "DELETE FROM invites WHERE expires < now_ms() - 30 * 86400000::bigint"] { let _ = sqlx::query(sql).execute(&app.db).await; }
    }
}
async fn presence(State(app): St, who: Caller, Path(p): Path<String>, Json(j): Json<Value>) -> Out {
    enter(&app, &who, &p, Role::Read, "requests").await?;
    let editing: Vec<String> = j["editing"].as_array().into_iter().flatten().filter_map(|f| f.as_str()).filter(|f| code::shareable(f)).take(200).map(str::to_string).collect();
    let (status, agent) = (text(&j, "status", 1500), text(&j, "agent", 40));
    // Tells others only when something they can see changed.
    let changed: bool = sqlx::query_scalar("WITH old AS (SELECT seen, status, editing, agent FROM presence WHERE project_id = $1 AND device_id = $3), up AS (INSERT INTO presence (project_id, user_id, device_id, seen, status, editing, agent) VALUES ($1, $2, $3, now_ms(), $4, $5, $6) ON CONFLICT (project_id, device_id) DO UPDATE SET seen = excluded.seen, status = excluded.status, editing = excluded.editing, agent = excluded.agent)
        SELECT NOT EXISTS (SELECT 1 FROM old WHERE seen > now_ms() - 75000 AND status = $4 AND editing = $5 AND agent = $6)").bind(&p).bind(&who.user).bind(who.device()?).bind(status).bind(editing).bind(agent).fetch_one(&app.db).await?;
    if changed { announce(&app.db, &p, "people").await?; }
    Ok(Json(json!({ "ok": true })))
}
/// For the tools of the program in a linked folder.
async fn secret_status(State(app): St, who: Caller, Path((p, name)): Path<(String, String)>) -> Out { Ok(Json(handover::status(&app, &who, &p, if name == "all" { "" } else { &name }).await?)) }
async fn for_you(State(app): St, who: Caller, Path(p): Path<String>) -> Out { enter(&app, &who, &p, Role::Read, "notes").await?; Ok(Json(json!(talk::waiting(&app, &p, &who.user).await?))) }
async fn health(State(app): St) -> impl IntoResponse {
    match sqlx::query("SELECT 1").execute(&app.db).await { Ok(_) => (StatusCode::OK, "ok"), Err(_) => (StatusCode::SERVICE_UNAVAILABLE, "database unavailable") }
}
/// The first page: the website for a visitor, the app for someone who is signed in or is setting the server up.
/// With WEBSITE_FIRST=1, as on counter-part.org, it is the website for everyone, and the app is at /home.
async fn front(State(app): St, h: axum::http::HeaderMap, web: PathBuf) -> impl IntoResponse {
    let ready = sqlx::query_scalar::<_, bool>("SELECT EXISTS (SELECT 1 FROM users)").fetch_one(&app.db).await.unwrap_or(true);
    let site = if ready && (app.set.website_first || cookie(&h, cookie_name(app.set.secure)).is_none()) { tokio::fs::read(web.join("about/index.html")).await.ok() } else { None };
    let page = match site { Some(p) => p, None => tokio::fs::read(web.join("index.html")).await.unwrap_or_default() };
    ([(header::CONTENT_TYPE, "text/html; charset=utf-8"), (header::CACHE_CONTROL, "no-cache"), (header::VARY, "cookie")], page)
}
/// Only the public website belongs in search engines. A team's own server never does.
async fn robots(State(app): St) -> impl IntoResponse {
    if app.set.website_first { format!("User-agent: *\nDisallow: /api/\nDisallow: /mcp$\nDisallow: /mcp/\nDisallow: /oauth/\n\nSitemap: {}/sitemap.xml\n", app.set.public_url) } else { "User-agent: *\nDisallow: /\n".into() }
}
/// An address that is not a file: a "not found" page in the documentation, the app everywhere else.
async fn other(uri: axum::http::Uri, web: PathBuf) -> Response {
    let docs = uri.path().starts_with("/docs/");
    let page = tokio::fs::read(web.join(if docs { "docs/404.html" } else { "index.html" })).await.unwrap_or_default();
    (if docs { StatusCode::NOT_FOUND } else { StatusCode::OK }, [(header::CONTENT_TYPE, "text/html; charset=utf-8"), (header::CACHE_CONTROL, "no-cache")], page).into_response()
}
/// Files with their content's fingerprint in the name never change, so browsers may keep them.
async fn keep(req: axum::extract::Request, next: axum::middleware::Next) -> Response {
    let fixed = ["/about/assets/", "/docs/assets/"].iter().any(|p| req.uri().path().starts_with(p));
    let mut r = next.run(req).await;
    if fixed && r.status().is_success() && !r.headers().contains_key(header::CACHE_CONTROL) { r.headers_mut().insert(header::CACHE_CONTROL, HeaderValue::from_static("public, max-age=31536000, immutable")); }
    r
}
async fn about(State(app): St, h: axum::http::HeaderMap) -> Out {
    let empty: bool = !sqlx::query_scalar::<_, bool>("SELECT EXISTS (SELECT 1 FROM users)").fetch_one(&app.db).await?;
    // An old cookie that no longer opens anything must not hide the way to sign up.
    let inside = match cookie(&h, cookie_name(app.set.secure)) { Some(c) => sqlx::query_scalar::<_, bool>("SELECT EXISTS (SELECT 1 FROM sessions WHERE hash = $1 AND expires > now_ms())").bind(sha(&c)).fetch_one(&app.db).await?, None => false };
    Ok(Json(json!({ "version": env!("CARGO_PKG_VERSION"), "openSignup": app.dials.read().unwrap().open_signup || empty, "first": empty, "signedIn": inside, "ways": app.set.supabase.as_ref().map(identity::Supabase::ways), "mail": mail::on(), "desktop": app.set.desktop, "passes": true, "sharing": app.set.desktop && !app.set.share_mark.is_empty() })))
}

fn router(app: App, web: PathBuf) -> Router {
    let project = Router::new()
        .route("/", delete(teams::delete_project).put(teams::change_project)).route("/calls", get(calls::list).post(calls::save)).route("/calls/send", post(calls::send)).route("/calls/check", post(signin::check_page)).route("/calls/each", post(signin::each)).route("/calls/whole", post(whole::page).layer(DefaultBodyLimit::max(14_000_000))).route("/calls/postman", post(whole::look)).route("/calls/sources", post(whole::connect)).route("/calls/sources/{id}", delete(whole::unlink)).route("/calls/{n}", delete(calls::remove)).route("/crew", get(crew::list)).route("/crew/keys", put(crew::set_key)).route("/crew/keys/{id}", delete(crew::remove_key)).route("/crew/keys/{id}/models", get(crew::key_models)).route("/crew/agents", put(crew::set_agent)).route("/crew/agents/{id}", delete(crew::remove_agent)).route("/crew/runs", post(crew::start)).route("/crew/runs/{id}", get(crew::show)).route("/crew/runs/{id}/say", post(crew::say)).route("/crew/runs/{id}/stop", post(crew::stop)).route("/envs", put(calls::set_env)).route("/envs/{id}", delete(calls::remove_env)).route("/promises/import", post(staging::import)).route("/promises/check", post(staging::check)).route("/promises/checked", post(staging::report)).route("/staging", get(staging::show).put(staging::set)).route("/alerts", get(outside::show).put(outside::set)).route("/hooks", get(hooks::list).post(hooks::make)).route("/hooks/{id}", put(hooks::change).delete(hooks::remove).post(hooks::again)).route("/brief", get(graph::brief)).route("/graph", get(graph::graph)).route("/find", get(graph::find)).route("/search", get(graph::search)).route("/events", get(events)).route("/presence", post(presence))
        .route("/members/{user}", put(teams::set_member)).route("/start", get(first::show)).route("/knocks", get(first::knocks)).route("/asked-in-notes", get(asking::list)).route("/log", get(teams::project_log)).route("/mcp/wishes", post(mcp::wished)).route("/mcp/wishes/{id}", delete(mcp::unwish)).route("/start/{user}", post(first::remind)).route("/tokens", get(teams::tokens).post(teams::create_token)).route("/tokens/{id}", delete(teams::delete_token).put(mcp::narrow)).route("/rules", get(rules::list).put(rules::set)).route("/invites", get(invites::list)).route("/invites/{id}", post(invites::project_renew).delete(invites::project_withdraw)).route("/mcp/use", post(mcp::used)).route("/mcp", get(mcp::show).put(mcp::set)).route("/mcp/try", post(mcp::attempt)).route("/devices", post(teams::link_device))
        .route("/blobs/missing", post(code::missing)).route("/blobs/read", post(code::get_bundle)).route("/blobs/write", post(code::put_bundle).layer(DefaultBodyLimit::max(40_000_000))).route("/turn", post(code::turn)).route("/intent", post(code::intent)).route("/blobs/{hash}", get(code::get_blob).put(code::put_blob).delete(code::purge).layer(DefaultBodyLimit::max(code::MAX_BLOB)))
        .route("/changes", get(code::changes)).route("/versions", get(code::versions).post(code::publish)).route("/versions/{n}", get(code::version)).route("/file", get(code::file))
        .route("/requests", get(requests::list).post(requests::ask)).route("/requests/{n}", get(requests::show)).route("/requests/{n}/{action}", post(requests::act)).route("/promises/{n}/release", post(requests::release)).route("/insights", get(requests::insights)).route("/catches", post(requests::caught))
        .route("/chats", get(chats::list).post(chats::add).put(chats::settings)).route("/chats/{n}", get(chats::show).put(chats::change).delete(chats::delete))
        .route("/notes", get(notes::list).post(notes::save)).route("/notes/{n}", get(notes::show).delete(notes::delete)).route("/notes/{n}/{action}", post(notes::act)).route("/notes/{n}/editions/{e}", get(notes::edition))
        .route("/requests/{n}/propose", post(github::propose)).route("/context", get(vault::pack)).route("/vault", get(vault::download).post(brought::bring).layer(DefaultBodyLimit::max(60_000_000))).route("/vault/folder", get(folder::show).post(folder::set)).route("/attachments", get(vault::attachments)).route("/attachments/{*path}", get(vault::attachment).delete(vault::drop_attachment)).route("/handbook", get(vault::handbook)).route("/unanswered", get(notes::unanswered)).route("/unanswered/{id}", delete(notes::not_needed))
        .route("/goals", get(goals::list).post(goals::create)).route("/goals/next", post(goals::next)).route("/goals/{n}", get(goals::show)).route("/goals/{n}/{action}", post(goals::act)).route("/live/{kind}/{n}", get(goals::watch).post(goals::tell))
        .route("/agent", get(ops::agent).put(ops::set_agent)).route("/agent/key", post(ops::agent_token)).route("/agent/allow", post(ops::allow)).route("/agent/hello", post(ops::hello))
        .route("/tests", get(testing::list).post(testing::report)).route("/tests/ask", post(testing::ask)).route("/tests/next", post(testing::next)).route("/tests/ready", post(lab::ready)).route("/tests/lock", post(lab::lock)).route("/tests/logins", get(lab::logins)).route("/tests/settings", put(lab::settings)).route("/tests/plans", post(lab::plan)).route("/tests/plans/{id}", delete(lab::end_plan)).route("/tests/kit", get(lab::kit).post(lab::push_kit)).route("/tests/kit/{n}/{action}", post(lab::act_kit)).route("/tests/{n}/files", post(lab::put_file)).route("/test-files/{id}", get(lab::file)).route("/reservations", get(numbers::list).post(numbers::reserve)).route("/reservations/release", post(numbers::release)).route("/tests/{n}", get(testing::show)).route("/tests/{n}/{action}", post(testing::act)).route("/testers", post(testing::add)).route("/testers/{id}", put(testing::change).delete(testing::remove)).route("/testers/{id}/key", post(testing::rekey)).route("/testers/{id}/login", post(lab::give))
        .route("/sheets", get(sheets::list).post(sheets::create)).route("/sheets/bring", post(sheets::bring)).route("/sheets/{s}", get(sheets::show).put(sheets::change).delete(sheets::delete)).route("/sheets/{s}/csv", get(sheets::csv)).route("/sheets/{s}/rows", post(sheets::put_rows)).route("/sheets/{s}/rows/{n}", get(sheets::row).delete(sheets::drop_row))
        .route("/production", get(ops::production)).route("/deploys", post(ops::report_deploy)).route("/errors", post(ops::report_error)).route("/errors/{id}/{action}", post(ops::act_error))
        .route("/github", get(github::show).post(github::connect)).route("/github/sign-in", post(github::sign_in)).route("/github/choices/{pick}", get(github::choices)).route("/github/do/{action}", post(github::act)).route("/github/pulls/{n}/merge", post(github::merge)).route("/checks/next", post(github::next_check)).route("/checks/{n}", post(github::checked))
        .route("/secrets", get(handover::list)).route("/secrets/mine", get(handover::mine)).route("/secrets/take", post(handover::take)).route("/secrets/browser", post(handover::browser)).route("/secrets/{name}/{action}", post(handover::act)).route("/secrets/{name}", get(secret_status))
        .route("/talk", get(talk::list).post(talk::add)).route("/talk/{id}", put(talk::change)).route("/talk/{id}/make", post(talk::make)).route("/timeline", get(talk::timeline)).route("/looked/{place}", post(talk::look)).route("/glance", get(talk::at_a_glance)).route("/for-you", get(for_you));
    let control = Router::new().route("/", get(admin::overview)).route("/people", get(admin::people)).route("/waiting", get(admin::waiting)).route("/people/{id}/{action}", post(admin::act_person)).route("/projects", get(admin::projects)).route("/projects/{id}/{action}", post(admin::act_project))
        .route("/work", get(admin::work)).route("/work/{p}/{kind}/{n}/stop", post(admin::stop)).route("/log", get(admin::history)).route("/settings", put(admin::settings)).route("/events", get(admin::events)).route("/teams", get(admin::teams));
    #[cfg(feature = "sell")]
    let control = control.route("/licences", get(sell::list).post(sell::create)).route("/licences/{id}/{action}", post(sell::act));
    #[cfg(feature = "sell")]
    let selling = Router::new().route("/orgs/{org}/licence/pay", post(pay::start)).route("/pay/told", post(pay::told).layer(DefaultBodyLimit::max(300_000)));
    #[cfg(not(feature = "sell"))]
    let selling = Router::new();
    let api = Router::new().merge(selling)
        .route("/about", get(about)).route("/signup", post(auth::signup)).route("/login", post(auth::login)).route("/login/second", post(second::enter)).route("/logout", post(auth::logout)).route("/reset", post(auth::reset))
        .route("/auth/forgot", post(identity::forgot)).route("/auth/confirm", post(identity::confirm)).route("/auth/go/{way}", get(identity::go)).route("/auth/back", get(identity::back))
        .route("/app/pass", post(auth::pass_make)).route("/app/enter", post(auth::pass_use))
        .route("/me", get(auth::me).patch(auth::update_me)).route("/me/news", get(talk::news).post(talk::seen)).route("/me/push", get(talk::push).post(talk::push_on)).route("/me/data", get(leaving::data)).route("/me/leave", get(leaving::plan).post(leaving::leave)).route("/me/second", get(second::show).post(second::begin)).route("/me/second/on", post(second::turn_on)).route("/me/second/off", post(second::turn_off)).route("/me/second/codes", post(second::again)).route("/me/access", get(auth::my_access)).route("/me/invitations/{id}", post(invites::accept_mine).delete(invites::decline_mine)).route("/me/access/{kind}/{id}", delete(auth::end_access)).route("/me/connections/{id}", put(first::reach))
        .route("/device", post(auth::device_start)).route("/device/finish", post(auth::device_finish)).route("/device/{code}", get(auth::device_show).post(auth::device_answer))
        .route("/orgs", post(teams::create_org)).route("/orgs/{org}", get(teams::org).put(teams::change_org)).route("/orgs/{org}/licence", get(licences::show).put(licences::add).post(licences::ask).delete(licences::cancel)).route("/orgs/{org}/licence/refund", post(licences::refund).delete(licences::keep)).route("/profiles/{name}", get(teams::profile)).route("/orgs/{org}/members/{user}", put(teams::set_org_member)).route("/orgs/{org}/audit", get(teams::org_audit)).route("/orgs/{org}/audit/file", get(teams::org_audit_file)).route("/orgs/{org}/projects", post(teams::create_project)).route("/orgs/{org}/invites", post(invites::create)).route("/orgs/{org}/invites/{id}", post(invites::org_renew).delete(invites::org_withdraw))
        .route("/invites/{code}", get(invites::show).post(invites::accept).delete(invites::decline))
        .route("/github/app", post(github::make_app)).route("/oauth/ask", post(oauth::ask)).route("/knock", post(first::knock)).route("/oauth/answer", post(oauth::answer))
        .nest("/projects/{p}", project).nest("/admin", control)
        .fallback(|| async { Fail(StatusCode::NOT_FOUND, "Not found.".into()) })
        .layer(SetResponseHeaderLayer::if_not_present(header::CACHE_CONTROL, HeaderValue::from_static("no-store")))
        .layer(DefaultBodyLimit::max(12_000_000));
    let fixed = |n: &'static str, v: &'static str| SetResponseHeaderLayer::overriding(HeaderName::from_static(n), HeaderValue::from_static(v));
    // On the public website the first page has one address.
    let mut r = if app.set.website_first { Router::new().route("/about", get(|| async { Redirect::permanent("/") })).route("/about/", get(|| async { Redirect::permanent("/") })) } else { Router::new() };
    r = r.nest("/api", api).route("/health", get(health)).route("/mcp", any(mcp::handle)).route("/mcp/{org}/{project}", any(mcp::handle))
        .route("/github/webhook", post(github::webhook).layer(DefaultBodyLimit::max(26_000_000))).route("/github/made", get(github::made)).route("/github/back", get(github::returned))
        .route("/.well-known/oauth-protected-resource", get(oauth::resource)).route("/.well-known/oauth-protected-resource/{*path}", get(oauth::resource)).route("/.well-known/oauth-authorization-server", get(oauth::server)).route("/.well-known/openid-configuration", get(oauth::server))
        .route("/.well-known/openai-apps-challenge", get(|| async { match var("OPENAI_APPS_CHALLENGE", "") { c if c.is_empty() => (StatusCode::NOT_FOUND, c), c => (StatusCode::OK, c) } }))
        .route("/oauth/register", post(oauth::register)).route("/oauth/token", post(oauth::token)).route("/oauth/revoke", post(oauth::revoke))
        .nest_service("/assets", tower_http::set_header::SetResponseHeader::overriding(ServeDir::new(web.join("assets")).precompressed_br().precompressed_gzip(), header::CACHE_CONTROL, HeaderValue::from_static("public, max-age=31536000, immutable")))
        .route("/robots.txt", get(robots))
        .route("/", get({ let web = web.clone(); move |s: St, h: axum::http::HeaderMap| front(s, h, web.clone()) }))
        .fallback_service(ServeDir::new(&web).fallback(any({ let web = web.clone(); move |uri: axum::http::Uri| other(uri, web.clone()) })))
        .layer(axum::middleware::from_fn(keep))
        .layer(CompressionLayer::new())
        .layer(fixed("content-security-policy", "default-src 'self'; connect-src 'self' http://localhost:* http://127.0.0.1:*; img-src 'self' data:; style-src 'self' 'unsafe-inline'; worker-src 'self' blob:; base-uri 'none'; form-action 'self' https://github.com; frame-ancestors 'none'; object-src 'none'"))
        .layer(fixed("x-content-type-options", "nosniff")).layer(fixed("referrer-policy", "no-referrer")).layer(fixed("x-frame-options", "DENY"));
    if app.set.secure { r = r.layer(fixed("strict-transport-security", "max-age=31536000")); }
    // Around everything else, because it decides which page a message is for.
    Router::new().fallback_service(r.layer(axum::middleware::from_fn(peer)).with_state(app)).layer(axum::middleware::from_fn(mcp::pasted))
}
async fn peer(ConnectInfo(at): ConnectInfo<SocketAddr>, mut req: axum::extract::Request, next: axum::middleware::Next) -> axum::response::Response {
    if let Ok(v) = HeaderValue::from_str(&at.ip().to_string()) { req.headers_mut().insert(PEER, v); }
    next.run(req).await
}

fn var(name: &str, or: &str) -> String { std::env::var(name).ok().filter(|v| !v.is_empty()).unwrap_or_else(|| or.into()) }

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    #[allow(deprecated)]
    let _ = rustls::crypto::ring::default_provider().install_default();
    let log = tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info,sqlx=warn".into());
    if var("LOG_FORMAT", "") == "json" { tracing_subscriber::fmt().json().with_env_filter(log).init() } else { tracing_subscriber::fmt().with_env_filter(log).init() }
    let url = std::env::var("DATABASE_URL").map_err(|_| "Set DATABASE_URL, for example postgres://user:password@localhost/counterpart")?;
    let db = PgPoolOptions::new().max_connections(var("DB_CONNECTIONS", "20").parse()?).acquire_timeout(Duration::from_secs(8)).connect(&url).await?;
    sqlx::migrate!().run(&db).await?;
    let addr: SocketAddr = var("LISTEN", "127.0.0.1:4747").parse()?;
    let tls = var("TLS_DIR", "");
    let public_url = var("PUBLIC_URL", &format!("{}://{addr}", if tls.is_empty() { "http" } else { "https" })).trim_end_matches('/').to_string();
    let args: Vec<String> = std::env::args().collect();
    if args.get(1).map(String::as_str) == Some("reset-link") {
        let user: Option<String> = sqlx::query_scalar("SELECT id FROM users WHERE lower(email) = lower($1)").bind(args.get(2).cloned().unwrap_or_default()).fetch_optional(&db).await?;
        let Some(user) = user else { return Err("Nobody has that email.".into()) };
        let code = random(24);
        sqlx::query("INSERT INTO reset_links VALUES ($1, $2, $3)").bind(sha(&code)).bind(user).bind(now() + 3_600_000).execute(&db).await?;
        println!("{public_url}/reset/{code}\nWorks once, for one hour. It signs them out everywhere.");
        return Ok(());
    }
    if args.get(1).map(String::as_str) == Some("second-step-off") {
        // For an admin who lost their phone and the spare codes, when nobody else can help them in.
        let name: Option<String> = sqlx::query_scalar("DELETE FROM second_steps s USING users u WHERE u.id = s.user_id AND lower(u.email) = lower($1) RETURNING u.name").bind(args.get(2).cloned().unwrap_or_default()).fetch_optional(&db).await?;
        let Some(name) = name else { return Err("Nobody with that email uses two-step sign-in.".into()) };
        sqlx::query("INSERT INTO admin_log (actor, action, detail) VALUES ('The command line', 'person.second', $1)").bind(&name).execute(&db).await?;
        println!("Two-step sign-in is off for {name}. Their password works as before.");
        return Ok(());
    }
    if args.get(1).map(String::as_str) == Some("make-admin") {
        // For when everyone who ran this server is gone. It needs the database, so it is as strong as the server itself.
        let name: Option<String> = sqlx::query_scalar("UPDATE users SET super = true, paused = NULL WHERE lower(email) = lower($1) AND NOT robot RETURNING name").bind(args.get(2).cloned().unwrap_or_default()).fetch_optional(&db).await?;
        let Some(name) = name else { return Err("Nobody has that email.".into()) };
        sqlx::query("INSERT INTO admin_log (actor, action, detail) VALUES ('The command line', 'person.promote', $1)").bind(&name).execute(&db).await?;
        println!("{name} can now open the control room at {public_url}/control");
        return Ok(());
    }
    let key = match var("SERVER_KEY", "") { k if k.is_empty() => None, k if k.len() < 32 => return Err("SERVER_KEY must be at least 32 characters, for example from: openssl rand -hex 32".into()), k => code::unhex(&sha(k)).and_then(|k| k.try_into().ok()) };
    #[cfg(feature = "sell")]
    let sells = sell::signer().is_some();
    #[cfg(not(feature = "sell"))]
    let sells = false;
    // The desktop app shows itself at one address and invites teammates to another, with the certificate they should expect.
    let (share_url, share_mark) = (var("SHARE_URL", &public_url).trim_end_matches('/').to_string(), match var("SHARE_CERT", "") { c if c.is_empty() => c, c => format!("#cert={c}") });
    let set = Settings { supabase: identity::Supabase::from_env()?, desktop: var("DESKTOP", "0") == "1", call_private: var("CALL_PRIVATE", "0") == "1", join_page: var("JOIN_PAGE", "https://counter-part.org/join/"), share_url, share_mark, key, github_api: var("GITHUB_API_URL", "https://api.github.com").trim_end_matches('/').into(), github_web: var("GITHUB_URL", "https://github.com").trim_end_matches('/').into(), origins: var("MCP_ORIGINS", "").split_whitespace().map(str::to_string).collect(), client_documents: public_url.starts_with("https://"), secure: public_url.starts_with("https://"), sells, public_url: public_url.clone(), open_signup: var("OPEN_SIGNUP", "0") == "1", website_first: var("WEBSITE_FIRST", "0") == "1", trust_proxy: var("TRUST_PROXY", "0") == "1", project_bytes: var("PROJECT_STORAGE_MB", "2048").parse::<i64>()? * 1_000_000, server_bytes: var("SERVER_STORAGE_MB", "0").parse::<i64>()? * 1_000_000, projects_each: var("MAX_PROJECTS", "0").parse()? };
    let http = reqwest::Client::builder().user_agent("counterpart").timeout(Duration::from_secs(60)).build()?;
    let app: App = Arc::new(Inner { db, dials: std::sync::RwLock::new(Dials { open_signup: set.open_signup, project_bytes: set.project_bytes, projects_each: set.projects_each, building: true, message: String::new() }), set, live: Default::default(), buckets: Default::default(), http, stored: Default::default() });
    std::sync::LazyLock::force(&admin::STARTED);
    admin::load(&app).await.map_err(|e| e.1)?;
    tokio::spawn(github::work(app.clone()));
    tokio::spawn(teams::end_visits(app.db.clone()));
    tokio::spawn(listen(app.clone()));
    tokio::spawn(tidy(app.clone()));
    tokio::spawn(hooks::work(app.clone()));
    tokio::spawn(folder::keep(app.clone()));
    tokio::spawn(identity::keep(app.clone()));
    tokio::spawn(admin::measure(app.db.clone()));
    let service = router(app, PathBuf::from(var("WEB_DIR", "../app/dist"))).into_make_service_with_connect_info::<SocketAddr>();
    let handle = axum_server::Handle::new();
    let h = handle.clone();
    tokio::spawn(async move {
        #[cfg(unix)]
        { let mut t = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()).unwrap(); tokio::select! { _ = tokio::signal::ctrl_c() => {}, _ = t.recv() => {} } }
        #[cfg(not(unix))]
        { let _ = tokio::signal::ctrl_c().await; }
        h.graceful_shutdown(Some(Duration::from_secs(5)));
    });
    // A program that started this one keeps its input open. When that program ends, however it ends, this one stops too.
    if var("STOP_WITH_PARENT", "") == "1" { let h = handle.clone(); std::thread::spawn(move || { let _ = std::io::copy(&mut std::io::stdin(), &mut std::io::sink()); h.graceful_shutdown(Some(Duration::from_secs(5))); }); }
    let ready = handle.clone();
    tokio::spawn(async move { if let Some(a) = ready.listening().await { println!("Counterpart is ready on {a}, at {public_url}"); } });
    if tls.is_empty() { axum_server::bind(addr).acceptor(axum_server::accept::NoDelayAcceptor::new()).handle(handle).serve(service).await?; }
    else {
        // A certificate for this server alone. Clients pin its fingerprint, so no outside authority is needed.
        let (c, k) = (PathBuf::from(&tls).join("cert.pem"), PathBuf::from(&tls).join("key.pem"));
        if !c.exists() { let g = rcgen::generate_simple_self_signed(vec!["counterpart".to_string()])?; std::fs::create_dir_all(&tls)?; std::fs::write(&k, g.signing_key.serialize_pem())?; std::fs::write(&c, g.cert.pem())?; }
        let config = axum_server::tls_rustls::RustlsConfig::from_pem_file(c, k).await?;
        axum_server::bind(addr).acceptor(axum_server::tls_rustls::RustlsAcceptor::new(config).acceptor(axum_server::accept::NoDelayAcceptor::new())).handle(handle).serve(service).await?;
    }
    Ok(())
}
