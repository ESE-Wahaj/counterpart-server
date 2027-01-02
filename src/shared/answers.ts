/** Expected answers and sample data for trying an API. Everything here is made up: no real person, address or number. */
import { shapeOf } from "./import.ts";

export interface Example { name: string; status: number; kind: string; body: string; about: string }
export interface Sampled { folder: string; title: string; about: string; method: string; path: string; headers: Record<string, string>; body: string; expect: { status?: number; json?: unknown; ms?: number; contains?: string }; take: Record<string, string>; examples: Example[] }
type Any = Record<string, any>;
const obj = (v: unknown): v is Any => Boolean(v) && typeof v === "object" && !Array.isArray(v);
const text = (v: unknown) => JSON.stringify(v, null, 2);

export const SAYS: Record<number, string> = { 200: "OK", 201: "Created", 202: "Accepted", 204: "No Content", 301: "Moved", 302: "Found", 304: "Not Modified", 400: "Bad Request", 401: "Not signed in", 403: "Not allowed", 404: "Not found", 409: "Conflict", 415: "Wrong format", 422: "Wrong values", 429: "Too many calls", 500: "Server error", 502: "Bad Gateway", 503: "Not available" };
/** Formats an answer or a body can have, each with something to start from. */
export const FORMATS: [label: string, kind: string, body: string][] = [
  ["JSON", "application/json", '{\n  "id": 42,\n  "name": "Ada Berg"\n}'],
  ["Form", "application/x-www-form-urlencoded", "name=Ada%20Berg&email=ada%40example.com"],
  ["XML", "application/xml", '<?xml version="1.0"?>\n<order id="42">\n  <product>Coffee mug</product>\n</order>'],
  ["CSV", "text/csv", "id,product,price\n42,Coffee mug,12.50\n43,Desk lamp,39.00"],
  ["Text", "text/plain", "ok"],
  ["HTML", "text/html", "<!doctype html>\n<title>Order 42</title>\n<h1>Thank you</h1>"],
];
/** Values the server makes up anew for each call. */
export const SAMPLES: [name: string, what: string][] = [["$name", "Ada Berg"], ["$first_name", "Ada"], ["$last_name", "Berg"], ["$email", "ada.512@example.com"], ["$phone", "+12025550123"], ["$company", "Blue Bakery"], ["$street", "12 Example Street"], ["$city", "Lisbon"], ["$country", "PT"], ["$product", "Coffee mug"], ["$price", "12.50"], ["$currency", "EUR"], ["$count", "3"], ["$id", "4711"], ["$bool", "true"], ["$text", "This is only a test."], ["$url", "https://example.com/77"], ["$date", "2026-12-31"], ["$tomorrow", "2027-01-01"], ["$date_time", "2026-12-31T12:00:00Z"], ["$uuid", "a new one each time"], ["$now", "seconds since 1970"], ["$random", "0 to 999999"]];

