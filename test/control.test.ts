import assert from "node:assert/strict";
import { test } from "node:test";
import { Browser, PASSWORD, pass, until, world, write } from "./helpers.ts";

test("the control room: only its admins get in, and it never shows a team's work", async (c) => {
  const w = await world({}); c.after(() => w.end());
  const ann = await w.person("Ann", "server"), bo = await w.person("Bo", "app");
  assert.equal((await ann.browser.get("/me")).super, true, "the first person runs the server");
  assert.equal((await bo.browser.get("/me")).super, false);
  for (const p of ["", "/people", "/projects", "/work", "/log", "/events"]) await assert.rejects(bo.browser.get(`/admin${p}`), /Only an admin of this server/);
  // The same person's programs and agents are not admins, whatever they ask for.
  for (const token of [ann.local.token, ann.account]) assert.equal((await fetch(`${w.url}/api/admin/people`, { headers: { authorization: `Bearer ${token}` } })).status, 403);
  write(ann.root, { "a.js": "const secretPlan = 1;" }); await ann.ws.publish("start", pass);
  await ann.api.post("notes", { title: "Private thought", body: "the body of a note" });
  await bo.api.post("requests", { title: "Login", need: "a long private description", to: "Ann" });
  const all = JSON.stringify(await Promise.all(["", "/people", "/projects", "/work", "/log"].map((p) => ann.browser.get(`/admin${p}`))));
  assert.match(all, /Login/); assert.doesNotMatch(all, /secretPlan|body of a note|private description/);
  const o = await ann.browser.get("/admin");
  assert.deepEqual([o.totals.people, o.totals.projects, o.totals.asked, o.totals.waiting, o.days.length, o.days.at(-1).versions], [2, 1, 1, 1, 30, 1]);
  assert.equal((await ann.browser.get("/admin/people?q=bo%25")).length, 0, "signs in a search are only text");
  assert.equal((await ann.browser.get("/admin/people?q=BO")).length, 1);
});

test("an admin can pause a person, and everything they had works again afterwards", async (c) => {
  const w = await world({}); c.after(() => w.end());
  const ann = await w.person("Ann", "server"), bo = await w.person("Bo", "app"), to = (id: string, a: string, body = {}) => ann.browser.post(`/admin/people/${id}/${a}`, body);
  await to(bo.id, "pause");
  await assert.rejects(bo.browser.get("/me"), /Sign in|sign-in/);
  await assert.rejects(bo.api.get("brief"), (e: any) => e.status === 403 && /paused/.test(e.message));
  await assert.rejects(bo.browser.post("/login", { email: "bo@test.example", password: PASSWORD }), /account is paused/);
  await assert.rejects(bo.browser.post("/login", { email: "bo@test.example", password: "not the password" }), /do not match/, "a stranger does not learn that the account is paused");
  await to(bo.id, "resume");
  await bo.browser.post("/login", { email: "bo@test.example", password: PASSWORD }); await bo.api.get("brief");
  await to(bo.id, "signout");
  await assert.rejects(bo.api.get("brief"), (e: any) => e.status === 401);
  await assert.rejects(to(ann.id, "pause"), /your own account/);
  // Handing over needs the password, and the server is never left without an admin.
  await assert.rejects(to(bo.id, "promote"), /not your password/); await assert.rejects(to(ann.id, "demote", { password: PASSWORD }), /Someone has to run/);
  await to(bo.id, "promote", { password: PASSWORD }); await assert.rejects(to(bo.id, "pause"), /Take that away first/);
  await to(ann.id, "demote", { password: PASSWORD }); await assert.rejects(ann.browser.get("/admin"), /Only an admin/);
  assert.match(w.admin("make-admin", "ann@test.example"), /control room/); await ann.browser.get("/admin");
  const { url } = await to(bo.id, "reset", { password: PASSWORD }), b = new Browser({ server: w.url });
  await b.post("/reset", { code: url.split("/").at(-1), password: "another long password" }); assert.equal((await b.get("/me")).name, "Bo");
  assert.deepEqual((await ann.browser.get("/admin/log")).filter((l: any) => l.server).map((l: any) => l.action).reverse(), ["person.pause", "person.resume", "person.signout", "person.promote", "person.demote", "person.promote", "person.reset"]);
});

