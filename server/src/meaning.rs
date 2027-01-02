//! Search by meaning, worked out on this server alone: no outside service, no downloaded model, nothing extra to back up.
//!
//! Every text is cut into passages, and every passage becomes 256 small numbers. Texts about the same thing get numbers that point the same way.
//! Where the numbers of a word come from:
//!   1. the word itself, spread over the numbers by a hash, so it always gets the same ones,
//!   2. its groups of three letters, so a typing mistake or another ending lands close by,
//!   3. the ideas it belongs to, from a small list of words that mean the same in software work,
//!   4. the company it keeps in this project. Words that stand together often move towards each other, so a team's own names get a meaning too.
//! A question is compared with every passage. The result is mixed with BM25, which ranks exact words, and with how much of the question a passage covers.
use crate::analyze;
use std::{collections::{HashMap, HashSet}, sync::LazyLock};

const DIM: usize = 256;
type Vector = [f32; DIM];

/// Words that mean nearly the same where people build software. `analyze` has the ones that code search uses as well.
const IDEAS: &str = "
invite invitation onboard join colleague teammate coworker member people person somebody everybody team
remove kick throw expel ban suspend pause block disable deactivate
forget forgot forgotten remember lost recover reset
allow permit permission role right access may restrict limit forbid
connect link plug attach hook integrate pair setup
program application app software tool client desktop
computer machine pc laptop device server host vm hardware
endpoint route api rest url path address http
sync synchronise synchronize synchronising mirror share exchange
request ask need want demand wish
state status pending waiting progress phase stage mean meaning
restore recover rollback revert undo back return previous
crash fail failure break broken broke error exception fault problem bug incident
upgrade update version release newer new latest
visible see view read look show privacy private public
conversation chat talk message history transcript dialogue
terminal command cli shell console prompt
configure configuration config setting option preference environment variable
different difference compare comparison competitor alternative versus
small tiny little minimal low
container docker image compose kubernetes
install installation setup download installer
store keep save disk folder file location where
repository repo git github code source branch
pull merge review change diff commit
split divide part piece step smaller plan break
grow growing scale scaling load handle several more many copies replica
fast speed slow performance quick latency measured time
price cost pay payment money fee licence license subscription buy much charge
modify change edit alter adapt fork
expire end run out renewal over
maximum minimum size limit most big large number
weakness risk danger dangerous unsafe unproven problem safe safety secure security
map overview graph visual picture diagram relate relation line connection
decide decision choose chose choice reason why
stale outdated old obsolete date fresh
export download backup vault copy everything
import bring load read
record log report register write note
live production deploy deployment ship running site
promise guarantee contract sure never always must
start begin started quick first minute tutorial guide introduction
automatic automatically itself own alone autonomous unattended night
approve approval accept agree confirm consent
secret key password credential token leak leaked exposed
administrator admin owner operator manager
mail email message send notify letter
login signin account identity google sso authenticate
test check verify nightly suite qa quality
quiet silent report missing heard gone unreachable
arrive receive get come incoming nothing
conflict same both together collision clash simultaneous
own self hosted host yourself
documentation docs doc manual page guide
agent ai assistant model robot claude codex cursor
question answer unanswered faq
design colour color style theme look brand
customer user visitor client buyer
order cart checkout purchase basket
list table sheet spreadsheet row column record
search find query lookup discover
picture photo image avatar upload attachment
schedule date calendar deadline day time week
";

