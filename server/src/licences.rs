//! A team of two is free. Bigger teams need a licence key.
//! The key is signed with Ed25519, so every server can check it by itself. Nothing is sent anywhere.
//! A missing or ended licence never locks anybody out: it only stops new people from joining.
use crate::{base::*, mail, one, run};
use axum::{Json, extract::{Path, State}};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use ring::signature::{ED25519, UnparsedPublicKey};
use serde_json::{Value, json};

pub const FREE: i64 = 2;
/// After its last day a licence still counts for this long, so nobody is caught out by a weekend.
pub const GRACE: i64 = 30 * 86_400_000;
/// The public half of the key that signs licences. The other half is with the people who sell them.
pub const PUBLIC: &str = include_str!("licence.pub");
const MARK: &str = "CPL1";

#[derive(Debug, PartialEq)]
pub struct Licence { pub id: String, pub holder: String, pub seats: i32, pub issued: i64, pub expires: Option<i64> }

/// Reads a key and checks who signed it.
pub fn check(key: &str, public: &str) -> Result<Licence, &'static str> {
    const BAD: &str = "This is not a licence key. Copy all of it, from CPL1 to the end.";
    let key: String = key.split_whitespace().collect();
    let mut parts = key.split('.');
    let (Some(MARK), Some(body), Some(sign), None) = (parts.next(), parts.next(), parts.next(), parts.next()) else { return Err(BAD) };
    let (Ok(sign), Ok(public)) = (URL_SAFE_NO_PAD.decode(sign), URL_SAFE_NO_PAD.decode(public.trim())) else { return Err(BAD) };
    UnparsedPublicKey::new(&ED25519, public).verify(format!("{MARK}.{body}").as_bytes(), &sign).map_err(|_| "This key was changed, or was not made by the makers of Counterpart.")?;
    let v: Value = URL_SAFE_NO_PAD.decode(body).ok().and_then(|b| serde_json::from_slice(&b).ok()).ok_or(BAD)?;
    match (v["id"].as_str(), v["to"].as_str(), v["seats"].as_i64(), v["issued"].as_i64()) {
        (Some(id), Some(to), Some(seats @ 1..=100_000), Some(issued)) => Ok(Licence { id: id.into(), holder: to.into(), seats: seats as i32, issued, expires: v["expires"].as_i64() }),
        _ => Err(BAD),
    }
}

const SEATS: &str = "SELECT greatest($2, coalesce(max(seats), 0)::bigint) FROM licences WHERE org_id = $1 AND ended IS NULL AND (expires IS NULL OR expires > now_ms() - $3)";
const TAKEN: &str = "SELECT count(*) FROM org_members WHERE org_id = $1 AND NOT visitor";
/// Called with a new person already added, inside the same transaction. The team's row stays locked, so two people cannot take one place.
pub async fn room(tx: &mut sqlx::PgConnection, org: &str) -> Result<(), Fail> {
    run!(&mut *tx, "SELECT 1 FROM orgs WHERE id = $1 FOR UPDATE", org);
    let seats: i64 = sqlx::query_scalar(SEATS).bind(org).bind(FREE).bind(GRACE).fetch_one(&mut *tx).await?;
    let taken: i64 = sqlx::query_scalar(TAKEN).bind(org).fetch_one(&mut *tx).await?;
    if taken <= seats { return Ok(()); }
    fail(402, format!("This team has {seats} places and all of them are taken. Its owner can add a licence under Licence, then this link works."))
}