test("a paused project can be read but not changed, and an admin who enters is seen", async (c) => {
  const w = await world({}); c.after(() => w.end());
  const root = await w.signup("Root"), ann = await w.person("Ann", "server"), bo = await w.person("Bo", "app"), P = `/admin/projects/${w.project}`;
  write(ann.root, { "a.js": "1" }); await ann.ws.publish("start", pass);
  const id = (await bo.api.post("requests", { title: "Login", need: "x", to: "Ann" })).id; await ann.browser.post(`requests/${id}/approve`);
  const { attempt } = await ann.api.post(`requests/${id}/claim`);
  await assert.rejects(root.post(`${P}/pause`), /Say why/); await root.post(`${P}/pause`, { reason: "exam week" });
  await ann.api.get("brief"); assert.equal((await bo.browser.get("/me")).projects[0].paused, "exam week");
  write(ann.root, { "a.js": "2" });
  await assert.rejects(ann.ws.publish("more", pass), /paused this project: exam week/);
  for (const call of [() => bo.api.post("requests", { title: "B", need: "y" }), () => ann.api.post(`requests/${id}/progress`, { attempt, text: "x" }), () => ann.api.post("notes", { title: "n", body: "b" })]) await assert.rejects(call(), /exam week/);
  await root.post(`${P}/resume`);
  // The build that was running went back in line, so nothing is lost.
  await assert.rejects(ann.api.post(`requests/${id}/progress`, { attempt }), (e: any) => e.status === 409);
  await ann.api.post(`requests/${id}/claim`); assert.equal((await ann.ws.publish("more", pass)).status, "published");
  root.project = w.project; await assert.rejects(root.get("brief"), /No such project/);
  await assert.rejects(root.post(`${P}/enter`), /not your password/); await assert.rejects(root.post(`${P}/enter`, { password: PASSWORD }), /has not let you in/); await ann.browser.raw("PUT", `/orgs/${w.org}`, { support: true }); await root.post(`${P}/enter`, { password: PASSWORD }); await root.get("brief");
  assert.ok((await ann.browser.get(`/orgs/${w.org}/audit`)).some((a: any) => a.action === "server.enter"), "the team can see it");
  await root.post(`/admin/work/${w.project}/request/${id}/stop`); await assert.rejects(root.post(`/admin/work/${w.project}/request/${id}/stop`), /already finished/);
  await assert.rejects(root.post(`${P}/delete`, { password: PASSWORD, name: "wrong" }), /Type the project/);
  await root.post(`${P}/delete`, { password: PASSWORD, name: "Shop" }); await assert.rejects(ann.browser.get("brief"), /No such project/);
});

test("the switches work at once, on every server, and outlive a restart", async (c) => {
  const w = await world({}); c.after(() => w.end());
  const ann = await w.person("Ann", "server"), bo = await w.person("Bo", "app"), set = (b: object) => ann.browser.raw("PUT", "/admin/settings", b);
  const id = (await bo.api.post("requests", { title: "Login", need: "x", to: "Ann" })).id; await ann.browser.post(`requests/${id}/approve`);
  await set({ building: false, message: "Back at nine", openSignup: false, projectMb: 1 });
  await assert.rejects(ann.api.post(`requests/${id}/claim`), (e: any) => e.status === 409 && /stopped AI building/.test(e.message));
  assert.deepEqual((await bo.browser.get("/me")).server, { message: "Back at nine", building: false, address: w.url, share: null });
  await assert.rejects(w.signup("Cy"), /need an invite/);
  write(ann.root, { "big.txt": "x".repeat(700) + Math.random(), "b.bin": Array.from({ length: 160_000 }, () => Math.random()).join("") }); await assert.rejects(ann.ws.publish("big", pass), /used all of its storage/);
  await w.halt(); await w.boot(); assert.equal((await fetch(`${w.url}/api/about`).then((r) => r.json())).openSignup, false);
  await assert.rejects(set({ projectMb: 0 }), /Pick between/); await set({ building: true, message: "" }); await until("building again", () => ann.api.post(`requests/${id}/claim`).catch(() => false));
});
