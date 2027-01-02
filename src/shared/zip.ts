/** A plain zip file without compression, small enough to write by hand. Works in a browser and in Node. */
const TABLE = Uint32Array.from({ length: 256 }, (_, n) => { let c = n; for (let k = 0; k < 8; k++) c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1; return c >>> 0; });
const crc = (d: Uint8Array) => { let c = 0xffffffff; for (let i = 0; i < d.length; i++) c = TABLE[(c ^ d[i]!) & 255]! ^ (c >>> 8); return (c ^ 0xffffffff) >>> 0; };
export function zip(files: Iterable<readonly [string, Uint8Array]>): Uint8Array<ArrayBuffer> {
  const parts: Uint8Array[] = [], index: Uint8Array[] = []; let at = 0, count = 0;
  for (const [path, data] of files) {
    const name = new TextEncoder().encode(path), sum = crc(data);
    // The same fields stand before each file and once more in the list at the end. 0x0800 says the name is UTF-8.
    const fields = (v: DataView, o: number) => { v.setUint16(o, 20, true); v.setUint16(o + 2, 0x0800, true); v.setUint16(o + 8, 0x21, true); v.setUint32(o + 10, sum, true); v.setUint32(o + 14, data.length, true); v.setUint32(o + 18, data.length, true); v.setUint16(o + 22, name.length, true); };
    const head = new Uint8Array(30 + name.length), h = new DataView(head.buffer); h.setUint32(0, 0x04034b50, true); fields(h, 4); head.set(name, 30);
    const line = new Uint8Array(46 + name.length), l = new DataView(line.buffer); l.setUint32(0, 0x02014b50, true); l.setUint16(4, 20, true); fields(l, 6); l.setUint32(42, at, true); line.set(name, 46);
    parts.push(head, data); index.push(line); at += head.length + data.length; count++;
  }
  if (count > 65_535) throw new Error("These are more than 65,535 files.");
  const size = index.reduce((n, l) => n + l.length, 0), end = new Uint8Array(22), e = new DataView(end.buffer);
  e.setUint32(0, 0x06054b50, true); e.setUint16(8, count, true); e.setUint16(10, count, true); e.setUint32(12, size, true); e.setUint32(16, at, true);
  const out = new Uint8Array(at + size + 22); let o = 0; for (const p of [...parts, ...index, end]) { out.set(p, o); o += p.length; }
  return out;
}
/** What of a folder belongs in a vault. Settings and hidden folders stay with the person. */
export const inVault = (path: string) => !path.split("/").some((x) => x.startsWith(".") || x === "node_modules") && /\.(md|base|canvas|avif|bmp|gif|jpe?g|png|svg|webp|flac|m4a|mp3|ogg|wav|webm|3gp|mkv|mov|mp4|ogv|pdf)$/i.test(path);
/** Notes go first and all together, because links are followed between them. Then files in parts the server takes. */
export function parcels(files: [string, Uint8Array][], most = 45_000_000): [string, Uint8Array][][] {
  const notes = files.filter(([f]) => /\.md$/i.test(f)), out = notes.length ? [notes] : []; let part: [string, Uint8Array][] = [], size = 0;
  for (const f of files.filter(([f]) => !/\.md$/i.test(f))) { if (part.length && size + f[1].length > most) { out.push(part); part = []; size = 0; } part.push(f); size += f[1].length; }
  if (part.length) out.push(part); return out;
}
export interface Brought { added: string[]; changed: string[]; put_together: string[]; both_kept: string[]; left_alone: string[]; wait_for_a_person: string[]; decisions: string[]; files: string[]; same: number; skipped: { file: string; why: string }[] }
export const together = (all: Brought[]): Brought => all.reduce((a, b) => ({ added: [...a.added, ...b.added], changed: [...a.changed, ...b.changed], put_together: [...a.put_together, ...b.put_together], both_kept: [...a.both_kept, ...b.both_kept], left_alone: [...a.left_alone, ...b.left_alone], wait_for_a_person: [...a.wait_for_a_person, ...b.wait_for_a_person], decisions: [...a.decisions, ...b.decisions], files: [...a.files, ...b.files], same: a.same + b.same, skipped: [...a.skipped, ...b.skipped] }));
