//! Two-step sign-in. After the first step a person types six digits from an app on their phone (TOTP, RFC 6238), or one of ten spare codes.
use crate::{auth, base::*, identity, run};
use axum::{Json, extract::State, http::{HeaderMap, HeaderValue, header::SET_COOKIE}, response::Response};
use ring::hmac;
use serde_json::{Value, json};

const HALF: &str = "counterpart-half";
const HALF_MS: i64 = 600_000;
/// Wrong codes for one first step. After that the person begins again.
const TRIES: i32 = 5;

fn digits(secret: &[u8], step: i64) -> String {
    let mac = hmac::sign(&hmac::Key::new(hmac::HMAC_SHA1_FOR_LEGACY_USE_ONLY, secret), &step.to_be_bytes()); let m = mac.as_ref();
    let at = (m[19] & 15) as usize; let n = u32::from_be_bytes([m[at] & 127, m[at + 1], m[at + 2], m[at + 3]]);
    format!("{:06}", n % 1_000_000)
}
/// The time step a code belongs to. One step early or late is fine, because clocks differ a little.
fn step_of(secret: &[u8], given: &str, now: i64) -> Option<i64> { let n = now / 30_000; (n - 1..=n + 1).find(|s| digits(secret, *s) == given) }
fn base32(data: &[u8]) -> String {
    let (mut out, mut hold, mut bits) = (String::new(), 0u32, 0);
    for b in data { hold = hold << 8 | *b as u32; bits += 8; while bits >= 5 { bits -= 5; out.push(b"ABCDEFGHIJKLMNOPQRSTUVWXYZ234567"[(hold >> bits & 31) as usize] as char); } }
    if bits > 0 { out.push(b"ABCDEFGHIJKLMNOPQRSTUVWXYZ234567"[(hold << (5 - bits) & 31) as usize] as char); } out
}
fn place(user: &str) -> String { format!("second {user}") }
/// Spaces, dashes and capitals do not matter.
fn plain(code: &str) -> String { code.chars().filter(|c| c.is_ascii_alphanumeric()).collect::<String>().to_lowercase() }
fn spare() -> Vec<String> {
    use rand::RngCore;
    let letters = b"abcdefghjkmnpqrstuvwxyz23456789x"; // 32 signs, and none that look alike
    (0..10).map(|_| { let mut b = [0u8; 10]; rand::rng().fill_bytes(&mut b); let s: String = b.iter().map(|x| letters[(x & 31) as usize] as char).collect(); format!("{}-{}", &s[..5], &s[5..]) }).collect()
}
fn kept(list: &[String]) -> Vec<String> { list.iter().map(|c| sha(plain(c))).collect() }

