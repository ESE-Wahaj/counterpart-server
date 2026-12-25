import { spawn, spawnSync } from "node:child_process";
import { X509Certificate } from "node:crypto";
import { existsSync, mkdirSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { networkInterfaces } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { dataDir, privately } from "./client/config.ts";
import { certFingerprint, randomToken } from "./shared/crypto.ts";

const exe = (name: string) => (process.platform === "win32" ? `${name}.exe` : name);
function findPostgres(): string | null {
  const roots = process.platform === "win32" ? ["C:/Program Files/PostgreSQL"] : ["/usr/lib/postgresql", "/opt/homebrew/opt", "/usr/local/opt", "/Library/PostgreSQL"];
  const dirs = roots.flatMap((r) => { try { return readdirSync(r).sort((a, b) => parseFloat(b.replace(/^\D+/, "")) - parseFloat(a.replace(/^\D+/, ""))).map((v) => join(r, v, "bin")); } catch { return []; } });
  return [...dirs, ...(process.env.PATH ?? "").split(process.platform === "win32" ? ";" : ":")].find((d) => existsSync(join(d, exe("initdb"))) && existsSync(join(d, exe("pg_ctl")))) ?? null;
}
/** A database of its own, reachable only from this computer. Never touches one that is already there. */
function ownDatabase(): string {
  const bin = findPostgres();
  if (!bin) throw new Error("Set DATABASE_URL to a PostgreSQL database, or install PostgreSQL and run this again. With Docker: docker compose up");
  const dir = dataDir("database"), passFile = dataDir("database-password"), port = "4748";
  const need = (name: string, args: string[], env = {}) => { const r = spawnSync(join(bin, exe(name)), args, { encoding: "utf8", windowsHide: true, stdio: name === "pg_ctl" ? "ignore" : "pipe", env: { ...process.env, ...env } }); return r; };
  if (!existsSync(join(dir, "PG_VERSION"))) {
    console.log("Creating a database for Counterpart. This happens once.");
    mkdirSync(dataDir(), { recursive: true });
    privately(passFile, randomToken());
    const r = need("initdb", ["-D", dir, "-U", "counterpart", "-A", "scram-sha-256", `--pwfile=${passFile}`, "-E", "UTF8", "--locale=C"]);
    if (r.status !== 0) { rmSync(dir, { recursive: true, force: true }); throw new Error(`The database could not be created.\n${r.stderr}`); }
    writeFileSync(join(dir, "postgresql.auto.conf"), `port = ${port}\nlisten_addresses = '127.0.0.1'\nunix_socket_directories = ''\n`);
  }
  if (need("pg_ctl", ["-D", dir, "status"]).status !== 0 && need("pg_ctl", ["-D", dir, "-l", dataDir("database.log"), "-w", "start"]).status !== 0) throw new Error(`The database did not start. See ${dataDir("database.log")}`);
  process.on("exit", () => { need("pg_ctl", ["-D", dir, "-m", "fast", "-w", "stop"]); });
  const password = readFileSync(passFile, "utf8").trim();
  return `postgres://counterpart:${password}@127.0.0.1:${port}/postgres`;
}

export async function serve(args: string[], opt: { port: number; lan: boolean; openSignup: boolean }) {
  const here = fileURLToPath(new URL("..", import.meta.url));
  const program = [process.env.COUNTERPART_SERVER, join(here, "server", "target", "release", exe("counterpart-server")), join(here, "server", "target", "debug", exe("counterpart-server"))].find((p) => p && existsSync(p));
  if (!program) throw new Error("The server program is not here. A copy installed from a server only connects to servers. To run one, see docs/deploy.md in the source, or with the source and Rust: npm run build");
  const lan = Object.values(networkInterfaces()).flat().find((n) => n?.family === "IPv4" && !n.internal)?.address ?? "127.0.0.1";
  const tls = dataDir("certificate"), url = process.env.PUBLIC_URL ?? (opt.lan ? `https://${lan}:${opt.port}` : `http://127.0.0.1:${opt.port}`);
  // Encrypts what the server keeps for GitHub. Kept beside the database, not in it.
  const keyFile = dataDir("server-key");
  if (!process.env.SERVER_KEY && !existsSync(keyFile)) { mkdirSync(dataDir(), { recursive: true }); privately(keyFile, randomToken()); }
  const env = {
    ...process.env, SERVER_KEY: process.env.SERVER_KEY || readFileSync(keyFile, "utf8").trim(), DATABASE_URL: process.env.DATABASE_URL ?? ownDatabase(), LISTEN: process.env.LISTEN ?? `${opt.lan ? "0.0.0.0" : "127.0.0.1"}:${opt.port}`, PUBLIC_URL: url,
    WEB_DIR: process.env.WEB_DIR ?? join(here, "app", "dist"), ...(opt.lan ? { TLS_DIR: tls } : {}), ...(opt.openSignup ? { OPEN_SIGNUP: "1" } : {}),
  };
  const child = spawn(program, args, { env, stdio: "inherit" });
  if (opt.lan && !args.length) setTimeout(() => {
    try { const c = new X509Certificate(readFileSync(join(tls, "cert.pem"))); console.log(`\nTeammates run:\n  counterpart login ${url} --fingerprint ${certFingerprint(c.raw)}\nTheir browser will warn about the certificate, because no outside authority vouches for it.`); } catch { /* the server says what went wrong */ }
  }, 2500);
  process.on("SIGINT", () => {}).on("SIGTERM", () => child.kill());
  process.exitCode = await new Promise<number>((done) => { child.on("error", (e) => { console.error(e.message); done(1); }); child.on("close", (c) => done(c ?? 0)); });
}
