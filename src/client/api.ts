import { Agent as HttpAgent, request as httpRequest, type ClientRequest, type IncomingMessage } from "node:http";
import { Agent as HttpsAgent, request as httpsRequest } from "node:https";
import { Readable } from "node:stream";
import { connect } from "node:tls";
import { certFingerprint, sha256 } from "../shared/crypto.ts";

export class ApiError extends Error {
  status: number;
  constructor(status: number, message: string) { super(message); this.status = status; }
}

/** Looks at a server's certificate. `known` means a public authority vouches for it, so nothing needs pinning. */
export function inspect(server: string): Promise<{ known: boolean; pem: string; fingerprint: string }> {
  const { hostname, port } = new URL(server), host = hostname.replace(/^\[|\]$/g, "");
  return new Promise((done, fail) => {
    // Nothing is sent on this connection. It only collects the certificate.
    const socket = connect({ host, port: Number(port || 443), servername: /^[\d.:]+$/.test(host) ? undefined : host, rejectUnauthorized: false }, () => {
      const raw = socket.getPeerCertificate().raw, known = socket.authorized;
      socket.destroy();
      if (!raw) return fail(new ApiError(0, "The server showed no certificate."));
      done({ known, fingerprint: certFingerprint(raw), pem: `-----BEGIN CERTIFICATE-----\n${raw.toString("base64").match(/.{1,64}/g)!.join("\n")}\n-----END CERTIFICATE-----\n` });
    });
    socket.setTimeout(15_000, () => socket.destroy(new Error("no answer")));
    socket.on("error", (e) => fail(new ApiError(0, `Cannot reach the server at ${server} (${e.message}).`)));
  });
}

export class Api {
  server: string; token: string; project: string; cert: string | undefined;
  /** How long to keep trying when the server cannot be reached. Builds set this, so a short outage never loses one. */
  patience = 0;
  #agent: HttpAgent | HttpsAgent;
  constructor(at: { server: string; token?: string; project?: string; cert?: string }) {
    this.server = at.server.replace(/\/+$/, ""); this.token = at.token ?? ""; this.project = at.project ?? ""; this.cert = at.cert;
    const plain = this.server.startsWith("http:");
    // A pinned certificate is trusted by itself, and nothing else is, so the name inside it does not matter.
    this.#agent = plain ? new HttpAgent({ keepAlive: true, timeout: 30_000 }) : new HttpsAgent({ keepAlive: true, timeout: 30_000, ...(at.cert ? { ca: at.cert, checkServerIdentity: () => undefined } : {}) });
  }

