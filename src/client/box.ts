import { spawnSync } from "node:child_process";
import { existsSync, lstatSync, realpathSync } from "node:fs";
import { dirname, join, sep } from "node:path";
import { dataDir } from "./config.ts";

/**
 * A locked box for the project's own code, made with bubblewrap on Linux. Inside it, a program sees the system's
 * programs and its own copy of the project. It cannot see home folders, other projects, the agents' keys or
 * sign-ins, or any other running program, and it can write only in its copy. It still has the network,
 * because installing packages and calling the app need it.
 */
let on = false;
export const boxed = () => on;
const inside = (path: string, dir: string) => path === dir || path.startsWith(dir + sep);

export function boxArgs(cwd: string, also: string[] = []): string[] {
  const root = realpathSync(cwd), home = process.env.HOME ?? "/root", hidden = [...new Set(["/home", "/root", "/tmp", "/var/tmp", "/run", "/mnt", "/media", home, existsSync(dataDir()) ? realpathSync(dataDir()) : dataDir()])].filter((d) => existsSync(d) && !lstatSync(d).isSymbolicLink());
  // Outer folders first, so hiding one never uncovers what was hidden inside it.
  hidden.sort((a, b) => a.length - b.length);
  const args = ["--ro-bind", "/", "/", "--dev", "/dev", "--proc", "/proc", ...hidden.flatMap((d) => ["--tmpfs", d]), "--ro-bind-try", "/run/systemd/resolve", "/run/systemd/resolve", "--ro-bind-try", "/mnt/wsl/resolv.conf", "/mnt/wsl/resolv.conf"];
  // Node may be installed in a home folder. Only that one installation comes along.
  const node = dirname(dirname(realpathSync(process.execPath)));
  if (node !== "/" && hidden.some((h) => inside(node, h))) args.push("--ro-bind", node, node);
  const links = ["node_modules", ".venv", "venv"].map((l) => join(root, l)).filter((l) => existsSync(l) && lstatSync(l).isSymbolicLink()).map((l) => realpathSync(l));
  for (const r of [...also.filter(existsSync).map((a) => realpathSync(a)), ...links]) if (!inside(r, root)) args.push("--ro-bind", r, r);
  return [...args, "--bind", root, root, "--dir", "/tmp/home", "--setenv", "HOME", "/tmp/home", "--unshare-pid", "--unshare-ipc", "--unshare-uts", "--die-with-parent", "--new-session", "--chdir", root];
}
/** COUNTERPART_BOX: "auto" uses the box where it works, "required" refuses to work without it, "off" never uses it. */
export function openBox(want = process.env.COUNTERPART_BOX || "auto"): { on: boolean; why: string } {
  on = false;
  if (want === "off") return { on, why: "It was switched off with COUNTERPART_BOX." };
  let why = "The locked box needs Linux.";
  if (process.platform === "linux") {
    const r = spawnSync("bwrap", [...boxArgs(process.cwd() === "/" ? "/opt" : process.cwd()), "true"], { encoding: "utf8" });
    on = r.status === 0;
    why = on ? "" : r.error ? "Install bubblewrap to get the locked box." : `The system did not allow the locked box: ${r.stderr.trim().slice(0, 200)}`;
  }
  if (!on && want === "required") throw new Error(`COUNTERPART_BOX is "required", but there is no locked box here. ${why}`);
  return { on, why };
}
