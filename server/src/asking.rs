//! Tells a note from a request. Agents like to write "Sara, please add refunds" into a note, where nobody is asked for anything.
use crate::{base::*, mcp, requests};
use axum::{Json, extract::{Path, State}};
use serde_json::{Value, json};
use regex::{Regex, escape};
use std::sync::LazyLock;

/// Somebody who can be asked.
pub struct Mate { pub id: String, pub name: String, pub area: String, pub robot: bool, pub email: String }
pub async fn mates(db: impl sqlx::PgExecutor<'_>, p: &str, me: &str) -> Result<Vec<Mate>, Fail> {
    let v: Vec<(String, String, String, bool, String)> = sqlx::query_as("SELECT u.id, u.name, m.area, u.robot, u.email FROM project_members m JOIN users u ON u.id = m.user_id WHERE m.project_id = $1 AND m.user_id <> $2 AND m.role <> 'read' ORDER BY m.joined").bind(p).bind(me).fetch_all(db).await?;
    Ok(v.into_iter().map(|(id, name, area, robot, email)| Mate { id, name, area, robot, email }).collect())
}
const NOBODY: [&str; 12] = ["anyone", "anybody", "someone", "somebody", "everyone", "everybody", "all", "team", "teammate", "teammates", "the team", "my team"];
/// Whom somebody means by "Sara", "sara@work.com", "@Sara" or "the backend team". Nothing for anybody at all; what is most exact wins.
pub fn whom<'a>(people: &'a [Mate], said: &str) -> Option<Vec<&'a Mate>> {
    let t = said.trim().trim_start_matches('@').trim().to_lowercase();
    if t.is_empty() || NOBODY.contains(&t.as_str()) { return None; }
    let bare = |s: &str| s.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| !["", "the", "our", "a", "team", "side", "developer", "developers", "dev", "devs", "engineer", "guy", "person", "s", "app"].contains(w)).collect::<Vec<_>>().join(" ");
    let (first, area) = (|m: &Mate| m.name.to_lowercase().split_whitespace().next().unwrap_or("").to_string(), bare(&t));
    let tries: [&dyn Fn(&Mate) -> bool; 6] = [&|m| m.id == said.trim(), &|m| m.name.to_lowercase() == t, &|m| !m.robot && m.email.to_lowercase() == t, &|m| first(m) == t, &|m| !area.is_empty() && bare(&m.area) == area,
        &|m| !area.is_empty() && area.len() > 1 && format!(" {} ", bare(&m.area)).contains(&format!(" {area} "))];
    Some(tries.into_iter().map(|f| people.iter().filter(|m| f(m)).collect::<Vec<_>>()).find(|v| !v.is_empty()).unwrap_or_default())
}

