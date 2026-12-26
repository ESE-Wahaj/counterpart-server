/** Turns what an agent prints while it works into short steps a person can follow, and finds out what it cost. */
export interface Step { at: number; kind: "read" | "edit" | "say" | "run"; text: string }
/** Codex wraps every command in a shell. People only want to see the command. */
const plainCommand = (c: unknown) => String(c ?? "").replace(/^"?[^"\s]*(?:powershell(?:\.exe)?|pwsh(?:\.exe)?|bash|zsh|sh)"?\s+(?:-Command|-lc|-c)\s+/i, "").replace(/^(["'])([\s\S]*)\1$/, "$2");
const short = (s: unknown, n = 400) => String(s ?? "").replace(/\s+/g, " ").trim().slice(0, n);

/** The words in a message, whether it is one text or a list of parts. */
export const said = (c: unknown): string => (typeof c === "string" ? c : Array.isArray(c) ? c.filter((x) => x?.type === "text").map((x) => x.text ?? "").join("\n") : "").trim();

export function stepsOf(line: string, root: string): { steps: Step[]; cost?: number } {
  let j: any;
  try { j = JSON.parse(line); } catch { return { steps: [] }; }
  const steps: Step[] = [], at = Date.now(), roots = [root, root.replaceAll("\\", "/")];
  /** Relative inside the project. Anything outside keeps its full path, so it is never taken for a project file. */
  const file = (p: unknown) => {
    const s = String(p ?? "").replaceAll("\\", "/"), low = s.toLowerCase();
    for (const r of roots) { const x = r.replaceAll("\\", "/").replace(/\/$/, "").toLowerCase(); if (low === x) return "the project"; if (low.startsWith(`${x}/`)) return s.slice(x.length + 1) || "the project"; }
    return s.replace(/^\.\//, "") || "the project";
  };
  const tool = (name: string, a: any = {}) => {
    const n = name.toLowerCase(), path = a.file_path ?? a.filePath ?? a.path;
    if (/edit|write|patch|replace/.test(n)) steps.push({ at, kind: "edit", text: `Changes ${file(path)}` });
    else if (/grep|search/.test(n)) steps.push({ at, kind: "read", text: `Looks for “${short(a.pattern ?? a.query, 80)}”` });
    else if (/glob|list|ls/.test(n)) steps.push({ at, kind: "read", text: `Looks through ${short(a.pattern ?? "", 80) || file(path)}` });
    else if (/read/.test(n)) steps.push({ at, kind: "read", text: `Reads ${file(path)}` });
    else if (/bash|shell|exec/.test(n)) steps.push({ at, kind: "run", text: `Runs ${short(a.command, 160)}` });
  };
  // Claude Code
  if (j.type === "assistant") for (const c of j.message?.content ?? []) { if (c.type === "tool_use") tool(c.name, c.input); else if (c.type === "text" && c.text.trim()) steps.push({ at, kind: "say", text: short(c.text) }); }
  // Codex
  if (j.type === "item.completed" && j.item) {
    const i = j.item;
    if (i.type === "agent_message" || i.type === "reasoning") { if (short(i.text)) steps.push({ at, kind: "say", text: short(i.text).replaceAll("**", "") }); }
    else if (i.type === "file_change") for (const c of i.changes ?? []) steps.push({ at, kind: "edit", text: `Changes ${file(c.path)}` });
    else if (i.type === "command_execution") steps.push({ at, kind: "run", text: `Runs ${short(plainCommand(i.command), 160)}` });
  }
  // OpenCode
  if (j.type === "tool_use" && j.part) tool(j.part.tool ?? "", j.part.state?.input);
  if (j.type === "text" && j.part?.text?.trim()) steps.push({ at, kind: "say", text: short(j.part.text) });
  // Kimi
  if (j.role === "assistant") {
    if (said(j.content)) steps.push({ at, kind: "say", text: short(said(j.content)) });
    for (const t of j.tool_calls ?? []) { let a = {}; try { a = JSON.parse(t.function?.arguments ?? "{}"); } catch { /* the name alone still says what it does */ } tool(t.function?.name ?? "", a); }
  }
  const cost = j.type === "result" ? j.total_cost_usd : j.type === "step_finish" ? j.part?.cost : undefined;
  return { steps, ...(typeof cost === "number" ? { cost } : {}) };
}
