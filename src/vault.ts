import { existsSync, lstatSync, mkdirSync, readdirSync, readFileSync, renameSync, rmdirSync, rmSync, writeFileSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import type { Api } from "./client/api.ts";
import { sha256 } from "./shared/crypto.ts";
import { isShareable } from "./shared/paths.ts";
import { type Brought, inVault, parcels, together, zip } from "./shared/zip.ts";

type List = Record<string, string>;
const listAt = (root: string) => join(root, ".counterpart", "files.json");
const readList = (root: string): List => { try { return JSON.parse(readFileSync(listAt(root), "utf8")); } catch { return {}; } };
const put = (file: string, data: string | Buffer) => { mkdirSync(dirname(file), { recursive: true }); const part = join(dirname(file), `.${process.pid}.part`); writeFileSync(part, data); renameSync(part, file); };
/** Every file of a vault. Links to other places are not followed. */
function walk(root: string, inside = ""): string[] {
  return readdirSync(join(root, inside), { withFileTypes: true }).flatMap((e) => { const f = inside ? `${inside}/${e.name}` : e.name; return e.name.startsWith(".") || e.name === "node_modules" ? [] : e.isDirectory() ? walk(root, f) : e.isFile() && inVault(f) ? [f] : []; });
}
const straight = (root: string, path: string) => { let at = root; return path.split("/").every((x) => { at = join(at, x); try { return !lstatSync(at).isSymbolicLink(); } catch { return true; } }); };
const sumOf = (file: string) => { try { return sha256(readFileSync(file)); } catch { return null; } };

/** Writes everything new. A file that somebody changed since the last time is never written over. Those are returned. */
async function write(api: Api, root: string, list: List, sent: List = {}): Promise<{ pages: number; kept: string[] }> {
  const texts = await api.get<Record<string, string>>("vault?as=json"), files = await api.get<{ path: string; hash: string }[]>("attachments"), first = !Object.keys(list).length, kept: string[] = [];
  const has = new Set(Object.keys(texts).map((f) => f.toLowerCase())), want: [string, string, () => Promise<string | Buffer>][] = Object.entries(texts).map(([f, t]) => [f, sha256(Buffer.from(t)), async () => t]);
  for (const { path, hash } of files) if (!has.has(path.toLowerCase())) want.push([path, hash, async () => { const d = Buffer.from(await (await api.raw("GET", `attachments/${path.split("/").map(encodeURIComponent).join("/")}`)).arrayBuffer()); if (sha256(d) !== hash) throw new Error(`${path} did not arrive whole. Try again.`); return d; }]);
  for (const [f] of want) if (!isShareable(f)) throw new Error(`The server sent an unsafe file name: ${f}`);
  const names = new Set(want.map(([f]) => f));
  for (const [f, sum] of Object.entries(list)) if (!names.has(f)) {
    const is = straight(root, f) ? sumOf(join(root, f)) : null;
    if (is === sum) { rmSync(join(root, f)); for (let d = dirname(f); d !== "."; d = dirname(d)) try { rmdirSync(join(root, d)); } catch { break; } }
    if (is === null || is === sum) delete list[f];
  }
  for (const [f, sum, get] of want) {
    if (!straight(root, f)) { kept.push(f); continue; }
    const is = sumOf(join(root, f));
    if (is !== sum) { if (is !== null && is !== list[f] && is !== sent[f]) { kept.push(f); continue; } put(join(root, f), await get()); }
    list[f] = sum;
  }
  // Colours for the graph and a place for pictures, only where Obsidian has not been yet.
  if (first && !existsSync(join(root, ".obsidian"))) put(join(root, ".obsidian", "app.json"), JSON.stringify({ newFileLocation: "folder", newFileFolderPath: "Notes", attachmentFolderPath: "Attachments", alwaysUpdateLinks: true }));
  put(listAt(root), JSON.stringify(list)); return { pages: want.length, kept };
}
function open(folder: string) {
  const root = resolve(folder), old = existsSync(join(root, "Home.md")) && existsSync(join(root, "Promises.md"));
  if (existsSync(root) && readdirSync(root).length && !existsSync(listAt(root)) && !old) throw new Error(`${root} already has other files in it. Pick an empty folder.`);
  mkdirSync(root, { recursive: true }); return root;
}
/** Writes the whole vault as a folder of linked Markdown, ready to open in Obsidian. */
export async function saveVault(api: Api, folder: string): Promise<{ pages: number; kept: string[] }> { const root = open(folder); return write(api, root, readList(root)); }

async function send(api: Api, root: string, files: string[], dry: boolean, follows = false): Promise<Brought> {
  const all: Brought[] = []; api.patience = 120_000;
  for (const part of parcels(files.map((f) => [f, readFileSync(join(root, f))]))) all.push(await (await api.raw("POST", `vault?as=is${dry ? "&dry=1" : ""}${follows ? "&follows=1" : ""}`, Buffer.from(zip(part)))).json() as Brought);
  return all.length ? together(all) : { added: [], changed: [], put_together: [], both_kept: [], left_alone: [], wait_for_a_person: [], decisions: [], files: [], same: 0, skipped: [] };
}
/** Brings a vault in, for example one from Obsidian that the team already has. With `dry`, it says what would happen and changes nothing. */
export async function addVault(api: Api, folder: string, dry = false): Promise<Brought> {
  const root = resolve(folder); if (!existsSync(root)) throw new Error(`There is no folder ${root}.`);
  return send(api, root, walk(root).sort(), dry);
}
/** Both ways: what changed in the folder goes to the team, then what the team changed is written into the folder. */
export async function syncVault(api: Api, folder: string): Promise<Brought & { pages: number; kept: string[] }> {
  const root = open(folder), list = readList(root), sent: List = {};
  const changed = walk(root).filter((f) => { const s = sumOf(join(root, f)); if (!s || s === list[f]) return false; sent[f] = s; return true; });
  const r = await send(api, root, changed, false, true);
  // What was refused stays as the person wrote it.
  for (const s of r.skipped) delete sent[s.file];
  return { ...r, ...(await write(api, root, list, sent)) };
}
export function say(r: Brought, dry = false): string {
  const some = (l: string[]) => l.slice(0, 40).map((t) => `\n  ${t}`).join("") + (l.length > 40 ? `\n  and ${l.length - 40} more` : ""), n = (c: number, w: string) => `${c} ${w}${c === 1 ? "" : "s"}`;
  return [
    r.added.length || dry ? `${dry ? "Would add" : "Added"} ${n(r.added.length, "note")}${dry ? some(r.added) : "."}` : "", r.changed.length ? `${dry ? "Would change" : "Changed"} ${n(r.changed.length, "note")}:${some(r.changed)}` : "",
    r.put_together.length ? `Both sides changed these, and the changes fit together:${some(r.put_together)}` : "", r.both_kept.length ? `Two people changed the same lines, so both texts are kept. Compare them:${some(r.both_kept)}` : "",
    r.files.length ? `${dry ? "Would bring in" : "Brought in"} ${n(r.files.length, "file")}.` : "", r.left_alone.length ? `Left alone, because these are here already with other content:${some(r.left_alone)}` : "",
    r.wait_for_a_person.length ? `These are decisions. They wait until a person accepts them in the app:${some(r.wait_for_a_person)}` : "", r.skipped.length ? `Not taken over:${r.skipped.slice(0, 40).map((s) => `\n  ${s.file}: ${s.why}`).join("")}` : "", dry ? "Nothing was changed." : "",
  ].filter(Boolean).join("\n");
}
