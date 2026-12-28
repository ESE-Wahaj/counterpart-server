/** Tries the GitHub connection with the real GitHub, not the stand-in. Run by hand, with a repository made for testing:
 *    GITHUB_TOKEN=... node test/real-github.ts owner/repository
 *  It works on branches of its own, never on the main one, and removes them at the end.
 *  The server under test never gets the token: a small go-between on this computer adds it, and lets only this one repository through. */
import assert from "node:assert/strict";
import { randomBytes } from "node:crypto";
import { createServer } from "node:http";
import { pass, until, world, write } from "./helpers.ts";

const repo = process.argv[2] ?? "", token = process.env.GITHUB_TOKEN ?? "", api = "https://api.github.com", given = `ghp_${randomBytes(18).toString("hex")}`, OURS = ["counterpart/sync", "counterpart-context"], seen = new Map<string, number>();
if (!/^[\w.-]+\/[\w.-]+$/.test(repo) || !token) throw new Error("Use: GITHUB_TOKEN=... node test/real-github.ts owner/repository");
const gate = createServer(async (q, r) => {
  const parts: Buffer[] = []; for await (const d of q) parts.push(d as Buffer);
  if (q.headers.authorization !== `Bearer ${given}`) { r.writeHead(401).end("{}"); return; }
  if (!new RegExp(`^/repos/${repo.replace(/\./g, "\\.")}(/|\\?|$)`, "i").test(q.url!) || q.url!.includes("..")) { r.writeHead(404).end("{}"); return; }
  const a = await fetch(api + q.url, { method: q.method!, headers: { authorization: `Bearer ${token}`, accept: q.headers.accept ?? "", "user-agent": "counterpart-test", "x-github-api-version": String(q.headers["x-github-api-version"] ?? "") }, ...(parts.length ? { body: Buffer.concat(parts) } : {}) });
  const kind = `${q.method} ${q.url!.split("?")[0]!.slice(repo.length + 7).replace(/[0-9a-f]{40}/g, "{sha}").replace(/\/\d+/g, "/{n}")}`; seen.set(`${kind} ${a.status}`, (seen.get(`${kind} ${a.status}`) ?? 0) + 1);
  r.writeHead(a.status, { "content-type": a.headers.get("content-type") ?? "application/json", "x-ratelimit-remaining": a.headers.get("x-ratelimit-remaining") ?? "" }); r.end(Buffer.from(await a.arrayBuffer()));
});
await new Promise<void>((done) => gate.listen(0, "127.0.0.1", done));
const gh = async (method: string, path: string, body?: unknown) => { const r = await fetch(`${api}/repos/${repo}${path}`, { method, headers: { authorization: `Bearer ${token}`, accept: "application/vnd.github+json", "user-agent": "counterpart-test" }, ...(body ? { body: JSON.stringify(body) } : {}) }), t = await r.text(); return { status: r.status, v: t ? JSON.parse(t) : null }; };
const text = async (path: string, ref: string) => { const r = await gh("GET", `/contents/${path}?ref=${encodeURIComponent(ref)}`); return r.status === 404 ? null : Buffer.from(r.v.content, "base64").toString(); };
/** GitHub answers from copies that can be some seconds old. */
const reads = (path: string, ref: string, want: string) => until(`${path} on ${ref} to be ${JSON.stringify(want)}`, async () => (await text(path, ref)) === want, 45_000);
const ok = (what: string) => console.log(`✓ ${what}`);

