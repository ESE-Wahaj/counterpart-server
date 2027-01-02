import { spawn } from "node:child_process";
import { seal, unseal } from "../shared/crypto.ts";
import type { Member } from "../shared/types.ts";
import type { Api } from "./api.ts";
import type { Local } from "./config.ts";

export async function mySecrets(api: Api, local: Local): Promise<Record<string, string>> {
  const rows = await api.get<{ name: string; sealed: string }[]>("secrets/mine");
  return Object.fromEntries(rows.map((r) => [r.name, unseal(r.sealed, local.publicKey, local.privateKey, r.name)]));
}
/** One locked copy for each computer the person has. The server can open none of them. */
const forAll = (m: Member, name: string, value: string) => Object.fromEntries(m.devices.map((d) => [d.id, seal(value, d.publicKey, name)]));
const people = async (api: Api) => (await api.get<{ members: Member[] }>("brief")).members;

interface Access { member: string; granted: boolean; once: boolean; every: boolean; computersMissing: number; until: number | null; uses: number | null; opened: number | null; openedOn: string | null; used: number | null }
export interface Secret { name: string; owner: string; purpose: string; old: boolean; access: Access[] }
export interface About { purpose?: string; remindDays?: number; /** Everybody else has to be given the new value again. */ onlyMe?: boolean }
/** A new value reaches everybody who had the old one, unless `onlyMe` is set. Answers with their names. */
export async function setSecret(api: Api, local: Local, name: string, value: string, about: About = {}): Promise<string[]> {
  const all = await people(api), me = all.find((m) => m.id === local.user);
  if (!me) throw new Error("You are not in this project any more.");
  const old = about.onlyMe ? undefined : (await api.get<Secret[]>("secrets")).find((s) => s.name === name && s.owner === local.user);
  const others = all.filter((m) => m.id !== me.id && old?.access.some((a) => a.member === m.id && a.granted && !a.once));
  await api.post(`secrets/${encodeURIComponent(name)}/set`, { sealed: Object.assign(forAll(me, name, value), ...others.map((m) => forAll(m, name, value))), keep: !about.onlyMe, ...(about.purpose !== undefined ? { purpose: about.purpose } : {}), ...(about.remindDays !== undefined ? { remindDays: about.remindDays } : {}) });
  return others.map((m) => m.name);
}
export async function findPerson(api: Api, who: string): Promise<Member> {
  const all = await people(api), hits = all.filter((m) => m.id === who || m.name.toLowerCase() === who.toLowerCase());
  if (hits.length === 1) return hits[0]!;
  throw new Error(hits.length ? `More than one person is called ${who}. Use an id: ${hits.map((m) => m.id).join(", ")}` : `No teammate called ${who}.`);
}
/** `every`: also computers they connect later. `once`: they see it one time, and no program can use it. */
export interface Terms { every?: boolean; once?: boolean; days?: number; uses?: number }
export async function grantSecret(api: Api, local: Local, name: string, to: string, terms: Terms = {}) {
  const member = await findPerson(api, to), value = (await mySecrets(api, local))[name];
  if (value === undefined) throw new Error(`You do not have ${name} on this computer.`);
  await api.post(`secrets/${encodeURIComponent(name)}/grant`, { user: member.id, sealed: forAll(member, name, value), ...terms });
  return member.devices;
}
/** Locks what I own for new computers of people who may have it on all of theirs. Answers with how many copies were made. */
export async function reachNewComputers(api: Api, local: Local): Promise<number> {
  const open = (await api.get<Secret[]>("secrets")).filter((s) => s.owner === local.user && s.access.some((a) => a.granted && a.every && a.computersMissing > 0));
  if (!open.length) return 0;
  const all = await people(api), values = await mySecrets(api, local); let made = 0;
  for (const s of open) {
    const value = values[s.name]; if (value === undefined) continue;
    const sealed = Object.assign({}, ...s.access.filter((a) => a.granted && a.every && a.computersMissing > 0).map((a) => forAll(all.find((m) => m.id === a.member) ?? ({ devices: [] } as unknown as Member), s.name, value)));
    if (Object.keys(sealed).length) { await api.post(`secrets/${encodeURIComponent(s.name)}/copies`, { sealed }); made += Object.keys(sealed).length; }
  }
  return made;
}

