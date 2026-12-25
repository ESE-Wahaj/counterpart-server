import { existsSync, openSync, closeSync, readFileSync, readSync, readdirSync, statSync, writeFileSync } from "node:fs";
import { homedir } from "node:os";
import { basename, join } from "node:path";
import keys from "../../shared/keys.json" with { type: "json" };
import { sha256 } from "../shared/crypto.ts";
import type { Api } from "./api.ts";
import { stepsOf } from "./steps.ts";

/** Reads the conversation files that agents keep on this computer, takes out private things, and sends the rest to the project.
 *  Off until this person switches it on. Only conversations held in this folder, only from then on, never what tools printed. */
export interface Line { who: "person" | "agent" | "step"; at: number; text: string; file?: string }
export type Kind = "claude" | "codex" | "gemini";
export const NAMES: Record<Kind, string> = { claude: "Claude Code", codex: "Codex", gemini: "Gemini CLI" };
interface State { files: Record<string, { at: number; sent: number; title: string }> }

const KEYS = (keys as [string, string][]).map(([name, p]) => [name, new RegExp(p, "g")] as const);
const PRIVATE: [RegExp, string][] = [
  [/-----BEGIN [A-Z ]*PRIVATE KEY-----[\s\S]*?(-----END [A-Z ]*PRIVATE KEY-----|$)/g, "[hidden private key]"],
  [/\beyJ[\w-]{8,}\.[\w-]{8,}\.[\w-]{8,}/g, "[hidden token]"],
  [/(\b[a-z][a-z0-9+.-]*:\/\/[^\s:/@]+:)[^\s@/]+@/gi, "$1[hidden]@"],
  [/(\bBearer\s+)[\w.~+/=-]{12,}/gi, "$1[hidden]"],
  // Words such as DB_PASSWORD=..., "apiKey": "...", password is ...
  [/((?:pass(?:word|wd|phrase)?|secret|token|api[_-]?key|private[_-]?key|credential)s?["']?\s*(?:=|:|\bis\b)\s*["'`]?)(?!\[hidden)[^\s"'`,;)}]{6,}/gi, "$1[hidden]"],
  [/\b(?!git@)[\w.%+-]+@[a-z0-9-]+(?:\.[a-z0-9-]+)*\.[a-z]{2,}\b/gi, "[email]"],
];
/** Takes out keys, passwords, email addresses, this project's own secrets and the name of this computer's user folder. */
export function clean(text: string, secrets: string[] = []): string {
  let t = text;
  for (const s of secrets.filter((s) => s.length >= 6).sort((a, b) => b.length - a.length)) t = t.replaceAll(s, "[hidden]");
  for (const [name, p] of KEYS) t = t.replace(p, `[hidden ${name}]`);
  for (const [p, to] of PRIVATE) t = t.replace(p, to);
  for (const h of [homedir(), homedir().replaceAll("\\", "/"), homedir().replaceAll("\\", "\\\\")]) t = t.split(h).join("~");
  return t;
}
/** What the program around the agent adds to a person's words is not the person speaking. */
const spoken = (t: string) => t.replace(/<(system-reminder|environment_context|user_instructions|command-[a-z]+|local-command-[a-z]+|task-notification|ide_[a-z_]+|session_context)\b[^>]*>[\s\S]*?<\/\1>/g, "").trim();
const words = (c: unknown): string => typeof c === "string" ? c : Array.isArray(c) ? c.map((x) => (typeof x === "string" ? x : /^(text|input_text|output_text)$/.test(x?.type ?? "text") ? x?.text ?? "" : "")).filter(Boolean).join("\n\n") : "";

export function linesOf(kind: Kind, raw: string, root: string): Line[] {
  let j: any; try { j = JSON.parse(raw); } catch { return []; }
  const at = Date.parse(j.timestamp ?? "") || Date.now(), out: Line[] = [], say = (who: Line["who"], text: string) => { const t = who === "person" ? spoken(text) : text.trim(); if (t) out.push({ who, at, text: t }); };
  const inside = (f: string) => f && f !== "the project" && !/^([a-z]:|\/|~|\.\.)/i.test(f) ? f : undefined;
  const steps = (line: object) => { for (const s of stepsOf(JSON.stringify(line), root).steps) if (s.kind === "edit" || s.kind === "run") { const file = s.kind === "edit" ? inside(s.text.slice(8)) : undefined; out.push({ who: "step", at, text: s.text, ...(file ? { file } : {}) }); } };
  if (kind === "claude") {
    if (j.isMeta || j.isSidechain || j.isCompactSummary || (j.type !== "user" && j.type !== "assistant")) return [];
    if (j.type === "user") { if (!/^\[Request interrupted/.test(words(j.message?.content))) say("person", words(j.message?.content)); }
    else { say("agent", words(j.message?.content)); steps({ type: "assistant", message: { content: (j.message?.content ?? []).filter?.((c: any) => c.type === "tool_use") ?? [] } }); }
  } else if (kind === "codex") {
    const p = j.payload ?? {};
    if (j.type !== "response_item") return [];
    if (p.type === "message" && p.role === "assistant") say("agent", words(p.content));
    else if (p.type === "message" && p.role === "user") { const t = words(p.content); if (!/^\s*(# AGENTS\.md|<INSTRUCTIONS>)/.test(t)) say("person", t); }
    else if (/call$/.test(p.type ?? "")) {
      const text = String(p.input ?? p.arguments ?? "").replaceAll("\\n", "\n");
      for (const m of text.matchAll(/^\*\*\* (?:Add|Update|Delete) File: (.+)$/gm)) { const f = stepsOf(JSON.stringify({ type: "item.completed", item: { type: "file_change", changes: [{ path: m[1]!.trim() }] } }), root).steps[0]!.text.slice(8), file = inside(f); out.push({ who: "step", at, text: `Changes ${f}`, ...(file ? { file } : {}) }); }
      if (!/\*\*\* Begin Patch/.test(text)) { let c = ""; try { const a = JSON.parse(p.arguments ?? p.input); c = Array.isArray(a.command) ? a.command.at(-1) : a.command ?? a.cmd ?? ""; } catch { /* its newer form is a small program, whose changes are seen in the folder instead */ } if (c) out.push({ who: "step", at, text: `Runs ${String(c).replace(/\s+/g, " ").slice(0, 160)}` }); }
    }
  } else if (j.type === "user") say("person", words((Array.isArray(j.content) ? j.content : [j.content]).filter((c: any) => !c?.functionResponse)));
  // Gemini writes an answer twice: once with its words, once more with the tools it used.
  else if (j.type === "gemini") { if (j.toolCalls?.length) steps({ type: "assistant", message: { content: j.toolCalls.map((t: any) => ({ type: "tool_use", name: t.name, input: t.args })) } }); else say("agent", words(j.content)); }
  return out;
}

const walk = (dir: string, deep: number): string[] => { try { return readdirSync(dir, { withFileTypes: true }).flatMap((e) => (e.isDirectory() ? (deep ? walk(join(dir, e.name), deep - 1) : []) : e.name.endsWith(".jsonl") ? [join(dir, e.name)] : [])); } catch { return []; } };
const same = (a: string, b: string) => a.replaceAll("\\", "/").replace(/\/$/, "").toLowerCase() === b.replaceAll("\\", "/").replace(/\/$/, "").toLowerCase();
const codexCwd = new Map<string, string>();
/** The conversation files that belong to this folder and changed since then. */
export function conversations(root: string, since: number): { kind: Kind; file: string }[] {
  const h = homedir(), fresh = (f: string) => (statSync(f, { throwIfNoEntry: false })?.mtimeMs ?? 0) >= since, out: { kind: Kind; file: string }[] = [];
  const projects = join(process.env.CLAUDE_CONFIG_DIR ?? join(h, ".claude"), "projects"), mine = root.replace(/[^a-zA-Z0-9]/g, "-").toLowerCase();
  if (existsSync(projects)) for (const d of readdirSync(projects)) if (d.toLowerCase() === mine) out.push(...walk(join(projects, d), 0).filter(fresh).map((file) => ({ kind: "claude" as const, file })));
  for (const file of walk(join(process.env.CODEX_HOME ?? join(h, ".codex"), "sessions"), 3).filter(fresh)) {
    if (!codexCwd.has(file)) try { codexCwd.set(file, JSON.parse(head(file)).payload?.cwd ?? ""); } catch { continue; }
    if (same(codexCwd.get(file)!, root)) out.push({ kind: "codex", file });
  }
  const gemini = join(h, ".gemini", "tmp");
  if (existsSync(gemini)) for (const d of readdirSync(gemini)) { let at = ""; try { at = readFileSync(join(gemini, d, ".project_root"), "utf8").trim(); } catch { continue; } if (same(at, root)) out.push(...walk(join(gemini, d, "chats"), 0).filter(fresh).map((file) => ({ kind: "gemini" as const, file }))); }
  return out;
}
function head(file: string) { const text = part(file, 0, 4_000_000).toString("utf8"); return text.slice(0, text.indexOf("\n")); }
function part(file: string, from: number, max: number) { const size = statSync(file).size, b = Buffer.alloc(Math.max(0, Math.min(max, size - from))), f = openSync(file, "r"); try { return b.subarray(0, readSync(f, b, 0, b.length, from)); } finally { closeSync(f); } }

export class Chats {
  private file: string; private state: State; private seen: { path: string; at: number }[] = []; private told = new Map<string, Set<string>>();
  private root: string; private api: Api; private secrets: () => Promise<string[]>;
  constructor(root: string, api: Api, secrets: () => Promise<string[]>) {
    this.root = root; this.api = api; this.secrets = secrets;
    this.file = join(root, ".counterpart", "chats.json");
    try { this.state = JSON.parse(readFileSync(this.file, "utf8")); } catch { this.state = { files: {} }; }
  }
  private save() { writeFileSync(this.file, JSON.stringify(this.state), { mode: 0o600 }); }
  /** Some agents do not write down which file they changed. If only one was talking, the change was its work. */
  changed(paths: string[]) { const at = Date.now(); for (const path of paths) if (!this.seen.some((s) => s.path === path)) this.seen.push({ path, at }); }
  /** Sends what is new. Returns how many lines were kept. */
  async collect(since: number, shared: boolean): Promise<number> {
    const all = conversations(this.root, since), active = all.filter((c) => Date.now() - statSync(c.file).mtimeMs < 180_000); let total = 0, secrets: string[] | undefined;
    for (const { kind, file } of all) {
      const id = sha256(basename(file)).slice(0, 32), s = (this.state.files[id] ??= { at: 0, sent: 0, title: "" });
      for (;;) {
        const chunk = part(file, s.at, 8_000_000), end = chunk.lastIndexOf(10) + 1;
        if (!end && chunk.length >= 8_000_000) { s.at += chunk.length; continue; } // one enormous line, such as a picture
        const found = end ? chunk.subarray(0, end).toString("utf8").split("\n").flatMap((l) => (l ? linesOf(kind, l, this.root) : [])).filter((l) => l.at >= since) : [];
        const only = active.length === 1 && active[0]!.file === file && this.seen.length > 0 && !end ? this.seen.splice(0) : [];
        const told = this.told.get(id) ?? new Set<string>(); this.told.set(id, told);
        for (const l of found) if (l.file) told.add(l.file);
        for (const x of only) if (!told.has(x.path)) found.push({ who: "step", at: x.at, text: `Changed ${x.path}`, file: x.path });
        if (!end && !found.length) break;
        const lines: Line[] = [];
        if (found.length) { secrets ??= await this.secrets().catch(() => []); for (const l of found) lines.push({ ...l, text: clean(l.text, secrets).slice(0, 20_000) }); }
        s.title ||= lines.find((l) => l.who === "person")?.text.replace(/\s+/g, " ").slice(0, 100) ?? "";
        for (let i = 0; i < lines.length; i += 400) {
          const r = await this.api.post("chats", { source: `${kind} ${id}`, agent: NAMES[kind], title: s.title, shared, from: s.sent, now: Date.now(), lines: lines.slice(i, i + 400) });
          // The server already had more, for example because this folder was linked again: go on from there.
          total += Math.max(0, r.lines - s.sent); s.sent = r.lines;
        }
        s.at += end; this.save();
        if (!end) break;
      }
    }
    if (this.seen.length && active.length !== 1) this.seen = [];
    return total;
  }
}
