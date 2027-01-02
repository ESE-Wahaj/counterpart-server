import assert from "node:assert/strict";
import { existsSync, readdirSync, readFileSync } from "node:fs";
import { after, before, test } from "node:test";
import { world } from "./helpers.ts";

const built = existsSync("app/dist/about/index.html") && existsSync("app/dist/docs/index.html"), skip = built ? false : "the website and documentation are not in this copy";
let open: Awaited<ReturnType<typeof world>>, own: Awaited<ReturnType<typeof world>>, ali: any;
const get = (w: { url: string }, path: string, cookie = "") => fetch(w.url + path, { headers: { cookie }, redirect: "manual" });
before(async () => { [open, own] = await Promise.all([world({ WEBSITE_FIRST: "1" }), world()]); ali = await open.person("Ali", "web"); await own.person("Sara", "web"); });
after(() => Promise.all([open?.end(), own?.end()]));

test("a public server shows its website to everyone, and the app has its own address", { skip }, async () => {
  for (const cookie of ["", ali.browser.cookie]) assert.match(await (await get(open, "/", cookie)).text(), /How it works/);
  assert.match(await (await get(open, "/home", ali.browser.cookie)).text(), /<div id="root"><\/div>/);
  const about = await get(open, "/about/"); assert.equal(about.status, 308); assert.equal(about.headers.get("location"), "/");
  assert.equal((await (await get(open, "/api/about")).json()).signedIn, false); assert.equal((await (await get(open, "/api/about", ali.browser.cookie)).json()).signedIn, true);
  assert.equal((await (await get(open, "/api/about", ali.browser.cookie.replace(/=.*/, "=ended"))).json()).signedIn, false, "an old cookie does not count");
  assert.equal((await get(own, "/about/")).status, 200, "a team's own server keeps it there");
});
test("search engines may read a public server, and never a team's own", { skip }, async () => {
  const robots = await (await get(open, "/robots.txt")).text(); assert.match(robots, /Sitemap: http/); assert.doesNotMatch(robots, /Disallow: \/\n/);
  assert.match(await (await get(own, "/robots.txt")).text(), /Disallow: \/\n/); assert.match(await (await get(open, "/home")).text(), /content="noindex"/);
  const list = [...(await (await get(open, "/sitemap.xml")).text()).matchAll(/<loc>https:\/\/counter-part\.org([^<]*)<\/loc>/g)].map((m) => m[1]!); assert.ok(list.length >= 7);
  // No page that we list may be closed to search engines: "/mcp" once closed "/mcp-server/" too.
  const closed = [...robots.matchAll(/^Disallow: (\S+)$/gm)].map((m) => m[1]!), shut = (p: string) => closed.some((c) => c.endsWith("$") ? p === c.slice(0, -1) : p.startsWith(c));
  assert.deepEqual(list.filter(shut), []); for (const p of ["/api/about", "/mcp", "/mcp/ali/shop", "/oauth/token"]) assert.ok(shut(p), `${p} stays closed`);
  const seen = new Set<string>();
  for (const path of list) {
    const r = await get(open, path), html = await r.text(), title = /<title>([^<]*)</.exec(html)![1]!, say = /name="description" content="([^"]*)"/.exec(html)![1]!;
    assert.equal(r.status, 200, path); assert.ok(html.includes(`<link rel="canonical" href="https://counter-part.org${path}">`), path); assert.equal(html.match(/<h1/g)?.length, 1, `${path} has one main heading`);
    assert.ok(!seen.has(title) && !seen.has(say), `${path} has its own title and description`); seen.add(title).add(say); assert.ok(title.length <= 65, `${path}: the title is ${title.length} characters`);
    JSON.parse(/<script type="application\/ld\+json">(.*?)<\/script>/s.exec(html)![1]!);
    // Every link on the page to this site leads to something.
    for (const [, to] of html.matchAll(/(?:href|src)="(\/[^"#]*)/g)) { if (/^\/(signup|login|home|buy|blog\/)$/.test(to!)) continue; // the blog comes from another program
      const x = await get(open, to!); assert.equal(x.status, 200, `${path} links to ${to}`); if (to !== "/" && !to!.startsWith("/docs/") && !list.includes(to!)) assert.doesNotMatch(await x.text(), /<div id="root"><\/div>/, `${path} links to ${to}, which is not there`); }
  }
});
test("the documentation says when a page does not exist, and is there as plain text", { skip }, async () => {
  const none = await get(open, "/docs/no-such-page/"); assert.equal(none.status, 404); assert.match(await none.text(), /does not exist/);
  assert.match(await (await get(open, "/docs/llms.txt")).text(), /## Reference/); assert.match(await (await get(open, "/docs/quick-start.md")).text(), /^# Quick start/);
  const css = readdirSync("app/dist/docs/assets").find((f) => f.endsWith(".css"))!; assert.match((await get(open, `/docs/assets/${css}`)).headers.get("cache-control") ?? "", /immutable/);
  assert.match(readFileSync("app/dist/docs/sitemap.xml", "utf8"), /https:\/\/docs\.counter-part\.org\/quick-start\//);
});
test("someone who searches for the app finds the download, and small pictures and news keys are real files", { skip }, async () => {
  const html = await (await get(open, "/download/")).text(), all = JSON.parse(/<script type="application\/ld\+json">(.*?)<\/script>/s.exec(html)![1]!)["@graph"], app = all.find((x: any) => x["@type"] === "SoftwareApplication");
  assert.equal(app.downloadUrl, "https://counter-part.org/download/"); assert.match(html, /<h1>Download Counterpart<\/h1>/);
  const icon = new Uint8Array(await (await get(open, "/favicon.ico")).arrayBuffer()); assert.deepEqual([...icon.slice(0, 4)], [0, 0, 1, 0], "favicon.ico is a picture, not a page");
  // A link to the Microsoft Store may only appear once the app is there.
  assert.equal(/apps\.microsoft\.com/.test(html), Boolean(app.installUrl));
  const key = readdirSync("app/dist").find((f) => /^[0-9a-f]{32}\.txt$/.test(f))!; assert.equal(await (await get(open, `/${key}`)).text(), key.slice(0, 32));
});
test("every feature page tells its story in pictures, can be read without a script, and every page leads to the Store", { skip }, async () => {
  const hub = await (await get(open, "/features/")).text(), parts = [...new Set([...hub.matchAll(/href="(\/features\/[a-z-]+\/)"/g)].map((m) => m[1]!))]; assert.ok(parts.length >= 15);
  for (const path of parts) { const html = await (await get(open, path)).text(), said = /class="tale-say"><ol>(.*?)<\/ol>/s.exec(html)?.[1]?.match(/<li>/g)?.length ?? 0; assert.ok(said >= 3, `${path} has a story`); assert.match(html, /How it goes/); }
  const script = /<script type="module" src="(\/about\/assets\/alive[^"]+)"/.exec(hub)![1]!; assert.equal((await get(open, script)).status, 200);
  for (const path of ["/", "/features/", "/compare/", "/download/", "/about/post.html"]) { const html = await (await get(open, path)).text(); assert.match(html, /https:\/\/apps\.microsoft\.com\/detail\/9nl31dr54wdt/i, `${path} leads to the Store`); }
});
test("the download page and the install lines give out the same files, with their fingerprints", { skip }, async () => {
  const r = JSON.parse(readFileSync(new URL("../app/site/release.json", import.meta.url), "utf8")), page = await (await get(open, "/download/")).text(), ps = await (await get(open, "/install.ps1")).text(), sh = await (await get(open, "/install.sh")).text();
  assert.ok(page.includes(`/releases/download/${r.windows.release}/Counterpart_x64-setup.exe"`)); for (const f of Object.keys(r.files).filter((f) => !f.endsWith(".exe"))) assert.ok(page.includes(`/releases/download/v${r.version}/${f}"`), f);
  assert.ok(ps.includes(`/releases/download/${r.windows.release}/$file`) && ps.includes(`$version = '${r.windows.version}'`) && ps.includes(r.files["Counterpart_x64-setup.exe"])); assert.ok(sh.includes(`version='${r.version}'`) && sh.includes(r.files["Counterpart_mac-apple.dmg"])); assert.doesNotMatch(ps + sh, /__[A-Z]/);
});
