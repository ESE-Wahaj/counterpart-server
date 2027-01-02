//! Invitations: a link, or a place kept for one email address. People see the ones for their own confirmed address after they sign in.
use crate::{base::*, licences, mail, one, rows, rules, run, teams::link_to};
use axum::{Json, extract::{Path, State}};
use serde_json::{Value, json};
use sqlx::PgConnection;

const WEEK: i64 = 7 * 86_400_000;
/// What a person sees before they say yes. The same words behind a link and on their own page.
const SHOWN: &str = "SELECT jsonb_build_object('id', i.id, 'org', o.name, 'project', p.name, 'place', o.slug || coalesce('/' || p.slug, ''), 'from', u.name, 'email', i.email, 'role', CASE WHEN i.project_id IS NULL THEN i.org_role ELSE i.project_role END, 'area', i.area, 'rule', i.rule, 'about', p.about, 'expires', i.expires) FROM invites i JOIN orgs o ON o.id = i.org_id JOIN users u ON u.id = i.created_by LEFT JOIN projects p ON p.id = i.project_id";
/// Already in the place that an invitation leads to. $1 is the person.
const IN: &str = "EXISTS (SELECT 1 FROM org_members m WHERE m.org_id = i.org_id AND m.user_id = $1 AND NOT m.visitor AND (i.project_id IS NULL OR EXISTS (SELECT 1 FROM project_members x WHERE x.project_id = i.project_id AND x.user_id = $1)))";

pub fn full_address(e: &str) -> bool { e.split_once('@').is_some_and(|(a, b)| !a.is_empty() && b.contains('.') && !b.contains('@') && !b.starts_with('.') && !b.ends_with('.')) && !e.contains(char::is_whitespace) }
/// For the log, which is kept longer than the invitation.
fn hidden(email: &str) -> String { match email.split_once('@') { Some((a, b)) => format!("{}…@{b}", a.chars().take(1).collect::<String>()), None => String::new() } }
fn whom(email: Option<&str>, uses: i32) -> String { match email { Some(e) => hidden(e), None => format!("{uses} {}", if uses == 1 { "person" } else { "people" }) } }
fn reachable(app: &App) -> Result<(), Fail> { if app.set.desktop && app.set.share_mark.is_empty() { fail(409, "This project is only on this computer, so a link could not reach it. Switch on \"Let teammates connect\" first.") } else { Ok(()) } }

/// The email with the link. "wait" when this address or this person had enough of them: then the link is still there to copy.
async fn letter(app: &App, who: &Caller, org: &str, project: Option<&str>, id: &str, to: &str, url: &str, again: bool) -> Result<&'static str, Fail> {
    if !mail::on() { return Ok("off"); }
    if app.limit(format!("invite-to {}", crate::identity::mailbox(to)), 5.0, 5.0 / 1440.0).is_err() || app.limit(format!("invite-mail {}", who.user), 10.0, 0.05).is_err() { return Ok("wait"); }
    let place: String = match project { Some(p) => sqlx::query_scalar("SELECT name FROM projects WHERE id = $1").bind(p).fetch_one(&app.db).await?, None => sqlx::query_scalar("SELECT name FROM orgs WHERE id = $1").bind(org).fetch_one(&app.db).await? };
    let (from, place) = (mail::named(&who.name), match mail::named(&place) { p if p == "Someone" => "a project".to_string(), p => p });
    let mut lines = vec![format!("{from} wants to build {place} together with you in Counterpart, the shared workspace for teams with AI agents."), "The link shows what you get before you join. It works for 7 days.".into()];
    if again { lines.push("It replaces the link you got before.".into()); }
    if app.set.supabase.is_some() { lines.push(format!("You can also sign in with {to}. The invitation is on your first page, and you can say no there.")); }
    let sent = mail::send(app, mail::Letter { to: to.into(), subject: format!("{from} invites you to {place}"), title: format!("{from} invites you to {place}"), lines, button: Some(("Open the invitation".into(), url.into())), small: "You got this email because somebody typed in your address. If you do not know them, do nothing.".into() });
    if !sent { return Ok("wait"); }
    run!(&app.db, "UPDATE invites SET mailed = now_ms(), mails = mails + 1 WHERE id = $1", id);
    Ok("sent")
}
/// What the person who invites sees afterwards: the link, this one time, and whether everybody will fit.
async fn answer(app: &App, org: &str, id: &str, url: String, mail: &str, again: bool) -> Out {
    // Said now, to the person who can do something about it, and not only to the guest at the door.
    let ((seats, taken), open) = (licences::places(&app.db, org).await?, licences::invited(&app.db, org).await?);
    let full = if open > 0 && taken + open > seats { Some(json!({ "seats": seats, "taken": taken, "invited": open })) } else { None };
    Ok(Json(json!({ "id": id, "url": url, "mailed": mail == "sent", "mail": mail, "again": again, "full": full })))
}

