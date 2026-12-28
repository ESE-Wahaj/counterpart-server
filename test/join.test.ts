import assert from "node:assert/strict";
import { test } from "node:test";
import { browser } from "./guide/browser.mjs";
import { until, world } from "./helpers.ts";

test("somebody who joins through a link sees the project at once, without loading the page again", async (c) => {
  const w = await world(), ali = await w.person("Ali", "web"), sara = await w.signup("Sara");
  const link = (await ali.browser.post(`/orgs/${w.org}/invites`, { project: w.project, projectRole: "write" })).url as string;
  const b = await browser(); c.after(() => b.end());
  const [name, ...value] = sara.cookie.split("=");
  await b.cmd("Network.setCookie", { url: w.url, name, value: value.join("=") });
  await b.go(link, 500);
  const press = `(() => { const x = [...document.querySelectorAll("button")].find((x) => x.textContent.startsWith("Join as Sara")); x?.click(); return Boolean(x); })()`;
  await until("the button", () => b.js(press));
  await until("the project's page", () => b.js(`location.pathname === "/${w.org}/shop" && document.body.innerText.includes("Connect your computer")`), 10_000);
  assert.deepEqual(b.logs.filter((x: string) => x.startsWith("ERR")), []);
});
