//! Reads routes, functions, settings and imports out of the code itself, so the map can never drift from it.
use regex::Regex;
use std::{collections::{BTreeSet, HashSet}, sync::LazyLock};

pub struct Symbol { pub kind: &'static str, pub name: String, pub line: i32, pub snippet: String }
#[derive(Default)]
pub struct Facts { pub symbols: Vec<Symbol>, pub imports: Vec<String> }

macro_rules! re { ($s:expr) => { LazyLock::new(|| Regex::new($s).unwrap()) } }
type R = LazyLock<Regex>;

static CODE: R = re!(r"(?i)\.(ts|tsx|js|jsx|mjs|cjs|vue|svelte|py|go|rs|java|kt|cs|rb|php|dart|swift)$");
static TEST: R = re!(r"(?i)(^|/)(tests?|__tests__|spec)/|\.(test|spec)\.|(^|/)test_|_test\.");
static CALLER: R = re!(r"(?i)^(axios|api|client|http|https|request|fetcher|supertest|agent|\$|ky|got|requests|httpx|session|dio)$");
static COMMENT: R = re!(r"^\s*(//|#[^\[!]|\*|/\*)");
static ENV: R = re!(r#"(?:process\.env\.|import\.meta\.env\.)([A-Z][A-Z0-9_]+)|(?:environ(?:\.get)?|getenv|Getenv|env::var|ENV|env)\s*(?:\(|\[)\s*["']([A-Z][A-Z0-9_]{2,})["']"#);
static JS_IMPORT: R = re!(r#"(?:from\s+|import\s*\(?\s*|require\(\s*)["'](\.[^"']+)["']"#);
static PY_IMPORT: R = re!(r"^\s*(?:from\s+([.\w]+)\s+import|import\s+([.\w]+))");
static DART_IMPORT: R = re!(r#"^\s*import\s+["']([^:"']+\.dart)["']"#);
static RS_MOD: R = re!(r"^\s*(?:pub(?:\([^)]*\))?\s+)?mod\s+(\w+)\s*;");
static RB_IMPORT: R = re!(r#"^\s*require_relative\s+["']([^"']+)["']"#);
static CALL: R = re!(r#"([\w$]+)(?:\.|::)(get|post|put|patch|delete|GET|POST|PUT|PATCH|DELETE|MapGet|MapPost|MapPut|MapPatch|MapDelete)\(\s*["'`](/[^"'`]*)["'`]"#);
static PY_ROUTE: R = re!(r#"^\s*@(\w+)\.(get|post|put|patch|delete|route)\(\s*["'](/[^"']*)["'](.*)"#);
static VERB: R = re!(r#"["'](GET|POST|PUT|PATCH|DELETE)["']"#);
static SPRING: R = re!(r#"@(Get|Post|Put|Patch|Delete)Mapping\(\s*(?:value\s*=\s*|path\s*=\s*)?["'](/?[^"']*)["']"#);
static DOTNET: R = re!(r#"\[Http(Get|Post|Put|Patch|Delete)\(\s*"([^"]*)""#);
static AXUM: R = re!(r#"\.route\(\s*"(/[^"]*)"\s*,\s*(.*)"#);
static AXUM_VERB: R = re!(r"\b(get|post|put|patch|delete)\(");
static GO_HANDLE: R = re!(r#"\.(?:HandleFunc|Handle)\(\s*"(?:(GET|POST|PUT|PATCH|DELETE)\s+)?(/[^"]*)""#);
static RAILS: R = re!(r#"^\s*(get|post|put|patch|delete)\s+["'](/?[^"']+)["']"#);
static PLAIN: R = re!(r#"(?:url|pathname|path)\s*===?\s*["'](/[^"']*)["']"#);
static METHOD: R = re!(r#"method\s*===?\s*["'](\w+)["']"#);
static NEXT: R = re!(r"(?:^|/)app/(?:(.*)/)?route\.[tj]sx?$");
static JS_DEF: R = re!(r"^export\s+(?:default\s+)?(?:async\s+)?(?:function\*?|class|const|let|interface|type|enum)\s+([A-Za-z_$][\w$]*)");
static PY_DEF: R = re!(r"^(?:async\s+)?(?:def|class)\s+([A-Za-z]\w*)");
static GO_DEF: R = re!(r"^(?:func\s+(?:\([^)]*\)\s*)?|type\s+)([A-Z]\w*)");
static RS_DEF: R = re!(r"^\s*pub(?:\([^)]*\))?\s+(?:async\s+)?(?:fn|struct|enum|trait|type)\s+(\w+)");
static JVM_DEF: R = re!(r"^\s*(?:public|export|open|data|sealed|abstract|static|override|suspend|internal|async|final|virtual|\s)*(?:class|interface|enum|record|object|fun|struct)\s+(\w+)");
static JVM_METHOD: R = re!(r"^\s*public\s+(?:static\s+|async\s+|virtual\s+|override\s+|final\s+)*[\w<>\[\],.?]+\s+(\w+)\s*\(");
static DYN_DEF: R = re!(r"^\s*(?:(?:public|private|protected|static|final|abstract)\s+)*(?:def|class|module|function|func|struct|protocol|enum)\s+(?:self\.)?([A-Za-z_]\w*)");
static DART_DEF: R = re!(r"^(?:abstract\s+)?(?:class|mixin|enum)\s+(\w+)");

pub fn is_code(path: &str) -> bool { CODE.is_match(path) }

pub fn read(path: &str, source: &str) -> Facts {
    let mut out = Facts::default();
    if source.len() > 600_000 { return out; }
    let lines: Vec<&str> = source.lines().collect();
    // Minified bundles are not something people read or ask about.
    if lines.iter().take(50).any(|l| l.len() > 3000) { return out; }
    let ext = path.rsplit('.').next().unwrap_or("").to_lowercase();
    let test = TEST.is_match(path);
    let next = NEXT.captures(path).map(|c| format!("/{}", c.get(1).map_or("", |m| m.as_str()).split('/').filter(|p| !p.is_empty() && !p.starts_with('(')).collect::<Vec<_>>().join("/")));
    let mut seen = HashSet::new();
    let mut imports = BTreeSet::new();
    let mut add = |kind: &'static str, name: String, i: usize| {
        if out.symbols.len() < 400 && seen.insert((kind, name.clone())) {
            let snippet: String = lines[i..lines.len().min(i + 12)].join("\n").replace('\0', "").chars().take(900).collect();
            out.symbols.push(Symbol { kind, name: name.chars().take(200).collect(), line: i as i32 + 1, snippet });
        }
    };
    for (i, line) in lines.iter().enumerate() {
        if COMMENT.is_match(line) { continue; }
        for c in ENV.captures_iter(line) { add("env", c.get(1).or(c.get(2)).unwrap().as_str().into(), i); }
        match ext.as_str() {
            "py" => if let Some(c) = PY_IMPORT.captures(line) { imports.insert(c.get(1).or(c.get(2)).unwrap().as_str().to_string()); },
            "dart" => if let Some(c) = DART_IMPORT.captures(line) { imports.insert(c[1].into()); },
            "rs" => if let Some(c) = RS_MOD.captures(line) { imports.insert(c[1].into()); },
            "rb" => if let Some(c) = RB_IMPORT.captures(line) { imports.insert(c[1].into()); },
            _ => for c in JS_IMPORT.captures_iter(line) { imports.insert(c[1].to_string()); },
        }
        if test { continue; }
        if let Some(c) = PY_ROUTE.captures(line).filter(|_| ext == "py") {
            let verbs: Vec<String> = if &c[2] == "route" { VERB.captures_iter(&c[4]).map(|m| m[1].to_string()).collect() } else { vec![c[2].to_uppercase()] };
            for v in if verbs.is_empty() { vec!["GET".to_string()] } else { verbs } { add("route", format!("{v} {}", &c[3]), i); }
        } else {
            for c in CALL.captures_iter(line) { if !CALLER.is_match(&c[1]) { add("route", format!("{} {}", c[2].trim_start_matches("Map").to_uppercase(), &c[3]), i); } }
        }
        for c in SPRING.captures_iter(line).chain(DOTNET.captures_iter(line)) { add("route", format!("{} /{}", c[1].to_uppercase(), c[2].trim_start_matches('/')), i); }
        if ext == "rs" { if let Some(c) = AXUM.captures(line) { for v in AXUM_VERB.captures_iter(&c[2]) { add("route", format!("{} {}", v[1].to_uppercase(), &c[1]), i); } } }
        if ext == "go" { if let Some(c) = GO_HANDLE.captures(line) { add("route", format!("{} {}", c.get(1).map_or("ANY", |m| m.as_str()), &c[2]), i); } }
        if ext == "rb" { if let Some(c) = RAILS.captures(line) { add("route", format!("{} /{}", c[1].to_uppercase(), c[2].trim_start_matches('/')), i); } }
        if let Some(c) = PLAIN.captures(line) { let verb = METHOD.captures(line).map_or("ANY".to_string(), |m| m[1].to_uppercase()); add("route", format!("{verb} {}", &c[1]), i); }
        let def = match ext.as_str() {
            "py" => PY_DEF.captures(line), "go" => GO_DEF.captures(line), "rs" => RS_DEF.captures(line), "dart" => DART_DEF.captures(line),
            "java" | "kt" | "cs" => JVM_DEF.captures(line).or_else(|| JVM_METHOD.captures(line)),
            "rb" | "php" | "swift" => DYN_DEF.captures(line),
            _ => JS_DEF.captures(line),
        };
        if let Some(c) = def {
            match &next { Some(url) if VERB.is_match(&format!("\"{}\"", &c[1])) => add("route", format!("{} {url}", &c[1]), i), _ => add("export", c[1].into(), i) }
        }
    }
    out.imports = imports.into_iter().take(300).collect();
    out
}

fn join(dir: &str, rest: &str) -> Option<String> {
    let mut parts: Vec<&str> = dir.split('/').filter(|p| !p.is_empty()).collect();
    for p in rest.split('/') { match p { "" | "." => {} ".." => { parts.pop()?; } p => parts.push(p) } }
    Some(parts.join("/"))
}
pub fn resolve(from: &str, spec: &str, files: &HashSet<&str>) -> Option<String> {
    let dir = from.rsplit_once('/').map_or("", |(d, _)| d);
    let mut tries = vec![];
    match from.rsplit('.').next().unwrap_or("") {
        "py" => {
            let dots = spec.len() - spec.trim_start_matches('.').len();
            let tail = spec[dots..].replace('.', "/");
            let mut bases = vec![];
            if dots > 0 { bases.push(join(dir, &format!("{}{tail}", "../".repeat(dots - 1)))?); } else { bases.push(tail.clone()); bases.push(join(dir, &tail)?); }
            for b in bases { tries.push(format!("{b}.py")); tries.push(format!("{b}/__init__.py")); }
        }
        "rs" => { let own = from.trim_end_matches(".rs"); for b in [join(dir, spec)?, format!("{own}/{spec}")] { tries.push(format!("{b}.rs")); tries.push(format!("{b}/mod.rs")); } }
        "rb" => { let b = join(dir, spec)?; tries.push(format!("{b}.rb")); tries.push(b); }
        _ => {
            let base = join(dir, spec)?;
            let bare = [".js", ".jsx", ".mjs", ".cjs"].iter().find_map(|e| base.strip_suffix(e)).unwrap_or(&base).to_string();
            tries.push(base.clone());
            for e in ["ts", "tsx", "js", "jsx", "mjs", "cjs", "vue", "svelte"] { tries.push(format!("{base}.{e}")); tries.push(format!("{bare}.{e}")); tries.push(format!("{base}/index.{e}")); }
        }
    }
    tries.into_iter().find(|t| files.contains(t.as_str()))
}

const SAME: &[&[&str]] = &[
    &["login", "signin", "auth", "authenticate", "session", "logon"], &["register", "signup", "join"], &["logout", "signout"],
    &["user", "account", "profile", "member"], &["pay", "payment", "checkout", "charge", "billing"], &["list", "all", "index"],
    &["delete", "remove", "destroy"], &["create", "add", "new"], &["update", "edit", "modify"], &["fetch", "get", "read", "load"],
    &["photo", "image", "picture", "avatar"], &["message", "chat"], &["notify", "notification", "alert"], &["search", "find", "query"], &["cancel", "revoke"],
];
const STOP: &str = " a an the i we you my our need needs want with for to of in on and or that is are be it this from by as at can api endpoint route function please should have has app get post put patch any ";
/// Questions and answers about how a team works seldom use the same word. These are for notes only: in code each of them means something of its own.
const NEAR: &[&[&str]] = &[
    &["ship", "deploy", "deployment", "release", "publish", "live", "launch", "rollout", "production", "prod", "golive"],
    &["secret", "key", "password", "credential", "token", "apikey", "passphrase", "env"], &["bug", "error", "issue", "problem", "crash", "fault", "failure", "broken"],
    &["test", "check", "verify", "qa", "testing", "tester"], &["database", "db", "schema", "migration", "postgre", "mysql", "sql", "table"],
    &["price", "money", "cost", "currency", "amount", "cent"], &["slow", "fast", "speed", "performance", "latency"],
    &["style", "convention", "naming", "format", "lint", "guideline"], &["staging", "environment", "preview"],
    &["branch", "merge", "commit", "git", "github", "pull"], &["setup", "install", "onboard", "onboarding", "start"],
    &["undo", "rollback", "revert", "restore", "backup"], &["permission", "role", "access", "allowed"], &["email", "mail"],
    &["integration", "integrate", "connect", "connection", "webhook"], &["rule", "policy", "must", "never", "always"], &["package", "dependency", "library", "npm"], &["design", "color", "colour", "theme", "brand", "logo"],
];
const ASKING: &str = " how do does did what when where why who which will would could me us if so into about am was were been there here their them then than not no yes some any every ";
/// The words of a question to the team's memory, without the ones that only make it a question.
pub fn asked(text: &str) -> Vec<String> { words(text).into_iter().filter(|w| !ASKING.contains(&format!(" {w} "))).collect() }
pub fn near(w: &str) -> impl Iterator<Item = &'static str> { similar(w).iter().chain(NEAR.iter().filter(|g| g.contains(&w)).flat_map(|g| g.iter())).copied().collect::<Vec<_>>().into_iter() }
/// How well a note answers: 1 when every word is in it. The title counts double, another word for the same thing a little less.
pub fn fits(want: &[String], title: &str, body: &str) -> f64 {
    if want.is_empty() { return 0.0; }
    let (t, b): (HashSet<_>, HashSet<_>) = (words(title).into_iter().collect(), words(body).into_iter().collect());
    // The same word with another ending: deploy, deploys, deploying.
    let has = |s: &HashSet<String>, w: &str| s.contains(w) || (w.len() >= 4 && s.iter().any(|x| x.starts_with(w) || (x.len() >= 4 && w.starts_with(x.as_str()))));
    want.iter().map(|w| if has(&t, w) { 2.0 } else if near(w).any(|n| t.contains(n)) { 1.5 } else if has(&b, w) { 1.0 } else if near(w).any(|n| b.contains(n)) { 0.6 } else { 0.0 }).sum::<f64>() / want.len() as f64
}
static CAMEL: R = re!(r"([a-z0-9])([A-Z])");
static PAIR: R = re!(r"\b(log|sign) (in|out|up|on)\b");
static WORD: R = re!(r"[\p{L}\p{N}]{2,}");

pub fn words(text: &str) -> Vec<String> { let mut seen = HashSet::new(); tokens(text).into_iter().filter(|w| seen.insert(w.clone())).collect() }
/// Every word in order, also when it comes back.
pub fn tokens(text: &str) -> Vec<String> {
    static STOPS: LazyLock<HashSet<&str>> = LazyLock::new(|| STOP.split_whitespace().collect());
    let t = CAMEL.replace_all(text, "$1 $2").to_lowercase();
    let t = PAIR.replace_all(&t, "$1$2");
    WORD.find_iter(&t).map(|m| m.as_str()).filter(|w| !STOPS.contains(w)).map(|w| {
        if let Some(b) = w.strip_suffix("ies") { format!("{b}y") } else if w.ends_with('s') && !w.ends_with("ss") && w.len() > 2 { w[..w.len() - 1].to_string() } else { w.to_string() }
    }).collect()
}
/// Words that only make something a question.
pub fn only_asks(w: &str) -> bool { static A: LazyLock<HashSet<&str>> = LazyLock::new(|| ASKING.split_whitespace().collect()); A.contains(w) }
pub fn groups() -> impl Iterator<Item = &'static [&'static str]> { SAME.iter().chain(NEAR).copied() }
pub fn similar(w: &str) -> &'static [&'static str] { SAME.iter().find(|g| g.contains(&w)).copied().unwrap_or(&[]) }
/// How well a named thing fits a question. Below 0.7 is not worth showing.
pub fn score(want: &[String], name: &str, path: &str, body: &str, route: bool) -> f64 {
    if want.is_empty() { return 0.0; }
    let (n, p, b): (HashSet<_>, HashSet<_>, HashSet<_>) = (words(name).into_iter().collect(), words(path).into_iter().collect(), words(body).into_iter().collect());
    let total: f64 = want.iter().map(|w| if n.contains(w) { 3.0 } else if similar(w).iter().any(|s| n.contains(*s)) { 2.0 } else if p.contains(w) { 1.0 } else if b.contains(w) { 0.5 } else { 0.0 }).sum();
    total / want.len() as f64 * if route { 1.2 } else { 1.0 }
}
/// Does "POST /users/42" belong to "POST /users/:id"? Understands :id, {id}, [id], <int:id>, $id and *.
pub fn calls_route(method: &str, path: &str, route: &str) -> bool {
    let Some((verb, pattern)) = route.split_once(' ') else { return false };
    if verb != method && verb != "ANY" && verb != "ALL" { return false; }
    let want: Vec<&str> = pattern.split('/').filter(|p| !p.is_empty()).collect();
    let got: Vec<&str> = path.split(['?', '#']).next().unwrap_or("").split('/').filter(|p| !p.is_empty()).collect();
    want.len() == got.len() && want.iter().zip(got).all(|(w, g)| *w == g || w.starts_with([':', '{', '[', '<', '$', '*']))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn routes(p: &str, s: &str) -> Vec<String> { read(p, s).symbols.into_iter().filter(|s| s.kind == "route").map(|s| s.name).collect() }
    #[test]
    fn finds_routes_in_many_frameworks_but_not_calls_comments_or_tests() {
        assert_eq!(routes("server.js", "app.post(\"/login\", h);\naxios.get(\"/other\");\n// app.get(\"/old\")"), ["POST /login"]);
        assert_eq!(routes("api.py", "@app.route(\"/users\", methods=[\"GET\", \"POST\"])\ndef users(): pass\n@router.delete(\"/users/{id}\")"), ["GET /users", "POST /users", "DELETE /users/{id}"]);
        assert_eq!(routes("src/app/api/(auth)/login/route.ts", "export async function POST(req) {}"), ["POST /api/login"]);
        assert_eq!(routes("main.go", "mux.HandleFunc(\"POST /pay\", pay)\nr.GET(\"/ping\", ping)"), ["POST /pay", "GET /ping"]);
        assert_eq!(routes("main.rs", ".route(\"/users/{id}\", get(show).delete(remove))"), ["GET /users/{id}", "DELETE /users/{id}"]);
        assert_eq!(routes("Users.java", "@GetMapping(\"/users/{id}\")"), ["GET /users/{id}"]);
        assert_eq!(routes("Program.cs", "app.MapPost(\"/orders\", Create);"), ["POST /orders"]);
        assert_eq!(routes("routes/web.php", "Route::get('/home', [Home::class, 'show']);"), ["GET /home"]);
        assert_eq!(routes("config/routes.rb", "get '/about', to: 'pages#about'"), ["GET /about"]);
        assert!(routes("test/server.test.js", "app.get(\"/fake\", h)").is_empty());
    }
    #[test]
    fn a_question_finds_a_note_that_uses_other_words() {
        let q = |q: &str, t: &str, b: &str| fits(&asked(q), t, b);
        assert!(q("how do I ship to production", "How a change goes live", "Merge it. The server picks it up.") >= 0.7);
        assert!(q("Store the Stripe API key for the new payments integration", "No secrets in the repository", "Passwords and tokens stay in the vault.") >= 0.2);
        assert!(q("deploying the app", "Deploy", "") > 0.5);
        assert!(q("how do I ship to production", "Ideas", "Sell hats") < 0.1);
        assert!(asked("how do I do it").is_empty());
    }
    #[test]
    fn follows_imports() {
        let files: HashSet<&str> = ["src/a.ts", "src/lib/index.ts", "pkg/util.py", "src/deep/b.rs"].into();
        assert_eq!(resolve("src/x/b.ts", "../a.js", &files).as_deref(), Some("src/a.ts"));
        assert_eq!(resolve("src/a.ts", "./lib", &files).as_deref(), Some("src/lib/index.ts"));
        assert_eq!(resolve("pkg/main.py", ".util", &files).as_deref(), Some("pkg/util.py"));
        assert_eq!(resolve("src/deep.rs", "b", &files).as_deref(), Some("src/deep/b.rs"));
        assert_eq!(resolve("a.ts", "../../outside", &files), None);
    }
    #[test]
    fn matches_meaning_and_admits_no_match() {
        assert!(score(&words("log in with email"), "POST /signin", "auth.js", "", true) > 0.7);
        assert!(score(&words("weather forecast"), "GET /products", "shop.js", "", true) < 0.7);
        assert!(calls_route("GET", "/users/42?x=1", "GET /users/:id") && !calls_route("POST", "/users/42", "GET /users/:id") && !calls_route("GET", "/users", "GET /users/:id"));
    }
}
