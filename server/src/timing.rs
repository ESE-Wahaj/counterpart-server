//! Times that people set: when a planned test run starts, and when nothing may be released.
use crate::{base::*, rows};
use axum::http::StatusCode;
use serde_json::{Value, json};

fn bad<T>(m: impl Into<String>) -> Result<T, Fail> { Err(Fail(StatusCode::BAD_REQUEST, m.into())) }
/// One field of a cron line as the numbers it allows, such as */15, 1-5 or 0,30.
fn field(t: &str, low: i32, high: i32) -> Option<Vec<i32>> {
    let mut out = vec![];
    for part in t.split(',') {
        let (span, step) = match part.split_once('/') { Some((a, b)) => (a, b.parse::<i32>().ok().filter(|s| *s > 0)?), None => (part, 1) };
        let (a, b) = if span == "*" { (low, high) } else if let Some((a, b)) = span.split_once('-') { (a.parse().ok()?, b.parse().ok()?) } else { let n: i32 = span.parse().ok()?; (n, if part.contains('/') { high } else { n }) };
        if a < low || b > high || a > b { return None; }
        out.extend((a..=b).step_by(step as usize));
    }
    out.sort_unstable(); out.dedup();
    Some(out)
}
#[derive(Debug)]
pub struct Cron { minute: Vec<i32>, hour: Vec<i32>, day: Vec<i32>, month: Vec<i32>, week: Vec<i32>, any_day: bool, any_week: bool }
pub fn cron(t: &str) -> Result<Cron, Fail> {
    let f: Vec<&str> = t.split_whitespace().collect();
    let read = || { let [mi, h, d, mo, w] = f[..] else { return None }; let mut week = field(w, 0, 7)?; if week.contains(&7) { week.retain(|n| *n != 7); if !week.contains(&0) { week.insert(0, 0); } } Some(Cron { minute: field(mi, 0, 59)?, hour: field(h, 0, 23)?, day: field(d, 1, 31)?, month: field(mo, 1, 12)?, week, any_day: d.starts_with('*'), any_week: w.starts_with('*') }) };
    let Some(c) = read() else { return bad("Give the time as five fields: minute, hour, day of the month, month and day of the week, such as 0 2 * * * for every night at two.") };
    if c.minute.len() > 4 { return bad("A planned run can start at most four times an hour."); }
    Ok(c)
}
pub async fn zone(db: &sqlx::PgPool, tz: &str) -> Result<String, Fail> {
    let tz = if tz.is_empty() { "UTC" } else { tz };
    if sqlx::query_scalar::<_, bool>("SELECT EXISTS (SELECT 1 FROM pg_timezone_names WHERE name = $1)").bind(tz).fetch_one(db).await? { Ok(tz.into()) } else { bad("Give the time zone by its name, such as Europe/Berlin.") }
}
/// The next moment this fits, on the clock of that place. Postgres knows the time zones, so summer time is right.
pub async fn next(db: &sqlx::PgPool, c: &Cron, tz: &str) -> Result<Option<i64>, Fail> {
    // As with every cron: if both days are given, either is enough.
    for days in [2, 40, 400] {
        let at: Option<i64> = sqlx::query_scalar("SELECT (extract(epoch FROM t) * 1000)::bigint FROM generate_series(date_trunc('minute', now()) + interval '1 minute', now() + $1 * interval '1 day', interval '1 minute') t, LATERAL (SELECT t AT TIME ZONE $2 l) x WHERE extract(minute FROM l)::int = ANY($3) AND extract(hour FROM l)::int = ANY($4) AND extract(month FROM l)::int = ANY($5) AND CASE WHEN $8 OR $9 THEN extract(day FROM l)::int = ANY($6) AND extract(dow FROM l)::int = ANY($7) ELSE extract(day FROM l)::int = ANY($6) OR extract(dow FROM l)::int = ANY($7) END ORDER BY t LIMIT 1")
            .bind(days).bind(tz).bind(&c.minute).bind(&c.hour).bind(&c.month).bind(&c.day).bind(&c.week).bind(c.any_day).bind(c.any_week).fetch_optional(db).await?;
        if at.is_some() { return Ok(at); }
    }
    Ok(None)
}