/// What a team has, for the people in it.
pub async fn show(State(app): St, who: Caller, Path(s): Path<String>) -> Out {
    let (org, role) = org_role(&app, &who, &s, false).await?;
    let seats: i64 = sqlx::query_scalar(SEATS).bind(&org).bind(FREE).bind(GRACE).fetch_one(&app.db).await?;
    let taken: i64 = sqlx::query_scalar(TAKEN).bind(&org).fetch_one(&app.db).await?;
    let list = crate::rows!(&app.db, "SELECT to_jsonb(x) FROM (SELECT id, holder, seats, issued, expires, ended, CASE WHEN $2 THEN key END key FROM licences WHERE org_id = $1 ORDER BY issued DESC) x", &org, role == "owner");
    let order = one!(&app.db, "SELECT to_jsonb(x) FROM (SELECT seats, at, state FROM licence_orders WHERE org_id = $1 ORDER BY at DESC LIMIT 1) x", &org);
    let pay: String = sqlx::query_scalar("SELECT pay FROM server_settings WHERE id = 1").fetch_one(&app.db).await?;
    Ok(Json(json!({ "free": FREE, "seats": seats, "taken": taken, "licences": list, "order": order, "sells": app.set.sells, "pay": pay, "owner": role == "owner" })))
}
/// An owner adds a key they were given.
pub async fn add(State(app): St, who: Caller, Path(s): Path<String>, Json(j): Json<Value>) -> Out {
    who.person()?;
    let (org, role) = org_role(&app, &who, &s, true).await?;
    if role != "owner" { return fail(403, "Only an owner can add a licence."); }
    app.limit(format!("licence {}", who.user), 10.0, 4.0)?;
    let key = text(&j, "key", 4000);
    let l = check(&key, PUBLIC).map_err(|e| Fail(axum::http::StatusCode::BAD_REQUEST, e.into()))?;
    if l.expires.is_some_and(|e| e < now()) { return fail(400, "This licence has ended."); }
    let mut tx = app.db.begin().await?;
    put(&mut tx, &org, &l, &key, &who.name).await?;
    audit(&mut *tx, &org, None, &who.user, "licence.added", &format!("{} people", l.seats)).await?;
    tx.commit().await?;
    Ok(Json(json!({ "seats": l.seats })))
}
pub async fn put(tx: &mut sqlx::PgConnection, org: &str, l: &Licence, key: &str, by: &str) -> Result<(), Fail> {
    let n = run!(&mut *tx, "INSERT INTO licences (id, org_id, holder, seats, issued, expires, key, added_by) VALUES ($1, $2, $3, $4, $5, $6, $7, $8) ON CONFLICT (id) DO UPDATE SET org_id = excluded.org_id WHERE licences.org_id IS NULL AND licences.ended IS NULL", &l.id, org, &l.holder, l.seats, l.issued, l.expires, key, by);
    if n == 0 { return fail(409, "This licence is already used by a team on this server, or was ended. One licence is for one team."); }
    Ok(())
}
/// Asks whoever runs this server for a licence.
pub async fn ask(State(app): St, who: Caller, Path(s): Path<String>, Json(j): Json<Value>) -> Out {
    who.person()?;
    let (org, role) = org_role(&app, &who, &s, true).await?;
    if role != "owner" { return fail(403, "Only an owner can ask for a licence."); }
    if !app.set.sells { return fail(409, "Licences are not sold on this server. Get a key on the Counterpart website, then add it here."); }
    app.limit(format!("licence {}", who.user), 10.0, 4.0)?;
    let seats = j["seats"].as_i64().unwrap_or(10).clamp(3, 10_000) as i32;
    let n = run!(&app.db, "INSERT INTO licence_orders (id, org_id, user_id, seats, note) VALUES ($1, $2, $3, $4, $5) ON CONFLICT (org_id) WHERE state = 'open' DO NOTHING", new_id(), &org, &who.user, seats, text(&j, "note", 300));
    if n == 0 { return fail(409, "You already asked. Whoever runs this server will answer."); }
    audit(&app.db, &org, None, &who.user, "licence.asked", &format!("{seats} people")).await?;
    announce(&app.db, "server", "licences").await?;
    if let Some(to) = mail::orders() { mail::send(&app, mail::Letter { to, subject: format!("A team asks for a licence for {seats} people"), title: "A new licence order".into(), lines: vec![format!("The team {s} asks for a licence for {seats} people.")], button: Some(("Open the control room".into(), format!("{}/control/licences", app.set.public_url))), small: "Sent to whoever runs this server.".into() }); }
    Ok(Json(json!({ "ok": true })))
}

#[cfg(test)]
mod tests {
    use super::*;
    use ring::signature::{Ed25519KeyPair, KeyPair};
    fn sign(k: &Ed25519KeyPair, v: Value) -> String { let b = format!("{MARK}.{}", URL_SAFE_NO_PAD.encode(v.to_string())); format!("{b}.{}", URL_SAFE_NO_PAD.encode(k.sign(b.as_bytes()))) }
    #[test]
    fn only_an_untouched_key_from_us_counts() {
        let (ours, other) = (Ed25519KeyPair::from_seed_unchecked(&[7; 32]).unwrap(), Ed25519KeyPair::from_seed_unchecked(&[8; 32]).unwrap());
        let public = URL_SAFE_NO_PAD.encode(ours.public_key());
        let good = json!({ "id": "a", "to": "Shop", "seats": 10, "issued": 5, "expires": 9 });
        let key = sign(&ours, good.clone());
        assert_eq!(check(&key, &public), Ok(Licence { id: "a".into(), holder: "Shop".into(), seats: 10, issued: 5, expires: Some(9) }));
        assert!(check(&format!(" {}\n{} ", &key[..30], &key[30..]), &public).is_ok(), "line breaks from an email do no harm");
        assert!(check(&sign(&other, good.clone()), &public).is_err());
        let more = URL_SAFE_NO_PAD.encode(json!({ "id": "a", "to": "Shop", "seats": 9999, "issued": 5 }).to_string());
        assert!(check(&format!("{MARK}.{more}.{}", key.rsplit('.').next().unwrap()), &public).is_err());
        for bad in ["", "CPL1", "CPL1..", "CPL2.a.b", &format!("{key}.x")] { assert!(check(bad, &public).is_err()); }
        assert!(check(&sign(&ours, json!({ "id": "a", "to": "x", "seats": 0, "issued": 1 })), &public).is_err());
    }
    #[test]
    fn the_public_key_is_a_real_one() { assert_eq!(URL_SAFE_NO_PAD.decode(PUBLIC.trim()).unwrap().len(), 32); }
}