pub async fn create(State(app): St, who: Caller, Path(s): Path<String>, Json(j): Json<Value>) -> Out {
    who.person()?; reachable(&app)?;
    let project = j["project"].as_str();
    // A project admin may invite people to their own project, as ordinary members.
    let (org, role) = org_role(&app, &who, &s, project.is_none()).await?;
    let org_role = j["role"].as_str().unwrap_or("member");
    if !["admin", "member"].contains(&org_role) || (org_role == "admin" && role != "owner") { return fail(403, "Only an owner of the team can invite somebody as an admin."); }
    let project_role = j["projectRole"].as_str().unwrap_or("write");
    if !["admin", "write", "read"].contains(&project_role) { return fail(400, "Pick admin, write or read."); }
    if let Some(p) = project { if enter(&app, &who, p, Role::Admin, "").await?.org != org { return fail(400, "That project is in another team."); } }
    let email = Some(text(&j, "email", 200).to_lowercase()).filter(|e| !e.is_empty());
    let uses = if email.is_some() { 1 } else { j["uses"].as_i64().unwrap_or(1).clamp(1, 200) as i32 };
    if let Some(e) = &email {
        if !full_address(e) { return fail(400, "Enter a full email address."); }
        let there: Option<(String, String)> = sqlx::query_as("SELECT u.id, u.name FROM users u JOIN org_members m ON m.user_id = u.id AND m.org_id = $1 AND NOT m.visitor WHERE NOT u.robot AND mailbox(u.email) = mailbox($2) AND ($3::text IS NULL OR EXISTS (SELECT 1 FROM project_members x WHERE x.project_id = $3 AND x.user_id = u.id)) LIMIT 1").bind(&org).bind(e).bind(project).fetch_optional(&app.db).await?;
        if let Some((id, name)) = there { return fail(409, if id == who.user { "That is your own address. You are already in.".to_string() } else { format!("{name} is already in. You can change what they may do under People.") }); }
    }
    let rule = if project.is_some() && j["rule"].is_object() { Some(rules::clean(&j["rule"])?) } else { None };
    app.limit(format!("invite {}", who.user), 60.0, 10.0)?;
    let code = random(24);
    // Asked again for the same person and place: the invitation that is there gets the new link and the new choices.
    let (id, again): (String, bool) = sqlx::query_as("INSERT INTO invites (id, hash, org_id, org_role, project_id, project_role, email, uses, created_by, expires, area, rule) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12)
        ON CONFLICT (org_id, coalesce(project_id, ''), mailbox(email)) WHERE email IS NOT NULL DO UPDATE SET hash = excluded.hash, old = (array_prepend(invites.hash, invites.old))[1:10], org_role = excluded.org_role, project_role = excluded.project_role, email = excluded.email, uses = excluded.uses, created_by = excluded.created_by, expires = excluded.expires, area = excluded.area, rule = excluded.rule, declined = NULL, renewed = now_ms()
        RETURNING id, renewed IS NOT NULL").bind(new_id()).bind(sha(&code)).bind(&org).bind(org_role).bind(project).bind(project_role).bind(&email).bind(uses).bind(&who.user).bind(now() + WEEK).bind(text(&j, "area", 120)).bind(rule).fetch_one(&app.db).await?;
    audit(&app.db, &org, project, &who.user, if again { "invite.renewed" } else { "invite.created" }, &whom(email.as_deref(), uses)).await?;
    if let Some(p) = project { announce(&app.db, p, "people").await?; }
    let url = link_to(&app.set, &format!("/invite/{code}"));
    // An email only when it was asked for, to one address, and not too many from one person.
    let mail = match &email { Some(to) if j["send"] == true => letter(&app, &who, &org, project, &id, to, &url, again).await?, _ => "none" };
    answer(&app, &org, &id, url, mail, again).await
}

/// Which invitations somebody may manage: a team's admins all of them, a project's admins those to their project.
struct Desk { org: String, project: Option<String>, boss: bool }
async fn org_desk(app: &App, who: &Caller, s: &str) -> Result<Desk, Fail> { who.person()?; Ok(Desk { org: org_role(app, who, s, true).await?.0, project: None, boss: true }) }
async fn project_desk(app: &App, who: &Caller, p: &str) -> Result<Desk, Fail> {
    who.person()?; let org = enter(app, who, p, Role::Admin, "").await?.org;
    let boss: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM org_members WHERE org_id = $1 AND user_id = $2 AND role IN ('owner', 'admin'))").bind(&org).bind(&who.user).fetch_one(&app.db).await?;
    Ok(Desk { org, project: Some(p.into()), boss })
}
/// Everything that is not finished, also what ended or was refused, so that it can be sent again.
pub async fn waiting(db: &sqlx::PgPool, org: &str, project: Option<&str>) -> Result<Vec<Value>, Fail> {
    Ok(rows!(db, "SELECT to_jsonb(x) FROM (SELECT i.id, i.email, i.uses, CASE WHEN $2::text IS NULL THEN i.org_role ELSE i.project_role END role, i.project_role \"projectRole\", p.name project, i.area, i.rule, i.created, coalesce(i.renewed, i.created) at, i.expires, i.mailed, i.mails, i.declined, invite_state(i) state, u.name \"from\" FROM invites i JOIN users u ON u.id = i.created_by LEFT JOIN projects p ON p.id = i.project_id WHERE i.org_id = $1 AND ($2 IS NULL OR i.project_id = $2) AND i.uses > 0 ORDER BY coalesce(i.renewed, i.created) DESC LIMIT 500) x", org, project))
}
pub async fn list(State(app): St, who: Caller, Path(p): Path<String>) -> Out { let d = project_desk(&app, &who, &p).await?; Ok(Json(json!(waiting(&app.db, &d.org, Some(&p)).await?))) }

