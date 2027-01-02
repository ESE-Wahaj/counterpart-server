# Agents

There are two separate jobs. **Your own agent** uses Counterpart's tools while you work. **The builder** works unattended on requests that you approved.

To connect once for all your projects, see [Connect your AI](connect.md). For the exact lines for each agent and one project, see [Set up each agent](agent-setup.md). For the list of tools, see [MCP tools](mcp-tools.md).

## What works with which agent

| Agent | Your own agent | Builder | Tested |
|---|---|---|---|
| Claude Code | Yes | Yes | Real builds through the whole loop |
| Codex | Yes | Yes | A real small build on Windows, with its own command |
| Gemini CLI | Yes | Yes | A real small build on Windows, with its own command |
| OpenCode | Yes | Yes | It starts, but the AI provider set up on our computer never answered, so no finished build |
| Grok Build | Yes | Yes | With a stand-in that is started the same way. The lines follow its documentation |
| Kimi Code | Yes | Yes | The same. The older Kimi 1.39 accepted our limits, but had no AI account to build with |
| Devin | Yes | Yes, its command line | With a stand-in that is started the same way. The lines follow its documentation |
| Cursor | Yes | No | The settings file only |
| VS Code Copilot | Yes | No | The settings file only |
| Windsurf | Yes, by address | No | Not yet |
| Antigravity | Yes | No, see below | The settings file only |
| Claude and ChatGPT apps | Yes, by address | No | Not yet |
| Anything else | If it supports MCP | If it has a command line | Tested with a stand-in agent |

## Two ways to connect

| | Linked folder | By address |
|---|---|---|
| Knows the project, asks, writes notes | Yes | Yes |
| Your own files stay in sync and are shared | Yes | No |
| Builds for teammates on this computer | Yes | No |
| Something to install | The `counterpart` program | Nothing |
| Works from the Claude or ChatGPT apps | No | Yes, once the server has a public https address |

You can use both at once.

| Tested by address | How |
|---|---|
| Kimi, version 1.39 | Really connected with a token: it found all 22 tools. The older program, not the newer Kimi Code |
| Claude Code | Really used: it found the decision, file and production error that mattered for a task, then asked for a fix |
| The official MCP library | Every tool, and the whole sign-in |
| All others | Not yet. The lines follow their documentation |

The server speaks MCP 2026-07-28 and the three versions before it.

## The MCP page

Open **MCP** in the project.

| Tab | For |
|---|---|
| Set up | The lines for your agent, with your project's address filled in |
| Tools | Switch each tool on or off for the whole project, and write one text that every agent reads when it connects |
| Connected | Every agent, what it may do, and fewer tools for just one of them |
| Activity | Which agent used which tool in the last 7 days, and whether it worked. What was asked or answered is not kept |
| Try it | Run a reading tool yourself and see exactly what an agent gets |

Only an admin of the project can change the tools and the text. A tool that is off disappears from the agent's list, and calling it anyway is refused. This also counts for linked folders, for the tools that exist in both. The agent may need to connect again before its list changes.

## Choose who builds for your teammates

The builder is the first installed one of Claude Code, Codex, Gemini CLI, OpenCode, Grok Build, Kimi Code and Devin. Choose another in your linked folder:

```
counterpart agents
counterpart agents use codex
```

The first line shows what is installed and connected, and which one builds. For the server agent, choose on its page in the web app.

The builder gets a clean copy of the project, and may only read and change files there. It gets no Counterpart sign-in. Claude Code gets no terminal and no web access. Codex works in its own sandbox. Grok Build and Kimi Code are started without their tools for commands and the web. Devin may change files, but a command would need a yes that nobody can give.

**Why Antigravity does not build.** Google's terms forbid other software to access the service, and name the suspension of the account as a consequence. Whether starting its own command line counts is not officially answered. So Counterpart gives Antigravity its tools, which is a feature of Antigravity, but never starts it by itself.

## Another builder

Set `agentCommand` in `.counterpart/local.json`, in your linked folder. The command runs in a clean copy of the project and gets the instructions on standard input. It edits files, then prints one line: `{"result": "what I did"}`. To ask the requester something, the result ends with `QUESTION: ...`.

```json
{ "agentCommand": "my-agent --unattended" }
```

Add this field to the file. Leave the other fields as they are. Give the command only the rights it needs.

For the server agent, set `COUNTERPART_AGENT_COMMAND` in the environment where it runs.

## Limits for a build

These are in `.counterpart/local.json` too:

| Field | Default | Meaning |
|---|---|---|
| `maxBudgetUsd` | `3` | Most that one run of the AI may spend, in US dollars. Only Claude Code obeys this |
| `buildMinutes` | `20` | Longest that one run of the AI may take |
| `quietSeconds` | `20` | How long nothing may change before your work is shared |
| `autoShare` | `true` | `false` shares only when you run `counterpart share` |