/// The word without its ending. Rough on purpose: both sides go through it, so only sameness counts.
pub fn stem(w: &str) -> String {
    if w.len() < 5 || !w.is_ascii() { return w.to_string(); }
    // In software these two only look like relatives.
    if w.starts_with("production") { return "production".into(); }
    let mut s = w;
    for (end, keep) in [("ations", 3), ("ation", 3), ("ition", 3), ("ising", 3), ("izing", 3), ("ments", 3), ("ment", 3), ("ness", 3), ("ings", 3), ("ing", 3), ("edly", 3), ("ally", 4), ("ers", 3), ("ies", 3), ("ied", 3), ("ion", 4), ("ed", 3), ("er", 4), ("ly", 3), ("es", 4), ("e", 3), ("s", 3)] {
        if let Some(b) = s.strip_suffix(end) { if b.len() >= keep && b.bytes().any(|c| b"aeiouy".contains(&c)) { s = b; break; } }
    }
    let b = s.as_bytes(); let n = b.len();
    // running, runner and run; stopped and stop
    if s != w && n > 3 && b[n - 1] == b[n - 2] && !b"lsz".contains(&b[n - 1]) { s = &s[..n - 1]; }
    s.trim_end_matches('e').to_string()
}
/// The words of a text that carry meaning, in order.
pub fn terms(text: &str) -> Vec<String> { analyze::tokens(text).into_iter().filter(|w| !analyze::only_asks(w)).map(|w| stem(&w)).collect() }

fn hash(s: &str, seed: u64) -> u64 { let mut h = 0xcbf2_9ce4_8422_2325u64 ^ seed.wrapping_mul(0x9e37_79b9_7f4a_7c15); for b in s.bytes() { h = (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3); } h ^= h >> 32; h = h.wrapping_mul(0xd6e8_feb8_6659_fd93); h ^ (h >> 32) }
/// Eight of the 256 numbers, each plus or minus. Two different names almost never share many.
fn mark(v: &mut Vector, name: &str, seed: u64, weight: f32) { let (a, b) = (hash(name, seed), hash(name, seed + 7)); for i in 0..8 { let at = (a >> (i * 8)) as usize % DIM; v[at] += if b >> i & 1 == 1 { weight } else { -weight }; } }
fn unit(v: &mut Vector) -> bool { let n = v.iter().map(|x| x * x).sum::<f32>().sqrt(); if n < 1e-6 { return false; } v.iter_mut().for_each(|x| *x /= n); true }
fn add(to: &mut Vector, from: &Vector, by: f32) { for (a, b) in to.iter_mut().zip(from) { *a += b * by; } }

/// Which ideas a word belongs to.
static BELONGS: LazyLock<HashMap<String, Vec<u32>>> = LazyLock::new(|| {
    let mut m: HashMap<String, Vec<u32>> = HashMap::new();
    let own = IDEAS.lines().filter(|l| !l.trim().is_empty()).map(|l| l.split_whitespace().collect::<Vec<_>>());
    for (i, g) in own.chain(analyze::groups().map(<[&str]>::to_vec)).enumerate() { for w in g { let e = m.entry(stem(w)).or_default(); if !e.contains(&(i as u32)) { e.push(i as u32); } } }
    m
});
fn ideas(w: &str) -> &'static [u32] { BELONGS.get(w).map_or(&[], Vec::as_slice) }
/// What a word means before anything was read: itself, its letters and its ideas.
fn seed_of(w: &str) -> Vector {
    let mut v = [0.0; DIM]; mark(&mut v, w, 1, 1.0);
    let c: Vec<char> = format!("<{w}>").chars().collect();
    if c.len() > 4 { let n = (c.len() - 2) as f32; for t in c.windows(3) { mark(&mut v, &t.iter().collect::<String>(), 2, 0.75 / n.sqrt()); } }
    let own = ideas(w); for i in own { mark(&mut v, &i.to_string(), 3, 1.5 / (own.len() as f32).sqrt()); }
    unit(&mut v); v
}

/// How much counts: how many words of the question are covered, exact words (BM25), meaning, words in the title, and a second passage that answers too.
/// Chosen on one half of tests/questions.txt. The other half only says how good it is.
const MIX: [f32; 5] = [0.1, 0.2, 1.0, 0.2, 0.4];
/// Below this there is no answer. Saying nothing is better than something wrong.
const LEAST: f32 = 0.27;

