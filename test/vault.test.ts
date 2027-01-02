import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { existsSync, mkdirSync, readFileSync, renameSync, rmSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { after, before, test } from "node:test";
import { zip } from "../src/shared/zip.ts";
import { addVault, saveVault, syncVault } from "../src/vault.ts";
import { until, world, write } from "./helpers.ts";

let w: Awaited<ReturnType<typeof world>>, ali: any, sara: any, home = "";
const PNG = Buffer.from("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==", "base64");
before(async () => { w = await world({ VAULT_REST_MS: "300", VAULT_HOME: join(process.env.TEMP ?? process.env.TMPDIR ?? "/tmp", `counterpart-vaults-${process.pid}`) }); home = join(process.env.TEMP ?? process.env.TMPDIR ?? "/tmp", `counterpart-vaults-${process.pid}`); ali = await w.person("Ali", "web"); sara = await w.person("Sara", "mobile"); });
after(async () => { await w.end(); rmSync(home, { recursive: true, force: true }); });
const send = async (files: Record<string, string | Buffer>, q = "", who = ali) => { const r = await fetch(`${w.url}/api/projects/${w.project}/vault${q}`, { method: "POST", headers: { "x-counterpart": "1", cookie: who.browser.cookie, "content-type": "application/zip" }, body: zip(Object.entries(files).map(([f, d]) => [f, Buffer.from(d)] as const)) }); return { status: r.status, v: await r.json() as any }; };
const notes = async () => await ali.browser.get("notes") as any[], note = async (title: string) => ali.browser.get(`notes/${(await notes()).find((n) => n.title === title)!.number}`);

const VAULT: Record<string, string | Buffer> = {
  "My brain/.obsidian/app.json": "{}", "My brain/.trash/Old.md": "gone",
  "My brain/Start.md": "Welcome. See [[Ideas]] and [[Projects/Beta/Ideas|the other ideas]], [[Pricing#Free plan|free]], ![[boat.png|120]] and [plan](Projects/Alpha/Road%20map.md#Next).",
  "My brain/Projects/Alpha/Ideas.md": "---\ntags:\n  - product\n  - idea/big\naliases: [Thoughts]\nrating: 5\nrelated: \"[[Start]]\"\n---\n\nSell hats. ```\n[[Ideas]]\n```",
  "My brain/Projects/Beta/Ideas.md": "Sell shoes. ^block1", "My brain/Projects/Alpha/Road map.md": "# Next\nShip.",
  "My brain/Decisions/Pricing.md": "# Free plan\nTwo people never pay.", "My brain/Files/boat.png": PNG, "My brain/setup.exe": "MZ",
  "My brain/Bad.md": `The key is sk_live_${"a1B2".repeat(8)}`,
};
test("a vault from Obsidian comes in with folders, properties, names, links and pictures", async () => {
  const dry = await send(VAULT, "?dry=1"); assert.equal(dry.status, 200, JSON.stringify(dry.v)); assert.equal(dry.v.added.length, 5); assert.deepEqual(await notes(), []);
  const { v } = await send(VAULT); assert.deepEqual(v.added.sort(), ["Ideas", "Ideas (Beta)", "Pricing", "Road map", "Start"]); assert.deepEqual(v.files, ["Files/boat.png"]); assert.deepEqual(v.decisions, ["Pricing"]); assert.deepEqual(v.skipped.map((s: any) => s.file).sort(), ["Bad.md", "setup.exe"]);
  const start = await note("Start"); assert.equal(start.folder, "."); assert.equal(start.body, "Welcome. See [[Ideas]] and [[Ideas (Beta)|the other ideas]], [[Pricing#Free plan|free]], ![[boat.png|120]] and [[Road map#Next|plan]]."); assert.deepEqual(start.missing, []);
  const a = await note("Ideas"); assert.deepEqual([a.folder, a.tags, a.aliases], ["Projects/Alpha", ["product", "idea/big"], ["Thoughts"]]); assert.ok(a.backlinks.some((b: any) => b.title === "Start"));
  assert.deepEqual((await note("Ideas (Beta)")).aliases, ["Ideas"]); assert.equal((await note("Pricing")).state, "accepted", "a person brought it");
  const p = await fetch(`${w.url}/api/projects/${w.project}/attachments/boat.png`, { headers: { cookie: ali.browser.cookie } }); assert.equal(p.headers.get("content-type"), "image/png"); assert.deepEqual(Buffer.from(await p.arrayBuffer()), PNG);
  const twice = (await send(VAULT)).v; assert.deepEqual([twice.added, twice.changed, twice.left_alone, twice.files], [[], [], [], []], "the same vault again changes nothing"); assert.equal(twice.same, 6);
});
test("what goes out comes back without a change, and a change in a file finds its note", async () => {
  const to = join(w.dir, "out"); const r = await saveVault(ali.api, to); assert.ok(r.pages > 10 && !r.kept.length);
  const read = (f: string) => readFileSync(join(to, f), "utf8"), a = read("Projects/Alpha/Ideas.md");
  assert.match(a, /^---\ntitle: "Ideas"\nkind: note\n/); assert.match(a, /tags: \["note", "product", "idea\/big"\]\naliases: \["Thoughts"\]\ncounterpart: "[0-9a-f]{1,8}\/\d+@1"\nrating: 5\nrelated: "\[\[Start\]\]"\n---\n/); assert.deepEqual(readFileSync(join(to, "Files/boat.png")), PNG);
  for (const f of ["Start.md", "Decisions/Pricing.md", "Home.md", "Tables/Test cases.base", "How this vault works.md", ".obsidian/app.json"]) assert.ok(existsSync(join(to, f)), f);
  // Every plain link in a page leads to a file that is there.
  const same = await addVault(ali.api, to); assert.deepEqual([same.added, same.changed, same.left_alone, same.skipped, same.files], [[], [], [], [], []]);
  write(to, { "Projects/Alpha/Ideas.md": a.replace("Sell hats.", "Sell hats and caps."), "Projects/Gamma/New one.md": "Fresh. See [[Ideas]]." }); renameSync(join(to, "Projects/Alpha/Road map.md"), join(to, "Projects/Alpha/Way ahead.md"));
  const s = await syncVault(ali.api, to); assert.deepEqual([s.added, s.changed.sort(), s.kept], [["New one"], ["Ideas", "Way ahead"], []]);
  const n = await note("Ideas"); assert.match(n.body, /hats and caps/); assert.equal(n.edition, 2); assert.equal((await note("New one")).folder, "Projects/Gamma"); assert.match(read("Projects/Alpha/Ideas.md"), /@2"/); assert.ok(!existsSync(join(to, "Projects/Alpha/Road map.md")));
  assert.ok(!(await notes()).some((x) => x.title === "Road map"), "a renamed file is the same note");
});
test("two people change the same note: both changes are kept", async () => {
  await ali.browser.post("notes", { title: "Menu", body: "one\ntwo\nthree\nfour\nfive" }); const to = join(w.dir, "both"); await saveVault(sara.api, to); const f = join(to, "Notes/Menu.md"), n = await note("Menu"), text = readFileSync(f, "utf8");
  await ali.browser.post("notes", { number: n.number, edition: 1, title: "Menu", kind: "note", body: "ONE\ntwo\nthree\nfour\nfive" }); writeFileSync(f, text.replace("five", "FIVE"));
  let r = await syncVault(sara.api, to); assert.deepEqual(r.put_together, ["Menu"]); assert.equal((await note("Menu")).body, "ONE\ntwo\nthree\nfour\nFIVE"); assert.match(readFileSync(f, "utf8"), /ONE[\s\S]*FIVE/);
  const now = await note("Menu"); await ali.browser.post("notes", { number: n.number, edition: now.edition, title: "Menu", kind: "note", body: "ONE\nTWO by Ali\nthree\nfour\nFIVE" }); writeFileSync(f, readFileSync(f, "utf8").replace("two", "two by Sara"));
  r = await syncVault(sara.api, to); assert.deepEqual(r.both_kept, ["Menu (another version)"]); assert.match((await note("Menu")).body, /by Ali/); assert.match((await note("Menu (another version)")).body, /by Sara/);
  // A saved vault never writes over a file that was changed and not sent.
  writeFileSync(f, "mine, not finished"); assert.deepEqual((await saveVault(sara.api, to)).kept, ["Notes/Menu.md"]); assert.equal(readFileSync(f, "utf8"), "mine, not finished");
});
test("an agent's file only proposes a decision, a reader brings nothing, and a broken file breaks nothing", async () => {
  const to = join(w.dir, "agent"); mkdirSync(to); write(to, { "Decisions/Use Rust.md": "Fast.", "Why.md": "---\nkind: decision\n---\nBecause." }); const r = await addVault(sara.api, to); assert.deepEqual(r.wait_for_a_person.sort(), ["Use Rust", "Why"]); assert.equal((await note("Use Rust")).state, "proposed");
  const rita = await w.person("Rita", "", { role: "read" }); assert.equal((await send({ "a.md": "x" }, "", rita)).status, 403);
  const bad = await fetch(`${w.url}/api/projects/${w.project}/vault`, { method: "POST", headers: { "x-counterpart": "1", cookie: ali.browser.cookie, "content-type": "application/zip" }, body: "PK not a zip" }); assert.equal(bad.status, 400);
  const out = await send({ "../../evil.md": "x", "C:/evil.md": "x", "ok/fine.md": "good" }); assert.deepEqual(out.v.added, ["fine"]); assert.deepEqual(out.v.skipped.map((s: any) => s.file), ["C:/evil.md"]); assert.ok(!(await notes()).some((n) => n.title === "evil"));
  const svg = await send({ "Files/x.svg": "<svg xmlns='http://www.w3.org/2000/svg'><script>alert(1)</script></svg>", "Files/y.pdf": "%PDF" }, "?as=is"); assert.equal(svg.v.files.length, 2);
  // A picture with the same path in somebody else's vault does not take its place, and an erased one stops nobody.
  const other = await send({ "Files/boat.png": "other", "x/y.md": "y" }); assert.deepEqual([other.v.files, other.v.left_alone], [[], ["Files/boat.png"]]); const pdf = (await ali.browser.get("attachments")).find((a: any) => a.path === "Files/y.pdf"); await ali.browser.raw("DELETE", `blobs/${pdf.hash}`); assert.ok(!(await ali.browser.get("attachments")).some((a: any) => a.path === "Files/y.pdf"));
  const x = await fetch(`${w.url}/api/projects/${w.project}/attachments/Files/x.svg`, { headers: { cookie: ali.browser.cookie } }); assert.equal(x.status, 200, await x.clone().text()); assert.match(x.headers.get("content-disposition")!, /^attachment/); assert.equal(x.headers.get("x-content-type-options"), "nosniff"); assert.equal((await fetch(`${w.url}/api/projects/${w.project}/attachments/Files/x.svg`)).status, 401);
});
test("the installed app keeps a real folder, both ways, and removes nothing it did not write", async () => {
  await assert.rejects(ali.api.post("vault/folder", {}), /Only a person/); const d = await ali.browser.post("vault/folder", {}); assert.ok(d.path.startsWith(home), d.path); const at = (f: string) => join(d.path, f);
  assert.ok(existsSync(at("Home.md")) && existsSync(at("Projects/Alpha/Ideas.md")) && existsSync(at(".obsidian/graph.json"))); assert.deepEqual(readFileSync(at("Files/boat.png")), PNG);
  const quiet = await note("Ideas");
  // In: a new note and a changed one.
  write(d.path, { "Projects/Delta/From Obsidian.md": "Typed there. [[Ideas]]", "Files/map.png": Buffer.concat([PNG, Buffer.from("x")]) }); writeFileSync(at("Projects/Alpha/Ideas.md"), readFileSync(at("Projects/Alpha/Ideas.md"), "utf8").replace("caps", "scarves"));
  await until("the new note", async () => (await notes()).some((n) => n.title === "From Obsidian")); await until("the change", async () => /scarves/.test((await note("Ideas")).body)); assert.equal((await note("Ideas")).edition, quiet.edition + 1, "one save is one edition"); assert.equal((await note("From Obsidian")).folder, "Projects/Delta");
  // Out: a change in the app, and a new name takes the old file away.
  const n = await note("From Obsidian"); await ali.browser.post("notes", { number: n.number, edition: n.edition, title: "Renamed in the app", kind: "note", body: "New words" });
  await until("the renamed file", () => existsSync(at("Projects/Delta/Renamed in the app.md")) && !existsSync(at("Projects/Delta/From Obsidian.md"))); assert.match(readFileSync(at("Projects/Delta/Renamed in the app.md"), "utf8"), /New words/);
  // A person's own files stay, and a deleted file comes back, because deleting is done in Counterpart.
  write(d.path, { "todo.txt": "mine" }); rmSync(at("Start.md")); await ali.browser.post("notes", { title: "Another", body: "x" }); await until("the new page", () => existsSync(at("Notes/Another.md"))); await until("the deleted file is back", () => existsSync(at("Start.md"))); assert.equal(readFileSync(at("todo.txt"), "utf8"), "mine");
  // It comes to rest: nothing changes by itself.
  await new Promise((r) => setTimeout(r, 4000)); const before = (await notes()).map((x) => `${x.title}@${x.edition}`).sort(); await new Promise((r) => setTimeout(r, 5000)); assert.deepEqual((await notes()).map((x) => `${x.title}@${x.edition}`).sort(), before);
  const off = await ali.browser.post("vault/folder", { on: false }); assert.equal(off.path, null); assert.ok(existsSync(at("Home.md")), "the files stay");
});
test("search understands other words, and says which part answers", async () => {
  await ali.browser.post("notes", { title: "How a change goes live", body: "# Before\nAsk someone.\n\n# Release\nPush a tag. The pipeline builds the image and rolls it out to the servers." }); await ali.browser.post("notes", { title: "Team lunch", body: "Fridays at one, pizza." });
  const hits = await ali.browser.get(`search?q=${encodeURIComponent("how do we ship to production")}`); assert.equal(hits[0].title, "How a change goes live"); assert.match(hits[0].detail, /tag|pipeline|rolls/);
  assert.equal((await ali.browser.get(`search?q=${encodeURIComponent("Thoughts")}`))[0].title, "Ideas", "another name finds it too");
});
test("the command line brings a vault in, says so, and keeps it in step", async () => {
  const from = join(w.dir, "cli"); mkdirSync(from); write(from, { "Cli note.md": "Hello" });
  const run = (...a: string[]) => { const r = spawnSync(process.execPath, ["--disable-warning=ExperimentalWarning", join(import.meta.dirname, "../src/cli.ts"), "vault", ...a], { cwd: sara.root, encoding: "utf8", timeout: 60_000, windowsHide: true }); return r.stdout + r.stderr; };
  assert.match(run("add", from, "--dry-run"), /Would add 1 note[\s\S]*Cli note[\s\S]*Nothing was changed/); assert.match(run("add", from), /Added 1 note\./); assert.match(run("add", from), /here already/);
});