  #open(method: string, path: string, headers: Record<string, string | number>, onResponse: (r: IncomingMessage) => void, signal: AbortSignal): ClientRequest {
    return (this.server.startsWith("http:") ? httpRequest : httpsRequest)(`${this.server}/api/${path.startsWith("/") ? path.slice(1) : `projects/${this.project}/${path}`}`, { method, headers, agent: this.#agent, signal }, onResponse);
  }
  async raw(method: string, path: string, body?: unknown, signal?: AbortSignal): Promise<Response> {
    const bytes = Buffer.isBuffer(body), data = body === undefined ? undefined : bytes ? body : Buffer.from(JSON.stringify(body));
    const headers = { "x-counterpart": "1", ...(this.token ? { authorization: `Bearer ${this.token}` } : {}), ...(data ? { "content-type": bytes ? "application/octet-stream" : "application/json", "content-length": data.length } : {}) };
    const send = (again: boolean): Promise<Response> => new Promise((done, fail) => {
      const req = this.#open(method, path, headers, (r) => done(new Response(r.statusCode === 204 ? null : Readable.toWeb(r) as ReadableStream, { status: r.statusCode })), signal ?? AbortSignal.timeout(120_000));
      // A kept-open connection can be closed by the server just as we use it. That call was never read, so send it once more.
      req.on("error", (e: NodeJS.ErrnoException) => (again && req.reusedSocket && e.code === "ECONNRESET" ? send(false).then(done, fail) : fail(e))).end(data);
    });
    for (const until = Date.now() + this.patience; ;) {
      let problem: ApiError;
      try {
        const res = await send(true);
        if (res.ok) return res;
        problem = new ApiError(res.status, ((await res.json().catch(() => ({}))) as { error?: string }).error ?? `The server answered ${res.status}.`);
      } catch (e) { problem = new ApiError(0, `Cannot reach the server at ${this.server} (${(e as Error).message}).`); }
      if (![0, 429, 502, 503, 504].includes(problem.status) || Date.now() > until || signal?.aborted) throw problem;
      await new Promise((r) => setTimeout(r, 2000));
    }
  }
  /** Paths starting with "/" are for the whole account. All others are inside this project. */
  async get<T = any>(path: string): Promise<T> { return (await this.raw("GET", path)).json() as Promise<T>; }
  async post<T = any>(path: string, body: unknown = {}): Promise<T> { return (await this.raw("POST", path, body)).json() as Promise<T>; }

  /** Fetches many files in few trips. Each one is checked against its own hash. */
  async blobs(hashes: Iterable<string>): Promise<Map<string, Buffer>> {
    const out = new Map<string, Buffer>();
    let left = [...new Set(hashes)];
    while (left.length) {
      const data = Buffer.from(await (await this.raw("POST", "blobs/read", { hashes: left.slice(0, 2000) })).arrayBuffer());
      const before = out.size;
      for (let at = 0; at < data.length;) {
        const hash = data.toString("hex", at, at + 32), size = data.readUInt32BE(at + 32), file = data.subarray(at + 36, at + 36 + size);
        if (sha256(file) !== hash) throw new Error("A downloaded file did not match its hash.");
        out.set(hash, file); at += 36 + size;
      }
      if (out.size === before) throw new ApiError(404, "Some files of this version were erased from the server.");
      left = left.filter((h) => !out.has(h));
    }
    return out;
  }
  async upload(files: Map<string, Buffer>) {
    const all = [...files.keys()], need: string[] = [];
    for (let i = 0; i < all.length; i += 5000) need.push(...await this.post<string[]>("blobs/missing", { hashes: all.slice(i, i + 5000) }));
    let parts: Buffer[] = [], size = 0;
    const flush = async () => { if (parts.length) await this.raw("POST", "blobs/write", Buffer.concat(parts)); parts = []; size = 0; };
    for (const h of need) {
      const data = files.get(h)!, head = Buffer.alloc(36);
      head.write(h, "hex"); head.writeUInt32BE(data.length, 32);
      if (size + data.length > 20_000_000) await flush();
      parts.push(head, data); size += data.length + 36;
    }
    await flush();
  }

  /** Calls back whenever something changes. Reconnects until stopped. */
  watch(onChange: (what: string) => void, signal: AbortSignal) {
    const loop = async () => {
      while (!signal.aborted) {
        const quiet = new AbortController(), both = AbortSignal.any([signal, quiet.signal]);
        // The server speaks every 20 seconds, so a longer silence means the line is dead, for example after sleep.
        let timer = setTimeout(() => quiet.abort(), 50_000);
        try {
          const res = await this.raw("GET", "events", undefined, both), decoder = new TextDecoder();
          let buffer = "";
          for await (const part of res.body!) {
            clearTimeout(timer); timer = setTimeout(() => quiet.abort(), 50_000);
            buffer += decoder.decode(part as Uint8Array, { stream: true });
            const lines = buffer.split("\n");
            buffer = lines.pop()!;
            for (const line of lines) if (line.startsWith("data:")) onChange(line.slice(5).trim());
          }
        } catch { /* reconnect below */ } finally { clearTimeout(timer); }
        // Spread out, so a restarted server is not met by everyone at once.
        if (!signal.aborted) await new Promise((r) => setTimeout(r, 500 + Math.random() * 2500));
      }
    };
    void loop();
  }
}
