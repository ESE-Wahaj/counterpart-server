//! Emails this server writes itself: invitations, and news about licences. Emails about signing in come from Supabase.
//! Optional: without RESEND_KEY nothing is sent, and people copy links instead.
use crate::base::*;
use serde_json::json;
use std::{sync::LazyLock, time::Duration};

struct Post { key: String, from: String, api: String }
static POST: LazyLock<Option<Post>> = LazyLock::new(|| {
    let get = |n: &str| std::env::var(n).ok().filter(|v| !v.trim().is_empty()).map(|v| v.trim().to_string());
    Some(Post { key: get("RESEND_KEY")?, from: get("MAIL_FROM")?, api: get("MAIL_API").unwrap_or("https://api.resend.com".into()) })
});
pub fn on() -> bool { POST.is_some() }
/// Who hears about new orders.
pub fn orders() -> Option<String> { std::env::var("MAIL_ORDERS").ok().filter(|v| v.contains('@')) }
fn safe(s: &str) -> String { s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;") }
/// A name that somebody chose, inside an email that we send. Mail programs turn addresses into links, so a name must not look like one.
pub fn named(s: &str) -> String { let t: String = s.chars().filter(|c| !c.is_control()).take(60).collect(); if t.contains("://") || t.contains('@') || t.to_lowercase().contains("www.") || t.split_whitespace().any(|w| w.trim_matches('.').contains('.')) { "Someone".into() } else { t } }

pub struct Letter { pub to: String, pub subject: String, pub title: String, pub lines: Vec<String>, pub button: Option<(String, String)>, pub small: String }
fn html(l: &Letter) -> String {
    let p = l.lines.iter().map(|x| format!("<p style=\"margin:0 0 14px;font-size:16px;line-height:1.6;color:#333c47\">{}</p>", safe(x))).collect::<String>();
    let b = l.button.as_ref().map(|(t, u)| format!("<p style=\"margin:26px 0\"><a href=\"{0}\" style=\"display:inline-block;padding:13px 24px;border-radius:10px;background:#ffc94d;color:#14181d;font-weight:700;font-size:16px;text-decoration:none\">{1}</a></p><p style=\"margin:0 0 14px;font-size:13px;line-height:1.5;color:#66717e\">Or open this address:<br><a href=\"{0}\" style=\"color:#1f6f94;word-break:break-all\">{0}</a></p>", safe(u), safe(t))).unwrap_or_default();
    format!("<!doctype html><html lang=\"en\"><body style=\"margin:0;padding:32px 12px;background:#eef1f5;font-family:-apple-system,'Segoe UI',Roboto,Arial,sans-serif\"><table role=\"presentation\" align=\"center\" width=\"100%\" style=\"max-width:560px;margin:0 auto;border-collapse:separate;background:#ffffff;border-radius:16px;overflow:hidden\"><tr><td style=\"padding:22px 32px;background:#0a0d12\"><img src=\"https://counter-part.org/about/icon-192.png\" width=\"32\" height=\"32\" alt=\"\" style=\"vertical-align:middle;border-radius:7px\"><span style=\"margin-left:12px;vertical-align:middle;color:#eef2f7;font-size:18px;font-weight:700\">Counterpart</span></td></tr><tr><td style=\"padding:32px\"><h1 style=\"margin:0 0 18px;font-size:24px;line-height:1.25;color:#14181d\">{}</h1>{p}{b}<p style=\"margin:24px 0 0;padding-top:18px;border-top:1px solid #e4e8ed;font-size:13px;line-height:1.5;color:#66717e\">{}</p></td></tr></table></body></html>", safe(&l.title), safe(&l.small))
}
fn plain(l: &Letter) -> String { format!("{}\n\n{}{}\n\n{}\n", l.title, l.lines.join("\n\n"), l.button.as_ref().map(|(t, u)| format!("\n\n{t}: {u}")).unwrap_or_default(), l.small) }
/// Sends in the background. Whether it arrived is never a reason to refuse what the person did.
pub fn send(app: &App, l: Letter) -> bool {
    let Some(p) = &*POST else { return false };
    // The free plan sends 100 a day, and emails about signing in come first.
    if app.limit("mail".into(), 60.0, 60.0 / 1440.0).is_err() { tracing::warn!("No more emails today."); return false; }
    let body = json!({ "from": p.from, "to": [l.to], "subject": l.subject.chars().filter(|c| !c.is_control()).collect::<String>(), "html": html(&l), "text": plain(&l) });
    let r = app.http.post(format!("{}/emails", p.api)).bearer_auth(&p.key).timeout(Duration::from_secs(20)).json(&body);
    tokio::spawn(async move { match r.send().await { Ok(r) if r.status().is_success() => {} Ok(r) => tracing::error!(code = r.status().as_u16(), "an email was refused"), Err(e) => tracing::error!(error = %e.without_url(), "an email was not sent") } });
    true
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_name_cannot_smuggle_a_link() { for bad in ["Win at evil.example", "https://evil.example", "www.evil", "a@b.c"] { assert_eq!(named(bad), "Someone"); } assert_eq!(named("Sara Khan"), "Sara Khan"); assert_eq!(named("J. Smith"), "J. Smith"); }
    #[test]
    fn what_people_wrote_stays_text() { let l = Letter { to: "a".into(), subject: "s".into(), title: "<b>".into(), lines: vec!["\"><script>".into()], button: Some(("Go".into(), "https://x/?a=1&b=\"".into())), small: "".into() }; let h = html(&l); assert!(!h.contains("<script>") && !h.contains("<b>") && h.contains("a=1&amp;b=&quot;")); }
}