const GUESS: [RegExp, string, unknown][] = [
  [/e?mail/i, "$email", "ada@example.com"], [/first_?name|given/i, "$first_name", "Ada"], [/last_?name|surname|family/i, "$last_name", "Berg"], [/phone|mobile|^tel/i, "$phone", "+12025550123"], [/company|organi[sz]ation|vendor|shop/i, "$company", "Blue Bakery"],
  [/street|address/i, "$street", "12 Example Street"], [/city|town/i, "$city", "Lisbon"], [/country/i, "$country", "PT"], [/currency/i, "$currency", "EUR"], [/price|amount|total|cost|fee/i, "$price", 12.5], [/count|qty|quantity|stock|number_of/i, "$count", 3], [/product|item_?name|^title$/i, "$product", "Coffee mug"],
  [/uuid|guid/i, "$uuid", "3f2b8c1e-5d4a-4e6b-a1c2-9d8e7f6a5b4c"], [/(_at|At)$|timestamp|date_?time/, "$date_time", "2026-12-31T12:00:00Z"], [/date|day|birth/i, "$date", "2026-12-31"], [/url|link|image|avatar/i, "$url", "https://example.com/77"], [/name|user/i, "$name", "Ada Berg"], [/^id$|_id$|Id$/, "$id", 42], [/note|comment|text|message|description|about/i, "$text", "This is only a test."],
];
/** Puts sample data where a value is. `live`: names the server fills anew each time. Otherwise fixed values, for an expected answer. */
export function sampleOf(v: unknown, live = false, key = "", deep = 0): unknown {
  if (deep > 8) return null;
  if (Array.isArray(v)) return v.length ? v.slice(0, 3).map((x) => sampleOf(x, live, key.replace(/s$/, ""), deep + 1)) : [];
  if (obj(v)) return Object.fromEntries(Object.entries(v).map(([k, x]) => [k, sampleOf(x, live, k, deep + 1)]));
  const t = typeof v === "string" ? /^<(\w+)>$/.exec(v)?.[1] : undefined, kind = t ?? typeof v;
  // What a person wrote as {{name}} is there for a reason.
  if (typeof v === "string" && v.includes("{{")) return v;
  if (kind === "boolean") return t ? true : v; if (kind === "array") return []; if (kind === "object") return v === null ? null : {};
  const hit = GUESS.find(([r]) => r.test(key));
  if (kind === "number") return hit && typeof hit[2] === "number" ? (live ? `{{${hit[1]}}}` : hit[2]) : t ? 1 : v;
  if (!hit) return t ? "example" : v;
  return live ? `{{${hit[1]}}}` : String(hit[2]);
}
/** A body with sample data. Numbers stand without quotes, so the call sends a number. */
export function sampleBody(body: string, path: string): string {
  let v: unknown; try { v = JSON.parse(body); } catch { v = undefined; }
  const thing = path.split("?")[0]!.split("/").filter((p) => p && !p.includes("{")).at(-1) ?? "";
  v ??= /login|sign-?in|session|token/i.test(thing) ? { email: "<string>", password: "{{password}}" } : /user|member|customer|people|person|contact/i.test(thing) ? { name: "<string>", email: "<string>", phone: "<string>", city: "<string>" } : /order|cart|checkout|booking/i.test(thing) ? { customer_name: "<string>", product: "<string>", quantity: "<number>", price: "<number>", delivery_date: "<string>" } : { name: "<string>", description: "<string>", price: "<number>" };
  return numbers(v, sampleOf(v, true));
}
function numbers(was: unknown, now: unknown): string {
  const walk = (a: unknown, b: unknown): unknown => Array.isArray(b) ? b.map((x, i) => walk((a as any[])?.[i], x)) : obj(b) ? Object.fromEntries(Object.entries(b).map(([k, x]) => [k, walk((a as Any)?.[k], x)])) : typeof b === "string" && /^\{\{\$\w+\}\}$/.test(b) && (typeof a === "number" || a === "<number>") ? `\u0001${b}\u0001` : b;
  return text(walk(was, now)).replace(/"\\u0001(\{\{\$\w+\}\})\\u0001"/g, "$1");
}

