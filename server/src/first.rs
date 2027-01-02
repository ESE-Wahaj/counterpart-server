//! The first steps of each member: what is done, what comes next, and for admins who is set up. Everything is read from what really happened, never ticked by hand.
use crate::{base::*, mail, one, rows, run};
use axum::{Json, extract::{Path, State}};
use serde_json::{Value, json};

/// One row for each person in the project. A test computer is no person.
const PEOPLE: &str = "SELECT to_jsonb(x) FROM (SELECT u.id, u.name, (m.user_id IS NOT NULL) added, coalesce(m.area, '') area,
    (SELECT count(*) FROM tokens t WHERE t.user_id = u.id AND ((t.project_id = $1 AND t.kind = 'access') OR token_reaches(t, $1)) AND coalesce(t.refresh_until, t.expires, 9e15) > now_ms()) agents,
    (SELECT count(*) FROM tokens t WHERE t.user_id = u.id AND t.project_id = $1 AND t.kind = 'device') folders,
    (SELECT at FROM first_uses f WHERE f.project_id = $1 AND f.user_id = u.id) used,
    (SELECT max(t.used) FROM tokens t WHERE t.user_id = u.id AND (t.project_id = $1 OR token_reaches(t, $1))) last,
    (EXISTS (SELECT 1 FROM notes n WHERE n.project_id = $1 AND n.author = u.id) OR EXISTS (SELECT 1 FROM requests r WHERE r.project_id = $1 AND r.requester = u.id) OR EXISTS (SELECT 1 FROM versions v WHERE v.project_id = $1 AND v.author = u.id)) gave
  FROM projects p JOIN org_members o ON o.org_id = p.org_id JOIN users u ON u.id = o.user_id LEFT JOIN project_members m ON m.project_id = p.id AND m.user_id = u.id
  WHERE p.id = $1 AND (m.user_id IS NOT NULL OR u.id = $2) AND NOT u.robot AND NOT EXISTS (SELECT 1 FROM testers s WHERE s.user_id = u.id) AND ($3 OR u.id = $2) ORDER BY u.id = $2 DESC, m.joined LIMIT 300) x";

