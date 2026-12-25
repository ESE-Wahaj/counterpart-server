// Stands in for a real agent in tests: reads the prompt, edits the copy, prints a result the way Claude Code does.
import { readFileSync, writeFileSync } from "node:fs";
let prompt = "";
for await (const part of process.stdin) prompt += part;
const say = (result) => { console.log(JSON.stringify({ type: "result", result, total_cost_usd: 0.1 })); process.exit(0); };
if (prompt.startsWith("You are planning work")) {
  // Shows its steps the way Claude Code does, then answers with a plan.
  console.log(JSON.stringify({ type: "assistant", message: { content: [{ type: "tool_use", name: "Read", input: { file_path: `${process.cwd()}/server.js` } }, { type: "text", text: "I see how it is built. sk_live_" + "a1B2".repeat(8) }] } }));
  const file = (name, after = [], more = "") => ({ title: `Make ${name}`, need: `MAKE_FILE ${prompt.includes("BREAKS") ? "b-" : ""}${name}.txt ${more}`, after, calls: [] });
  const plan = prompt.includes("BAD_PLAN") ? { parts: [file("x", [5])] } : prompt.includes("ASK_ME") && !prompt.includes(" adds: ") ? { summary: "It depends.", questions: ["Card or cash?"], parts: [file("one")] }
    : { summary: "Two parts side by side, then one that joins them.", questions: [], parts: [file("one", [], "SLOW"), file("two", [], prompt.includes("BREAKS") ? "GIVE_UP" : "SLOW REMEMBER_THIS"), file("three", [1, 2])] };
  console.log(JSON.stringify({ type: "result", result: `Here it is.\n\`\`\`json\n${JSON.stringify(plan)}\n\`\`\``, total_cost_usd: 0.25 }));
  process.exit(0);
}
const server = readFileSync("server.js", "utf8"), retry = prompt.includes("<failure>"), 
  // Only its own request counts, not the earlier work it is shown for context.
  own = prompt.match(/<request>[\s\S]*?<\/request>/)?.[0] ?? prompt, has = (w) => own.includes(w);
if (has("ASK_FIRST") && !has("Answer: use email")) say("Two ways fit.\n\nQUESTION: Log in with email or phone?");
if (has("GIVE_UP")) say("This cannot be done.");
if (has("TOUCH_CONFIG")) writeFileSync("counterpart.json", "{}");
if (has("CHANGE_SCRIPTS")) writeFileSync("package.json", JSON.stringify({ scripts: { test: "node -e 1" } }));
for (const [, name] of own.matchAll(/MAKE_FILE ([\w.-]+\.txt)/g)) writeFileSync(name, `${name}\n`);
if (has("SLOW")) await new Promise((r) => setTimeout(r, 2000));
if (has("CLASH") && retry) { writeFileSync("server.js", server.replace(/<<<<<<<.*\r?\n|=======\r?\n|>>>>>>>.*\r?\n/g, "")); say("Kept both."); }
const body = has("FAIL_ONCE") && !retry ? "{ wrong: true }" : has("ALWAYS_WRONG") ? `{ wrong: true, n: "${Date.now()}" }` : '{ token: "t-" + Date.now() }';
const line = (path, json) => `  if (req.method === "POST" && url === "${path}") return send(res, 200, ${json});\n  // ROUTES`;
writeFileSync("server.js", server.replace(/^.*"\/login".*\n/m, "").replace("  // ROUTES", line("/login", body)));
if (has("CLASH")) {
  // Meanwhile the owner changes the same place in their own folder, and it is shared before this finishes.
  const own = `${process.env.FAKE_ROOT}/server.js`;
  writeFileSync(own, readFileSync(own, "utf8").replace("  // ROUTES", line("/other", "{}")));
  await new Promise((r) => setTimeout(r, 4000));
}
if (has("REMEMBER_THIS")) say("Added it.\n\nREMEMBER: Files end with a new line | The reader skips a last line without one. | server.js, `two.txt`");
say("Added POST /login.");