/// A new link for 7 more days. The old one stops, because nobody can know who still has it.
async fn renew(app: &App, who: &Caller, d: Desk, id: &str, send: bool) -> Out {
    reachable(app)?; app.limit(format!("invite {}", who.user), 60.0, 10.0)?;
    let code = random(24);
    let mut tx = app.db.begin().await?;
    let row: Option<(String, Option<String>, Option<String>, i32)> = sqlx::query_as("SELECT org_role, project_id, email, uses FROM invites WHERE id = $1 AND org_id = $2 AND ($3::text IS NULL OR project_id = $3) AND uses > 0 FOR UPDATE").bind(id).bind(&d.org).bind(&d.project).fetch_optional(&mut *tx).await?;
    let Some((role, project, email, uses)) = row else { return fail(404, "This invitation is gone. It was used or withdrawn.") };
    // Whoever sends it again answers for it. So they need the right to give what it gives.
    if role == "admin" && !d.boss { return fail(403, "Only an owner or admin of the team can send this one again."); }
    run!(&mut *tx, "UPDATE invites SET old = (array_prepend(hash, old))[1:10], hash = $2, expires = $3, renewed = now_ms(), declined = NULL, created_by = $4 WHERE id = $1", id, sha(&code), now() + WEEK, &who.user);
    audit(&mut *tx, &d.org, project.as_deref(), &who.user, "invite.renewed", &whom(email.as_deref(), uses)).await?;
    if let Some(p) = &project { announce(&mut *tx, p, "people").await?; }
    tx.commit().await?;
    let url = link_to(&app.set, &format!("/invite/{code}"));
    let mail = match &email { Some(to) if send => letter(app, who, &d.org, project.as_deref(), id, to, &url, true).await?, _ => "none" };
    answer(app, &d.org, id, url, mail, true).await
}
async fn withdraw(app: &App, who: &Caller, d: Desk, id: &str) -> Out {
    let mut tx = app.db.begin().await?;
    let row: Option<(Option<String>, Option<String>, i32)> = sqlx::query_as("DELETE FROM invites WHERE id = $1 AND org_id = $2 AND ($3::text IS NULL OR project_id = $3) RETURNING project_id, email, uses").bind(id).bind(&d.org).bind(&d.project).fetch_optional(&mut *tx).await?;
    if let Some((project, email, uses)) = row {
        audit(&mut *tx, &d.org, project.as_deref(), &who.user, "invite.withdrawn", &whom(email.as_deref(), uses)).await?;
        if let Some(p) = &project { announce(&mut *tx, p, "people").await?; }
    }
    tx.commit().await?; Ok(Json(json!({ "ok": true })))
}
pub async fn org_renew(State(app): St, who: Caller, Path((s, id)): Path<(String, String)>, Json(j): Json<Value>) -> Out { let d = org_desk(&app, &who, &s).await?; renew(&app, &who, d, &id, j["send"] == true).await }
pub async fn org_withdraw(State(app): St, who: Caller, Path((s, id)): Path<(String, String)>) -> Out { let d = org_desk(&app, &who, &s).await?; withdraw(&app, &who, d, &id).await }
pub async fn project_renew(State(app): St, who: Caller, Path((p, id)): Path<(String, String)>, Json(j): Json<Value>) -> Out { let d = project_desk(&app, &who, &p).await?; renew(&app, &who, d, &id, j["send"] == true).await }
pub async fn project_withdraw(State(app): St, who: Caller, Path((p, id)): Path<(String, String)>) -> Out { let d = project_desk(&app, &who, &p).await?; withdraw(&app, &who, d, &id).await }