/** What goes wrong in nearly every API. A team changes the wording to its own. */
const error = (code: string, message: string, more = {}) => text({ error: { code, message, ...more } });
const WRONG: Record<number, [name: string, body: string, about: string]> = {
  400: ["The call is not understood", error("bad_request", "The body is not valid JSON."), "Something about the call itself is wrong. Sending it again does not help."],
  401: ["Nobody is signed in", error("not_signed_in", "Sign in first."), "The token is missing or has ended. The app should ask the person to sign in again."],
  403: ["Not allowed", error("not_allowed", "Your role may not do this."), "Signed in, but without the right to do this."],
  404: ["Not there", error("not_found", "There is nothing with this id."), "The id does not exist, or this person may not know that it does."],
  409: ["Somebody was faster", error("conflict", "This was changed meanwhile. Load it again."), "It exists already, or was changed by somebody else."],
  422: ["Wrong values", error("wrong_values", "Some fields are wrong.", { fields: { email: "This is not an email address." } }), "The app shows each message beside its field."],
  429: ["Too many calls", error("too_many", "Try again in 30 seconds.", { retry_after: 30 }), "Wait as long as it says, then send it again."],
  500: ["Something broke", error("server_error", "Something went wrong on our side."), "Never holds details of the server. Sending it again later may help."],
};
export const PICK = [200, 201, 202, 204, ...Object.keys(WRONG).map(Number)];
/** One expected answer for a status. `from` is a known answer, or its shape. */
export function answerFor(status: number, from?: unknown): Example {
  const w = WRONG[status]; if (w) return { name: w[0], status, kind: "application/json", body: w[1], about: w[2] };
  if (status === 204) return { name: "Done, nothing to say", status, kind: "text/plain", body: "", about: "An empty answer." };
  return { name: status === 201 ? "It was made" : status === 202 ? "It will be done" : "It works", status, kind: "application/json", body: text(sampleOf(from ?? { id: "<number>", name: "<string>" })), about: "" };
}
/** The answers a call of this kind usually has. Those that are there stay as they are. */
export function usual(d: { method: string; path: string; expect: { status?: number; json?: unknown }; body?: string; examples: Example[] }): Example[] {
  const write = ["POST", "PUT", "PATCH"].includes(d.method), one = /\{\{|\/\d+(\/|$|\?)/.test(d.path), good = d.expect.status ?? (d.method === "POST" ? 201 : d.method === "DELETE" ? 204 : 200);
  let sent: unknown; try { sent = JSON.parse(d.body ?? ""); } catch { /* no JSON body to go by */ }
  const from = d.expect.json ?? (obj(sent) ? { id: "<number>", ...Object.fromEntries(Object.entries(sent).filter(([k]) => !/pass|secret|token/i.test(k)).map(([k, x]) => [k, typeof x === "string" && x.includes("{{") ? "<string>" : x])) } : undefined);
  const want = [good, ...(write ? [400] : []), 401, 403, ...(one ? [404] : []), ...(write ? [409, 422] : []), 429, 500].filter((s) => !d.examples.some((x) => x.status === s));
  return [...d.examples, ...want.map((s) => answerFor(s, s === good ? from : undefined))].sort((a, b) => a.status - b.status).slice(0, 20);
}
const PRIVATE = /token|secret|password|passwd|api[-_]?key|signature|credential|^(sig|auth|pwd|pin|otp|cvv)$/i;
/** A real answer, made fit to be kept: what signs somebody in is taken out, and long lists are cut. */
export function keep(a: { status?: number; kind?: string; body?: string | null }): Example {
  const status = a.status ?? 200, kind = (a.kind || "text/plain").split(";")[0]!.trim(), short = (v: unknown, k = ""): unknown => Array.isArray(v) ? v.slice(0, 5).map((x) => short(x)) : obj(v) ? Object.fromEntries(Object.entries(v).map(([n, x]) => [n, short(x, n)])) : typeof v === "string" && PRIVATE.test(k) ? "example" : v;
  let body = a.body ?? ""; try { body = text(short(JSON.parse(body))); } catch { /* not JSON, so it is kept as it came */ }
  return { name: SAYS[status] ?? "Answer", status, kind, body: body.slice(0, 40_000), about: "" };
}

/** An answer as rows, when it is a list or holds one. */
export function rowsOf(v: unknown): { at: string; head: string[]; rows: string[][] } | null {
  const list = (Array.isArray(v) ? ["", v] : obj(v) ? Object.entries(v).find(([, x]) => Array.isArray(x) && x.some(obj)) ?? Object.entries(v).flatMap(([k, x]) => (obj(x) ? Object.entries(x).filter(([, y]) => Array.isArray(y) && y.some(obj)).map(([n, y]) => [`${k}.${n}`, y]) : []))[0] : undefined) as [string, unknown[]] | undefined;
  const items = list?.[1].filter(obj) ?? []; if (!items.length) return null;
  const head = [...new Set(items.slice(0, 200).flatMap((x) => Object.keys(x)))].slice(0, 30); return { at: list![0], head, rows: items.slice(0, 200).map((x) => head.map((h) => (x[h] === undefined ? "" : typeof x[h] === "object" && x[h] !== null ? JSON.stringify(x[h]) : String(x[h])))) };
}
/** TypeScript types for an answer. */
export function typesOf(v: unknown, name = "Answer"): string {
  const out: string[] = [], used = new Set<string>(), big = (s: string) => (s.replace(/(^|[^A-Za-z0-9]+)([A-Za-z0-9])/g, (_, _a, c: string) => c.toUpperCase()).replace(/[^A-Za-z0-9]/g, "") || "Item").replace(/^(\d)/, "N$1");
  const type = (l: unknown[], k: string): string => {
    const kinds = new Set<string>(), objects = l.filter(obj), lists = l.filter(Array.isArray) as unknown[][];
    for (const x of l) if (x === null) kinds.add("null"); else if (!obj(x) && !Array.isArray(x)) kinds.add(typeof x);
    if (lists.length) { const all = lists.flat(), t = all.length ? type(all, k.replace(/s$/, "") || "Item") : "unknown"; kinds.add(t.includes(" | ") ? `(${t})[]` : `${t}[]`); }
    if (objects.length) {
      let n = big(k); for (let i = 2; used.has(n); i++) n = `${big(k)}${i}`; used.add(n); const at = out.length; out.push("");
      const keys = [...new Set(objects.flatMap((x) => Object.keys(x)))];
      out[at] = keys.length ? `export interface ${n} {\n${keys.map((f) => { const have = objects.filter((x) => Object.hasOwn(x, f)); return `  ${/^[A-Za-z_$][\w$]*$/.test(f) ? f : JSON.stringify(f)}${have.length < objects.length ? "?" : ""}: ${type(have.map((x) => x[f]), f)};`; }).join("\n")}\n}` : `export type ${n} = Record<string, unknown>;`; kinds.add(n);
    }
    return [...kinds].sort((a, b) => Number(a === "null") - Number(b === "null")).join(" | ") || "unknown";
  };
  const top = type([v], name); return obj(v) ? out.join("\n\n") : [`export type ${name}${out.length ? "s" : ""} = ${top};`, ...out].join("\n\n");
}

/** The saved calls as an OpenAPI file, for other tools and for people outside the project. Hidden values are not in it. */
export function openApi(title: string, calls: Sampled[], url?: string): object {
  const schema = (v: unknown): Any => Array.isArray(v) ? { type: "array", items: v.length ? schema(v[0]) : {} } : obj(v) ? { type: "object", properties: Object.fromEntries(Object.entries(v).map(([k, x]) => [k, schema(x)])) } : typeof v === "string" && /^<(string|number|boolean|array|object)>$/.test(v) ? { type: v.slice(1, -1) } : v === null || v === "<any>" ? {} : { type: typeof v };
  const parse = (s: string) => { try { return JSON.parse(s); } catch { return undefined; } }, paths: Any = {};
  for (const c of calls) {
    const [raw, search] = c.path.split("?"), path = raw!.replace(/\{\{\s*\$?([^{}]+?)\s*\}\}/g, "{$1}"), at = (paths[path] ??= {}), m = c.method.toLowerCase(); if (at[m]) continue;
    const sent = parse(c.body), type = Object.entries(c.headers).find(([k]) => /^content-type$/i.test(k))?.[1] ?? (sent !== undefined ? "application/json" : "text/plain"), answers: Any = {};
    for (const x of c.examples) { const v = /json/.test(x.kind) ? parse(x.body) ?? x.body : x.body, r = (answers[x.status] ??= { description: x.about || x.name || SAYS[x.status] || "Answer" }); if (!x.body) continue; const one = ((r.content ??= {})[x.kind] ??= { schema: schema(v), examples: {} }); let n = x.name || "example"; while (one.examples[n]) n += " 2"; one.examples[n] = { value: v }; }
    const status = c.expect.status ?? 200; answers[status] ??= { description: SAYS[status] ?? "Answer", ...(c.expect.json !== undefined ? { content: { "application/json": { schema: schema(c.expect.json) } } } : {}) };
    at[m] = { summary: c.title, ...(c.about ? { description: c.about } : {}), ...(c.folder ? { tags: [c.folder] } : {}),
      parameters: [...[...path.matchAll(/\{([^{}]+)\}/g)].map((x) => ({ name: x[1], in: "path", required: true, schema: { type: "string" } })), ...[...new URLSearchParams(search ?? "")].map(([name, v]) => ({ name, in: "query", schema: { type: "string" }, example: v })), ...Object.entries(c.headers).filter(([k]) => !/^(content-type|accept|authorization)$/i.test(k)).map(([name, v]) => ({ name, in: "header", schema: { type: "string" }, ...(v.includes("{{") ? {} : { example: v }) }))],
      ...(c.body.trim() && !["get", "head"].includes(m) ? { requestBody: { content: { [type]: sent !== undefined ? { schema: schema(sent), example: sent } : { schema: { type: "string" }, example: c.body } } } } : {}), responses: answers };
  }
  return { openapi: "3.1.0", info: { title, version: "1.0.0" }, ...(url ? { servers: [{ url }] } : {}), paths };
}

/** A small made-up shop, so a new team sees every part at work before its own server is there. */
export function starter(): Sampled[] {
  const call = (title: string, method: string, path: string, good: number, answer: unknown, more: Partial<Sampled> = {}): Sampled => { const d: Sampled = { folder: "Sample shop", title, about: "", method, path, headers: { Authorization: "Bearer {{token}}" }, body: "", expect: { status: good, ...(answer === undefined ? {} : { json: shapeOf(answer) }) }, take: {}, examples: [], ...more }; if (!d.examples.length) d.examples = [answer === undefined ? answerFor(good) : { ...answerFor(good), body: text(answer) }]; d.examples = usual(d); return d; };
  const order = { id: 42, customer_name: "Ada Berg", product: "Coffee mug", quantity: 2, price: 12.5, state: "open", created_at: "2026-12-31T12:00:00Z" };
  return [
    call("Sign in", "POST", "/login", 200, { token: "sample-token", user: { id: 7, name: "Ada Berg", role: "customer" } }, { about: "Send this first. The next calls use the token from its answer.", headers: {}, body: text({ email: "ada@example.com", password: "{{$random}}" }), take: { token: "token" } }),
    call("Who am I", "GET", "/me", 200, { id: 7, name: "Ada Berg", email: "ada@example.com", role: "customer" }),
    call("List orders", "GET", "/orders?state=open&page=1", 200, { items: [order, { ...order, id: 43, product: "Desk lamp", quantity: 1, price: 39 }, { ...order, id: 44, customer_name: "Omar Khan", product: "Notebook", quantity: 5, price: 4.2 }], page: 1, total: 3 }, { about: "The newest orders first, 20 on each page.", take: { order_id: "items[0].id" } }),
    call("One order", "GET", "/orders/{{order_id}}", 200, order),
    call("Place an order", "POST", "/orders", 201, order, { body: sampleBody('{"customer_name":"<string>","product":"<string>","quantity":"<number>","price":"<number>"}', "/orders") }),
    call("Change an order", "PATCH", "/orders/{{order_id}}", 200, { ...order, state: "paid" }, { body: text({ state: "paid" }) }),
    call("Remove an order", "DELETE", "/orders/{{order_id}}", 204, undefined),
    call("Orders as a table file", "GET", "/orders/export", 200, undefined, { headers: { Accept: "text/csv", Authorization: "Bearer {{token}}" }, expect: { status: 200, contains: "id,product" }, examples: [{ name: "The file", status: 200, kind: "text/csv", body: "id,product,quantity,price\n42,Coffee mug,2,12.50\n43,Desk lamp,1,39.00", about: "For a spreadsheet." }] }),
  ];
}