// ---- opened once, by a person ----
const TOOLS: Record<string, [string, string[]][]> = {
  win32: [["powershell", ["-NoProfile", "-NonInteractive", "-Command", "[Console]::InputEncoding = New-Object Text.UTF8Encoding $false; Set-Clipboard -Value ([Console]::In.ReadToEnd())"]]],
  darwin: [["pbcopy", []]], linux: [["wl-copy", []], ["xclip", ["-selection", "clipboard"]], ["xsel", ["--clipboard", "--input"]]],
};
export type Clip = (text: string) => Promise<boolean>;
const clip: Clip = async (text) => {
  for (const [tool, args] of TOOLS[process.platform] ?? TOOLS.linux!) if (await new Promise<boolean>((done) => { const c = spawn(tool, args, { stdio: ["pipe", "ignore", "ignore"], windowsHide: true }); c.on("error", () => done(false)).on("exit", (n) => done(n === 0)); c.stdin.on("error", () => {}); c.stdin.end(text); })) return true;
  return false;
};
/** Puts the value on the clipboard and takes it off again. The copy on the server is gone from the moment it is opened. */
export async function openOnce(api: Api, local: Local, name: string, ask: (q: string) => Promise<string>, put: Clip = clip, seconds = 30): Promise<void> {
  const s = (await api.get<Secret[]>("secrets")).find((x) => x.name === name), mine = s?.access.find((a) => a.member === local.user);
  if (!s || !mine || mine.opened) throw new Error(mine?.opened ? `${name} was opened already${mine.openedOn ? ` on ${mine.openedOn}` : ""}. Ask its owner for it again.` : `Nobody shared ${name} with you.`);
  if (!mine.once) throw new Error(`${name} is not meant to be shown. Start your program with it: counterpart run -- <command>`);
  // First the clipboard, then the only copy.
  if (!(await put(" "))) throw new Error("There is no clipboard here to put it on. Open it in the web app instead, under Tokens and secrets.");
  if ((await ask(`${name} can be opened one time. Have the place ready where you will keep it.\nType its name to open it now: `)).trim() !== name) throw new Error("Not opened. It still waits for you.");
  const { sealed } = await api.post<{ sealed: string }>(`secrets/${encodeURIComponent(name)}/open`), value = unseal(sealed, local.publicKey, local.privateKey, name);
  if (!(await put(value))) { console.log(value); return; }
  console.log(`On your clipboard for ${seconds} seconds. Paste it now. It cannot be opened again.`);
  await new Promise((r) => setTimeout(r, seconds * 1000)); await put(" ");
  console.log("The clipboard is empty again.");
}

/** Locks one of your own values for a test computer. It gets it as a file, only while a run lasts. */
export async function giveTester(api: Api, local: Local, name: string, computer: string, take = false) {
  const { computers } = await api.get<{ computers: { id: string; name: string; publicKey: string | null }[] }>("tests"), pc = computers.find((c) => c.id === computer || c.name.toLowerCase() === computer.toLowerCase());
  if (!pc) throw new Error(`No test computer called ${computer}.${computers.length ? ` There is: ${computers.map((c) => c.name).join(", ")}.` : ""}`);
  if (take) { await api.post(`testers/${pc.id}/login`, { name }); return pc.name; }
  if (!pc.publicKey) throw new Error(`${pc.name} has not shown its lock yet. Start counterpart tester on it once.`);
  const value = (await mySecrets(api, local))[name]; if (value === undefined) throw new Error(`You do not have ${name} on this computer. First: counterpart secret set ${name}`);
  await api.post(`testers/${pc.id}/login`, { name, publicKey: pc.publicKey, sealed: seal(value, pc.publicKey, `tester ${name}`) });
  return pc.name;
}

