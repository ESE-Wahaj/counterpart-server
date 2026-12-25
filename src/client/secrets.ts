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

export async function setSecret(api: Api, local: Local, name: string, value: string) {
  const me = (await people(api)).find((m) => m.id === local.user);
  if (!me) throw new Error("You are not in this project any more.");
  await api.post(`secrets/${encodeURIComponent(name)}/set`, { sealed: forAll(me, name, value) });
}
export async function findPerson(api: Api, who: string): Promise<Member> {
  const all = await people(api), hits = all.filter((m) => m.id === who || m.name.toLowerCase() === who.toLowerCase());
  if (hits.length === 1) return hits[0]!;
  throw new Error(hits.length ? `More than one person is called ${who}. Use an id: ${hits.map((m) => m.id).join(", ")}` : `No teammate called ${who}.`);
}
export async function grantSecret(api: Api, local: Local, name: string, to: string) {
  const member = await findPerson(api, to), value = (await mySecrets(api, local))[name];
  if (value === undefined) throw new Error(`You do not have ${name} on this computer.`);
  await api.post(`secrets/${encodeURIComponent(name)}/grant`, { user: member.id, sealed: forAll(member, name, value) });
  return member.devices;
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

/** Runs a command with your secrets in its environment, keeping their values out of the output. */
export async function runWithSecrets(api: Api, local: Local, command: string[], cwd: string): Promise<number> {
  const secrets = await mySecrets(api, local);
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