/// Something to be found: a note, a request, a file, a piece of code.
#[derive(Clone, Default)]
pub struct Doc { pub id: String, pub kind: String, pub title: String, pub text: String, pub line: i32, pub state: String, /* Code is one passage. Its lines that start with # are no headings. */ pub whole: bool }
struct Piece { doc: u32, head: String, text: String, words: u32, line: i32 }
pub struct Index { pub docs: Vec<Doc>, pieces: Vec<Piece>, vectors: Vec<i8>, held: HashMap<String, Vec<(u32, u8)>>, titles: Vec<HashSet<String>>, mean: Vec<(Vector, f32)>, at: HashMap<String, u32>, known: Vec<String>, average: f32 }
#[derive(Debug, Clone)]
pub struct Hit { pub doc: usize, pub score: f32, pub head: String, pub passage: String, pub line: i32, /* The second best passage of the same document, if it answers too. */ pub more: Option<(String, String)> }

/// Cuts Markdown at its headings, and long parts at paragraphs. Each passage keeps the headings above it.
fn cut(text: &str, first: i32) -> Vec<(String, String, i32)> {
    let (mut out, mut heads, mut now, mut from, mut fence) = (vec![], Vec::<(usize, String)>::new(), String::new(), first, false);
    let trail = |h: &[(usize, String)]| h.iter().map(|x| x.1.as_str()).collect::<Vec<_>>().join(" > ");
    for (i, l) in text.lines().enumerate() {
        let line = first + i as i32;
        if l.trim_start().starts_with("```") { fence = !fence; }
        let level = l.bytes().take_while(|b| *b == b'#').count();
        let head = !fence && (1..=6).contains(&level) && l.as_bytes().get(level) == Some(&b' ');
        if (head || (now.len() > 700 && l.trim().is_empty() && !fence) || now.len() > 1600) && !now.trim().is_empty() { out.push((trail(&heads), std::mem::take(&mut now).trim().to_string(), from)); }
        if now.trim().is_empty() { now.clear(); from = line; }
        if head { heads.retain(|h| h.0 < level); heads.push((level, l[level..].trim().to_string())); from = line + 1; } else { now.extend(l.chars().take(4000)); now.push('\n'); }
        if out.len() > 2000 { break; }
    }
    if !now.trim().is_empty() || out.is_empty() { out.push((trail(&heads), now.trim().to_string(), from)); }
    out
}