const home = (await gh("GET", "")).v.default_branch as string, main = (await gh("GET", `/git/ref/heads/${home}`)).v.object.sha as string, branch = `try-${randomBytes(4).toString("hex")}`;
// A branch that was there before is somebody's work, so nothing is started.
for (const b of OURS) if ((await gh("GET", `/git/ref/heads/${b}`)).status !== 404) throw new Error(`The branch ${b} exists already. Use a repository that is only for this.`);
let said = "", made: number[] = [], w: Awaited<ReturnType<typeof world>> | undefined;
try {
  assert.equal((await gh("POST", "/git/refs", { ref: `refs/heads/${branch}`, sha: main })).status, 201);
  w = await world({ GITHUB_API_URL: `http://127.0.0.1:${(gate.address() as { port: number }).port}`, SERVER_KEY: "k".repeat(40) });
  const ali = await w.person("Ali", "everything"), b = ali.browser, link = async () => (await b.get("github")).link;
  const settled = async (want = "ok") => { const from = Date.now() - 1; await b.post("github/do/sync"); return until(`GitHub to be ${want}`, async () => { const l = await link(); if (l.state === "error" && l.checked > from) throw new Error(l.detail); return l.state === want && l.checked > from && l; }, 90_000); };
  const files = (await gh("GET", `/git/trees/${main}?recursive=1`)).v.tree.filter((t: any) => t.type === "blob").map((t: any) => t.path) as string[];
  await b.post("github", { repo, token: given, branch }); await settled();
  const here = (await b.get("graph")).nodes.filter((n: any) => n.kind === "file").map((n: any) => n.label), first = files.find((f) => here.includes(f) && /\.(js|ts|json|md)$/.test(f))!;
  assert.ok(first && here.length); assert.equal((await b.get(`file?path=${encodeURIComponent(first)}`)).content, await text(first, branch)); ok(`${here.length} of ${files.length} files came in, with the same content`);
  await gh("PUT", `/contents/from-github.txt`, { message: "A push on GitHub", content: Buffer.from("hello\n").toString("base64"), branch }); await settled();
  assert.equal((await b.get("file?path=from-github.txt")).content, "hello\n"); await ali.ws.pull(); ok("a push on GitHub reaches the team");
  write(ali.root, { "from-here.txt": "one\n" }); await ali.ws.publish("Shared here", pass); await settled();
  const pulls = (await gh("GET", `/pulls?state=open&base=${branch}`)).v; made = pulls.map((p: any) => p.number); assert.equal(pulls.length, 1); assert.equal(pulls[0].title, "Shared here"); await reads("from-here.txt", OURS[0]!, "one\n"); assert.equal(await text("from-here.txt", branch), null); ok("work shared here becomes a pull request, and the branch itself is untouched");
  write(ali.root, { "from-here.txt": "two\n" }); await ali.ws.publish("Shared again", pass); await settled(); assert.equal((await gh("GET", `/pulls?state=open&base=${branch}`)).v.length, 1); await reads("from-here.txt", OURS[0]!, "two\n"); ok("the same pull request grows");
  const before = (await b.get("brief")).version; await until("the merge", async () => { const m = await gh("PUT", `/pulls/${made[0]}/merge`, { merge_method: "squash" }); if (m.status !== 200) { if (!said.includes(m.v.message)) console.log(`  GitHub says ${m.status}: ${said = m.v.message}`); await new Promise((r) => setTimeout(r, 3000)); } return m.status === 200; }, 45_000); await settled(); await reads("from-here.txt", branch, "two\n"); assert.equal((await b.get("brief")).version, before); ok("it is merged on GitHub, and does not come back as new work");
  await b.post("github/do/set", { mode: "push", vault: true }); await b.post("notes", { title: "Kept on GitHub", body: "Yes" }); write(ali.root, { "from-here.txt": "three\n" }); await ali.ws.publish("Straight in", pass); await settled(); await reads("from-here.txt", branch, "three\n"); ok("pushing straight to the branch works");
  await until("the vault", () => text("Notes/Kept on GitHub.md", OURS[1]!), 60_000); ok("the copy of the team's memory is there");
  await b.post("github/do/disconnect"); assert.equal((await gh("GET", `/git/ref/heads/${home}`)).v.object.sha, main); ok(`${home} was never touched`);
} finally {
  // Stopped first, or it would put back what is removed here.
  await w?.end();
  for (const n of made) await gh("PATCH", `/pulls/${n}`, { state: "closed" });
  for (const x of [branch, ...OURS]) await gh("DELETE", `/git/refs/heads/${x}`);
  gate.close();
}
console.log([...seen].map(([k, n]) => `  ${String(n).padStart(3)} ${k}`).sort().join("\n"));
