/** Reads the part of YAML that API descriptions are written in: nested maps and lists, quoted and long text, flow lists, comments, and anchors.
 *  Anything else stops with a clear message instead of being read wrongly. */
export function readYaml(text: string): unknown {
  const lines = text.replace(/^\uFEFF/, "").split(/\r?\n/), marks = new Map<string, unknown>(), lent = new WeakMap<object, Set<string>>(); let i = 0, size = 0;
  const stop = (why: string, at = i): never => { throw new Error(`Line ${at + 1} of the file: ${why} Save the file as JSON and try again.`); };
  const blank = (l: string) => /^\s*(#.*)?$/.test(l), depth = (l: string) => /^ */.exec(l)![0].length;
  const skip = () => { while (i < lines.length && (blank(lines[i]!) || /^(%|---\s*(#.*)?$)/.test(lines[i]!))) i++; if (i < lines.length && /^\.\.\.\s*$/.test(lines[i]!)) i = lines.length; if (i < lines.length && /^ *\t/.test(lines[i]!)) stop("it is indented with a tab."); };
  /** What came in through "<<" may be written over once. Anything else that is there twice is a mistake. */
  const set = (o: Record<string, unknown>, k: string, v: unknown) => {
    const over = lent.get(o) ?? new Set<string>(); lent.set(o, over);
    if (k === "<<") { for (const m of Array.isArray(v) ? v : [v]) for (const [a, b] of Object.entries((m ?? {}) as object)) if (!Object.hasOwn(o, a)) { put(o, a, b); over.add(a); } return; }
    if (Object.hasOwn(o, k) && !over.delete(k)) stop(`"${k}" is there twice.`); put(o, k, v);
  };
  const put = (o: Record<string, unknown>, k: string, v: unknown) => void Object.defineProperty(o, k, { value: v, enumerable: true, configurable: true, writable: true });

  /** Cuts off a comment, but not a # inside quotes or inside a word. */
  function bare(s: string): string {
    let q = "";
    for (let n = 0; n < s.length; n++) { const c = s[n]!; if (q) { if (q === '"' && c === "\\") n++; else if (c === q) q = ""; } else if ((c === '"' || c === "'") && (n === 0 || /[\s[{,:]/.test(s[n - 1]!))) q = c; else if (c === "#" && (n === 0 || /\s/.test(s[n - 1]!))) return s.slice(0, n).trimEnd(); }
    return s.trimEnd();
  }
  const word = (t: string): unknown => {
    if (t === "" || t === "~" || /^(null|Null|NULL)$/.test(t)) return null;
    if (/^(true|True|TRUE)$/.test(t)) return true; if (/^(false|False|FALSE)$/.test(t)) return false;
    if (/^[-+]?(0|[1-9]\d*)$/.test(t) || /^[-+]?(\d+\.\d*|\.\d+)([eE][-+]?\d+)?$/.test(t) || /^[-+]?\d+[eE][-+]?\d+$/.test(t)) return Number(t);
    if (/^0x[\da-f]+$/i.test(t)) return Number.parseInt(t, 16);
    return t;
  };
  const twice = (s: string): string => s.replace(/\\(x[\da-fA-F]{2}|u[\da-fA-F]{4}|U[\da-fA-F]{8}|[\s\S])/g, (_, e: string) => (/^[xuU]./.test(e) ? String.fromCodePoint(Number.parseInt(e.slice(1), 16)) : ({ n: "\n", t: "\t", r: "\r", "0": "\0", b: "\b", f: "\f", e: "\x1b", a: "\x07", v: "\v" } as Record<string, string>)[e] ?? e));
  /** A list or map on one line, or text in quotes. Goes over several lines when it is not closed yet. */
  function flow(first: string): unknown {
    let s = first; const start = i, more = (text = false) => { if (++i >= lines.length) stop("a bracket or quote is not closed.", start); s += `\n${(text ? lines[i]! : bare(lines[i]!)).trim()}`; };
    let n = 0;
    const gap = () => { for (;;) { while (n < s.length && /\s/.test(s[n]!)) n++; if (n < s.length) return; more(); } };
    const quoted = (): string => { const q = s[n++]!; let out = ""; for (;;) { if (n >= s.length) { more(true); continue; } const c = s[n++]!; if (q === '"' && c === "\\") { if (n >= s.length) more(true); const x = s[n++]!; if (x !== "\n") out += c + x; } else if (c === q) { if (q === "'" && s[n] === "'") { out += "'"; n++; } else break; } else out += c; } out = out.replace(/ *\n+ */g, (m) => (m.trim() === "" && m.split("\n").length > 2 ? "\n".repeat(m.split("\n").length - 2) : " ")); return q === '"' ? twice(out) : out; };
    const one = (inside: string): unknown => {
      gap(); const c = s[n]!; if (++size > 200_000) stop("the file is too large.");
      if (c === '"' || c === "'") return quoted();
      if (c === "[") { n++; const out: unknown[] = []; for (;;) { gap(); if (s[n] === "]") { n++; return out; } const v = one("]"); gap(); if (s[n] === ":" ) { n++; const o = {}; set(o, String(v), one("]")); out.push(o); gap(); } else out.push(v); if (s[n] === ",") n++; else if (s[n] !== "]") stop("a list is not written as expected."); } }
      if (c === "{") { n++; const out: Record<string, unknown> = {}; for (;;) { gap(); if (s[n] === "}") { n++; return out; } const k = String(one("}:")); gap(); let v: unknown = null; if (s[n] === ":") { n++; gap(); v = s[n] === "," || s[n] === "}" ? null : one("}"); gap(); } set(out, k, v); if (s[n] === ",") n++; else if (s[n] !== "}") stop("a map is not written as expected."); } }
      let t = ""; while (n < s.length && !/[,\n]/.test(s[n]!) && !(inside.includes("]") && s[n] === "]") && !(inside.includes("}") && s[n] === "}") && !(s[n] === ":" && /[\s,\]}]|$/.test(s[n + 1] ?? " ") && (inside.includes(":") || inside === "]"))) t += s[n++];
      t = t.trim(); if (t[0] === "*") return alias(t); if (t[0] === "&" || t[0] === "!") stop("it uses a mark that cannot be read here."); return inside.includes(":") ? t : word(t);
    };
    const v = one(""); if (bare(s.slice(n)).trim()) stop("there is text after a closing bracket or quote."); i++; return v;
  }
  const alias = (t: string) => { const k = t.slice(1).trim(); if (!marks.has(k)) stop(`"${t}" points to nothing.`); return marks.get(k); };
  /** Text over several lines, after | or >. */
  function long(head: string, parent: number): string {
    const m = /^([|>])([-+]?)([1-9]?)([-+]?)$/.exec(head) ?? stop("this way of writing long text cannot be read."), keep = m[2] || m[4], from = ++i; let deep = m[3] ? parent + Number(m[3]) : -1; const got: string[] = [];
    for (; i < lines.length; i++) { const l = lines[i]!; if (!l.trim()) { got.push(deep >= 0 ? l.slice(deep) : ""); continue; } if (deep < 0) deep = depth(l); if (depth(l) < deep || deep <= parent) break; got.push(l.slice(deep)); }
    if (i === from) return "";
    let end = got.length; while (end && !got[end - 1]!.trim()) end--; const tail = got.length - end, body = got.slice(0, end); let out = "";
    if (m[1] === "|") out = body.join("\n");
    else body.forEach((l, n) => { const last = body[n - 1]; if (n === 0) out = l; else if (l === "") out += "\n"; else if (last === "") out += l; else out += /^\s/.test(l) || /^\s/.test(last!) ? `\n${l}` : ` ${l}`; });
    return keep === "-" || !end ? out : keep === "+" ? out + "\n".repeat(tail + 1) : `${out}\n`;
  }
  /** What stands after "key:" or "- ". */
  function value(rest: string, parent: number, inList: boolean): unknown {
    let t = bare(rest).trim(), name = ""; const mark = /^&(\S+)\s*/.exec(t); if (mark) { name = mark[1]!; t = t.slice(mark[0].length); }
    const type = /^!!(str|int|float|bool|null|map|seq)(?=\s|$)\s*/.exec(t); if (type) t = t.slice(type[0].length); else if (t[0] === "!" && !/^!(\s|$)/.test(t)) stop("it uses a type that cannot be read here."); else if (t[0] === "!") { t = t.slice(1).trim(); }
    let v: unknown = t === "" ? (() => { i++; skip(); const d = i < lines.length ? depth(lines[i]!) : -1; return d > parent || (!inList && d === parent && /^ *-(\s|$)/.test(lines[i]!)) ? block(d) : null; })()
      : /^[|>]/.test(t) ? long(t, parent) : /^["'[{]/.test(t) ? flow(t) : t[0] === "*" ? (i++, alias(t)) : t[0] === "@" || t[0] === "`" ? stop("a text starts with a sign that needs quotes.") : plain(t, parent);
    if (type && /^(int|float|bool|null)$/.test(type[1]!) && typeof v === "string") v = word(v); else if (type?.[1] === "str" && typeof v !== "string") v = t;
    if (name) marks.set(name, v); return v;
  }
  /** Text without quotes may go on in the next, deeper lines. */
  function plain(t: string, parent: number): unknown {
    let more = false; i++;
    while (i < lines.length) { const l = lines[i]!; if (!l.trim()) { let n = i; while (n < lines.length && !lines[n]!.trim()) n++; if (n >= lines.length || depth(lines[n]!) <= parent) break; t += "\n".repeat(n - i); i = n; more = true; continue; } if (depth(l) <= parent || blank(l)) break; if (/^[^"'#]*?:(\s|$)/.test(l.trim())) stop("a text goes on in the next line and has a colon in it."); t += `${t.endsWith("\n") ? "" : " "}${bare(l).trim()}`; more = true; i++; }
    return more ? t : word(t);
  }
  /** Splits "key: value". The key may be in quotes. */
  function pair(s: string): [string, string] | null {
    if (/^["']/.test(s)) { const m = /^("(?:[^"\\]|\\.)*"|'(?:[^']|'')*')\s*:(?=\s|$)/.exec(s); return m ? [m[1]![0] === '"' ? twice(m[1]!.slice(1, -1)) : m[1]!.slice(1, -1).replaceAll("''", "'"), s.slice(m[0].length)] : null; }
    const m = /^([^\s#[\]{},&*!|>%@`"'?-][^#]*?|[-?][^\s#][^#]*?|<<)\s*:(?=\s|$)/.exec(s); return m ? [m[1]!, s.slice(m[0].length)] : null;
  }
  function block(at: number): unknown {
    if (++size > 200_000) stop("the file is too large."); const l = lines[i]!, s = l.slice(at);
    if (/^-(\s|$)/.test(s)) {
      const out: unknown[] = [];
      for (skip(); i < lines.length && depth(lines[i]!) === at && /^-(\s|$)/.test(lines[i]!.slice(at)); skip()) {
        const rest = lines[i]!.slice(at + 1), t = rest.trimStart(), inner = at + 1 + (rest.length - t.length);
        // "- a: 1" starts a map whose other keys stand below the a.
        if (t && !/^[&!]/.test(t) && (pair(t) || /^-(\s|$)/.test(t))) { lines[i] = " ".repeat(inner) + t; out.push(block(inner)); } else out.push(value(rest, at, true));
      }
      if (i < lines.length && depth(lines[i]!) > at) stop("it is indented in an unexpected way."); return out;
    }
    if (/^\?(\s|$)/.test(s)) stop("it uses a kind of key that cannot be read here.");
    if (!pair(s)) return value(s, at - 1, false);
    const out: Record<string, unknown> = {};
    for (skip(); i < lines.length && depth(lines[i]!) === at; skip()) { const p = pair(lines[i]!.slice(at)) ?? stop("a \"name: value\" was expected."); set(out, p[0], value(p[1], at, false)); }
    if (i < lines.length && depth(lines[i]!) > at) stop("it is indented in an unexpected way."); return out;
  }
  skip(); if (i >= lines.length) return null;
  const v = block(depth(lines[i]!)); skip(); if (i < lines.length) stop("the file does not go on as expected."); return v;
}
