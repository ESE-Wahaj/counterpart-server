// Fetches the web interface that belongs to this version, checks it, and unpacks it into app/dist.
import { createHash } from "node:crypto";
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, join, resolve, sep } from "node:path";
import { gunzipSync } from "node:zlib";
const { version, web } = JSON.parse(readFileSync("package.json", "utf8")), url = `https://github.com/ESE-Wahaj/counterpart-server/releases/download/web/web-${web.slice(0, 16)}.tar.gz`;
const file = process.argv[2] ? readFileSync(process.argv[2]) : Buffer.from(await fetch(url).then((r) => { if (!r.ok) throw new Error(`${url} answered ${r.status}`); return r.arrayBuffer(); }));
const sum = createHash("sha256").update(file).digest("hex");
if (sum !== web) { console.error(`The web interface is not the one this version expects.\nExpected ${web}\nGot      ${sum}`); process.exit(1); }
const tar = gunzipSync(file), out = resolve("app/dist");
for (let i = 0; i + 512 <= tar.length && tar[i]; ) {
  const field = (from, n) => tar.toString("utf8", i + from, i + from + n).replace(/\0.*$/s, ""), name = join(field(345, 155), field(0, 100)), size = parseInt(field(124, 12), 8), to = resolve(out, name);
  if (!to.startsWith(out + sep)) throw new Error("A file in the archive wants to leave its folder.");
  mkdirSync(dirname(to), { recursive: true }); writeFileSync(to, tar.subarray(i + 512, i + 512 + size)); i += 512 + Math.ceil(size / 512) * 512;
}
console.log(`Web interface ${version} is ready in app/dist`);
