//! Teams, projects, who is in them, invites and tokens.
use crate::{base::*, licences, mail, one, rows, rules, run};
use axum::{Json, extract::{Path, State}};
use serde_json::{Value, json};

pub const SCOPES: [&str; 6] = ["code:read", "code:write", "requests", "notes", "production", "secrets"];

pub async fn create_org(State(app): St, who: Caller, Json(j): Json<Value>) -> Out {
    who.person()?;
    let name = text(&j, "name", 60);
    if name.is_empty() { return fail(400, "Give the team a name."); }
    app.limit(format!("org {}", who.user), 10.0, 1.0)?;
    let most = app.dials.read().unwrap().projects_each;
    let mut tx = app.db.begin().await?;
    if most > 0 {
        run!(&mut *tx, "SELECT 1 FROM users WHERE id = $1 FOR UPDATE", &who.user);
        let own: i64 = sqlx::query_scalar("SELECT count(*) FROM org_members WHERE user_id = $1 AND role = 'owner'").bind(&who.user).fetch_one(&mut *tx).await?;
        if own > most { return fail(403, "You own as many teams as this server allows. Remove one, or ask whoever runs it."); }
    }
    let (id, s) = new_org(&mut tx, &who.user, &name, &slug(&name)).await?;
    tx.commit().await?;
    Ok(Json(json!({ "id": id, "slug": s })))
}
/// The app's own addresses. A team with one of these names could never be opened.
const KEPT: [&str; 47] = ["buy", "join", "confirm", "forgot", "auth", "guides", "home", "start", "compare", "security", "blog", "changelog", "app", "sitemap", "robots", "contact", "help", "download", "desktop", "support", "terms", "privacy", "status", "licence", "www", "docs", "pricing", "user", "admin", "settings", "org", "account", "control", "login", "signup", "reset", "invite", "connect", "oauth", "mcp", "api", "assets", "about", "github", "health", "get", "well-known"];
pub async fn new_org(tx: &mut sqlx::PgConnection, user: &str, name: &str, want: &str) -> Result<(String, String), Fail> {
    let id = new_id();
    let mut s = if KEPT.contains(&want) || sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM org_names WHERE slug = $1)").bind(want).fetch_one(&mut *tx).await? { format!("{want}-{}", &new_id()[..4]) } else { want.to_string() };
    for _ in 0..5 {
        if run!(&mut *tx, "INSERT INTO orgs (id, slug, name) VALUES ($1, $2, $3) ON CONFLICT DO NOTHING", &id, &s, name) == 0 { s = format!("{want}-{}", &new_id()[..4]); continue; }
        run!(&mut *tx, "INSERT INTO org_members (org_id, user_id, role) VALUES ($1, $2, 'owner')", &id, user);
        audit(&mut *tx, &id, None, user, "org.created", name).await?;
        return Ok((id, s));
    }
    fail(409, "Pick a different name.")
}
/// A server admin who was let in leaves when the day is over, with everything they connected.
const LEAVE: &[&str] = &[
    "DELETE FROM tokens t USING projects p, orgs o, org_members m WHERE t.project_id = p.id AND p.org_id = o.id AND m.org_id = o.id AND m.visitor AND t.user_id = m.user_id AND coalesce(o.support_until, 0) <= now_ms()",
    "DELETE FROM project_members t USING projects p, orgs o, org_members m WHERE t.project_id = p.id AND p.org_id = o.id AND m.org_id = o.id AND m.visitor AND t.user_id = m.user_id AND coalesce(o.support_until, 0) <= now_ms()",
    "DELETE FROM org_members m USING orgs o WHERE m.org_id = o.id AND m.visitor AND coalesce(o.support_until, 0) <= now_ms()",
];
pub async fn end_visits(db: sqlx::PgPool) {
    loop {
        for q in LEAVE { if let Err(e) = sqlx::query(q).execute(&db).await { tracing::warn!(error = %e, "visits"); } }
        if let Err(e) = crate::chats::forget_old(&db).await { tracing::warn!(error = %e, "old conversations"); }
        tokio::time::sleep(std::time::Duration::from_secs(60)).await;
    }
}
/// Whether this can be a username or a team's address.
pub fn address(s: &str) -> Result<(), Fail> {
    if s.len() < 2 || s.len() > 40 || slug(s) != s { return fail(400, "Use 2 to 40 small letters, digits and single dashes."); }
    if KEPT.contains(&s) { return fail(409, "This name is kept for the app itself. Pick another."); }
    Ok(())
}
pub async fn used(db: &sqlx::PgPool, s: &str) -> Result<bool, Fail> { Ok(sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM orgs WHERE slug = $1) OR EXISTS (SELECT 1 FROM org_names WHERE slug = $1)").bind(s).fetch_one(db).await?) }
/// The page at /{name}: a person or a team. Without being in it, only what they chose to show, and never a project's name.
pub async fn profile(State(app): St, who: Caller, Path(s): Path<String>) -> Out {
    who.account()?;
    match one!(&app.db, "SELECT to_jsonb(x) FROM (SELECT o.slug, o.name, o.about, o.link, o.open, o.created, o.person IS NOT NULL person, coalesce(m.role, '') role, CASE WHEN m.role IS NOT NULL OR o.open THEN (SELECT count(*) FROM org_members WHERE org_id = o.id) END people, CASE WHEN m.role IS NOT NULL THEN (SELECT jsonb_agg(jsonb_build_object('id', u.id, 'name', u.name, 'username', h.slug) ORDER BY mm.joined) FROM org_members mm JOIN users u ON u.id = mm.user_id LEFT JOIN orgs h ON h.person = u.id WHERE mm.org_id = o.id) END members FROM orgs o LEFT JOIN org_members m ON m.org_id = o.id AND m.user_id = $2 WHERE (o.slug = $1 OR o.id = (SELECT org_id FROM org_names WHERE slug = $1)) AND (m.role IS NOT NULL OR o.open)) x", &s, &who.user) { Some(v) => Ok(Json(v)), None => fail(404, "Nobody shows a profile here.") }
}
pub async fn change_org(State(app): St, who: Caller, Path(s): Path<String>, Json(j): Json<Value>) -> Out {
    who.person()?;
    let (id, role) = org_role(&app, &who, &s, true).await?;
    let mut tx = app.db.begin().await?;
    let name = text(&j, "name", 60);
    if !name.is_empty() { run!(&mut *tx, "UPDATE orgs SET name = $2 WHERE id = $1", &id, &name); run!(&mut *tx, "UPDATE users SET name = $2 WHERE id = (SELECT person FROM orgs WHERE id = $1)", &id, &name); }
    if j["about"].is_string() { run!(&mut *tx, "UPDATE orgs SET about = $2 WHERE id = $1", &id, text(&j, "about", 300)); }
    if j["link"].is_string() {
        let l = text(&j, "link", 200);
        if !l.is_empty() && !l.starts_with("https://") && !l.starts_with("http://") { return fail(400, "A link starts with https://"); }
        run!(&mut *tx, "UPDATE orgs SET link = $2 WHERE id = $1", &id, l);
    }
    if let Some(v) = j["open"].as_bool() { run!(&mut *tx, "UPDATE orgs SET open = $2 WHERE id = $1", &id, v); }
    if let Some(v) = j["support"].as_bool() {
        if role != "owner" { return fail(403, "Only an owner can let the server's admin in."); }
        run!(&mut *tx, "UPDATE orgs SET support_until = $2 WHERE id = $1", &id, if v { Some(now() + 86_400_000) } else { None });
        if !v { for q in LEAVE { run!(&mut *tx, *q); } }
        audit(&mut *tx, &id, None, &who.user, if v { "support.on" } else { "support.off" }, "").await?;
    }
    let mut at: String = sqlx::query_scalar("SELECT slug FROM orgs WHERE id = $1").bind(&id).fetch_one(&mut *tx).await?;
    let want = text(&j, "slug", 60).to_lowercase();
    if !want.is_empty() && want != at {
        if role != "owner" { return fail(403, "Only an owner can change the address."); }
        address(&want)?;
        app.limit(format!("rename {id}"), 5.0, 0.1)?;
        // One's own old name can be taken back. Anybody else's stays theirs.
        run!(&mut *tx, "DELETE FROM org_names WHERE slug = $1 AND org_id = $2", &want, &id);
        if sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM org_names WHERE slug = $1)").bind(&want).fetch_one(&mut *tx).await? { return fail(409, "This name is taken."); }
        match sqlx::query("UPDATE orgs SET slug = $2 WHERE id = $1").bind(&id).bind(&want).execute(&mut *tx).await { Err(e) if taken(&e) => return fail(409, "This name is taken."), r => r? };
        run!(&mut *tx, "INSERT INTO org_names (slug, org_id) VALUES ($1, $2)", &at, &id);
        audit(&mut *tx, &id, None, &who.user, "org.renamed", &want).await?;
        at = want;
    }
    tx.commit().await?;
    Ok(Json(json!({ "slug": at })))
}
pub async fn org(State(app): St, who: Caller, Path(s): Path<String>) -> Out {
    let (id, role) = org_role(&app, &who, &s, false).await?;
    let admin = role != "member";
    let members = rows!(&app.db, "SELECT to_jsonb(x) FROM (SELECT u.id, u.name, CASE WHEN $2 THEN u.email END email, m.role, m.joined, (SELECT count(*) FROM project_members pm JOIN projects p ON p.id = pm.project_id WHERE p.org_id = $1 AND pm.user_id = u.id) projects FROM org_members m JOIN users u ON u.id = m.user_id WHERE m.org_id = $1 ORDER BY m.joined) x", &id, admin);
    let invites = if admin { rows!(&app.db, "SELECT to_jsonb(x) FROM (SELECT i.id, i.email, i.uses, i.org_role role, p.name project, i.created, i.expires FROM invites i LEFT JOIN projects p ON p.id = i.project_id WHERE i.org_id = $1 AND i.expires > now_ms() AND i.uses > 0 ORDER BY i.created DESC) x", &id) } else { vec![] };
    let name: String = sqlx::query_scalar("SELECT name FROM orgs WHERE id = $1").bind(&id).fetch_one(&app.db).await?;
    let more = one!(&app.db, "SELECT to_jsonb(x) FROM (SELECT slug, about, link, open, person IS NOT NULL person, CASE WHEN support_until > now_ms() THEN support_until END support FROM orgs WHERE id = $1) x", &id).unwrap_or_default();
    Ok(Json(json!({ "id": id, "slug": more["slug"], "about": more["about"], "link": more["link"], "open": more["open"], "own": more["person"], "support": more["support"], "name": name, "role": role, "members": members, "invites": invites })))
}
pub async fn set_org_member(State(app): St, who: Caller, Path((s, user)): Path<(String, String)>, Json(j): Json<Value>) -> Out {
    who.person()?;
    let (id, mine) = org_role(&app, &who, &s, false).await?;
    let role = j["role"].as_str(); // null removes
    if role.is_some_and(|r| !["owner", "admin", "member"].contains(&r)) { return fail(400, "Pick owner, admin or member."); }
    let leaving = role.is_none() && user == who.user;
    let mut tx = app.db.begin().await?;
    // Locking the team keeps two owners from removing each other at the same moment.
    run!(&mut *tx, "SELECT 1 FROM orgs WHERE id = $1 FOR UPDATE", &id);
    let now_role: Option<String> = sqlx::query_scalar("SELECT role FROM org_members WHERE org_id = $1 AND user_id = $2").bind(&id).bind(&user).fetch_optional(&mut *tx).await?;
    let Some(now_role) = now_role else { return fail(404, "They are not in this team.") };
    let owner_matter = now_role == "owner" || role == Some("owner");
    if !leaving && (mine == "member" || (owner_matter && mine != "owner")) { return fail(403, if owner_matter { "Only an owner can do this." } else { "Only an owner or admin can do this." }); }
    if now_role == "owner" && role != Some("owner") {
        let owners: i64 = sqlx::query_scalar("SELECT count(*) FROM org_members WHERE org_id = $1 AND role = 'owner'").bind(&id).fetch_one(&mut *tx).await?;
        if owners < 2 { return fail(409, "Make someone else an owner first."); }
    }
    match role {
        Some(r) => { run!(&mut *tx, "UPDATE org_members SET role = $3 WHERE org_id = $1 AND user_id = $2", &id, &user, r); }
        None => {
            run!(&mut *tx, "DELETE FROM org_members WHERE org_id = $1 AND user_id = $2", &id, &user);
            let projects: Vec<String> = sqlx::query_scalar("SELECT id FROM projects WHERE org_id = $1").bind(&id).fetch_all(&mut *tx).await?;
            for p in projects { remove_from_project(&mut tx, &p, &user).await?; }
        }
    }
    audit(&mut *tx, &id, None, &who.user, if role.is_some() { "member.role" } else { "member.removed" }, &format!("{user} {}", role.unwrap_or(""))).await?;
    tx.commit().await?;
    Ok(Json(json!({ "ok": true })))
}
/// Someone who leaves loses their tokens at once, and nothing stays stuck waiting for them.
async fn remove_from_project(tx: &mut sqlx::PgConnection, project: &str, user: &str) -> Result<(), Fail> {
    run!(&mut *tx, "DELETE FROM project_members WHERE project_id = $1 AND user_id = $2", project, user);
    run!(&mut *tx, "DELETE FROM tokens WHERE project_id = $1 AND user_id = $2", project, user);
    run!(&mut *tx, "DELETE FROM presence WHERE project_id = $1 AND user_id = $2", project, user);
    run!(&mut *tx, "DELETE FROM grants WHERE project_id = $1 AND user_id = $2", project, user);
    run!(&mut *tx, "DELETE FROM agents WHERE project_id = $1 AND user_id = $2", project, user);
    run!(&mut *tx, "DELETE FROM rules WHERE project_id = $1 AND (owner = $2 OR who = $2)", project, user);
    let open = "state IN ('pending','approved','building','question','review','delivered','failed','rejected')";
    run!(&mut *tx, "DELETE FROM drafts d USING requests r WHERE d.project_id = $1 AND r.project_id = $1 AND r.number = d.request AND (r.assignee = $2 OR r.requester = $2)", project, user);
    sqlx::query(&format!("WITH r AS (UPDATE requests SET assignee = NULL, state = 'pending', attempt = NULL, lease = NULL, updated = now_ms() WHERE project_id = $1 AND assignee = $2 AND requester <> $2 AND {open} RETURNING number) INSERT INTO request_events (project_id, request, actor, kind, text) SELECT $1, number, $2, 'reassigned', 'Left the project. Anyone can take this now.' FROM r")).bind(project).bind(user).execute(&mut *tx).await?;
    sqlx::query(&format!("WITH r AS (UPDATE requests SET state = 'cancelled', attempt = NULL, lease = NULL, updated = now_ms() WHERE project_id = $1 AND requester = $2 AND {open} RETURNING number) INSERT INTO request_events (project_id, request, actor, kind, text) SELECT $1, number, $2, 'cancelled', 'The person who asked left the project.' FROM r")).bind(project).bind(user).execute(&mut *tx).await?;
    announce(&mut *tx, project, "people").await?;
    announce(&mut *tx, project, "requests").await?;
    Ok(())
}
pub async fn org_audit(State(app): St, who: Caller, Path(s): Path<String>) -> Out {
    let (id, _) = org_role(&app, &who, &s, true).await?;
    Ok(Json(json!(rows!(&app.db, "SELECT to_jsonb(x) FROM (SELECT a.id, a.at, a.action, a.detail, coalesce(u.name, 'someone') actor, p.name project, t.name target FROM audit a LEFT JOIN users u ON u.id = a.actor LEFT JOIN projects p ON p.id = a.project_id LEFT JOIN users t ON t.id = split_part(a.detail, ' ', 1) WHERE a.org_id = $1 ORDER BY a.id DESC LIMIT 200) x", id))))
}

