// Stands in for Supabase and Resend: just the calls that Counterpart makes, with the answers the real ones give.
import { createHash, randomUUID } from "node:crypto";
import { createServer } from "node:http";

export interface Person { id: string; email: string; password?: string; confirmed: boolean; meta: Record<string, string>; by: string[] }
export async function fakeSupabase() {
  const people: Person[] = [], links = new Map<string, { type: string; id: string }>(), codes = new Map<string, { id: string; challenge: string }>(), licences = new Map<string, any>(), mails: any[] = [], seen: { path: string; key: string; bearer: string; ip: string }[] = [], say = { auto: false, down: false };
  const by = (email: string) => people.find((p) => p.email === email), user = (p: Person) => ({ id: p.id, email: p.email, email_confirmed_at: p.confirmed ? "2026-12-26T00:00:00Z" : null, user_metadata: p.meta, app_metadata: { provider: p.by[0], providers: p.by }, identities: p.by.map((provider) => ({ provider })) });
  const letter = (type: string, p: Person) => { const hash = randomUUID(); links.set(hash, { type, id: p.id }); letters.push({ type, to: p.email, hash }); }, letters: { type: string; to: string; hash: string }[] = [];
  const server = createServer(async (req, res) => {
    let raw = ""; for await (const c of req) raw += c;
    const at = new URL(req.url!, "http://x"), b = raw ? JSON.parse(raw) : {}, key = String(req.headers.apikey ?? ""), send = (code: number, body: unknown) => { res.writeHead(code, { "content-type": "application/json" }); res.end(JSON.stringify(body)); }, no = (code: number, error_code: string) => send(code, { code, error_code, msg: error_code });
    seen.push({ path: at.pathname + at.search, key, bearer: String(req.headers.authorization ?? ""), ip: String(req.headers["sb-forwarded-for"] ?? "") });
    if (say.down) return no(500, "unexpected_failure");
    if (at.pathname === "/emails") { mails.push(b); return send(200, { id: "1" }); }
    if (key !== "public-key" && key !== "secret-key") return no(401, "no_authorization");
    const ours = key === "secret-key", into = (p: Person) => send(200, { access_token: `t-${p.id}`, user: user(p) });
    if (at.pathname === "/rest/v1/licences") { if (!ours) return no(401, "42501"); for (const l of Array.isArray(b) ? b : []) licences.set(l.id, l); return send(200, []); }
    if (at.pathname === "/auth/v1/settings") return send(200, { external: { google: true, github: true, email: true }, mailer_autoconfirm: say.auto });
    if (at.pathname === "/auth/v1/logout") return send(204, null);
    if (at.pathname === "/auth/v1/signup") {
      if (b.password === "password12") return no(422, "weak_password");
      let p = by(b.email); if (p?.confirmed) return send(200, { ...user(p), id: randomUUID(), app_metadata: {}, identities: [] }); // the real one hides that it exists
      if (!p) people.push(p = { id: randomUUID(), email: b.email, confirmed: false, meta: {}, by: ["email"] }); p.password = b.password; p.meta = b.data;
      if (say.auto) { p.confirmed = true; return into(p); } letter("email", p); return send(200, user(p));
    }
    if (at.pathname === "/auth/v1/token" && at.searchParams.get("grant_type") === "password") { const p = by(b.email); return !p?.password || p.password !== b.password ? no(400, "invalid_credentials") : p.confirmed ? into(p) : no(400, "email_not_confirmed"); }
    if (at.pathname === "/auth/v1/token") { const c = codes.get(b.auth_code); codes.delete(b.auth_code); return c && createHash("sha256").update(b.code_verifier).digest("base64url") === c.challenge ? into(people.find((p) => p.id === c.id)!) : no(400, "bad_code_verifier"); }
    if (at.pathname === "/auth/v1/resend") { const p = by(b.email); if (p) letter("email", p); return send(200, {}); }
    if (at.pathname === "/auth/v1/recover") { const p = by(b.email); if (p) letter("recovery", p); return send(200, {}); }
    if (at.pathname === "/auth/v1/verify") { const l = links.get(b.token_hash), p = people.find((x) => x.id === l?.id); if (!l || !p || l.type !== b.type) return no(403, "otp_expired"); links.delete(b.token_hash); if (l.type === "recovery" && !p.confirmed) delete p.password; p.confirmed = true; return into(p); }
    if (at.pathname === "/auth/v1/admin/users" && req.method === "GET") return ours ? send(200, { users: people.map((p) => ({ ...user(p), created_at: "2026-12-27T10:00:00.123456Z" })) }) : no(403, "not_admin");
    if (at.pathname === "/auth/v1/admin/users") { if (!ours) return no(403, "not_admin"); if (by(b.email)) return no(422, "email_exists"); people.push({ id: randomUUID(), email: b.email, confirmed: false, meta: {}, by: ["email"] }); return send(200, {}); }
    const one = /^\/auth\/v1\/admin\/users\/(.+)$/.exec(at.pathname); if (one) { const p = people.find((x) => x.id === one[1]); if (!ours || !p) return no(403, "not_admin"); if (req.method === "DELETE") { people.splice(people.indexOf(p), 1); return send(200, {}); } if (b.password) p.password = b.password; return send(200, user(p)); }
    no(404, "not_found");
  });
  await new Promise<void>((r) => server.listen(0, "127.0.0.1", r)); const url = `http://127.0.0.1:${(server.address() as { port: number }).port}`;
  /** What happens at Google or GitHub: the person agrees, and comes back with a code. */
  const agree = (to: string, email: string, meta: Record<string, string> = {}, confirmed = true) => { const q = new URL(to).searchParams, way = q.get("provider")!; let p = by(email); if (!p) people.push(p = { id: randomUUID(), email, confirmed, meta, by: [] });
    if (confirmed && !p.confirmed) { p.by = []; delete p.password; p.confirmed = true; } if (!p.by.includes(way)) p.by.push(way); // a proven owner ends what an unproven one began
    const code = randomUUID(); codes.set(code, { id: p.id, challenge: q.get("code_challenge")! }); return `${q.get("redirect_to")}?code=${code}`; };
  return { url, people, letters, licences, mails, seen, say, agree, env: { SUPABASE_URL: url, SUPABASE_KEY: "public-key", SUPABASE_SECRET: "secret-key", RESEND_KEY: "mail-key", MAIL_FROM: "Counterpart <hello@counter-part.org>", MAIL_API: url }, end: () => { server.closeAllConnections(); server.close(); } };
}
