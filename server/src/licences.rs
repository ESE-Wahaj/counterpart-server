//! A team of four is free. Bigger teams need a licence key.
//! The key is signed with Ed25519, so every server can check it by itself. Nothing is sent anywhere.
//! A missing or ended licence never locks anybody out: it only stops new people from joining.
use crate::{base::*, mail, one, run};
use axum::{Json, extract::{Path, State}};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use ring::signature::{ED25519, UnparsedPublicKey};
use serde_json::{Value, json};

pub const FREE: i64 = 4;
/// What one licence costs, in dollars, and how many people it is for.
pub const PRICE: f64 = 25.0;
pub const UP_TO: i32 = 10;
#[cfg(feature = "sell")]
fn card() -> bool { crate::pay::on() }
#[cfg(not(feature = "sell"))]
fn card() -> bool { false }
/// A buyer gets the whole price back when they ask within this many days, for any reason.
pub const MONEY_BACK: i64 = 14;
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

/// People who may still come: everybody with an invitation of their own, once, and for a link that many may use, as often as it may be used.
pub async fn invited(db: &sqlx::PgPool, org: &str) -> Result<i64, Fail> { Ok(sqlx::query_scalar("SELECT (coalesce(sum(uses) FILTER (WHERE email IS NULL), 0) + count(DISTINCT mailbox(email)))::bigint FROM invites WHERE org_id = $1 AND invite_state(invites) = 'open' AND (email IS NULL OR NOT EXISTS (SELECT 1 FROM org_members m JOIN users u ON u.id = m.user_id WHERE m.org_id = $1 AND NOT m.visitor AND mailbox(u.email) = mailbox(invites.email)))").bind(org).fetch_one(db).await?) }
/// How many places a team has, and how many are taken.
pub async fn places(db: &sqlx::PgPool, org: &str) -> Result<(i64, i64), Fail> { Ok((sqlx::query_scalar(SEATS).bind(org).bind(FREE).bind(GRACE).fetch_one(db).await?, sqlx::query_scalar(TAKEN).bind(org).fetch_one(db).await?)) }
/// What a team has, for the people in it.
pub async fn show(State(app): St, who: Caller, Path(s): Path<String>) -> Out {
    let (org, role) = org_role(&app, &who, &s, false).await?;
    let (seats, taken) = places(&app.db, &org).await?;
    let list = crate::rows!(&app.db, "SELECT to_jsonb(x) FROM (SELECT id, holder, seats, issued, expires, ended, CASE WHEN $2 THEN key END key FROM licences WHERE org_id = $1 ORDER BY issued DESC) x", &org, role == "owner");
    let order = one!(&app.db, "SELECT to_jsonb(x) FROM (SELECT number, seats, at, state, price::float8 price, paid, refund_asked \"refundAsked\", CASE WHEN state = 'done' AND price > 0 THEN paid + $2 * 86400000 END \"refundUntil\" FROM licence_orders WHERE org_id = $1 ORDER BY at DESC LIMIT 1) x", &org, MONEY_BACK);
    let pay: String = sqlx::query_scalar("SELECT pay FROM server_settings WHERE id = 1").fetch_one(&app.db).await?;
    Ok(Json(json!({ "free": FREE, "seats": seats, "taken": taken, "invited": invited(&app.db, &org).await?, "price": PRICE, "upTo": UP_TO, "moneyBack": MONEY_BACK, "card": app.set.sells && card(), "licences": list, "order": order, "sells": app.set.sells, "pay": pay, "owner": role == "owner" })))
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
/// Asks for a licence. The buyer gets a number, the price and what happens next, on the page and by email.
pub async fn ask(State(app): St, who: Caller, Path(s): Path<String>, Json(j): Json<Value>) -> Out {
    who.person()?;
    let (org, role) = org_role(&app, &who, &s, true).await?;
    if role != "owner" { return fail(403, "Only an owner can ask for a licence."); }
    if !app.set.sells { return fail(409, "Licences are not sold on this server. Get a key on the Counterpart website, then add it here."); }
    app.limit(format!("licence {}", who.user), 10.0, 4.0)?;
    let seats = j["seats"].as_i64().unwrap_or(UP_TO as i64);
    if !(1..=500).contains(&seats) { return fail(400, "Pick between 5 and 500 people. For more, write to us."); }
    let seats = (seats as i32).max(UP_TO); let fixed = seats == UP_TO;
    let number: Option<i64> = sqlx::query_scalar("INSERT INTO licence_orders (id, org_id, user_id, seats, note, price) VALUES ($1, $2, $3, $4, $5, $6::float8::numeric) ON CONFLICT (org_id) WHERE state = 'open' DO NOTHING RETURNING number").bind(new_id()).bind(&org).bind(&who.user).bind(seats).bind(text(&j, "note", 300)).bind(fixed.then_some(PRICE)).fetch_optional(&app.db).await?;
    let Some(number) = number else { return fail(409, "There is already an open order for this team. Cancel it first if you want to change it.") };
    audit(&app.db, &org, None, &who.user, "licence.asked", &format!("{seats} people")).await?;
    announce(&app.db, "server", "licences").await?;
    let card = card() && fixed;
    // Somebody who pays by card gets one email, when it worked. Everybody else hears now what comes next.
    if !card {
        let email: String = sqlx::query_scalar("SELECT email FROM users WHERE id = $1").bind(&who.user).fetch_one(&app.db).await?;
        let price = if fixed { format!("The price is ${PRICE:.0}, paid once for the whole team.") } else { "We work out a price for a team of this size and send it to you. You decide after that.".into() };
        mail::send(&app, mail::Letter { to: email, subject: format!("We have your order {number}"), title: format!("Order {number}: a licence for {seats} people"), lines: vec![price, "A person answers by email, usually within two working days, and says how to pay. Nothing is charged before that.".into(), "You can see the state of the order, or cancel it, on the page below.".into()], button: Some(("Open the order".into(), format!("{}/org/{s}/licence", app.set.public_url))), small: "You got this email because you asked for a licence for this team.".into() });
        if let Some(to) = mail::orders() { mail::send(&app, mail::Letter { to, subject: format!("Order {number}: a licence for {seats} people"), title: "A new licence order".into(), lines: vec![format!("The team {s} asks for a licence for {seats} people. They were told to expect an answer within two working days.")], button: Some(("Open the control room".into(), format!("{}/control/licences", app.set.public_url))), small: "Sent to whoever runs this server.".into() }); }
    }
    Ok(Json(json!({ "ok": true, "number": number, "card": card })))
}
pub async fn cancel(State(app): St, who: Caller, Path(s): Path<String>) -> Out {
    who.person()?;
    let (org, role) = org_role(&app, &who, &s, true).await?;
    if role != "owner" { return fail(403, "Only an owner can cancel an order."); }
    if run!(&app.db, "UPDATE licence_orders SET state = 'cancelled' WHERE org_id = $1 AND state = 'open'", &org) == 0 { return fail(409, "There is no open order."); }
    audit(&app.db, &org, None, &who.user, "licence.cancelled", "").await?;
    announce(&app.db, "server", "licences").await?;
    Ok(Json(json!({ "ok": true })))
}

/// The buyer wants the money back. Within the first days no reason is needed. A person sends it back, and only then the licence ends.
pub async fn refund(State(app): St, who: Caller, Path(s): Path<String>, Json(j): Json<Value>) -> Out {
    who.person()?;
    let (org, role) = org_role(&app, &who, &s, true).await?;
    if role != "owner" { return fail(403, "Only an owner can ask for the money back."); }
    app.limit(format!("licence {}", who.user), 10.0, 4.0)?;
    let why = text(&j, "why", 500);
    let mut tx = app.db.begin().await?;
    let row: Option<(String, i64, f64, Option<i64>, Option<i64>, Option<String>, String)> = sqlx::query_as("SELECT r.id, r.number, r.price::float8, r.paid, r.refund_asked, r.payment, u.email FROM licence_orders r JOIN users u ON u.id = r.user_id WHERE r.org_id = $1 AND r.state = 'done' AND r.price > 0 ORDER BY r.at DESC LIMIT 1 FOR UPDATE OF r").bind(&org).fetch_optional(&mut *tx).await?;
    let Some((id, number, price, paid, asked, payment, buyer)) = row else { return fail(409, "There is no paid order to give money back for.") };
    if asked.is_some() { return fail(409, "You already asked. We answer by email."); }
    if paid.unwrap_or(0) + MONEY_BACK * 86_400_000 < now() { return fail(409, format!("The {MONEY_BACK} days are over. If the licence does not work, write to us and name order {number}.")); }
    run!(&mut *tx, "UPDATE licence_orders SET refund_asked = now_ms(), refund_why = $2 WHERE id = $1", &id, &why);
    audit(&mut *tx, &org, None, &who.user, "licence.refund", &number.to_string()).await?;
    announce(&mut *tx, "server", "licences").await?;
    tx.commit().await?;
    mail::send(&app, mail::Letter { to: buyer, subject: format!("We send the money for order {number} back"), title: "You get your money back".into(), lines: vec![format!("You asked for the money for order {number} back. A person sends all of it back the way it came, usually within two working days. Your bank may need some days more to show it."), "Until then the licence keeps working. When the money is on its way, the licence ends, and everybody in your team stays in.".into(), "If you changed your mind, take the request back on the page below.".into()], button: Some(("Open the licence page".into(), format!("{}/org/{s}/licence", app.set.public_url))), small: "You got this email because you bought a licence for this team.".into() });
    if let Some(to) = mail::orders() {
        let how = match &payment { Some(p) => format!("It was paid by card, as payment {p}. Send it back in Polar's dashboard, under Sales. The licence then ends here by itself."), None => "It was not paid by card. Send the money back the way it came, then press \"Money sent back\" at the order.".into() };
        mail::send(&app, mail::Letter { to, subject: format!("Order {number}: the buyer wants the money back"), title: format!("Send ${price:.2} back"), lines: vec![format!("The team {s} asked within {MONEY_BACK} days, so they get all of it. They were told to expect it within two working days."), how, if why.is_empty() { "They gave no reason.".into() } else { format!("Their reason: {why}") }], button: Some(("Open the licences".into(), format!("{}/control/licences", app.set.public_url))), small: "Sent to whoever runs this server.".into() });
    }
    Ok(Json(json!({ "ok": true })))
}
/// The buyer keeps the licence after all.
pub async fn keep(State(app): St, who: Caller, Path(s): Path<String>) -> Out {
    who.person()?;
    let (org, role) = org_role(&app, &who, &s, true).await?;
    if role != "owner" { return fail(403, "Only an owner can do this."); }
    let number: Option<i64> = sqlx::query_scalar("UPDATE licence_orders SET refund_asked = NULL, refund_why = '' WHERE org_id = $1 AND state = 'done' AND refund_asked IS NOT NULL RETURNING number").bind(&org).fetch_optional(&app.db).await?;
    let Some(number) = number else { return fail(409, "There is no open request. The money may already be on its way.") };
    audit(&app.db, &org, None, &who.user, "licence.kept", &number.to_string()).await?;
    announce(&app.db, "server", "licences").await?;
    if let Some(to) = mail::orders() { mail::send(&app, mail::Letter { to, subject: format!("Order {number}: do not send the money back"), title: "The buyer keeps the licence".into(), lines: vec![format!("The team {s} took the request back. Nothing is left to do.")], button: None, small: "Sent to whoever runs this server.".into() }); }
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
