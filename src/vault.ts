import { existsSync, mkdirSync, readdirSync, readFileSync, writeFileSync } from "node:fs";
import { basename, dirname, join, resolve } from "node:path";
import type { Api } from "./client/api.ts";
import { isShareable } from "./shared/paths.ts";

/** Writes the whole vault as a folder of linked Markdown, ready to open in Obsidian. */
export async function saveVault(api: Api, folder: string): Promise<number> {
  const to = resolve(folder);
  if (existsSync(to) && readdirSync(to).length && !existsSync(join(to, "Home.md"))) throw new Error(`${to} already has other files in it. Pick an empty folder.`);
  const files = Object.entries(await api.get<Record<string, string>>("vault?as=json"));
  for (const [path, text] of files) {
    if (!isShareable(path)) throw new Error(`The server sent an unsafe file name: ${path}`);
    mkdirSync(dirname(join(to, path)), { recursive: true }); writeFileSync(join(to, path), text);
  }
  return files.length;
}
/** One Markdown file as a note, with links the way Counterpart writes them. Null when it is a page the vault makes by itself. */
export function readNote(path: string, text: string): { title: string; kind: string; body: string } | null {
  const front = /^---\r?\n([\s\S]*?)\r?\n---\r?\n?/.exec(text), field = (k: string) => new RegExp(`^${k}: *(.*)$`, "m").exec(front?.[1] ?? "")?.[1]?.trim();
  if (/\[(request|code)\]/.test(field("tags") ?? "")) return null;
  let title = field("title") ?? "";
  if (title.startsWith('"')) try { title = JSON.parse(title); } catch { title = ""; }
  const kind = field("kind") ?? "";
  const body = (front ? text.slice(front[0].length) : text).trim()
    .replace(/\[\[Requests\/(\d+) [^\]|]*(?:\|[^\]]*)?\]\]/g, "[[#$1]]").replace(/\[\[Code\/([^\]|]+)(?:\|[^\]]*)?\]\]/g, "[[$1]]").replace(/\[\[(?:Notes|Decisions|Handoffs)\/([^\]|]+)(?:\|([^\]]*))?\]\]/g, (_, f, l) => `[[${l ?? f}]]`);
  return { title: title || basename(path, ".md"), kind: ["decision", "handoff"].includes(kind) ? kind : "note", body };
}
/** Brings Markdown notes in, for example an Obsidian vault the team already has. Never replaces a note that exists. With `only`, it says what would happen and changes nothing. */
export async function addVault(api: Api, folder: string, only = false) {
  const root = resolve(folder), have = new Set((await api.get<{ title: string }[]>("notes")).map((n) => n.title.toLowerCase())), added: string[] = [], kept: string[] = [], decisions: string[] = [];
  if (!existsSync(root)) throw new Error(`There is no folder ${root}.`);
  const own = existsSync(join(root, "Home.md")) && existsSync(join(root, "Promises.md"));
  api.patience = 180_000; // the server spreads out many notes at once
  for (const f of readdirSync(root, { recursive: true, encoding: "utf8" }).map((f) => f.replaceAll("\\", "/")).sort()) {
    if (!/\.md$/i.test(f) || f.split("/").some((x) => x.startsWith("."))) continue;
    if (own && ["Home.md", "Promises.md", "Versions.md", "Production.md", "Routes and settings.md"].includes(f)) continue;
    const n = readNote(f, readFileSync(join(root, f), "utf8"));
    if (!n) continue;
    if (have.has(n.title.toLowerCase())) { kept.push(n.title); continue; }
    if (n.kind === "decision") decisions.push(n.title);
    if (!only) await api.post("notes", n); have.add(n.title.toLowerCase()); added.push(n.title);
  }
  return { added, kept, decisions };
}
