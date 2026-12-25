import type { ContractCase } from "./types.ts";

const METHODS = new Set(["GET", "POST", "PUT", "PATCH", "DELETE"]);

/** Contracts are data, never code: a request from a teammate cannot smuggle in a script. */
export function parseContract(input: unknown): ContractCase[] {
  if (input == null) return [];
  if (!Array.isArray(input) || input.length > 30) throw new Error("contract must be a list of at most 30 cases");
  return input.map((raw, i) => {
    const c = raw as Record<string, any>;
    const at = `contract case ${i + 1}`;
    if (!c || typeof c !== "object") throw new Error(`${at} must be an object`);
    const method = String(c.method ?? "GET").toUpperCase();
    if (!METHODS.has(method)) throw new Error(`${at}: unsupported method ${method}`);
    if (typeof c.path !== "string" || !/^\/(?![/\\])/.test(c.path)) throw new Error(`${at}: path must start with a single "/"`);
    const status = c.expect?.status;
    if (!Number.isInteger(status) || status < 100 || status > 599) throw new Error(`${at}: expect.status is required`);
    const headers: Record<string, string> = {};
    for (const [k, v] of Object.entries(c.headers ?? {})) headers[k] = String(v);
    return {
      name: String(c.name ?? `${method} ${c.path}`).slice(0, 200), method, path: c.path,
      ...(Object.keys(headers).length ? { headers } : {}),
      ...(c.body !== undefined ? { body: c.body } : {}),
      expect: { status, ...(c.expect.json !== undefined ? { json: c.expect.json } : {}) },
    };
  });
}

/** Compares a response with an example. Extra fields are fine; "<string>" style markers match by type. */
export function mismatch(expected: any, actual: any, at = "response"): string | null {
  if (typeof expected === "string" && /^<(string|number|boolean|array|object|any)>$/.test(expected)) {
    const want = expected.slice(1, -1);
    const got = actual === null ? "null" : Array.isArray(actual) ? "array" : typeof actual;
    if (want === "any") return actual === undefined ? `${at} is missing` : null;
    return want === got ? null : `${at} should be a ${want} but was ${got}`;
  }
  if (Array.isArray(expected)) {
    if (!Array.isArray(actual)) return `${at} should be a list`;
    for (let i = 0; i < expected.length; i++) {
      const m = mismatch(expected[i], actual[i], `${at}[${i}]`);
      if (m) return m;
    }
    return null;
  }
  if (expected && typeof expected === "object") {
    if (!actual || typeof actual !== "object" || Array.isArray(actual)) return `${at} should be an object`;
    for (const key of Object.keys(expected)) {
      const m = mismatch(expected[key], Object.hasOwn(actual, key) ? actual[key] : undefined, `${at}.${key}`);
      if (m) return m;
    }
    return null;
  }
  return Object.is(expected, actual) ? null : `${at} should be ${JSON.stringify(expected)} but was ${JSON.stringify(actual)}`;
}
