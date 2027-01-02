import { createHash, createHmac, createPublicKey, createVerify, generateKeyPairSync, randomBytes } from "node:crypto";
import { createServer, type IncomingMessage, type ServerResponse } from "node:http";
import { gzipSync } from "node:zlib";
import { freePort } from "./helpers.ts";

const git = (kind: string, data: Buffer) => createHash("sha1").update(`${kind} ${data.length}\0`).update(data).digest("hex");
type Files = Map<string, { sha: string; mode: string }>;
interface Commit { tree: string; parents: string[]; message: string; author: string }
interface Pull { number: number; title: string; body: string; head: string; base: string; state: string; merged: boolean; fork?: string; mergeSha: string | null }

/** Behaves like the parts of GitHub's API that Counterpart uses, including when it says no. Contents carry real Git hashes. */
export async function fakeGitHub(repo = "acme/shop") {
  const port = await freePort(), url = `http://127.0.0.1:${port}`, token = `ghp_${randomBytes(12).toString("hex")}`;
  const blobs = new Map<string, Buffer>(), trees = new Map<string, Files>(), commits = new Map<string, Commit>(), refs = new Map<string, string>(), pulls: Pull[] = [];
  const statuses: { sha: string; state: string; description: string }[] = [], deployments: any[] = [], issues: any[] = [], calls: string[] = [];
  const keys = generateKeyPairSync("rsa", { modulusLength: 2048, publicKeyEncoding: { type: "spki", format: "pem" }, privateKeyEncoding: { type: "pkcs1", format: "pem" } });
  const app = { id: 4242, slug: "counterpart-test", client_id: "Iv1.test", client_secret: randomBytes(8).toString("hex"), webhook_secret: randomBytes(8).toString("hex"), minted: 0 };
  const installToken = `ghs_${randomBytes(12).toString("hex")}`, userToken = `ghu_${randomBytes(12).toString("hex")}`;
  const state = { /** How long each answer takes, in milliseconds. */ slow: 0, /** Happens once, right after somebody has read a branch. */ afterBranch: null as null | (() => void), down: false, protected: false, push: true, /** Whether issues may be written. */ issues: true };

  const blob = (d: Buffer) => { const sha = git("blob", d); blobs.set(sha, d); return sha; };
  const tree = (f: Files) => { const list = [...f].sort(([a], [b]) => (a < b ? -1 : 1)), sha = git("tree", Buffer.from(JSON.stringify(list))); trees.set(sha, new Map(list)); return sha; };
  const commit = (t: string, parents: string[], message: string, author = "Counterpart") => { const c = { tree: t, parents, message, author }, sha = git("commit", Buffer.from(JSON.stringify([c, commits.size]))); commits.set(sha, c); return sha; };
  const files = (ref: string) => trees.get(commits.get(refs.get(ref) ?? ref)!.tree)!;
  const ancestors = (sha: string) => { const seen = new Set<string>(), go = [sha]; for (let c; (c = go.pop());) if (!seen.has(c)) { seen.add(c); go.push(...commits.get(c)!.parents); } return seen; };
  /** File by file, as GitHub does when nobody touched the same file. */
  function merge(into: string, from: string): Files | null {
    const mine = ancestors(into), base = [...ancestors(from)].find((c) => mine.has(c)), b = base ? files(base) : new Map(), a = files(into), x = files(from), out: Files = new Map(a);
    for (const p of new Set([...b.keys(), ...x.keys()])) { const [was, now, ours] = [b.get(p)?.sha, x.get(p)?.sha, a.get(p)?.sha]; if (now === was || now === ours) continue; if (ours !== was) return null; if (now) out.set(p, x.get(p)!); else out.delete(p); }
    return out;
  }
  /** A person pushes from their own computer. null deletes. */
  function push(changes: Record<string, string | Buffer | null>, message = "Work", branch = "main", author = "Dana") {
    const old = refs.get(branch) ?? (branch === "main" ? undefined : refs.get("main")), f: Files = new Map(old ? files(old) : []);
    for (const [p, v] of Object.entries(changes)) if (v === null) f.delete(p); else f.set(p, { sha: blob(Buffer.from(v)), mode: /\.sh$/.test(p) ? "100755" : "100644" });
    const sha = commit(tree(f), old ? [old] : [], message, author); refs.set(branch, sha); return sha;
  }
  const text = (path: string, ref = "main") => { const f = files(ref).get(path); return f ? blobs.get(f.sha)!.toString() : null; };
  function open(head: string, title: string, fork?: string) { const p: Pull = { number: pulls.length + 1, title, body: "", head, base: "main", state: "open", merged: false, fork, mergeSha: null }; pulls.push(p); return p; }
  function mergePull(n: number) { const p = pulls[n - 1]!, m = merge(refs.get(p.base)!, refs.get(p.head)!); if (!m) throw new Error("does not merge"); const sha = commit(tree(m), [refs.get(p.base)!, refs.get(p.head)!], `Merge pull request #${n}`); refs.set(p.base, sha); Object.assign(p, { state: "closed", merged: true, mergeSha: sha }); return sha; }
  const view = (p: Pull) => {
    let mergeable: boolean | null = p.merged ? null : false, sha = p.mergeSha;
    if (p.state === "open") { const m = merge(refs.get(p.base)!, refs.get(p.head)!); mergeable = Boolean(m); sha = m ? commit(tree(m), [refs.get(p.base)!, refs.get(p.head)!], "test merge") : null; }
    return { number: p.number, title: p.title, body: p.body, state: p.state, merged: p.merged, mergeable, merge_commit_sha: sha, html_url: `${url}/${repo}/pull/${p.number}`, user: { login: "dana" }, head: { ref: p.head, sha: refs.get(p.head), repo: { full_name: p.fork ?? repo } }, base: { ref: p.base } };
  };
  const tar = (f: Files) => gzipSync(Buffer.concat([...f].flatMap(([p, { sha }]) => {
    const d = blobs.get(sha)!, h = Buffer.alloc(512);
    h.write(`acme-shop-abc/${p}`, 0); h.write("0000644\0", 100); h.write("0000000\0", 108); h.write("0000000\0", 116); h.write(d.length.toString(8).padStart(11, "0") + "\0", 124); h.write("00000000000\0", 136); h.write("        ", 148); h.write("0", 156); h.write("ustar\0", 257); h.write("00", 263);
    h.write(h.reduce((a, b) => a + b, 0).toString(8).padStart(6, "0") + "\0 ", 148);
    return [h, d, Buffer.alloc((512 - (d.length % 512)) % 512)];
  }).concat(Buffer.alloc(1024))));

  async function handle(req: IncomingMessage, res: ServerResponse) {
    const parts: Buffer[] = []; for await (const c of req) parts.push(c as Buffer);
    const body = parts.length ? JSON.parse(Buffer.concat(parts).toString()) : {}, at = new URL(req.url!, url), m = req.method!, auth = req.headers.authorization?.replace("Bearer ", "");
    const say = async (status: number, v?: unknown) => { if (state.slow) await new Promise((r) => setTimeout(r, state.slow)); res.writeHead(status, { "content-type": "application/json" }); res.end(v === undefined ? undefined : JSON.stringify(v)); }, no = (status: number, message: string) => say(status, { message });
    calls.push(`${m} ${at.pathname}`);
    if (state.down) return no(503, "Unicorn");
    let r: RegExpExecArray | null;
    if (m === "POST" && /^\/app-manifests\/[\w-]+\/conversions$/.test(at.pathname)) return say(201, { ...app, name: "Counterpart Test", pem: keys.privateKey });
    if (at.pathname === "/login/oauth/access_token") return say(200, body.client_secret === app.client_secret && body.code === "goodcode" ? { access_token: userToken } : { error: "bad_verification_code" });
    if (at.pathname === "/user/installations") return auth === userToken ? say(200, { installations: [{ id: 77 }] }) : no(401, "Bad credentials");
    if (at.pathname === "/user/installations/77/repositories") return auth === userToken ? say(200, { repositories: [{ full_name: repo, default_branch: "main", permissions: { push: true } }, { full_name: "acme/other", default_branch: "main", permissions: { push: false } }] }) : no(401, "Bad credentials");
    if (at.pathname === "/app/installations/77/access_tokens") {
      const [h, c, s] = (auth ?? "").split("."), claims = JSON.parse(Buffer.from(c ?? "", "base64url").toString() || "{}"), t = Date.now() / 1000;
      if (!createVerify("RSA-SHA256").update(`${h}.${c}`).verify(createPublicKey(keys.publicKey), s ?? "", "base64url") || claims.iss !== app.client_id || claims.iat > t || claims.exp > t + 600) return no(401, "A JSON web token could not be decoded");
      app.minted++; return say(201, { token: installToken, expires_at: new Date(Date.now() + 3.6e6).toISOString() });
    }
    if (![token, installToken].includes(auth ?? "")) return no(401, "Bad credentials");
    if (!at.pathname.startsWith(`/repos/${repo}`)) return no(404, "Not Found");
    const p = decodeURIComponent(at.pathname.slice(`/repos/${repo}`.length));
    if (p === "") return say(200, { full_name: repo, default_branch: "main", private: true, ...(auth === token ? { permissions: { push: state.push } } : {}) });
    if (p === "/deployments") return say(200, deployments.toReversed());
    if ((r = /^\/deployments\/(\d+)\/statuses$/.exec(p))) return say(200, [deployments.find((d) => d.id === Number(r![1])).status]);
    if ((r = /^\/statuses\/(\w+)$/.exec(p))) { statuses.push({ sha: r[1]!, ...body }); return say(201, {}); }
    if (p === "/labels" || p.startsWith("/issues")) {
      if (!state.issues) return no(403, "Resource not accessible by integration");
      if (p === "/labels") return no(422, "Validation Failed");
      if (p === "/issues") { const x = { number: 100 + issues.length, state: "open", comments: [], ...body }; issues.push(x); return say(201, { number: x.number, html_url: `${url}/${repo}/issues/${x.number}` }); }
      const x = issues.find((i) => i.number === Number(p.split("/")[2])); if (!x) return no(404, "Not Found");
      if (p.endsWith("/comments")) x.comments.push(body.body); else Object.assign(x, body); return say(200, {});
    }
    if ((r = /^\/commits\/(\w+)$/.exec(p))) { const full = [...commits.keys()].find((k) => k.startsWith(r![1]!)); return full ? say(200, { sha: full }) : no(422, "No commit found"); }
    if (!refs.size) return no(409, "Git Repository is empty.");
    if ((r = /^\/git\/ref\/heads\/(.+)$/.exec(p))) { const sha = refs.get(r[1]!), then = state.afterBranch; state.afterBranch = null; then?.(); return sha ? say(200, { ref: `refs/heads/${r[1]}`, object: { type: "commit", sha } }) : no(404, "Not Found"); }
    if ((r = /^\/git\/refs\/heads\/(.+)$/.exec(p)) && m === "PATCH") {
      if (!refs.has(r[1]!)) return no(422, "Reference does not exist");
      if (state.protected && r[1] === "main") return no(422, "Protected branch update failed");
      if (!body.force && !ancestors(body.sha).has(refs.get(r[1]!)!)) return no(422, "Update is not a fast forward");
      refs.set(r[1]!, body.sha); return say(200, {});
    }
    if (p === "/git/refs" && m === "POST") { const n = body.ref.replace("refs/heads/", ""); if (refs.has(n)) return no(422, "Reference already exists"); refs.set(n, body.sha); return say(201, {}); }
    if ((r = /^\/git\/commits\/(\w+)$/.exec(p))) { const c = commits.get(r[1]!); return c ? say(200, { sha: r[1], tree: { sha: c.tree }, message: c.message, author: { name: c.author }, parents: c.parents.map((sha) => ({ sha })) }) : no(404, "Not Found"); }
    if (p === "/git/commits") return trees.has(body.tree) ? say(201, { sha: commit(body.tree, body.parents, body.message) }) : no(422, "Tree SHA does not exist");
    if ((r = /^\/git\/trees\/(\w+)$/.exec(p))) { const t = trees.get(r[1]!); return t ? say(200, { sha: r[1], truncated: false, tree: [...new Set([...t.keys()].filter((f) => f.includes("/")).map((f) => f.slice(0, f.lastIndexOf("/"))))].map((d) => ({ path: d, type: "tree", mode: "040000", sha: "0" })).concat([...t].map(([path, f]) => ({ path, type: "blob", mode: f.mode, sha: f.sha, size: blobs.get(f.sha)!.length }))) }) : no(404, "Not Found"); }
    if (p === "/git/trees") {
      const f: Files = new Map(body.base_tree ? trees.get(body.base_tree) : []);
      for (const e of body.tree) { if (e.sha === null) { if (!f.delete(e.path)) return no(422, "GitRPC::BadObjectState"); } else { const sha = e.content !== undefined ? blob(Buffer.from(e.content)) : e.sha; if (!blobs.has(sha)) return no(422, "tree.sha is not a valid blob"); f.set(e.path, { sha, mode: e.mode }); } }
      return say(201, { sha: tree(f) });
    }
    if (p === "/git/blobs") return say(201, { sha: blob(Buffer.from(body.content, body.encoding === "base64" ? "base64" : "utf8")) });
    if ((r = /^\/git\/blobs\/(\w+)$/.exec(p))) { const d = blobs.get(r[1]!); if (!d) return no(404, "Not Found"); res.writeHead(200); return res.end(d); }
    if ((r = /^\/tarball\/(\w+)$/.exec(p))) { res.writeHead(200, { "content-type": "application/x-gzip" }); return res.end(tar(files(r[1]!))); }
    if (p === "/pulls" && m === "GET") { const h = at.searchParams.get("head")?.split(":")[1]; return say(200, pulls.filter((x) => x.state === "open" && (!h || x.head === h)).map(view)); }
    if (p === "/pulls") { if (!refs.has(body.head)) return no(422, "Validation Failed"); if (pulls.some((x) => x.state === "open" && x.head === body.head)) return no(422, "A pull request already exists"); const x = open(body.head, body.title); x.body = body.body; return say(201, view(x)); }
    if ((r = /^\/pulls\/(\d+)$/.exec(p))) { const x = pulls[Number(r[1]) - 1]; if (!x) return no(404, "Not Found"); if (m === "PATCH") Object.assign(x, body); return say(200, view(x)); }
    if ((r = /^\/pulls\/(\d+)\/files$/.exec(p))) { const x = pulls[Number(r[1]) - 1]; if (!x) return no(404, "Not Found"); const a = files(refs.get(x.base)!), b = files(refs.get(x.head)!); return say(200, [...new Set([...a.keys(), ...b.keys()])].filter((f) => a.get(f)?.sha !== b.get(f)?.sha).map((filename) => ({ filename }))); }
    if ((r = /^\/pulls\/(\d+)\/merge$/.exec(p))) { const x = pulls[Number(r[1]) - 1]!; if (body.sha !== refs.get(x.head)) return no(409, "Head branch was modified. Review and try the merge again."); return say(200, { merged: true, sha: mergePull(x.number) }); }
    return no(404, `Not Found: ${m} ${p}`);
  }
  const server = createServer((q, s) => void handle(q, s).catch((e) => { s.writeHead(500); s.end(String(e)); }));
  await new Promise<void>((done) => server.listen(port, "127.0.0.1", done));
  const hook = (to: string, event: string, body: any, secret = app.webhook_secret) => { const data = JSON.stringify(body); return fetch(`${to}/github/webhook`, { method: "POST", headers: { "content-type": "application/json", "x-github-event": event, "x-hub-signature-256": `sha256=${createHmac("sha256", secret).update(data).digest("hex")}` }, body: data }); };
  return { url, token, repo, push, text, files, refs, pulls, statuses, deployments, issues, calls, state, app, open, mergePull, hook, end: () => { server.closeAllConnections(); server.close(); } };
}
