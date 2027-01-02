import { createServer } from "node:http";

/** What the stand-in model does next. It sees the conversation in one plain form, whatever format was used. */
export type Turn = { say?: string; calls?: [string, object][]; refuse?: string; cut?: boolean; status?: number; wait?: number };
export type Seen = { format: string; model: string; system: string; tools: string[]; last: string; turns: number; raw: any; key: string };
/** Speaks like Anthropic, OpenAI and everyone who copies OpenAI's older way, so no test needs a real key or costs money. */
export function fakeLlm(port: number, brain: (s: Seen) => Turn) {
  const seen: Seen[] = []; let id = 0;
  const server = createServer((q, r) => { let b = ""; q.on("data", (d) => (b += d)).on("end", async () => {
    const say = (s: number, v: unknown, h = {}) => { r.writeHead(s, { "content-type": "application/json", ...h }); r.end(JSON.stringify(v)); };
    const key = String(q.headers["x-api-key"] ?? q.headers.authorization?.replace("Bearer ", "") ?? ""), path = q.url!.split("?")[0]!;
    if (!key.startsWith("good-key")) return say(401, { error: { message: `invalid key ${key}` } });
    if (path.endsWith("/models")) return say(200, { data: [{ id: "big-1" }, { id: "small-1" }] });
    const j = JSON.parse(b), format = path.endsWith("/messages") ? "messages" : path.endsWith("/responses") ? "responses" : "chat", list = j.messages ?? j.input, end = list.at(-1);
    const words = (m: any): string => typeof m.content === "string" ? m.content : m.output ?? (m.content ?? []).map((c: any) => (typeof c.content === "string" ? c.content : c.text ?? "")).join("\n");
    let last = words(end); if (format !== "messages") for (let i = list.length - 2; i >= 0 && (list[i].role === "tool" || list[i].type === "function_call_output"); i--) last = `${words(list[i])}\n${last}`;
    const s: Seen = { format, model: j.model, system: j.system ?? j.instructions ?? list[0].content, tools: (j.tools ?? []).map((t: any) => t.name ?? t.function.name), last, turns: list.filter((m: any) => m.role === "assistant" || m.type === "function_call" || m.type === "message").length, raw: j, key }; seen.push(s);
    const t = brain(s); if (t.wait) await new Promise((d) => setTimeout(d, t.wait)); if (t.status) return say(t.status, { error: { message: `trouble with ${key}` } }, { "retry-after": "1" });
    const calls = (t.calls ?? []).map(([name, input]) => ({ at: `call_${++id}`, name, input }));
    if (format === "messages") return say(200, { content: [{ type: "thinking", thinking: "", signature: `sig-${++id}` }, ...(t.say ? [{ type: "text", text: t.say }] : []), ...calls.map((c) => ({ type: "tool_use", id: c.at, name: c.name, input: c.input }))], stop_reason: t.refuse ? "refusal" : t.cut ? "max_tokens" : calls.length ? "tool_use" : "end_turn", stop_details: t.refuse ? { explanation: t.refuse } : null, usage: { input_tokens: 100, cache_read_input_tokens: 900, output_tokens: 50 } });
    if (format === "responses") return say(200, { status: "completed", output: [{ type: "reasoning", id: `rs_${++id}`, encrypted_content: "e", summary: [] }, ...(t.say ? [{ type: "message", role: "assistant", content: [{ type: "output_text", text: t.say }] }] : []), ...calls.map((c) => ({ type: "function_call", id: `fc_${c.at}`, call_id: c.at, name: c.name, arguments: JSON.stringify(c.input) }))], usage: { input_tokens: 1000, output_tokens: 50 } });
    say(200, { choices: [{ message: { role: "assistant", content: t.say ?? null, ...(calls.length ? { tool_calls: calls.map((c) => ({ id: c.at, type: "function", function: { name: c.name, arguments: JSON.stringify(c.input) }, extra_content: { signature: "g" } })) } : {}) }, finish_reason: calls.length ? "tool_calls" : "stop" }], usage: { prompt_tokens: 1000, completion_tokens: 50 } });
  }); }).listen(port, "127.0.0.1");
  return { seen, url: `http://127.0.0.1:${port}`, end: () => { server.closeAllConnections(); server.close(); } };
}