// ---- the person who is invited ----
/// The invitations for somebody's own address. Only when that address is confirmed: on a server that does not check addresses, anybody could sign up with somebody else's.
pub async fn mine(app: &App, user: &str) -> Result<Vec<Value>, Fail> {
    let sql = format!("{SHOWN} JOIN users me ON me.id = $1 AND me.auth_id IS NOT NULL AND mailbox(me.email) = mailbox(i.email) WHERE invite_state(i) = 'open' AND NOT {IN} ORDER BY coalesce(i.renewed, i.created) DESC LIMIT 50");
    Ok(sqlx::query_scalar(&sql).bind(user).fetch_all(&app.db).await?)
}
fn gone(state: &str) -> &'static str {
    match state {
        "used" => "This invitation was already used. Ask for a new one.", "declined" => "This invitation was refused. If that was a mistake, ask for a new one.", "expired" => "This invitation has expired. They work for 7 days. Ask for a new one.",
        "stopped" => "Whoever made this invitation cannot invite people here any more. Ask the team for a new one.", "replaced" => "A newer invitation replaced this link. Open the newest one you got.",
        _ => "This invitation does not exist. It was withdrawn, or the link is not complete. Ask for a new one.",
    }
}
/// Why a link leads nowhere.
async fn lost(db: impl sqlx::PgExecutor<'_>, code: &str) -> Result<&'static str, Fail> { Ok(gone(if sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM invites WHERE $1 = ANY(old))").bind(sha(code)).fetch_one(db).await? { "replaced" } else { "" })) }

pub async fn show(State(app): St, h: axum::http::HeaderMap, who: Result<Caller, Fail>, Path(code): Path<String>) -> Out {
    app.limit(format!("invite-look {}", app.ip(&h)), 120.0, 60.0)?;
    let me = who.ok().filter(|w| w.person).map(|w| w.user).unwrap_or_default();
    let row: Option<(String, bool, bool)> = sqlx::query_as(&format!("SELECT invite_state(i), {IN}, i.email IS NULL OR EXISTS (SELECT 1 FROM users u WHERE u.id = $1 AND mailbox(u.email) = mailbox(i.email)) FROM invites i WHERE i.hash = $2")).bind(&me).bind(sha(&code)).fetch_optional(&app.db).await?;
    let Some((state, inside, fits)) = row else { return fail(404, lost(&app.db, &code).await?) };
    // Who joined already and opens the email again only wants to go there.
    if state != "open" && !inside { return fail(404, gone(&state)); }
    let mut v = one!(&app.db, &format!("{SHOWN} WHERE i.hash = $1"), sha(&code)).unwrap_or_default();
    if !me.is_empty() { v["inside"] = json!(inside); v["fits"] = json!(fits); }
    Ok(Json(v))
}
enum By<'a> { Code(&'a str), Id(&'a str) }
type Found = (String, String, String, Option<String>, String, String, Option<Value>, String, Option<String>, String, bool, bool);
/// Finds an invitation for this person and holds it, so that two clicks at once count as one.
async fn find(tx: &mut PgConnection, user: &str, by: By<'_>) -> Result<Found, Fail> {
    let (clause, key) = match by { By::Code(c) => ("i.hash = $2", sha(c)), By::Id(id) => ("i.id = $2 AND i.email IS NOT NULL AND EXISTS (SELECT 1 FROM users u WHERE u.id = $1 AND u.auth_id IS NOT NULL AND mailbox(u.email) = mailbox(i.email))", id.to_string()) };
    // Held first and read afterwards. In one step the second click would still see how things were before the first.
    sqlx::query(&format!("SELECT 1 FROM invites i WHERE {clause} AND $1::text IS NOT NULL FOR UPDATE OF i")).bind(user).bind(&key).execute(&mut *tx).await?;
    let row: Option<Found> = sqlx::query_as(&format!("SELECT i.id, i.org_id, i.org_role, i.project_id, i.project_role, i.area, i.rule, i.created_by, i.email, invite_state(i), {IN}, i.email IS NULL OR EXISTS (SELECT 1 FROM users u WHERE u.id = $1 AND mailbox(u.email) = mailbox(i.email)) FROM invites i WHERE {clause}")).bind(user).bind(&key).fetch_optional(&mut *tx).await?;
    match (row, by) { (Some(r), _) => Ok(r), (None, By::Code(c)) => fail(403, lost(&mut *tx, c).await?), (None, _) => fail(404, gone("")) }
}
/// Somebody is in now, however they came. What was still waiting for them here is done.
pub async fn settle(tx: &mut PgConnection, org: &str, project: Option<&str>, user: &str) -> Result<(), Fail> {
    run!(&mut *tx, "UPDATE invites SET uses = 0 WHERE org_id = $1 AND email IS NOT NULL AND mailbox(email) = (SELECT mailbox(email) FROM users WHERE id = $3) AND (project_id = $2 OR (project_id IS NULL AND ($2::text IS NULL OR org_role = 'member')))", org, project, user); Ok(())
}
/// Somebody was taken out. An invitation from before must not bring them back.
pub async fn forget(tx: &mut PgConnection, org: &str, project: Option<&str>, user: &str) -> Result<(), Fail> {
    run!(&mut *tx, "DELETE FROM invites WHERE org_id = $1 AND ($2::text IS NULL OR project_id = $2) AND email IS NOT NULL AND mailbox(email) = (SELECT mailbox(email) FROM users WHERE id = $3)", org, project, user); Ok(())
}
async fn take(app: &App, who: &Caller, by: By<'_>) -> Out {
    who.person()?; app.limit(format!("invite-take {}", who.user), 30.0, 10.0)?;
    let mut tx = app.db.begin().await?;
    let (id, org, role, project, project_role, area, rule, from, email, state, inside, fits) = find(&mut tx, &who.user, by).await?;
    if !inside {
        if state != "open" { return fail(403, gone(&state)); }
        if !fits { return fail(403, "This invitation is for a different email address. Sign in with that one, or ask for an invitation to yours."); }
        // A link that many can use may still be in the hands of somebody who was taken out.
        if email.is_none() && sqlx::query_scalar::<_, bool>("SELECT EXISTS (SELECT 1 FROM audit a JOIN invites i ON i.id = $2 WHERE a.org_id = i.org_id AND a.at >= coalesce(i.renewed, i.created) AND a.actor <> $1 AND (a.action = 'member.removed' AND a.detail LIKE $1 || ' %' OR a.action = 'project.member' AND a.project_id = i.project_id AND a.detail = $1 || ' removed'))").bind(&who.user).bind(&id).fetch_one(&mut *tx).await? { return fail(403, "You were taken out of this team after this link was made. Ask for an invitation of your own."); }
        run!(&mut *tx, "UPDATE invites SET uses = uses - 1 WHERE id = $1", &id);
        let new = run!(&mut *tx, "INSERT INTO org_members (org_id, user_id, role) VALUES ($1, $2, $3) ON CONFLICT (org_id, user_id) DO UPDATE SET visitor = false, role = excluded.role WHERE org_members.visitor", &org, &who.user, &role) > 0;
        if new { licences::room(&mut tx, &org).await?; }
        if let Some(p) = &project {
            // Someone who is already in keeps the role and rule they have.
            let new = run!(&mut *tx, "INSERT INTO project_members (project_id, user_id, role, area) VALUES ($1, $2, $3, $4) ON CONFLICT DO NOTHING", p, &who.user, &project_role, &area) > 0;
            if let Some(r) = rule.filter(|_| new) { rules::put(&mut tx, p, "", &who.user, &r, &from).await?; }
            announce(&mut *tx, p, "people").await?; }
        audit(&mut *tx, &org, project.as_deref(), &who.user, "invite.accepted", if project.is_some() { &project_role } else { &role }).await?;
    }
    settle(&mut tx, &org, project.as_deref(), &who.user).await?;
    let mut to = one!(&mut *tx, "SELECT jsonb_build_object('org', o.slug, 'project', p.slug) FROM orgs o LEFT JOIN projects p ON p.id = $2 WHERE o.id = $1", &org, &project).unwrap_or_default();
    tx.commit().await?;
    to["already"] = json!(inside); Ok(Json(to))
}
/// "No, thanks." Only the person it is for can say that, never somebody who found the link.
async fn refuse(app: &App, who: &Caller, by: By<'_>) -> Out {
    who.person()?;
    let mut tx = app.db.begin().await?;
    let (id, org, _, project, .., email, state, _, fits) = find(&mut tx, &who.user, by).await?;
    if email.is_none() { return fail(400, "This link is not only for you, so there is nothing to refuse. Just do not open it."); }
    if !fits { return fail(403, "This invitation is for a different email address."); }
    if state != "open" { return fail(403, gone(&state)); }
    run!(&mut *tx, "UPDATE invites SET declined = now_ms() WHERE id = $1", id);
    audit(&mut *tx, &org, project.as_deref(), &who.user, "invite.declined", &whom(email.as_deref(), 1)).await?;
    if let Some(p) = &project { announce(&mut *tx, p, "people").await?; }
    tx.commit().await?; Ok(Json(json!({ "ok": true })))
}
pub async fn accept(State(app): St, who: Caller, Path(code): Path<String>) -> Out { take(&app, &who, By::Code(&code)).await }
pub async fn decline(State(app): St, who: Caller, Path(code): Path<String>) -> Out { refuse(&app, &who, By::Code(&code)).await }
pub async fn accept_mine(State(app): St, who: Caller, Path(id): Path<String>) -> Out { take(&app, &who, By::Id(&id)).await }
pub async fn decline_mine(State(app): St, who: Caller, Path(id): Path<String>) -> Out { refuse(&app, &who, By::Id(&id)).await }

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn an_address_must_be_whole() { for ok in ["a@b.co", "ali.khan+x@work.example"] { assert!(full_address(ok), "{ok}"); } for bad in ["", "a", "a@b", "@b.co", "a b@c.co", "a@b@c.co", "a@.co", "a@b."] { assert!(!full_address(bad), "{bad}"); } }
    #[test]
    fn the_log_does_not_keep_whole_addresses() { assert_eq!(hidden("sara@work.example"), "s…@work.example"); assert_eq!(whom(None, 5), "5 people"); }
}