/// Names that are also everyday words count only with their capital letter.
const WORDS: [&str; 22] = ["will", "may", "mark", "grace", "hope", "joy", "rose", "art", "bill", "max", "sky", "summer", "dawn", "faith", "dean", "drew", "chase", "pat", "sue", "rob", "frank", "jack"];
static CODE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?s)```.*?(?:```|$)|`[^`\n]*`|(?m:^\s*>.*$)").unwrap());
static HEAD: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)^\W*(?:(?:new|open|urgent|feature|change|team|backend|frontend)\s+)*(?:request|ask|to-?do|ticket|action needed|action required)(?:\s*:|\s+[-–—]\s)").unwrap());
static POLITE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)^\W*(?:please|pls|plz|kindly)\b").unwrap());
/// Reads notes of one project. Its rules know the people there, so it is made once and used for many notes.
struct Reader { to: Regex, title: [Regex; 2], wish: [Regex; 3], note_title: [Regex; 2], note_body: [Regex; 3] }
impl Reader {
    fn new(people: &[Mate]) -> Option<Reader> {
        let names = people.iter().filter(|m| !m.robot).flat_map(|m| [m.name.as_str(), m.name.split_whitespace().next().unwrap_or("")]).filter(|n| n.chars().count() > 1).flat_map(|n| { let mut v = vec![format!("(?-i:{})", escape(n))]; if !WORDS.contains(&n.to_lowercase().as_str()) { v.push(escape(n)); } v });
        let areas = people.iter().map(|m| m.area.trim()).filter(|a| !a.is_empty() && a.len() < 50).map(|a| format!("(?:the |our )?{}(?: (?:team|side|developers?|devs?))?", escape(a)));
        let team = r"(?:the |our |another |other )?(?:back-?end|front-?end|full-?stack|mobile|web|ios|android|api|design|devops|infra(?:structure)?|qa|server|database|platform|data|security)(?: (?:team|side|developers?|devs?|engineers?|guys|folks))|(?:the |our )?(?:back-?end|front-?end|devops)|(?:the |our |another |other |a |my )(?:team|teammates?|colleagues?)";
        let who = format!("(?P<who>{})", names.chain(areas).chain([team.to_string()]).collect::<Vec<_>>().join("|"));
        let r = |rule: &str| Regex::new(&rule.replace("WHO", &who).replace("POLITE", r"(?:please|pls|plz|kindly|can you|could you|would you|will you)")).ok();
        Some(Reader {
            to: r(r"(?i)\b(?:to|for|from)\s+@?WHO\b")?,
            title: [r(r"(?i)^\W*(?:\w+ )?requests? (?:for|to|from)\s+@?WHO\b")?, r(r"(?i)^\W*(?:ask|asking|tell)\s+@?WHO\b")?],
            // Somebody is asked in so many words.
            wish: [r(r"(?i)\b(?:needs?|wants?|would like|asking|requesting|requests|asks)\s+@?WHO\s+to\b")?, r(r"(?i)\b(?:please |should |must |need to |needs to )(?:ask|tell)\s+@?WHO\b")?, r(r"(?im)^\W*(?:action needed|action required|requested action|what (?:we|i) need)(?: (?:from|by))?(?: @?WHO\b)?[^\n]*:")?],
            note_title: [r(r"(?i)^\W*@?WHO\b\W{0,3}(?:please|pls|needs? to|has to|have to|to (?:add|build|fix|make|change|create|provide|expose|send|implement|update|check))\b")?, r(r"(?i)\b(?:needed|required|wanted|need|needs|missing)\b.{0,60}\bfrom\s+@?WHO\b")?],
            note_body: [r(r"(?i)(?:^|[^\w])@?WHO\b[^.!?\n]{0,80}\bPOLITE\b")?, r(r"(?i)\bPOLITE\b[^.!?\n]{0,80}\b@?WHO\b")?, r(r"(?i)\b(?:is |are )?(?:needed|requested|required) from\s+@?WHO\b")?],
        })
    }
    /// Whom the text asks, in its own words, or an empty text if it names nobody. Nothing when it asks nothing. A decision or a handoff speaks about people more freely than a note.
    fn asks(&self, title: &str, body: &str, kind: &str) -> Option<String> {
        let (t, b) = (CODE.replace_all(title, " ").to_string(), CODE.replace_all(body, " ").chars().take(20_000).collect::<String>());
        let find = |r: &Regex, t: &str| r.captures(t).map(|c| c.name("who").map_or(String::new(), |m| m.as_str().to_string()));
        if HEAD.is_match(&t) && !t.to_lowercase().contains("response") { return Some(find(&self.to, &t).unwrap_or_default()); }
        if let Some(w) = self.title.iter().find_map(|r| find(r, &t)) { return Some(w); }
        if POLITE.is_match(&t) { return Some(String::new()); }
        if let Some(w) = self.wish.iter().find_map(|r| find(r, &t).or_else(|| find(r, &b))) { return Some(w); }
        if kind != "note" { return None; }
        self.note_title.iter().find_map(|r| find(r, &t)).or_else(|| self.note_body.iter().find_map(|r| find(r, &b)))
    }
}
/// The answer an agent gets instead of a saved note. Nothing if it may be saved. `title` is empty when the note exists already.
pub async fn instead(app: &App, who: &Caller, p: &str, title: &str, body: &str, kind: &str) -> Result<Option<String>, Fail> {
    if who.person || who.machine() || !mcp::can_ask(app, who, p).await? { return Ok(None); }
    let people = mates(&app.db, p, &who.user).await?;
    let Some(said) = Reader::new(&people).and_then(|r| r.asks(title, body, kind)) else { return Ok(None) };
    let to = match whom(&people, &said).as_deref() { Some([one]) => format!(", and to \"{}\"", one.name), _ => String::new() };
    let title = requests::short(title);
    Ok(Some(format!("Not saved. This asks somebody for something, and nobody is asked by a note. Make it a request now: call ask_teammate with {}need set to this text{to}. It then stands on the Requests page, and the person is told. If it asks nobody and only records what is known, call write_note again with asks_nobody set to true.", if title.is_empty() { String::new() } else { format!("title \"{title}\", ") })))
}

/// Notes that agents wrote, that ask somebody for something, and that no request came from yet. With `one` only that note.
pub async fn lost(app: &App, p: &str, one: Option<i32>) -> Result<Vec<Value>, Fail> {
    let notes: Vec<(i32, String, String, String, String, i64)> = sqlx::query_as("SELECT n.number, n.title, n.body, n.kind, n.author, n.created FROM notes n WHERE n.project_id = $1 AND n.app IS NOT NULL AND n.state = 'accepted' AND NOT n.pinned AND ($2::int IS NULL OR n.number = $2) AND n.created > now_ms() - 120 * 86400000::bigint AND NOT EXISTS (SELECT 1 FROM requests r WHERE r.project_id = $1 AND (strpos(r.need, '[[' || n.title || ']]') > 0 OR lower(r.title) = lower(n.title))) ORDER BY n.created DESC LIMIT 300").bind(p).bind(one).fetch_all(&app.db).await?;
    if notes.is_empty() { return Ok(vec![]); }
    let people = mates(&app.db, p, "").await?;
    let Some(reader) = Reader::new(&people) else { return Ok(vec![]) };
    Ok(notes.iter().filter_map(|(n, title, body, kind, author, at)| { let said = reader.asks(title, body, kind)?; let to = whom(&people, &said).and_then(|v| match v[..] { [one] if &one.id != author => Some(one), _ => None }); Some(json!({ "number": n, "title": title, "created": at, "author": people.iter().find(|m| &m.id == author).map(|m| &m.name), "to": to.map(|m| &m.id), "toName": to.map(|m| &m.name) })) }).collect())
}
pub async fn list(State(app): St, who: Caller, Path(p): Path<String>) -> Out {
    enter(&app, &who, &p, Role::Read, "notes").await?;
    Ok(Json(json!(lost(&app, &p, None).await?)))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn asks(t: &str, b: &str, k: &str, p: &[Mate]) -> Option<String> { Reader::new(p).unwrap().asks(t, b, k) }
    fn people() -> Vec<Mate> { [("1", "Sara Khan", "web"), ("2", "Will Stone", "the mobile app"), ("3", "Omar", "Backend API"), ("4", "Omar Ali", "payments")].into_iter().map(|(i, n, a)| Mate { id: i.into(), name: n.into(), area: a.into(), robot: false, email: format!("{i}@x.y") }).collect() }
    #[test]
    fn a_wish_is_seen() {
        let p = people();
        for (t, b) in [("Request: refund endpoint", "POST /refunds"), ("Feature request - dark mode", "x"), ("Backend request: add paging", "x"), ("Request for backend team", "x"), ("Request to Sara", "x"), ("Please add paging", "x"), ("Ask Sara for the logo", "x"), ("Backend needs to add refunds", "x"), ("Sara to fix the login", "x"), ("Refund endpoint needed from backend", "x"), ("TODO: paging", "x"), ("sara please look", "x"),
            ("Refunds", "Hi Sara, could you add POST /refunds?"), ("Refunds", "We need the backend team to add POST /refunds."), ("Refunds", "@Omar please add it"), ("Refunds", "Can you add this for the mobile app, Will?"), ("Refunds", "The user wants Sara to build it."), ("Refunds", "## Action needed\n\nAction needed from Sara: add it"), ("Refunds", "A new route is needed from the backend team."), ("Refunds", "Please ask Omar about it.")] { assert!(asks(t, b, "note", &p).is_some(), "{t} | {b}"); }
        for (t, b) in [("Request: refund endpoint", ""), ("Ask Sara about refunds", ""), ("Refunds", "The user needs Sara to build it.")] { for k in ["decision", "handoff"] { assert!(asks(t, b, k, &p).is_some(), "{k} {t}"); } }
    }
    #[test]
    fn knowledge_is_left_alone() {
        let p = people();
        for (t, b) in [("Request lifecycle", "A request is approved, built and shared."), ("Request: response pairs", "x"), ("Requests are limited", "100 a minute"), ("How login works", "Request:\n\nPOST /login\n\nResponse: 200"), ("Login request headers", "Send a token."), ("Orders", "Orders are never deleted. Please note that prices are in cents."), ("Backend rules", "The backend must check every price."), ("Errors", "The app shows \"Please try again\" when the network is gone."), ("Payments", "Sara built this in May. It will stop working when the key ends."), ("Retry", "This will, please note, retry three times."),
            ("Copy", "```\nSara, please add refunds\n```"), ("Copy", "> Sara, please add refunds"), ("Ticket sales", "How tickets are sold"), ("Who does what", "Sara does the web, Omar the backend API."), ("Form texts", "`Backend team, can you help?` is the placeholder."), ("", "")] { assert!(asks(t, b, "note", &p).is_none(), "{t} | {b}: {:?}", asks(t, b, "note", &p)); }
        for (t, b) in [("Prices in cents", "The backend team, please remember, sends cents."), ("Backend needs to check prices", "Every price is checked.")] { for k in ["decision", "handoff"] { assert!(asks(t, b, k, &p).is_none(), "{k} {t}"); } }
        assert!(asks("Orders", "x", "note", &[]).is_none()); assert!(asks("Request: x", "x", "note", &[]).is_some());
    }
    #[test]
    fn people_are_found_as_they_are_called() {
        let p = people(); let id = |t: &str| whom(&p, t).map(|v| v.iter().map(|m| m.id.as_str()).collect::<Vec<_>>().join(","));
        for (t, want) in [("Sara", "1"), ("@sara", "1"), ("SARA KHAN", "1"), ("1", "1"), ("2@x.y", "2"), ("mobile", "2"), ("the mobile team", "2"), ("Omar", "3"), ("omar ali", "4"), ("backend", "3"), ("the backend API team", "3"), ("payments", "4"), ("Web developer", "1"), ("Bob", ""), ("the", ""), ("api", "3")] { assert_eq!(id(t).as_deref(), Some(want), "{t}"); }
        for t in ["", " ", "anyone", "the team", "@all"] { assert_eq!(id(t), None, "{t}"); }
        let two = vec![Mate { id: "a".into(), name: "Ali Raza".into(), area: "web".into(), robot: false, email: String::new() }, Mate { id: "b".into(), name: "Ali Shah".into(), area: "web".into(), robot: false, email: String::new() }];
        assert_eq!(whom(&two, "Ali").unwrap().len(), 2); assert_eq!(whom(&two, "web").unwrap().len(), 2);
    }
}