pub async fn show(State(app): St, who: Caller, Path(p): Path<String>) -> Out {
    who.person()?;
    let room = enter(&app, &who, &p, Role::Read, "").await?;
    let admin = room.role == Role::Admin;
    let mut people = rows!(&app.db, PEOPLE, &p, &who.user, admin);
    let me = if people.is_empty() { Value::Null } else { people.remove(0) };
    let project = one!(&app.db, "SELECT jsonb_build_object('shared', head IS NOT NULL, 'apart', coalesce(mcp->'apart', 'false'), 'rules', (SELECT count(*) FROM notes WHERE project_id = $1 AND kind = 'decision'), 'invited', (SELECT count(*) FROM invites i WHERE i.project_id = $1 AND invite_state(i) = 'open')) FROM projects WHERE id = $1", &p).unwrap_or_default();
    // Connections of this person that could reach the project with one press.
    let near = rows!(&app.db, "SELECT to_jsonb(x) FROM (SELECT t.id, t.name, token_reaches(t, $2) here FROM tokens t WHERE t.user_id = $1 AND t.kind = 'account' ORDER BY t.used DESC NULLS LAST) x", &who.user, &p);
    Ok(Json(json!({ "me": me, "project": project, "connections": near, "team": if admin { json!(people) } else { Value::Null }, "mail": mail::on() })))
}
/// A short email with the way to the first steps, from the person who presses the button.
pub async fn remind(State(app): St, who: Caller, Path((p, user)): Path<(String, String)>) -> Out {
    who.person()?;
    let room = enter(&app, &who, &p, Role::Admin, "").await?;
    if !mail::on() { return fail(409, "This server sends no email. Send them the address of this page yourself."); }
    let row: Option<(String, String)> = sqlx::query_as("SELECT u.email, p.name FROM project_members m JOIN users u ON u.id = m.user_id JOIN projects p ON p.id = m.project_id WHERE m.project_id = $1 AND m.user_id = $2 AND NOT u.robot AND u.paused IS NULL AND u.id <> $3 AND NOT EXISTS (SELECT 1 FROM testers s WHERE s.user_id = u.id)").bind(&p).bind(&user).bind(&who.user).fetch_optional(&app.db).await?;
    let Some((email, name)) = row else { return fail(404, "That person is not in this project.") };
    if app.limit(format!("remind {p} {user}"), 1.0, 1.0 / 1440.0).is_err() { return fail(429, "They got a reminder in the last 24 hours."); }
    app.limit(format!("reminds {}", who.user), 20.0, 0.2)?;
    let (from, place) = (match mail::named(&who.name) { n if n == "Someone" => "A teammate".to_string(), n => n }, match mail::named(&name) { n if n == "Someone" => "your project".to_string(), n => n });
    let slug = crate::vault::slugs(&app, &p).await?;
    if !mail::send(&app, mail::Letter { to: email, subject: format!("{from} is waiting for you in {place}"), title: format!("Connect your AI to {place}"), lines: vec![format!("{from} asks you to finish your first steps in {place}. It takes about two minutes."), "You copy one line, press Allow once, and your AI knows what the team decided and what everybody is doing.".into()], button: Some(("Show me the steps".into(), format!("{}/{slug}/start", app.set.public_url))), small: "You got this email because you are in this project on Counterpart.".into() }) { return fail(502, "The email could not be sent. Try again later."); }
    audit(&app.db, &room.org, Some(&p), &who.user, "member.reminded", &user).await?;
    Ok(Json(json!({ "ok": true })))
}
/// Which projects one of my connections reaches.
pub async fn reach(State(app): St, who: Caller, Path(id): Path<String>, Json(j): Json<Value>) -> Out {
    who.person()?;
    let mut tx = app.db.begin().await?;
    let name: Option<String> = sqlx::query_scalar("SELECT name FROM tokens WHERE id = $1 AND user_id = $2 AND (kind = 'account' OR ($3 AND kind = 'access')) FOR UPDATE").bind(&id).bind(&who.user).bind(j["requests"] == true).fetch_optional(&mut *tx).await?;
    let Some(name) = name else { return fail(404, "That connection has ended.") };
    if j["requests"] == true {
        run!(&mut *tx, "UPDATE tokens SET scopes = array_append(scopes, 'requests') WHERE id = $1 AND NOT 'requests' = ANY(scopes)", &id);
    } else if let Some(p) = j["add"].as_str() {
        enter(&app, &who, p, Role::Read, "").await?;
        run!(&mut *tx, "INSERT INTO token_projects (token, project_id) VALUES ($1, $2) ON CONFLICT (token, project_id) DO UPDATE SET off = false", &id, p);
    } else {
        let (every, some) = (j["every"] == true, j["projects"].as_array().into_iter().flatten().filter_map(|p| p.as_str()).take(200).map(str::to_string).collect::<Vec<_>>());
        if !every && some.is_empty() { return fail(400, "Pick at least one project, or end the connection."); }
        for p in if every { &[][..] } else { &some[..] } { enter(&app, &who, p, Role::Read, "").await?; }
        run!(&mut *tx, "UPDATE tokens SET every = $2 WHERE id = $1", &id, every);
        // Chosen tools of a project stay as they were.
        run!(&mut *tx, "UPDATE token_projects SET off = NOT ($2 OR project_id = ANY($3)) WHERE token = $1", &id, every, &some);
        if !every { run!(&mut *tx, "INSERT INTO token_projects (token, project_id) SELECT $1, id FROM projects WHERE id = ANY($2) ON CONFLICT DO NOTHING", &id, &some); }
    }
    // Each team it now reaches can read it in its log.
    run!(&mut *tx, "INSERT INTO audit (org_id, actor, action, detail) SELECT DISTINCT p.org_id, t.user_id, 'app.reach', $2 FROM tokens t JOIN org_members m ON m.user_id = t.user_id JOIN projects p ON p.org_id = m.org_id WHERE t.id = $1 AND token_reaches(t, p.id)", &id, &name);
    let at: Vec<String> = sqlx::query_scalar("SELECT p.id FROM tokens t JOIN org_members m ON m.user_id = t.user_id JOIN projects p ON p.org_id = m.org_id WHERE t.id = $1 AND token_reaches(t, p.id) LIMIT 200").bind(&id).fetch_all(&mut *tx).await?;
    for p in &at { announce(&mut *tx, p, "people").await?; }
    tx.commit().await?;
    Ok(Json(json!({ "ok": true, "projects": at.len() })))
}
/// Somebody has the address of a project but is not in it. Its admins hear that they would like to be. The answer is always the same, so nobody learns which projects exist.
pub async fn knock(State(app): St, who: Caller, Json(j): Json<Value>) -> Out {
    who.person()?;
    app.limit(format!("knock {}", who.user), 10.0, 0.05)?;
    let said = text(&j, "project", 200);
    let found: Option<(String, String, String, String)> = match said.split_once('/') { Some((o, s)) => sqlx::query_as("SELECT p.id, p.org_id, p.name, u.email FROM projects p JOIN orgs o ON o.id = p.org_id, users u WHERE u.id = $3 AND NOT u.robot AND p.slug = $2 AND (o.slug = $1 OR o.id = (SELECT org_id FROM org_names WHERE slug = $1)) AND NOT EXISTS (SELECT 1 FROM project_members m WHERE m.project_id = p.id AND m.user_id = $3)").bind(o).bind(s).bind(&who.user).fetch_optional(&app.db).await?, None => None };
    if let Some((p, org, name, email)) = found && app.limit(format!("knock {} {p}", who.user), 1.0, 1.0 / 1440.0).is_ok() {
        audit(&app.db, &org, Some(&p), &who.user, "member.asked", "").await?;
        announce(&app.db, &p, "people").await?;
        if mail::on() {
            let admins: Vec<String> = sqlx::query_scalar("SELECT u.email FROM projects p JOIN org_members o ON o.org_id = p.org_id AND NOT o.visitor JOIN users u ON u.id = o.user_id LEFT JOIN project_members m ON m.project_id = p.id AND m.user_id = u.id WHERE p.id = $1 AND (o.role IN ('owner', 'admin') OR m.role = 'admin') AND NOT u.robot AND u.paused IS NULL LIMIT 10").bind(&p).fetch_all(&app.db).await?;
            let (from, place, slug) = (match mail::named(&who.name) { n if n == "Someone" => "Somebody".to_string(), n => n }, match mail::named(&name) { n if n == "Someone" => "your project".to_string(), n => n }, crate::vault::slugs(&app, &p).await?);
            for to in admins { mail::send(&app, mail::Letter { to, subject: format!("{from} would like to join {place}"), title: format!("Let {from} into {place}?"), lines: vec![format!("{from} ({email}) opened the address of {place} and asks to join. They see nothing of it until you invite them."), "Invite only people you know. If you do not know them, there is nothing to do.".into()], button: Some(("Open the people page".into(), format!("{}/{slug}/people", app.set.public_url))), small: "You got this email because you are an admin there.".into() }); }
        }
    }
    Ok(Json(json!({ "ok": true })))
}
/// Who asked to join in the last 30 days and has no answer yet.
pub async fn knocks(State(app): St, who: Caller, Path(p): Path<String>) -> Out {
    who.person()?;
    enter(&app, &who, &p, Role::Admin, "").await?;
    Ok(Json(json!(rows!(&app.db, "SELECT to_jsonb(x) FROM (SELECT u.id, u.name, u.email, max(a.at) at FROM audit a JOIN users u ON u.id = a.actor WHERE a.project_id = $1 AND a.action = 'member.asked' AND a.at > now_ms() - 30 * 86400000::bigint AND u.paused IS NULL AND NOT EXISTS (SELECT 1 FROM project_members m WHERE m.project_id = $1 AND m.user_id = u.id) AND NOT EXISTS (SELECT 1 FROM invites i WHERE i.project_id = $1 AND lower(i.email) = lower(u.email) AND invite_state(i) = 'open') GROUP BY u.id, u.name, u.email ORDER BY at DESC LIMIT 50) x", &p))))
}
