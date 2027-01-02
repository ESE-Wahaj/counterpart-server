import type { ContractCase } from "./types.ts";
import { type Example, keep } from "./answers.ts";
import { readYaml } from "./yaml.ts";

/** One call found in a file. `left` says what a person still has to fill in, `note` what was changed or guessed. */
export interface Found { group: string; call: ContractCase; left: string[]; note: string[]; answers?: Example[] }
export interface Read { kind: "Postman" | "OpenAPI"; title: string; base: string; found: Found[]; skipped: string[] }
type Any = Record<string, any>;

const PRIVATE = /^(authorization|cookie|proxy-authorization)$|api[-_]?key|token|secret|password|passwd|signature|credential|^(sig|auth|key|pwd|pin|otp|cvv|cvc)$/i;
const METHODS = ["get", "post", "put", "patch", "delete"];
const SKIP_HEADERS = /^(content-length|host|user-agent|accept-encoding|connection|postman-token|cache-control|accept|content-type)$/i;
const obj = (v: unknown): v is Any => Boolean(v) && typeof v === "object" && !Array.isArray(v);

/** What an answer looks like, without what it says: every value becomes its type, because the values differ from server to server. */
export function shapeOf(v: unknown, deep = 0): unknown {
  if (v === null || v === undefined) return "<any>";
  if (Array.isArray(v)) return "<array>";
  if (obj(v)) return deep > 3 ? "<object>" : Object.fromEntries(Object.entries(v).slice(0, 60).map(([k, x]) => [k, shapeOf(x, deep + 1)]));
  return `<${typeof v}>`;
}
/** Takes out what gives somebody access. The whole team can read a promise. */
function clean(v: unknown, note: string[], deep = 0): unknown {
  if (Array.isArray(v)) return deep > 8 ? [] : v.map((x) => clean(x, note, deep + 1));
  if (!obj(v)) return v;
  return Object.fromEntries(Object.entries(v).map(([k, x]) => { if (PRIVATE.test(k) && (typeof x === "string" || typeof x === "number") && x !== "") { note.push(`The value of "${k}" was taken out`); return [k, "example"]; } return [k, clean(x, note, deep + 1)]; }));
}
function query(list: [string, string][], note: string[]): string {
  const keep = list.filter(([k, v]) => { if (!PRIVATE.test(k)) return true; if (v) note.push(`"${k}" was taken out of the address`); return false; });
  return keep.length ? `?${keep.map(([k, v]) => `${encodeURIComponent(k)}=${/^\{.*\}$/.test(v) ? v : encodeURIComponent(v)}`).join("&")}` : "";
}
export const holes = (path: string) => [...new Set([...path.matchAll(/\{([^{}]+)\}/g)].map((m) => m[1]!))];

