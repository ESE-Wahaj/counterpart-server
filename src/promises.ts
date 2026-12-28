import { readFileSync } from "node:fs";
import { basename } from "node:path";
import { Api } from "./client/api.ts";
import { findRoot, loadLocal } from "./client/config.ts";
import { callCases } from "./client/verify.ts";
import { groups, readApi } from "./shared/import.ts";
import type { Promised } from "./shared/types.ts";

/** A linked folder, or a build machine that only has a token. */
async function project(): Promise<{ api: Api; page: string }> {
  const { COUNTERPART_TOKEN: token, COUNTERPART_PROJECT: at } = process.env;
  if (!token || !at) { const l = loadLocal(findRoot()); return { api: new Api(l), page: `${l.server}/${l.org}/${l.slug}/promises` }; }
  const u = new URL(at), [org, slug] = u.pathname.split("/").filter(Boolean);
  if (u.protocol === "http:" && !/^(127(\.\d{1,3}){3}|localhost|\[::1\])$/.test(u.hostname)) throw new Error("COUNTERPART_PROJECT must be an https address.");
  const { projects } = await new Api({ server: u.origin, token }).get<{ projects: any[] }>("/me"), p = projects.find((x) => x.org === org && x.slug === slug);
  if (!p) throw new Error(`This token does not open ${org}/${slug}.`);
  return { api: new Api({ server: u.origin, token, project: p.id }), page: `${u.origin}/${org}/${slug}/promises` };
}
/** Returns whether all is well, so a build can stop on it. */
export async function promises([action, file]: string[], opt: { url?: string; header?: string[]; writes?: boolean; "dry-run"?: boolean }): Promise<boolean> {
  if (action === "import" && file) {
    const r = readApi(readFileSync(file, "utf8")), ready = r.found.filter((f) => !f.left.length), open = r.found.filter((f) => f.left.length);
    console.log(`${r.title} (${r.kind}): ${r.found.length} calls${r.base ? `, at ${r.base}` : ""}`);
    for (const f of ready) console.log(`  ${f.call.method} ${f.call.path} -> ${f.call.expect.status}   ${f.group}${f.note.length ? `\n      ${f.note.join(". ")}.` : ""}`);
    if (open.length) console.log(`\nNot added, because something has to be filled in. Import the file on the Promises page to do that:\n${open.map((f) => `  ${f.call.method} ${f.call.path}`).join("\n")}`);
    if (r.skipped.length) console.log(`\nLeft out:\n${r.skipped.map((s) => `  ${s}`).join("\n")}`);
    if (opt["dry-run"]) { console.log("\nNothing was changed."); return true; }
    if (!ready.length) return false;
    const { api, page } = await project(), done = await api.post("promises/import", { groups: groups(ready), from: basename(file) });
    console.log(`\nAdded ${done.calls} calls as ${done.promises.length} promises.${done.already ? ` ${done.already} were there already.` : ""}\n${page}`); return true;
  }
  if (action && action !== "check") throw new Error("Use: counterpart promises, counterpart promises import <file>, or counterpart promises check");
  const { api, page } = await project(), b = await api.get("brief"), all: Promised[] = [...b.promises, ...(b.stagingPromises ?? [])];
  if (!all.length) { console.log("There are no promises yet."); return true; }
  if (!action) { for (const p of all) console.log(`${p.works === true ? "✓" : p.works === false ? "✗" : "·"} #${p.id} ${p.title}\n${p.contract.map((c) => `      ${c.method} ${c.path} -> ${c.expect.status}`).join("\n")}`); return true; }
  const set = await api.get("staging"), url = (opt.url ?? set?.url ?? "").replace(/\/+$/, "");
  if (!url) throw new Error(`Say where the app runs: counterpart promises check --url https://staging.example.com\nOr set the address once, on ${page}`);
  if (!/^https?:$/.test(new URL(url).protocol)) throw new Error("The address must start with https:// or http://");
  const headers = Object.fromEntries((opt.header ?? []).map((h) => { const at = h.indexOf(":"); if (at < 1) throw new Error('Write a header as "Name: value".'); return [h.slice(0, at).trim(), h.slice(at + 1).trim()]; })), results = [];
  const hide = (t: string) => Object.values(headers).map((v) => v.split(/\s+/).at(-1)!).filter((v) => v.length > 3).reduce((s, v) => s.replaceAll(v, "[hidden]"), t);
  if (set?.header && !headers[set.header]) console.log(`This project sends a ${set.header} header. Its value stays on the server, so give your own with --header.`);
  for (const p of all) {
    const run = p.contract.filter((c) => c.method === "GET" || opt.writes), left = p.contract.filter((c) => !run.includes(c)).map((c) => `– ${c.name}: not called, because it changes data`);
    const r = run.length ? await callCases(url, run, undefined, headers) : null, detail = hide([...(r ? [r.detail] : []), ...left].join("\n"));
    results.push({ id: p.id, ok: r ? r.ok : null, detail }); console.log(`#${p.id} ${p.title}\n${detail.split("\n").map((l) => `  ${l}`).join("\n")}`);
  }
  await api.post("promises/checked", { results }); const bad = results.filter((r) => r.ok === false).length;
  console.log(`\n${bad ? `${bad} of ${all.length} promises do not work at ${url}.` : `Nothing is broken at ${url}.`}`); return !bad;
}