pub async fn create_project(State(app): St, who: Caller, Path(s): Path<String>, Json(j): Json<Value>) -> Out {
    let (org, role) = org_role(&app, &who, &s, false).await?;
    if role == "member" && !who.person { return fail(403, "Create the project in the web app."); }
    let name = text(&j, "name", 60);
    if name.is_empty() { return fail(400, "Give the project a name."); }
    let (id, ps) = (new_id(), slug(&name));
    let mut tx = app.db.begin().await?;
    let most = app.dials.read().unwrap().projects_each;
    if most > 0 {
        run!(&mut *tx, "SELECT 1 FROM users WHERE id = $1 FOR UPDATE", &who.user);
        let made: i64 = sqlx::query_scalar("SELECT count(*) FROM projects WHERE created_by = $1").bind(&who.user).fetch_one(&mut *tx).await?;
        if made >= most { return fail(403, format!("Each person can create {most} projects on this server. Delete one, or ask whoever runs it.")); }
    }
    match sqlx::query("INSERT INTO projects (id, org_id, slug, name, about, created_by, mcp) VALUES ($1, $2, $3, $4, $5, $6, $7)").bind(&id).bind(&org).bind(&ps).bind(&name).bind(text(&j, "about", 300)).bind(&who.user).bind(if j["mode"] == "notes" { json!({ "mode": "notes" }) } else { json!({}) }).execute(&mut *tx).await {
        Err(e) if taken(&e) => return fail(409, "There is already a project with this name."),
        r => r?,
    };
    run!(&mut *tx, "INSERT INTO project_members (project_id, user_id, role, area) VALUES ($1, $2, 'admin', $3)", &id, &who.user, text(&j, "area", 120));
    audit(&mut *tx, &org, Some(&id), &who.user, "project.created", &name).await?;
    tx.commit().await?;
    Ok(Json(json!({ "id": id, "slug": ps })))
}
/// Name, what it is, and whether it holds code. The address stays, so nobody's agent loses its way.
pub async fn change_project(State(app): St, who: Caller, Path(p): Path<String>, Json(j): Json<Value>) -> Out {
    who.person()?;
    let room = enter(&app, &who, &p, Role::Admin, "").await?;
    if j["name"].is_string() { let n = text(&j, "name", 60); if n.is_empty() { return fail(400, "The project needs a name."); } run!(&app.db, "UPDATE projects SET name = $2 WHERE id = $1", &p, n); }
    if j["about"].is_string() { run!(&app.db, "UPDATE projects SET about = $2 WHERE id = $1", &p, text(&j, "about", 300)); }
    if let Some(m) = j["mode"].as_str() {
        if !["all", "notes"].contains(&m) { return fail(400, "A project holds code and notes, or notes only."); }
        run!(&app.db, "UPDATE projects SET mcp = CASE WHEN $2 = 'notes' THEN mcp || '{\"mode\":\"notes\"}' ELSE mcp - 'mode' END WHERE id = $1", &p, m);
        announce(&app.db, &p, "mcp").await?;
    }
    audit(&app.db, &room.org, Some(&p), &who.user, "project.changed", &text(&j, "name", 60)).await?;
    announce(&app.db, &p, "people").await?;
    Ok(Json(json!({ "ok": true })))
}
pub async fn delete_project(State(app): St, who: Caller, Path(p): Path<String>, Json(j): Json<Value>) -> Out {
    who.person()?;
    let room = enter(&app, &who, &p, Role::Admin, "").await?;
    let name: String = sqlx::query_scalar("SELECT name FROM projects WHERE id = $1").bind(&p).fetch_one(&app.db).await?;
    if j["name"].as_str() != Some(name.as_str()) { return fail(400, "Type the project's name to confirm."); }
    let mut tx = app.db.begin().await?;
    run!(&mut *tx, "DELETE FROM projects WHERE id = $1", &p);
    audit(&mut *tx, &room.org, None, &who.user, "project.deleted", &name).await?;
    tx.commit().await?;
    Ok(Json(json!({ "ok": true })))
}
/// People in a project with their computers, and what each is doing now.
pub async fn members(db: &sqlx::PgPool, project: &str) -> Result<Vec<Value>, Fail> {
    Ok(rows!(db, "SELECT to_jsonb(x) FROM (SELECT u.id, u.name, u.robot, coalesce(m.role, 'admin') role, coalesce(m.area, '') area, coalesce(pr.seen > now_ms() - 75000, false) online, CASE WHEN pr.seen > now_ms() - 75000 THEN pr.status ELSE 'offline' END status, CASE WHEN pr.seen > now_ms() - 75000 THEN pr.editing ELSE '{}' END editing, coalesce(pr.agent, '') agent, pr.seen, (SELECT i.what FROM intents i WHERE i.project_id = $1 AND i.user_id = u.id AND i.at > now_ms() - 3600000 ORDER BY i.at DESC LIMIT 1) doing,
          coalesce((SELECT jsonb_agg(jsonb_build_object('id', t.id, 'name', t.name, 'publicKey', t.public_key) ORDER BY t.created) FROM tokens t WHERE t.project_id = $1 AND t.user_id = u.id AND t.kind = 'device' AND t.public_key IS NOT NULL), '[]') devices
        FROM (SELECT user_id FROM project_members WHERE project_id = $1 UNION SELECT user_id FROM tokens WHERE project_id = $1) ids JOIN users u ON u.id = ids.user_id LEFT JOIN project_members m ON m.project_id = $1 AND m.user_id = u.id LEFT JOIN LATERAL (SELECT * FROM presence WHERE project_id = $1 AND user_id = u.id ORDER BY seen DESC LIMIT 1) pr ON true
        ORDER BY coalesce(m.joined, 0), u.id) x", project))
}
pub async fn set_member(State(app): St, who: Caller, Path((p, user)): Path<(String, String)>, Json(j): Json<Value>) -> Out {
    who.person()?;
    let own_area = user == who.user && j.get("role").is_none();
    let room = enter(&app, &who, &p, if own_area { Role::Read } else { Role::Admin }, "").await?;
    let mut tx = app.db.begin().await?;
    if own_area { run!(&mut *tx, "UPDATE project_members SET area = $3 WHERE project_id = $1 AND user_id = $2", &p, &user, text(&j, "area", 120)); }
    else if j["role"].is_null() { remove_from_project(&mut tx, &p, &user).await?; }
    else {
        let role = j["role"].as_str().unwrap_or("");
        if !["admin", "write", "read"].contains(&role) { return fail(400, "Pick admin, write or read."); }
        let n = run!(&mut *tx, "INSERT INTO project_members (project_id, user_id, role, area) SELECT $1, user_id, $3, coalesce($4, '') FROM org_members WHERE org_id = $5 AND user_id = $2 ON CONFLICT (project_id, user_id) DO UPDATE SET role = excluded.role, area = coalesce($4, project_members.area)", &p, &user, role, j["area"].as_str().map(|a| a.chars().take(120).collect::<String>()), &room.org);
        if n == 0 { return fail(404, "Invite them to the team first."); }
        // Read-only people keep no token that can write.
        if role == "read" { run!(&mut *tx, "DELETE FROM tokens WHERE project_id = $1 AND user_id = $2 AND 'code:write' = ANY(scopes) AND kind = 'access'", &p, &user); }
    }
    if !own_area { audit(&mut *tx, &room.org, Some(&p), &who.user, "project.member", &format!("{user} {}", j["role"].as_str().unwrap_or("removed"))).await?; }
    announce(&mut *tx, &p, "people").await?;
    tx.commit().await?;
    Ok(Json(json!({ "ok": true })))
}

pub async fn create_invite(State(app): St, who: Caller, Path(s): Path<String>, Json(j): Json<Value>) -> Out {
    who.person()?;
    if app.set.desktop && app.set.share_mark.is_empty() { return fail(409, "This project is only on this computer, so a link could not reach it. Switch on \"Let teammates connect\" first."); }
    let project = j["project"].as_str();
    // A project admin may invite people to their own project, as ordinary members.
    let (org, role) = org_role(&app, &who, &s, project.is_none()).await?;
    let org_role = j["role"].as_str().unwrap_or("member");
    if !["admin", "member"].contains(&org_role) || (org_role == "admin" && role == "member") { return fail(403, "You cannot invite someone with that role."); }
    let project_role = j["projectRole"].as_str().unwrap_or("write");
    if !["admin", "write", "read"].contains(&project_role) { return fail(400, "Pick admin, write or read."); }
    if let Some(p) = project { if enter(&app, &who, p, Role::Admin, "").await?.org != org { return fail(400, "That project is in another team."); } }
    let uses = j["uses"].as_i64().unwrap_or(1).clamp(1, 200) as i32;
    let email = text(&j, "email", 200).to_lowercase(); let to = if email.is_empty() { None } else { Some(email.clone()) };
    let rule = if project.is_some() && j["rule"].is_object() { Some(rules::clean(&j["rule"])?) } else { None };
    let code = random(24);
    run!(&app.db, "INSERT INTO invites (id, hash, org_id, org_role, project_id, project_role, email, uses, created_by, expires, area, rule) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12)", new_id(), sha(&code), &org, org_role, project, project_role, if email.is_empty() { None } else { Some(email) }, uses, &who.user, now() + 7 * 86_400_000, text(&j, "area", 120), rule);
    audit(&app.db, &org, project, &who.user, "invite.created", &format!("{uses} {org_role}")).await?;
    let url = link_to(&app.set, &format!("/invite/{code}"));
    // An email only when it was asked for, to one address, and not too many from one person.
    let mut mailed = false;
    if j["send"] == true && let Some(to) = to && mail::on() {
        app.limit(format!("invite-mail {}", who.user), 10.0, 0.05)?;
        let place: String = match project { Some(p) => sqlx::query_scalar("SELECT name FROM projects WHERE id = $1").bind(p).fetch_one(&app.db).await?, None => sqlx::query_scalar("SELECT name FROM orgs WHERE id = $1").bind(&org).fetch_one(&app.db).await? };
        let (from, place) = (mail::named(&who.name), match mail::named(&place) { p if p == "Someone" => "a project".to_string(), p => p });
        mailed = mail::send(&app, mail::Letter { to, subject: format!("{from} invites you to {place}"), title: format!("{from} invites you to {place}"), lines: vec![format!("{from} wants to build {place} together with you in Counterpart, the shared workspace for teams with AI agents."), "The link shows what you get before you join. It works for 7 days.".into()], button: Some(("Open the invitation".into(), url.clone())), small: "You got this email because somebody typed in your address. If you do not know them, do nothing.".into() });
    }
    // Said now, to the person who can do something about it, and not only to the guest at the door.
    let ((seats, taken), open) = (licences::places(&app.db, &org).await?, licences::invited(&app.db, &org).await?);
    let full = if open > 0 && taken + open > seats { Some(json!({ "seats": seats, "taken": taken, "invited": open })) } else { None };
    Ok(Json(json!({ "url": url, "mailed": mailed, "full": full })))
}
/// From the app on a computer the link goes through our website. That page explains it and opens the teammate's app. All of it stands behind the #, which browsers never send, so the website learns nothing.
pub fn link_to(set: &Settings, at: &str) -> String {
    match set.share_mark.strip_prefix("#cert=") { Some(cert) if set.desktop => format!("{}#to={}&at={at}&cert={cert}", set.join_page, set.share_url), _ => format!("{}{at}{}", set.share_url, set.share_mark) }
}
pub async fn delete_invite(State(app): St, who: Caller, Path((s, id)): Path<(String, String)>) -> Out {
    who.person()?;
    let (org, _) = org_role(&app, &who, &s, true).await?;
    run!(&app.db, "DELETE FROM invites WHERE id = $1 AND org_id = $2", id, org);
    Ok(Json(json!({ "ok": true })))
}
pub async fn show_invite(State(app): St, Path(code): Path<String>) -> Out {
    match one!(&app.db, "SELECT jsonb_build_object('org', o.name, 'project', p.name, 'place', o.slug || coalesce('/' || p.slug, ''), 'from', u.name, 'email', i.email, 'role', CASE WHEN i.project_id IS NULL THEN i.org_role ELSE i.project_role END, 'area', i.area, 'rule', i.rule, 'about', p.about, 'expires', i.expires) FROM invites i JOIN orgs o ON o.id = i.org_id JOIN users u ON u.id = i.created_by LEFT JOIN projects p ON p.id = i.project_id WHERE i.hash = $1 AND i.expires > now_ms() AND i.uses > 0", sha(code)) { Some(v) => Ok(Json(v)), None => fail(404, "This invite was already used or has expired. Ask for a new one.") }
}
pub async fn accept_invite(State(app): St, who: Caller, Path(code): Path<String>) -> Out {
    who.person()?;
    let mut tx = app.db.begin().await?;
    let row: Option<(String, String, Option<String>, String, String, Option<Value>, String)> = sqlx::query_as("UPDATE invites i SET uses = uses - 1 WHERE hash = $1 AND expires > now_ms() AND uses > 0 AND (email IS NULL OR lower(email) = (SELECT lower(email) FROM users WHERE id = $2)) RETURNING org_id, org_role, project_id, project_role, area, rule, created_by").bind(sha(code)).bind(&who.user).fetch_optional(&mut *tx).await?;
    let Some((org, role, project, project_role, area, rule, by)) = row else { return fail(403, "This invite was already used, has expired, or is for a different email address.") };
    let new = run!(&mut *tx, "INSERT INTO org_members (org_id, user_id, role) VALUES ($1, $2, $3) ON CONFLICT (org_id, user_id) DO UPDATE SET visitor = false, role = excluded.role WHERE org_members.visitor", &org, &who.user, &role) > 0;
    if new { licences::room(&mut tx, &org).await?; }
    if let Some(p) = &project {
        // Someone who is already in keeps the role and rule they have.
        let new = run!(&mut *tx, "INSERT INTO project_members (project_id, user_id, role, area) VALUES ($1, $2, $3, $4) ON CONFLICT DO NOTHING", p, &who.user, &project_role, &area) > 0;
        if let Some(r) = rule.filter(|_| new) { rules::put(&mut tx, p, "", &who.user, &r, &by).await?; }
        announce(&mut *tx, p, "people").await?; }
    audit(&mut *tx, &org, project.as_deref(), &who.user, "invite.accepted", &role).await?;
    let to = one!(&mut *tx, "SELECT jsonb_build_object('org', o.slug, 'project', p.slug) FROM orgs o LEFT JOIN projects p ON p.id = $2 WHERE o.id = $1", &org, &project);
    tx.commit().await?;
    Ok(Json(to.unwrap_or_default()))
}

/// Connects one folder on one computer. Uses the person's terminal sign-in, gives back a token for this project only.
pub async fn link_device(State(app): St, who: Caller, Path(p): Path<String>, Json(j): Json<Value>) -> Out {
    let room = enter(&app, &who, &p, Role::Read, "link").await?;
    let key = text(&j, "publicKey", 200);
    if key.is_empty() { return fail(400, "Missing public key."); }
    let (id, token) = (new_id(), format!("cpd_{}", random(32)));
    let scopes: Vec<&str> = if room.role == Role::Read { vec!["code:read", "requests", "notes", "production"] } else { SCOPES.to_vec() };
    run!(&app.db, "INSERT INTO project_members (project_id, user_id, role) VALUES ($1, $2, 'admin') ON CONFLICT DO NOTHING", &p, &who.user);
    run!(&app.db, "INSERT INTO tokens (id, hash, kind, user_id, project_id, name, scopes, public_key) VALUES ($1, $2, 'device', $3, $4, $5, $6, $7)", &id, sha(&token), &who.user, &p, text(&j, "name", 80), scopes, key);
    audit(&app.db, &room.org, Some(&p), &who.user, "computer.connected", &text(&j, "name", 80)).await?;
    announce(&app.db, &p, "people").await?;
    Ok(Json(json!({ "id": id, "token": token, "user": who.user, "name": who.name })))
}
pub async fn create_token(State(app): St, who: Caller, Path(p): Path<String>, Json(j): Json<Value>) -> Out {
    who.person()?;
    let name = text(&j, "name", 80);
    let scopes: Vec<String> = j["scopes"].as_array().into_iter().flatten().filter_map(|s| s.as_str()).filter(|s| SCOPES.contains(s) && *s != "secrets").map(str::to_string).collect();
    if name.is_empty() || scopes.is_empty() { return fail(400, "A token needs a name and at least one permission."); }
    let room = enter(&app, &who, &p, if scopes.iter().any(|s| s == "code:write") { Role::Write } else { Role::Read }, "").await?;
    let days = j["days"].as_i64().unwrap_or(30).clamp(1, 366);
    let token = format!("cpa_{}", random(32));
    run!(&app.db, "INSERT INTO tokens (id, hash, kind, user_id, project_id, name, scopes, expires) VALUES ($1, $2, 'access', $3, $4, $5, $6, $7)", new_id(), sha(&token), &who.user, &p, &name, &scopes, now() + days * 86_400_000);
    audit(&app.db, &room.org, Some(&p), &who.user, "token.created", &format!("{name}: {}", scopes.join(", "))).await?;
    Ok(Json(json!({ "token": token })))
}
pub async fn tokens(State(app): St, who: Caller, Path(p): Path<String>) -> Out {
    let room = enter(&app, &who, &p, Role::Read, "").await?;
    Ok(Json(json!(rows!(&app.db, "SELECT to_jsonb(x) FROM (SELECT t.id, t.kind, t.name, t.scopes, t.created, t.used, coalesce(t.refresh_until, t.expires) expires, t.client IS NOT NULL app, u.name \"user\", t.user_id = $2 mine FROM tokens t JOIN users u ON u.id = t.user_id WHERE t.project_id = $1 AND (t.user_id = $2 OR $3) ORDER BY t.created DESC) x", &p, &who.user, room.role == Role::Admin))))
}
pub async fn delete_token(State(app): St, who: Caller, Path((p, id)): Path<(String, String)>) -> Out {
    who.person()?;
    let room = enter(&app, &who, &p, Role::Read, "").await?;
    let n = run!(&app.db, "DELETE FROM tokens WHERE id = $1 AND project_id = $2 AND (user_id = $3 OR $4)", id, &p, &who.user, room.role == Role::Admin);
    if n > 0 { audit(&app.db, &room.org, Some(&p), &who.user, "token.removed", "").await?; announce(&app.db, &p, "people").await?; }
    Ok(Json(json!({ "ok": true })))
}
