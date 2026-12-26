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
  const seen = new Set<string>();
  for (const path of list) {
    const r = await get(open, path), html = await r.text(), title = /<title>([^<]*)</.exec(html)![1]!, say = /name="description" content="([^"]*)"/.exec(html)![1]!;
    assert.equal(r.status, 200, path); assert.ok(html.includes(`<link rel="canonical" href="https://counter-part.org${path}">`), path); assert.equal(html.match(/<h1/g)?.length, 1, `${path} has one main heading`);
    assert.ok(!seen.has(title) && !seen.has(say), `${path} has its own title and description`); seen.add(title).add(say); assert.ok(title.length <= 65, `${path}: the title is ${title.length} characters`);
    JSON.parse(/<script type="application\/ld\+json">(.*?)<\/script>/s.exec(html)![1]!);
    // Every link on the page to this site leads to something.
    for (const [, to] of html.matchAll(/(?:href|src)="(\/[^"#]*)/g)) { if (/^\/(signup|login|home)$/.test(to!)) continue; const x = await get(open, to!); assert.equal(x.status, 200, `${path} links to ${to}`); if (to !== "/" && !to!.startsWith("/docs/") && !list.includes(to!)) assert.doesNotMatch(await x.text(), /<div id="root"><\/div>/, `${path} links to ${to}, which is not there`); }
  }
});
test("the documentation says when a page does not exist, and is there as plain text", { skip }, async () => {
  const none = await get(open, "/docs/no-such-page/"); assert.equal(none.status, 404); assert.match(await none.text(), /does not exist/);
  assert.match(await (await get(open, "/docs/llms.txt")).text(), /## Reference/); assert.match(await (await get(open, "/docs/quick-start.md")).text(), /^# Quick start/);
  const css = readdirSync("app/dist/docs/assets").find((f) => f.endsWith(".css"))!; assert.match((await get(open, `/docs/assets/${css}`)).headers.get("cache-control") ?? "", /immutable/);
  assert.match(readFileSync("app/dist/docs/sitemap.xml", "utf8"), /https:\/\/docs\.counter-part\.org\/quick-start\//);
});