pub async fn on(app: &App, user: &str) -> Result<bool, Fail> { Ok(sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM second_steps WHERE user_id = $1 AND since IS NOT NULL)").bind(user).fetch_one(&app.db).await?) }

/// True when this code is right now theirs. It is used up by asking, also when two browsers send the same one at once.
pub async fn proves(app: &App, user: &str, code: &str) -> Result<bool, Fail> {
    app.limit(format!("second {user}"), 10.0, 0.5)?;
    let code = plain(code);
    let Some(sealed) = sqlx::query_scalar::<_, Vec<u8>>("SELECT sealed FROM second_steps WHERE user_id = $1").bind(user).fetch_optional(&app.db).await? else { return Ok(false) };
    if code.len() == 6 {
        let Some(step) = step_of(&unseal(&app.set.key, &place(user), &sealed)?, &code, now()) else { return Ok(false) };
        return Ok(run!(&app.db, "UPDATE second_steps SET last = $2 WHERE user_id = $1 AND last < $2", user, step) == 1);
    }
    Ok(run!(&app.db, "UPDATE second_steps SET spare = array_remove(spare, $2) WHERE user_id = $1 AND since IS NOT NULL AND $2 = ANY(spare)", user, sha(code)) == 1)
}
pub const WRONG: &str = "That code is not right. Wait for the next one, and check that the clock of your phone is right.";

fn half(app: &App, value: &str, seconds: i64) -> String { format!("{HALF}={value}; Path=/api/login/second; HttpOnly; SameSite=Lax; Max-Age={seconds}{}", if app.set.secure { "; Secure" } else { "" }) }
/// The cookie for somebody who still owes the code.
pub async fn owes(app: &App, user: &str) -> Result<String, Fail> {
    let token = random(32);
    run!(&app.db, "DELETE FROM half_ins WHERE expires < now_ms()");
    run!(&app.db, "INSERT INTO half_ins (hash, user_id, expires) VALUES ($1, $2, $3)", sha(&token), user, now() + HALF_MS);
    Ok(half(app, &token, HALF_MS / 1000))
}
/// The second step itself.
pub async fn enter(State(app): St, h: HeaderMap, Json(j): Json<Value>) -> Result<Response, Fail> {
    app.limit(format!("second-ip {}", app.ip(&h)), 30.0, 10.0)?;
    let hash = sha(cookie(&h, HALF).unwrap_or_default());
    // Counted before looking, so many tries at once do not get more than their number.
    let user: Option<String> = sqlx::query_scalar("UPDATE half_ins SET tries = tries + 1 WHERE hash = $1 AND expires > now_ms() AND tries < $2 RETURNING user_id").bind(&hash).bind(TRIES).fetch_optional(&app.db).await?;
    let Some(user) = user else { return fail(410, "This took too long, or there were too many wrong codes. Sign in again.") };
    if !proves(&app, &user, &text(&j, "code", 40)).await? { return fail(403, WRONG); }
    if run!(&app.db, "DELETE FROM half_ins WHERE hash = $1", &hash) == 0 { return fail(410, "This sign-in was already used. Sign in again."); }
    if sqlx::query_scalar("SELECT paused IS NOT NULL FROM users WHERE id = $1").bind(&user).fetch_one(&app.db).await? { return fail(403, "This account is paused. Ask whoever runs this server."); }
    let mut r = auth::open(&app, &user, &h, json!({ "ok": true })).await?;
    r.headers_mut().append(SET_COOKIE, HeaderValue::from_str(&half(&app, "", 0)).unwrap());
    Ok(r)
}

// ---- on the account page ----
pub async fn has_password(app: &App, user: &str) -> Result<bool, Fail> { Ok(sqlx::query_scalar("SELECT CASE WHEN auth_id IS NULL OR NOT $2 THEN pass <> '' ELSE 'password' = ANY(coalesce(ways, '{}')) END FROM users WHERE id = $1").bind(user).bind(app.set.supabase.is_some()).fetch_one(&app.db).await?) }
pub async fn show(State(app): St, who: Caller) -> Out {
    who.person()?;
    let row: Option<(i64, i32)> = sqlx::query_as("SELECT since, cardinality(spare) FROM second_steps WHERE user_id = $1 AND since IS NOT NULL").bind(&who.user).fetch_optional(&app.db).await?;
    Ok(Json(json!({ "on": row.is_some(), "since": row.map(|r| r.0), "left": row.map(|r| r.1), "password": has_password(&app, &who.user).await?, "can": app.set.key.is_some() })))
}
/// Makes a key for the phone. Nothing changes for the person until `turn_on` gets a code made with it.
pub async fn begin(State(app): St, who: Caller, Json(j): Json<Value>) -> Out {
    who.person()?;
    if on(&app, &who.user).await? { return fail(409, "Two-step sign-in is already on."); }
    // A browser that somebody left open must not be enough to lock its owner out.
    if has_password(&app, &who.user).await? && !auth::knows_password(&app, &who.user, j["password"].as_str().unwrap_or("")).await? { return fail(403, "That is not your password."); }
    let mut key = [0u8; 20]; { use rand::RngCore; rand::rng().fill_bytes(&mut key); }
    run!(&app.db, "INSERT INTO second_steps (user_id, sealed) VALUES ($1, $2) ON CONFLICT (user_id) DO UPDATE SET sealed = $2, last = 0 WHERE second_steps.since IS NULL", &who.user, seal(&app.set.key, &place(&who.user), &key)?);
    let email: String = sqlx::query_scalar("SELECT email FROM users WHERE id = $1").bind(&who.user).fetch_one(&app.db).await?;
    let host = app.set.public_url.split("://").last().unwrap_or("").split('/').next().unwrap_or("").replace(':', " ");
    let (key, label) = (base32(&key), identity::escape(&format!("Counterpart {host}")));
    Ok(Json(json!({ "key": key, "url": format!("otpauth://totp/{label}:{}?secret={key}&issuer={label}", identity::escape(&email)) })))
}
async fn news(app: &App, user: &str, title: &str, line: &str) -> Result<(), Fail> { let email: String = sqlx::query_scalar("SELECT email FROM users WHERE id = $1").bind(user).fetch_one(&app.db).await?; identity::tell(app, &email, title, line.into()); Ok(()) }
pub async fn turn_on(State(app): St, who: Caller, Json(j): Json<Value>) -> Out {
    who.person()?;
    if on(&app, &who.user).await? { return fail(409, "Two-step sign-in is already on."); }
    let code = plain(&text(&j, "code", 40));
    if code.len() != 6 || !proves(&app, &who.user, &code).await? { return fail(403, WRONG); }
    let list = spare();
    if run!(&app.db, "UPDATE second_steps SET since = now_ms(), spare = $2 WHERE user_id = $1 AND since IS NULL", &who.user, kept(&list)) == 0 { return fail(409, "Two-step sign-in is already on."); }
    news(&app, &who.user, "Two-step sign-in is on", "From now on your Counterpart account asks for a code from your phone when somebody signs in.").await?;
    Ok(Json(json!({ "codes": list })))
}
/// New spare codes. The old ones stop working.
pub async fn again(State(app): St, who: Caller, Json(j): Json<Value>) -> Out {
    who.person()?;
    if !on(&app, &who.user).await? { return fail(409, "Two-step sign-in is off."); }
    if !proves(&app, &who.user, &text(&j, "code", 40)).await? { return fail(403, WRONG); }
    let list = spare(); run!(&app.db, "UPDATE second_steps SET spare = $2 WHERE user_id = $1", &who.user, kept(&list));
    Ok(Json(json!({ "codes": list })))
}
pub async fn turn_off(State(app): St, who: Caller, Json(j): Json<Value>) -> Out {
    who.person()?;
    if !on(&app, &who.user).await? { return fail(409, "Two-step sign-in is off."); }
    if !proves(&app, &who.user, &text(&j, "code", 40)).await? { return fail(403, WRONG); }
    if let Some(team) = sqlx::query_scalar::<_, String>("SELECT o.name FROM orgs o JOIN org_members m ON m.org_id = o.id AND m.user_id = $1 WHERE o.two_steps ORDER BY o.name LIMIT 1").bind(&who.user).fetch_optional(&app.db).await? { return fail(409, format!("{team} asks everyone for two-step sign-in. Leave that team first, or ask its owner.")); }
    run!(&app.db, "DELETE FROM second_steps WHERE user_id = $1", &who.user);
    news(&app, &who.user, "Two-step sign-in is off", "Your Counterpart account does not ask for a code from your phone any more.").await?;
    Ok(Json(json!({ "ok": true })))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_codes_are_those_of_the_standard() {
        // RFC 6238, appendix B. The standard shows eight digits, and ours are the last six.
        for (seconds, code) in [(59, "287082"), (1111111109, "081804"), (1111111111, "050471"), (1234567890, "005924"), (2000000000, "279037"), (20000000000i64, "353130")] { assert_eq!(digits(b"12345678901234567890", seconds / 30), code); }
    }
    #[test]
    fn a_clock_may_be_half_a_minute_wrong() { let (k, t) = (b"12345678901234567890", 1_800_000_000_000i64); for d in -1..=1 { assert_eq!(step_of(k, &digits(k, t / 30_000 + d), t), Some(t / 30_000 + d)); } assert_eq!(step_of(k, &digits(k, t / 30_000 + 3), t), None); }
    #[test]
    fn keys_are_written_as_phones_read_them() { assert_eq!(base32(b"12345678901234567890"), "GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ"); assert_eq!(base32(b"fo"), "MZXQ"); }
    #[test]
    fn spare_codes_forgive_how_they_are_typed() { let c = spare(); assert_eq!(c.len(), 10); assert_eq!(plain(&format!(" {} ", c[0].to_uppercase())), plain(&c[0])); assert_eq!(plain(&c[0]).len(), 10); }
}