/** Hides known values in a stream, including one split across two chunks. */
export function redactor(values: string[]) {
  const hide = values.filter((v) => v.length >= 6).sort((a, b) => b.length - a.length);
  const hold = Math.max(0, ...hide.map((v) => v.length - 1));
  let rest = "";
  const clean = (s: string) => hide.reduce((t, v) => t.replaceAll(v, "[hidden]"), s);
  return {
    push(chunk: string) {
      rest = clean(rest + chunk);
      // Keep back only a tail that could be the start of a value.
      let keep = 0;
      for (let n = Math.min(hold, rest.length); n > 0; n--) if (hide.some((v) => v.startsWith(rest.slice(-n)))) { keep = n; break; }
      const out = rest.slice(0, rest.length - keep);
      rest = rest.slice(rest.length - keep);
      return out;
    },
    end() { const out = clean(rest); rest = ""; return out; },
  };
}

/** What stands before the command: which secrets it gets as --dart-define, and which it needs by name. */
export function readRun(argv: string[]) {
  const defines: [string, string][] = [], named: string[] = []; let i = 0;
  for (; i < argv.length; i++) {
    const [flag, inline] = argv[i]!.split(/=(.*)/s) as [string, string?];
    if (argv[i] === "--") { i++; break; }
    if (flag !== "--as-define" && flag !== "--with") break;
    const v = inline ?? argv[++i]; if (!v) throw new Error(`${flag} needs a name, such as ${flag} STRIPE_KEY`);
    if (flag === "--with") named.push(...v.split(",")); else { const [k, s] = v.split("="); defines.push([k!, s ?? k!]); }
  }
  return { defines, named, command: argv.slice(i) };
}
/** Puts values where {{NAME}} stands, and adds the defines. In a Windows shell some characters would end the argument, so such a value is refused. */
export function fillIn(command: string[], defines: [string, string][], secrets: Record<string, string>, shell: boolean): string[] {
  const value = (n: string) => {
    const v = secrets[n]; if (v === undefined) throw new Error(`${n} is not available on this computer. See who has it: counterpart secret list`);
    if (shell && /["%&|<>^!\s]/.test(v)) throw new Error(`${n} has a character that Windows would change inside a command. Let the program read it from its environment instead, where it is unchanged.`);
    return v;
  };
  return [...command.map((a) => a.replace(/\{\{([A-Z][A-Z0-9_]*)\}\}/g, (_, n) => value(n))), ...defines.map(([k, n]) => `--dart-define=${k}=${value(n)}`)];
}
/** Runs a command with your secrets in its environment, keeping their values out of the output. */
export async function runWithSecrets(api: Api, local: Local, argv: string[], cwd: string): Promise<number> {
  const { defines, named, command: said } = readRun(argv);
  if (!said.length) throw new Error("Say what to run, e.g. counterpart run -- npm start");
  const names = [...new Set([...named, ...defines.map((d) => d[1]), ...said.flatMap((a) => [...a.matchAll(/\{\{([A-Z][A-Z0-9_]*)\}\}/g)].map((m) => m[1]!))])];
  let secrets: Record<string, string>;
  try { secrets = Object.fromEntries((await api.post<{ secrets: { name: string; sealed: string }[] }>("secrets/take", { names })).secrets.map((r) => [r.name, unseal(r.sealed, local.publicKey, local.privateKey, r.name)])); }
  // A server from before 0.14 does not count uses.
  catch (e) { if ((e as { status?: number }).status !== 404) throw e; secrets = await mySecrets(api, local); }
  for (const n of named) if (secrets[n] === undefined) throw new Error(`${n} is not available on this computer. See who has it: counterpart secret list`);
  const command = fillIn(said, defines, secrets, process.platform === "win32");
  const windows = process.platform === "win32"; // npm and friends are .cmd files there, which need a shell
  const quoted = command.map((a) => (/^[\w@%+=:,./\\-]+$/.test(a) ? a : JSON.stringify(a))).join(" ");
  const options = { cwd, env: { ...process.env, ...secrets }, stdio: ["inherit", "pipe", "pipe"] as ["inherit", "pipe", "pipe"] };
  const child = windows ? spawn(quoted, { ...options, shell: true }) : spawn(command[0]!, command.slice(1), options);
  for (const [from, to] of [[child.stdout, process.stdout], [child.stderr, process.stderr]] as const) {
    const r = redactor(Object.values(secrets));
    from.setEncoding("utf8").on("data", (d: string) => to.write(r.push(d))).on("end", () => to.write(r.end()));
  }
  return new Promise((resolve) => { child.on("error", () => resolve(1)); child.on("close", (code) => resolve(code ?? 1)); });
}
