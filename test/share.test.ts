import { after, before, test } from "node:test";
import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { PASSWORD, world } from "./helpers.ts";

// How the desktop app runs the server: seen at one address, inviting to another, and gone when the app is gone.
let w: Awaited<ReturnType<typeof world>>, ali: any;
const cert = "ab".repeat(32);
before(async () => { w = await world({ SHARE_URL: "https://192.0.2.7:4758/", SHARE_CERT: cert }); ali = await w.person("Ali", "web"); });
after(() => w.end());

test("invitations and password links lead to the shared address and carry the certificate", async () => {
  const invite = (await ali.browser.post(`/orgs/${w.org}/invites`, { project: w.project, projectRole: "write", uses: 1 })).url as string;
  assert.match(invite, new RegExp(`^https://192\\.0\\.2\\.7:4758/invite/[\\w-]+#cert=${cert}$`));
  const sara = await w.signup("Sara"), id = (await sara.get("/me")).id;
  assert.match((await ali.browser.post(`/admin/people/${id}/reset`, { password: PASSWORD })).url, new RegExp(`^https://192\\.0\\.2\\.7:4758/reset/[\\w-]+#cert=${cert}$`));
});
test("the server stops when the program that started it ends", async () => {
  const program = process.env.COUNTERPART_SERVER ?? `server/target/release/counterpart-server${process.platform === "win32" ? ".exe" : ""}`;
  const s = spawn(program, [], { env: { ...process.env, DATABASE_URL: w.db.url, LISTEN: "127.0.0.1:0", PUBLIC_URL: "http://127.0.0.1", STOP_WITH_PARENT: "1", DB_CONNECTIONS: "2" }, stdio: ["pipe", "pipe", "inherit"], windowsHide: true });
  await new Promise<void>((r, no) => { s.stdout!.on("data", (d) => String(d).includes("is ready") && r()); s.once("exit", (code) => no(new Error(`The server ended before it was ready (${code}).`))); });
  const gone = new Promise((r) => s.once("exit", r)); s.stdin!.end();
  assert.notEqual(await Promise.race([gone, new Promise((r) => setTimeout(r, 9000, "still running"))]), "still running");
});