impl Index {
    pub fn build(docs: Vec<Doc>) -> Index {
        let (mut pieces, mut lists, mut titles) = (vec![], Vec::<Vec<u32>>::new(), vec![]);
        let (mut at, mut known): (HashMap<String, u32>, Vec<String>) = (HashMap::new(), vec![]);
        let mut number = |w: String| match at.get(&w) { Some(n) => *n, None => { let n = known.len() as u32; known.push(w.clone()); at.insert(w, n); n } };
        let mut named: Vec<Vec<u32>> = vec![];
        for (d, doc) in docs.iter().enumerate() {
            let t = terms(&doc.title); titles.push(t.iter().cloned().collect::<HashSet<_>>()); let t: Vec<u32> = t.into_iter().map(&mut number).collect();
            for (head, text, line) in if doc.whole { vec![(String::new(), doc.text.clone(), doc.line)] } else { cut(&doc.text, doc.line) } {
                let own: Vec<u32> = terms(&text).into_iter().map(&mut number).collect(); let h: Vec<u32> = terms(&head).into_iter().map(&mut number).collect();
                // Title and headings count again, because they say what a passage is about.
                named.push(t.iter().chain(&h).copied().collect());
                pieces.push(Piece { doc: d as u32, head, text, words: (own.len() + h.len() + t.len()) as u32, line }); lists.push(own);
            }
        }
        // How rare each word is. A word that stands everywhere says nothing.
        let n = pieces.len().max(1) as f32; let mut seen_in = vec![0u32; known.len()];
        let mut held: HashMap<String, Vec<(u32, u8)>> = HashMap::new();
        for (i, (own, top)) in lists.iter().zip(&named).enumerate() {
            let mut count: HashMap<u32, u32> = HashMap::new(); for w in own { *count.entry(*w).or_default() += 1; } for w in top { *count.entry(*w).or_default() += 2; }
            for (w, c) in count { seen_in[w as usize] += 1; held.entry(known[w as usize].clone()).or_default().push((i as u32, c.min(255) as u8)); }
        }
        let rare: Vec<f32> = seen_in.iter().map(|c| (1.0 + (n - *c as f32 + 0.5) / (*c as f32 + 0.5)).ln()).collect();
        // The company a word keeps: the words up to five places away, rare ones more, near ones more.
        let seeds: Vec<Vector> = known.iter().map(|w| seed_of(w)).collect(); let mut near = vec![[0f32; DIM]; known.len()];
        for own in &lists { for (i, w) in own.iter().enumerate() { for (j, o) in own.iter().enumerate().take(i + 6).skip(i.saturating_sub(5)) { if o != w { add(&mut near[*w as usize], &seeds[*o as usize], rare[*o as usize] / i.abs_diff(j) as f32); } } } }
        let mean: Vec<(Vector, f32)> = seeds.into_iter().zip(near).enumerate().map(|(i, (mut v, mut c))| { if seen_in[i] > 1 && unit(&mut c) { add(&mut v, &c, 0.35); unit(&mut v); } (v, rare[i]) }).collect();
        let mut vectors = Vec::with_capacity(pieces.len() * DIM);
        for (own, top) in lists.iter().zip(&named) {
            let mut count: HashMap<u32, f32> = HashMap::new(); for w in own { *count.entry(*w).or_default() += 1.0; } for w in top { *count.entry(*w).or_default() += 2.0; }
            let mut v = [0.0; DIM]; for (w, c) in count { let (m, r) = &mean[w as usize]; add(&mut v, m, r * (1.0 + c.ln())); }
            unit(&mut v); vectors.extend(v.iter().map(|x| (x * 400.0).clamp(-127.0, 127.0) as i8));
        }
        let average = pieces.iter().map(|p| p.words as f32).sum::<f32>() / n;
        Index { docs, pieces, vectors, held, titles, mean, at, known, average }
    }
    pub fn passages(&self) -> usize { self.pieces.len() }
    fn close(&self, p: usize, q: &Vector) -> f32 {
        let (mut dot, mut own) = (0f32, 0f32);
        for (a, b) in self.vectors[p * DIM..(p + 1) * DIM].iter().zip(q) { let a = f32::from(*a); dot += a * b; own += a * a; }
        if own == 0.0 { 0.0 } else { dot / own.sqrt() }
    }
    /// A word nobody wrote is often a typing mistake. The closest known word with the same first letter takes its place.
    fn mended(&self, w: &str) -> Option<&String> {
        if w.len() < 5 { return None; }
        self.known.iter().filter(|k| k.len().abs_diff(w.len()) <= 1 && k.as_bytes()[0] == w.as_bytes()[0] && one_off(k, w)).max_by_key(|k| self.held.get(*k).map_or(0, Vec::len))
    }
    /// The best place of each document that answers, best first. `may` says which documents this caller is allowed to see.
    pub fn search(&self, question: &str, most: usize, may: impl Fn(&Doc) -> bool) -> Vec<Hit> { self.weigh(question, most, may, MIX, LEAST) }
    fn weigh(&self, question: &str, most: usize, may: impl Fn(&Doc) -> bool, by: [f32; 5], least: f32) -> Vec<Hit> {
        let mut want = terms(&question.chars().take(4000).collect::<String>()); let mut once = HashSet::new(); want.retain(|w| once.insert(w.clone())); want.truncate(60);
        if want.is_empty() || self.pieces.is_empty() { return vec![]; }
        let most_rare = (1.0 + self.pieces.len() as f32 / 0.5).ln();
        let want: Vec<(String, f32)> = want.into_iter().map(|w| match self.at.get(&w) { Some(n) => { let r = self.mean[*n as usize].1; (w, r) } None => match self.mended(&w) { Some(m) => { let r = self.mean[self.at[m] as usize].1; (m.clone(), r) } None => (w, most_rare) } }).collect();
        let mut q = [0.0; DIM]; for (w, r) in &want { match self.at.get(w) { Some(n) => add(&mut q, &self.mean[*n as usize].0, *r), None => add(&mut q, &seed_of(w), *r) } }
        unit(&mut q);
        let n = self.pieces.len(); let (mut exact, mut covers) = (vec![0f32; n], vec![0f32; n]);
        let all: f32 = want.iter().map(|w| w.1).sum();
        let mut best = vec![0f32; n]; let mut touched: Vec<u32> = vec![];
        for (w, r) in &want {
            let mut give = |list: &[(u32, u8)], worth: f32, bm: bool| for (p, c) in list { let i = *p as usize; if best[i] == 0.0 { touched.push(*p); } if worth > best[i] { best[i] = worth; }
                if bm { let c = f32::from(*c); exact[i] += r * c * 2.2 / (c + 1.2 * (0.25 + 0.75 * self.pieces[i].words as f32 / self.average)); } };
            if let Some(l) = self.held.get(w) { give(l, 1.0, true); }
            // Another word for the same thing counts, but less.
            for k in self.kin(w) { if let Some(l) = self.held.get(k) { give(l, 0.6, false); } }
            for p in touched.drain(..) { covers[p as usize] += best[p as usize] * r; best[p as usize] = 0.0; }
        }
        let mut top: HashMap<u32, (f32, usize, f32, usize)> = HashMap::new();
        for i in 0..n {
            let p = &self.pieces[i]; if !may(&self.docs[p.doc as usize]) { continue; }
            let cover = covers[i] / all; let titled = want.iter().filter(|(w, _)| self.titles[p.doc as usize].contains(w)).map(|w| w.1).sum::<f32>() / all;
            let s = by[0] * cover + by[1] * (exact[i] / (all * 1.6)).min(1.0) + by[2] * self.close(i, &q).max(0.0) + by[3] * titled;
            // `more` is the second best passage: a page that answers in two places is about the question.
            let e = top.entry(p.doc).or_insert((0.0, i, 0.0, i)); if s > e.0 { *e = (s, i, e.0, e.1); } else if s > e.2 { e.2 = s; e.3 = i; }
        }
        let mut v: Vec<(f32, usize, Option<usize>)> = top.into_values().filter(|e| e.0 >= least).map(|(s, i, more, j)| (s + by[4] * more, i, (i != j && more >= least).then_some(j))).collect(); v.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1))); v.truncate(most);
        v.into_iter().map(|(score, i, j)| { let p = &self.pieces[i]; Hit { doc: p.doc as usize, score, head: p.head.clone(), passage: p.text.clone(), line: p.line, more: j.map(|j| (self.pieces[j].head.clone(), self.pieces[j].text.clone())) } }).collect()
    }
    fn kin(&self, w: &str) -> Vec<&'static str> {
        static MEMBERS: LazyLock<HashMap<u32, Vec<&'static str>>> = LazyLock::new(|| { let mut m: HashMap<u32, Vec<&'static str>> = HashMap::new(); for (w, g) in BELONGS.iter() { for i in g { m.entry(*i).or_default().push(w); } } m });
        let mut v: Vec<&'static str> = ideas(w).iter().filter_map(|i| MEMBERS.get(i)).flatten().copied().filter(|k| *k != w).collect(); v.sort_unstable(); v.dedup(); v
    }
}
/// One letter more, less, other, or two swapped.
fn one_off(a: &str, b: &str) -> bool {
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    let start = a.iter().zip(&b).take_while(|(x, y)| x == y).count(); let (a, b) = (&a[start..], &b[start..]);
    let end = a.iter().rev().zip(b.iter().rev()).take_while(|(x, y)| x == y).count(); let (a, b) = (&a[..a.len() - end.min(a.len())], &b[..b.len() - end.min(b.len())]);
    match (a.len(), b.len()) { (0, 0) => true, (1, 0) | (0, 1) | (1, 1) => true, (2, 2) => a[0] == b[1] && a[1] == b[0], _ => false }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn docs() -> Vec<Doc> {
        let mut v: Vec<_> = std::fs::read_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/../docs")).unwrap().flatten().filter(|f| f.path().extension().is_some_and(|e| e == "md")).collect(); v.sort_by_key(|f| f.path());
        v.into_iter().map(|f| { let text = std::fs::read_to_string(f.path()).unwrap(); let title = text.lines().next().unwrap().trim_start_matches("# ").to_string(); Doc { id: f.path().file_stem().unwrap().to_string_lossy().into(), kind: "note".into(), title, text, line: 1, ..Doc::default() } }).collect()
    }
    fn questions() -> Vec<(&'static str, Vec<&'static str>)> { include_str!("../tests/questions.txt").lines().filter(|l| !l.starts_with('#') && l.contains('|')).map(|l| { let (q, a) = l.split_once('|').unwrap(); (q.trim(), a.split_whitespace().collect()) }).collect() }
    /// How often the right page is first, among the first five, one over its place on average, and how often nothing is said when there is nothing.
    fn marks(set: &[(&str, Vec<&str>)], find: impl Fn(&str) -> Vec<String>) -> (f32, f32, f32, f32) {
        let (mut first, mut five, mut place, mut n, mut quiet, mut none) = (0.0, 0.0, 0.0, 0.0, 0.0, 0.0);
        for (q, want) in set { let got = find(q); if want == &["nothing"] { none += 1.0; if got.is_empty() { quiet += 1.0; } continue; } n += 1.0; if let Some(i) = got.iter().position(|g| want.contains(&g.as_str())) { if i == 0 { first += 1.0; } if i < 5 { five += 1.0; } place += 1.0 / (i as f32 + 1.0); } }
        (first / n * 100.0, five / n * 100.0, place / n, quiet / f32::max(none, 1.0) * 100.0)
    }
    #[test]
    fn finds_the_right_page_more_often_than_before() {
        let all = questions(); let (seen, aside): (Vec<_>, Vec<_>) = all.into_iter().enumerate().partition(|(i, _)| i % 2 == 0);
        let (seen, aside): (Vec<_>, Vec<_>) = (seen.into_iter().map(|x| x.1).collect(), aside.into_iter().map(|x| x.1).collect());
        let ix = Index::build(docs());
        let before = |q: &str| { let want = analyze::asked(q); let mut v: Vec<(f64, String)> = ix.docs.iter().map(|d| (analyze::fits(&want, &d.title, &d.text), d.id.clone())).filter(|x| x.0 >= 0.45).collect(); v.sort_by(|a, b| b.0.total_cmp(&a.0)); v.into_iter().take(8).map(|x| x.1).collect::<Vec<_>>() };
        let with = |by: [f32; 5], least: f32| move |q: &str| ix_ids(q, by, least);
        fn ix_ids(q: &str, by: [f32; 5], least: f32) -> Vec<String> { static IX: LazyLock<Index> = LazyLock::new(|| Index::build(docs())); IX.weigh(q, 8, |_| true, by, least).into_iter().map(|h| IX.docs[h.doc].id.clone()).collect() }
        println!("{:<26}{:>8}{:>8}{:>8}{:>8}   aside:{:>8}{:>8}{:>8}{:>8}", "", "first", "in 5", "place", "quiet", "first", "in 5", "place", "quiet");
        let show = |name: &str, f: &dyn Fn(&str) -> Vec<String>| { let (a, b) = (marks(&seen, f), marks(&aside, f)); println!("{name:<26}{:>8.0}{:>8.0}{:>8.2}{:>8.0}         {:>8.0}{:>8.0}{:>8.2}{:>8.0}", a.0, a.1, a.2, a.3, b.0, b.1, b.2, b.3); (a, b) };
        let old = show("before", &before); show("words only (BM25)", &with([0.0, 1.0, 0.0, 0.0, 0.0], 0.05)); show("meaning only (vectors)", &with([0.0, 0.0, 1.0, 0.0, 0.0], 0.25));
        let new = show("all together", &|q: &str| ix.search(q, 8, |_| true).into_iter().map(|h| ix.docs[h.doc].id.clone()).collect());
        assert!(new.1.2 > old.1.2, "better than before on questions it was not adjusted to"); assert_eq!((new.0.3, new.1.3), (100.0, 100.0), "nothing is said when there is nothing");
    }
    #[test]
    fn a_small_project_works_too_and_a_typing_mistake_does_no_harm() {
        let ix = Index::build([("How a change goes live", "Merge it, and the server picks it up."), ("Lunch", "The place at the corner."), ("No secrets in the repository", "# Why\nPasswords stay in the vault, because the repository is copied everywhere.")].iter().map(|(t, b)| Doc { id: t.to_string(), title: t.to_string(), text: b.to_string(), ..Doc::default() }).collect());
        let first = |q: &str| ix.search(q, 3, |_| true).first().map(|h| ix.docs[h.doc].id.clone()).unwrap_or_default();
        assert_eq!(first("how do I ship to production"), "How a change goes live"); let ix2 = Index::build([("Ideas", "Sell hats.\n\nproduct idea"), ("Road map", "Ship in March."), ("How a change goes live", "Push a tag. The pipeline builds the image and rolls it out to the servers.")].iter().map(|(t, b)| Doc { id: t.to_string(), title: t.to_string(), text: b.to_string(), ..Doc::default() }).collect());
        let all: Vec<_> = ix2.search("how do we ship to production", 3, |_| true).iter().map(|h| (ix2.docs[h.doc].id.clone(), h.score)).collect(); println!("{all:?}"); assert_ne!(all[0].0, "Ideas");
        assert_eq!(first("pasword"), "No secrets in the repository"); assert_eq!(first("lunch"), "Lunch");
        assert_eq!(first("how do I"), ""); assert_eq!(first(""), ""); assert!(ix.search("lunch", 3, |d| d.id != "Lunch").is_empty(), "what a caller may not see is never an answer");
        assert!(Index::build(vec![]).search("anything", 3, |_| true).is_empty());
    }
    #[test]
    fn long_texts_are_cut_at_headings_but_never_inside_code() {
        let c = cut("# A\none\n## B\n```\n# not a heading\n```\n# C\nthree", 1);
        assert_eq!(c.iter().map(|x| x.0.as_str()).collect::<Vec<_>>(), ["A", "A > B", "C"]); assert_eq!(c[1].2, 4);
        assert_eq!(cut("", 1).len(), 1);
    }
    /// Run it in a release build: cargo test --release how_fast -- --ignored --nocapture
    #[test] #[ignore]
    fn how_fast() {
        let words: Vec<String> = std::fs::read_dir("../docs").unwrap().filter_map(|f| std::fs::read_to_string(f.ok()?.path()).ok()).flat_map(|t| t.split_whitespace().map(str::to_string).collect::<Vec<_>>()).collect();
        for n in [300usize, 5000] {
            let docs: Vec<Doc> = (0..n).map(|i| Doc { id: i.to_string(), title: words[(i * 37) % (words.len() - 5)..][..5].join(" "), text: words[(i * 101) % (words.len() - 250)..][..250].join(" "), ..Doc::default() }).collect();
            let t = std::time::Instant::now(); let ix = Index::build(docs); let built = t.elapsed();
            let t = std::time::Instant::now(); for _ in 0..50 { std::hint::black_box(ix.search("how do we ship a change to production without breaking the login", 10, |_| true)); }
            println!("{n} notes of 250 words: {} passages, built in {built:?}, one question {:?}, numbers {} KB", ix.passages(), t.elapsed() / 50, ix.passages() * DIM / 1024);
        }
    }
}