export function readApi(text: string): Read {
  let j: unknown;
  if (/^\s*[{[]/.test(text)) { try { j = JSON.parse(text); } catch { throw new Error("This file is not valid JSON."); } } else j = readYaml(text);
  if (!obj(j)) throw new Error("This is not a Postman collection or an OpenAPI file.");
  if (obj(j.collection) && Array.isArray(j.collection.item)) j = j.collection;
  const d = j as Any;
  if (Array.isArray(d.item) && d.info) return postman(d);
  if (d.openapi || d.swagger) return openapi(d);
  throw new Error("This is not a Postman collection (version 2) or an OpenAPI file. In Postman: the three dots beside the collection, More, Export.");
}

const json5 = (s: unknown) => { try { JSON.parse(String(s)); return true; } catch { return false; } };
function postman(d: Any): Read {
  const vars = new Map<string, string>(), found: Found[] = [], skipped: string[] = [], bases = new Map<string, number>(), from = new Map<Found, string>();
  for (const v of d.variable ?? []) if (v?.key && !PRIVATE.test(v.key) && v.value !== undefined && v.value !== "") vars.set(v.key, String(v.value));
  const fill = (s: string) => { let t = s; for (let n = 0; n < 5 && /\{\{/.test(t); n++) t = t.replace(/\{\{\s*([^{}]+?)\s*\}\}/g, (m, k) => vars.get(k) ?? m); return t.replace(/\{\{\s*([^{}]+?)\s*\}\}/g, "{$1}"); };
  const walk = (items: any[], group: string, deep: number) => { for (const it of items) { if (!obj(it)) continue; if (Array.isArray(it.item)) { if (deep < 20) walk(it.item, group ? group : String(it.name ?? "Calls"), deep + 1); } else if (it.request) try { one(it, group || String(d.info?.name ?? "Calls")); } catch (e) { skipped.push(`${it.name ?? "A call"}: ${(e as Error).message}`); } } };
  function one(it: Any, group: string) {
    const r: Any = typeof it.request === "string" ? { url: it.request, method: "GET" } : it.request, method = String(r.method ?? "GET").toUpperCase(), note: string[] = [], name = String(it.name ?? "").slice(0, 200);
    if (!METHODS.includes(method.toLowerCase())) return void skipped.push(`${name}: ${method} is not a kind of call that can be promised`);
    const u: Any = typeof r.url === "string" ? { raw: r.url } : r.url ?? {}, raw = fill(String(u.raw ?? "")).trim();
    if (!raw) return void skipped.push(`${name}: it has no address`);
    // {baseUrl}/users, https://api.example.com/users or api.example.com/users
    const m = /^(\{[^{}]+\}|[a-z][a-z0-9+.-]*:\/\/[^/?#]*|[^/?#]*)([^?#]*)(?:\?([^#]*))?/i.exec(raw)!, host = m[1]!; let path = m[2] || "/";
    if (/^wss?:/i.test(host)) return void skipped.push(`${name}: it is a WebSocket`);
    bases.set(host, (bases.get(host) ?? 0) + 1);
    const own = new Map<string, string>((u.variable ?? []).filter((v: Any) => v?.key && v.value).map((v: Any) => [String(v.key), fill(String(v.value))]));
    path = path.split("/").map((p) => (/^:[\w-]+$/.test(p) ? own.get(p.slice(1)) || `{${p.slice(1)}}` : p)).join("/").replace(/^\/{2,}/, "/");
    const params: [string, string][] = Array.isArray(u.query) ? u.query.filter((q: Any) => q && !q.disabled && q.key).map((q: Any) => [fill(String(q.key)), fill(String(q.value ?? ""))]) : [...new URLSearchParams(m[3] ?? "")];
    path = (path.startsWith("/") ? path : `/${path}`) + query(params, note);
    const headers: Record<string, string> = {};
    for (const h of Array.isArray(r.header) ? r.header : []) { if (!h?.key || h.disabled || SKIP_HEADERS.test(h.key)) continue; const v = fill(String(h.value ?? "")); if (PRIVATE.test(h.key)) note.push(`The ${h.key} header was taken out`); else if (/\{[^{}]+\}/.test(v)) note.push(`The ${h.key} header needs a value, so it was left out`); else headers[h.key] = v; }
    if (r.auth || d.auth) note.push("It needs a sign-in");
    let body: unknown;
    if (method !== "GET" && r.body?.mode) {
      if (r.body.mode === "raw" && String(r.body.raw ?? "").trim()) { const t = fill(String(r.body.raw)); try { body = clean(JSON.parse(t), note); } catch { return void skipped.push(`${name}: its body is not JSON${/\{[^{}"]+\}/.test(t) ? ", or has a variable in it" : ""}`); } }
      else if (["urlencoded", "formdata", "file", "graphql"].includes(r.body.mode) && (r.body[r.body.mode]?.length || obj(r.body[r.body.mode]))) return void skipped.push(`${name}: it sends ${r.body.mode === "graphql" ? "GraphQL" : "a form or a file"}, and a promise sends JSON`);
    }
    // A saved answer says the most. Next comes a test that names the status.
    const saved = (it.response ?? []).filter((x: Any) => x?.code), good = saved.find((x: Any) => x.code >= 200 && x.code < 300) ?? saved[0];
    const tested = /(?:to\.have\.status|status\)\.to\.(?:eql|equal|be\.equal)|to\.be\.equal|responseCode\.code\s*===?)\s*\(?\s*(\d{3})/.exec((it.event ?? []).filter((e: Any) => e?.listen === "test").flatMap((e: Any) => e.script?.exec ?? []).join("\n"));
    const status = good?.code ?? (tested ? Number(tested[1]) : method === "POST" ? 201 : method === "DELETE" ? 204 : 200); let json: unknown;
    if (good?.body) try { const b = JSON.parse(good.body); json = shapeOf(b); } catch { /* not JSON, so only the status counts */ }
    if (!good && !tested) note.push(`The file does not say what comes back, so ${status} is a guess`);
    const f: Found = { group, call: { name: name || `${method} ${path}`, method, path, ...(Object.keys(headers).length ? { headers } : {}), ...(body !== undefined ? { body } : {}), expect: { status, ...(json !== undefined ? { json } : {}) } }, left: holes(path), note: [...new Set(note)], ...(saved.length ? { answers: saved.slice(0, 20).map((x: Any) => ({ ...keep({ status: x.code, kind: json5(x.body) ? "application/json" : "text/plain", body: String(x.body ?? "") }), name: String(x.name ?? "").slice(0, 100) })) } : {}) }; found.push(f); from.set(f, host);
  }
  walk(d.item, "", 0);
  const base = [...bases].sort((a, b) => b[1] - a[1])[0]?.[0] ?? "";
  // Most calls go to one server. The others would be sent to the wrong one, so a person has to choose them.
  for (const f of found) { const h = from.get(f)!; if (h !== base && !h.startsWith("{") && !base.startsWith("{")) f.note.unshift(`It goes to ${h}, not to ${base}`); }
  return { kind: "Postman", title: String(d.info?.name ?? "Postman collection"), base: base.startsWith("{") ? "" : base, found, skipped };
}

function openapi(d: Any): Read {
  const found: Found[] = [], skipped: string[] = [], follow = (v: any, n = 0): any => { if (!obj(v) || typeof v.$ref !== "string") return v; if (n > 20 || !v.$ref.startsWith("#/")) return {}; let at: any = d; for (const k of v.$ref.slice(2).split("/").map((x: string) => decodeURIComponent(x).replaceAll("~1", "/").replaceAll("~0", "~"))) { if (!obj(at) && !Array.isArray(at)) return {}; at = Object.hasOwn(at, k) ? (at as Any)[k] : undefined; } return follow(at, n + 1) ?? {}; };
  const typeOf = (s: Any) => { const t = Array.isArray(s.type) ? s.type.filter((x: string) => x !== "null") : [s.type]; return { type: t.length === 1 ? t[0] : undefined, empty: s.nullable === true || (Array.isArray(s.type) && s.type.includes("null")) || s["x-nullable"] === true }; };
  /** Everything in allOf counts together. */
  const whole = (raw: any, n = 0): Any => { const s = follow(raw); if (!obj(s)) return {}; if (!Array.isArray(s.allOf) || n > 10) return s; const all = [{ ...s, allOf: undefined }, ...s.allOf.map((x: any) => whole(x, n + 1))]; return { ...Object.assign({}, ...all.toReversed()), properties: Object.assign({}, ...all.map((x) => x.properties ?? {})), required: all.flatMap((x) => x.required ?? []), type: all.map((x) => x.type).find(Boolean) ?? "object" }; };
  /** Only what the description guarantees: the fields that are required, by type. */
  function shape(raw: any, deep = 0): unknown {
    const s = whole(raw), { type, empty } = typeOf(s);
    if (empty || s.oneOf || s.anyOf || s.not) return "<any>";
    if (type === "object" || s.properties) { const must = (s.required ?? []).filter((k: string) => obj(s.properties) && Object.hasOwn(s.properties, k) && !whole(s.properties[k]).writeOnly); return !must.length || deep > 3 ? "<object>" : Object.fromEntries(must.map((k: string) => [k, shape(s.properties[k], deep + 1)])); }
    return type === "integer" || type === "number" ? "<number>" : type === "string" || type === "boolean" || type === "array" ? `<${type}>` : "<any>";
  }
  const sampled = (raw: any): unknown => { const s = whole(raw); return s.example ?? s.examples?.[0] ?? s.default ?? s.const ?? s.enum?.[0]; };
  /** Something that fits, to send. */
  function sample(raw: any, note: string[], deep = 0, all = false): unknown {
    const s = whole(raw), given = sampled(s); if (given !== undefined) return given; if (s.oneOf || s.anyOf) return sample((s.oneOf ?? s.anyOf)[0], note, deep + 1, all);
    const { type } = typeOf(s);
    if (type === "object" || s.properties) return deep > 4 ? {} : Object.fromEntries((all ? Object.keys(s.properties ?? {}).slice(0, 60) : s.required ?? []).filter((k: string) => obj(s.properties) && Object.hasOwn(s.properties, k) && !whole(s.properties[k])[all ? "writeOnly" : "readOnly"]).map((k: string) => [k, sample(s.properties[k], note, deep + 1, all)]));
    if (type === "array") return (all || s.minItems) && deep < 5 ? [sample(s.items, note, deep + 1, all)] : [];
    note.push("What it sends is made up from the description, so look at it"); if (type === "integer" || type === "number") return s.minimum ?? 1; if (type === "boolean") return true;
    return ({ email: "someone@example.com", date: "2026-01-01", "date-time": "2026-01-01T00:00:00Z", uuid: "00000000-0000-4000-8000-000000000000", uri: "https://example.com" } as Record<string, string>)[s.format] ?? "example".padEnd(s.minLength ?? 0, "x").slice(0, s.maxLength ?? 1000);
  }
  const jsonOf = (content: any): Any | undefined => { if (!obj(content)) return; const k = Object.keys(content).find((x) => /^application\/([\w.+-]+\+)?json\b/i.test(x)); return k ? content[k] ?? {} : undefined; };
  const exampleOf = (m: Any | undefined) => m?.example ?? (follow(Object.values(m?.examples ?? {})[0]) as Any | undefined)?.value;
  for (const [path, rawItem] of Object.entries(d.paths ?? {})) {
    const item = follow(rawItem); if (!obj(item) || !path.startsWith("/")) continue;
    for (const m of METHODS) {
      const op = item[m]; if (!obj(op)) continue;
      const method = m.toUpperCase(), name = String(op.summary || op.operationId || `${method} ${path}`).slice(0, 200), note: string[] = [];
      if (op.deprecated) { skipped.push(`${method} ${path}: the file says it is going away`); continue; }
      const params = new Map<string, Any>(); for (const p of [...(item.parameters ?? []), ...(op.parameters ?? [])].map((p: any) => follow(p))) if (p?.name) params.set(`${p.in} ${p.name}`, p);
      const valueOf = (p: Any): string => { const v = p.example ?? exampleOf(p) ?? p["x-example"] ?? (p.schema ? sampled(p.schema) : p.default ?? p.enum?.[0]); return v === undefined || obj(v) ? `{${p.name}}` : Array.isArray(v) ? v.join(",") : String(v); };
      let to = path; for (const p of params.values()) if (p.in === "path") { const v = valueOf(p); to = to.replaceAll(`{${p.name}}`, /^\{/.test(v) ? v : encodeURIComponent(v)); }
      to += query([...params.values()].filter((p) => p.in === "query" && p.required).map((p) => [p.name, valueOf(p)]), note);
      const headers: Record<string, string> = {}; for (const p of params.values()) if (p.in === "header" && p.required && !SKIP_HEADERS.test(p.name)) { const v = valueOf(p); if (PRIVATE.test(p.name)) note.push(`The ${p.name} header was taken out`); else if (/^\{/.test(v)) note.push(`The ${p.name} header needs a value, so it was left out`); else headers[p.name] = v; }
      const secured = op.security ?? d.security; if (Array.isArray(secured) && secured.length && !secured.some((s: any) => obj(s) && !Object.keys(s).length)) note.push("It needs a sign-in");
      let body: unknown;
      if (m !== "get") {
        const rb = follow(op.requestBody), old = [...params.values()].find((p) => p.in === "body");
        if ([...params.values()].some((p) => p.in === "formData" && p.required) || (rb?.required && obj(rb.content) && !jsonOf(rb.content))) { skipped.push(`${method} ${path}: it sends a form or a file, and a promise sends JSON`); continue; }
        const media = jsonOf(rb?.content), schema = media?.schema ?? old?.schema; if (media || old) body = clean(exampleOf(media) ?? (schema ? sample(schema, note) : {}), note);
      }
      const answers = Object.entries(op.responses ?? {}).map(([k, v]) => [/^[1-5]XX$/i.test(k) ? Number(k[0]) * 100 : Number(k), follow(v)] as const).filter(([k]) => k >= 100), pick = answers.filter(([k]) => k >= 200 && k < 300).sort((a, b) => a[0] - b[0])[0] ?? answers.filter(([k]) => k >= 300 && k < 400)[0];
      const status = pick?.[0] ?? 200, media = jsonOf(pick?.[1]?.content), schema = media?.schema ?? pick?.[1]?.schema, example = exampleOf(media); if (!pick) note.push("The file does not say what comes back, so 200 is a guess");
      // Every answer the file describes, with all its fields. The names of the statuses say what they are for.
      const told = answers.flatMap(([code, r]): Example[] => { const inside = obj(r?.content) ? Object.entries(r.content as Any).slice(0, 4) : [], about = String(r?.description ?? "").slice(0, 500); if (!inside.length) return [{ ...keep({ status: code, body: r?.schema ? JSON.stringify(sample(r.schema, [], 0, true)) : "" }), ...(r?.schema ? { kind: "application/json" } : {}), about }];
        return inside.flatMap(([kind, m]: [string, any]) => { const many = Object.entries(m?.examples ?? {}).slice(0, 4).map(([n, x]) => [n, (follow(x) as Any)?.value] as const).filter(([, v]) => v !== undefined), list = many.length ? many : [["", m?.example ?? (m?.schema ? sample(m.schema, [], 0, true) : undefined)] as const]; return list.map(([n, v]) => { const e = keep({ status: code, kind, body: v === undefined ? "" : typeof v === "string" && !/json/.test(kind) ? v : JSON.stringify(v) }); return { ...e, name: n.slice(0, 100) || e.name, about }; }); }); }).slice(0, 20);
      const json = schema ? shape(schema) : example !== undefined ? shapeOf(example) : undefined;
      found.push({ group: String(op.tags?.[0] ?? path.split("/").find((x) => x && !/^(\{|api$|v\d+$)/.test(x)) ?? "Calls"), call: { name, method, path: to, ...(Object.keys(headers).length ? { headers } : {}), ...(body !== undefined ? { body } : {}), expect: { status, ...(json !== undefined && json !== "<any>" ? { json } : {}) } }, left: holes(to), note: [...new Set(note)], ...(told.length ? { answers: told } : {}) });
    }
  }
  const server = d.servers?.[0], base = server?.url ? String(server.url).replace(/\{([^{}]+)\}/g, (m, k) => server.variables?.[k]?.default ?? m) : d.host ? `${(d.schemes ?? ["https"])[0]}://${d.host}${d.basePath ?? ""}` : d.basePath ?? "";
  return { kind: "OpenAPI", title: String(d.info?.title ?? "API"), base: base === "/" ? "" : base.replace(/\/+$/, ""), found, skipped };
}
/** The way the server wants them: one promise for each group. */
export function groups(list: Found[]): { title: string; contract: ContractCase[] }[] {
  const out = new Map<string, ContractCase[]>(); for (const f of list) out.set(f.group, [...(out.get(f.group) ?? []), f.call]);
  return [...out].map(([title, contract]) => ({ title: title.slice(0, 140), contract }));
}