// ---- times when nothing may be released ----
fn clock(t: &str) -> Option<i32> { let (h, m) = t.split_once(':')?; let (h, m): (i32, i32) = (h.parse().ok()?, m.parse().ok()?); ((0..24).contains(&h) && (0..60).contains(&m)).then_some(h * 60 + m) }
/// Checks what a person wrote. days: 1 is Monday, 7 is Sunday. None means every day.
pub async fn freezes(db: &sqlx::PgPool, j: &Value) -> Result<Value, Fail> {
    let Some(all) = j.as_array() else { return bad("freezes is a list.") };
    if all.len() > 20 { return bad("Keep at most 20 of these times."); }
    let mut out = vec![];
    for f in all {
        let (place, from, to) = (text(f, "place", 60).to_lowercase(), text(f, "from", 5), text(f, "to", 5));
        if place.is_empty() { return bad("Say which place it is about, such as production."); }
        let (Some(a), Some(b)) = (clock(&from), clock(&to)) else { return bad("Give both times as 19:00.") };
        if a == b { return bad("The two times are the same."); }
        let mut days: Vec<i64> = f["days"].as_array().into_iter().flatten().filter_map(|d| d.as_i64()).filter(|d| (1..=7).contains(d)).collect(); days.sort_unstable(); days.dedup();
        out.push(json!({ "place": place, "days": days, "from": from, "to": to, "tz": zone(db, &text(f, "tz", 60)).await?, "why": text(f, "why", 200) }));
    }
    Ok(json!(out))
}
/// Whether now, on that clock, lies inside. One that goes past midnight belongs to the day it began.
fn inside(f: &Value, day: i64, minute: i32) -> bool {
    let (Some(a), Some(b)) = (f["from"].as_str().and_then(clock), f["to"].as_str().and_then(clock)) else { return false };
    let on = |d: i64| f["days"].as_array().is_none_or(|x| x.is_empty() || x.iter().any(|x| x.as_i64() == Some(d)));
    if a < b { on(day) && minute >= a && minute < b } else { (on(day) && minute >= a) || (on((day + 5) % 7 + 1) && minute < b) }
}
/// What is frozen right now, and until when.
pub async fn frozen(db: &sqlx::PgPool, p: &str) -> Result<Vec<Value>, Fail> {
    let all = rows!(db, "SELECT f || jsonb_build_object('day', extract(isodow FROM l)::int, 'minute', (extract(hour FROM l) * 60 + extract(minute FROM l))::int) FROM projects p, jsonb_array_elements(p.freezes) f, LATERAL (SELECT now() AT TIME ZONE (f->>'tz') l) x WHERE p.id = $1", p);
    Ok(all.into_iter().filter(|f| inside(f, f["day"].as_i64().unwrap_or(0), f["minute"].as_i64().unwrap_or(0) as i32)).map(|f| {
        let mut v = json!({ "place": f["place"], "until": format!("{} ({})", f["to"].as_str().unwrap_or(""), f["tz"].as_str().unwrap_or("")), "say": format!("{} is frozen until {}. Release nothing there.", f["place"].as_str().unwrap_or(""), f["to"].as_str().unwrap_or("")) });
        if f["why"].as_str().is_some_and(|w| !w.is_empty()) { v["why"] = f["why"].clone(); }
        v
    }).collect())
}
/// Whether these words tell somebody to release to that place. Agents also say it with a field of its own.
pub fn releases(words: &str, place: &str) -> bool {
    let w: Vec<String> = words.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(str::to_string).collect();
    let verb = |x: &str| ["deploy", "deploys", "release", "releases", "publish", "rollout", "ship", "promote"].contains(&x);
    // Close together and in this order, so that "find the release notes of the production build" is not one.
    w.iter().enumerate().any(|(i, x)| verb(x) && w[i + 1..].iter().take(6).any(|y| y == place || (place == "production" && y == "prod")))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cron_lines_are_read_or_refused() {
        let c = cron("0,30 2-4 * * 1-5").unwrap();
        assert_eq!((c.minute, c.hour, c.week, c.any_day, c.any_week), (vec![0, 30], vec![2, 3, 4], vec![1, 2, 3, 4, 5], true, false));
        assert_eq!(cron("0 */6 * * 7").unwrap().hour, [0, 6, 12, 18]); assert_eq!(cron("0 0 * * 7").unwrap().week, [0]);
        for b in ["", "0 2 * *", "60 2 * * *", "0 24 * * *", "a 2 * * *", "0 2 0 * *", "5-1 2 * * *", "*/0 2 * * *", "* * * * *", "0 2 * * * *"] { assert!(cron(b).is_err(), "{b}"); }
    }
    #[test]
    fn a_freeze_can_go_past_midnight() {
        let day = json!({ "from": "19:00", "to": "23:00", "days": [5] }); assert!(inside(&day, 5, 19 * 60) && !inside(&day, 5, 23 * 60) && !inside(&day, 4, 20 * 60));
        let night = json!({ "from": "22:00", "to": "06:00", "days": [7] }); assert!(inside(&night, 7, 23 * 60) && inside(&night, 1, 60) && !inside(&night, 7, 60) && !inside(&night, 1, 23 * 60));
    }
    #[test]
    fn telling_someone_to_release_is_noticed() {
        assert!(releases("Deploy the API to production", "production") && releases("release 1.4 to prod now", "production") && releases("ship it to staging", "staging"));
        assert!(!releases("Fix the production error in deploy.ts", "production") && !releases("Deploy to staging", "production"));
    }
}
