# Set up each agent

These lines connect an agent to **one project**. Most people connect once for all their projects instead: see [Connect your AI](connect.md).

Find your agent and copy its lines. In every line, replace `https://your-server/mcp/team/project` with the address of your project. The **MCP** page in the web app shows the same lines with the address already filled in.

## The two ways, for every agent

**By address.** Nothing to install. The agent opens your browser once, you see its name, choose what it may do, and allow it. You can end it at any time on the MCP page.

**In a linked folder.** Your files also stay in step with the team. Do this once in your project folder:

```
npm install -g --allow-remote=root https://your-server/counterpart.tgz
counterpart setup https://your-server/team/project
```

It signs you in through your browser, connects the folder and its agents, shows the commands the project runs, and starts. It connects Claude Code, Codex, Gemini CLI, OpenCode, Grok Build, Kimi Code and Devin if they are installed. It connects Cursor, VS Code and Antigravity if the folder has a `.cursor`, `.vscode` or `.agents` folder. If you installed an agent later, connect it with `counterpart agents connect` and its name. Restart the agent afterwards.

## Use a token instead of the browser

For servers and agents that cannot open a browser. Make a token on the MCP page under **Set up**, **With a token**. It ends after 90 days. Put it in the environment, never in a file that is shared.

On macOS or Linux:

```bash
export COUNTERPART_TOKEN="paste the token here"
```

On Windows, in PowerShell:

```powershell
$env:COUNTERPART_TOKEN="paste the token here"
```

Both count only for the terminal window you type them in. Start your agent from the same window.

## Claude Code

By address. Run this in your project folder:

```
claude mcp add --transport http counterpart https://your-server/mcp/team/project
```

Then start Claude Code, type this, choose **counterpart** and sign in:

```
/mcp
```

With a token, on macOS or Linux:

```bash
claude mcp add --transport http counterpart https://your-server/mcp/team/project --header "Authorization: Bearer $COUNTERPART_TOKEN"
```

With a token, in PowerShell:

```powershell
claude mcp add --transport http counterpart https://your-server/mcp/team/project --header "Authorization: Bearer $env:COUNTERPART_TOKEN"
```

In a linked folder:

```
counterpart agents connect claude
```

This writes `.mcp.json`, and hooks in `.claude/settings.local.json` that tell Counterpart when Claude is working. Check with `claude mcp list`.

## Codex

By address:

```
codex mcp add counterpart-project --url https://your-server/mcp/team/project
codex mcp login counterpart-project
```

The second line opens your browser, where you allow it. On a computer without a browser, add `--no-browser`, open the address elsewhere, and paste back the one you land on.

With a token:

```
codex mcp add counterpart --url https://your-server/mcp/team/project --bearer-token-env-var COUNTERPART_TOKEN
```

Codex keeps only the name `COUNTERPART_TOKEN` in its settings, never the token. So the value must be set in every window where you start Codex. If it is not, Codex starts without Counterpart.

In a linked folder:

```
counterpart agents connect codex
```

This writes `.codex/config.toml` in the project. Codex reads that file only in a folder you trust, and asks you the first time.

**Check it.** `codex mcp list` shows `counterpart` as enabled. In Codex, `/mcp` shows its tools. Then ask it: "What did our team decide?"

**Make it a habit.** Codex reads `AGENTS.md` in your project. One line there is enough: "Before you plan or change anything, call get_context from Counterpart. Save decisions with write_note."

**Without anybody there**, `codex exec "..."` uses the tools of Counterpart without asking. If you want Codex to ask before it changes something, put `default_tools_approval_mode = "writes"` under `[mcp_servers.counterpart]` in `~/.codex/config.toml`. For a computer that tests by itself, use the key of a [test computer](testing.md) and not your own token.

## Grok Build

By address:

```
grok mcp add --transport http counterpart https://your-server/mcp/team/project
```

Then start Grok, type this, and press `i` on **counterpart** to sign in:

```
/mcps
```

With a token. Keep the single quotes: Grok then reads the token from the environment, and it is not written down.

```bash
grok mcp add --transport http counterpart https://your-server/mcp/team/project --header 'Authorization: Bearer ${COUNTERPART_TOKEN}'
```

In a linked folder:

```
counterpart agents connect grok
```

Check with `grok mcp doctor counterpart`.

## Cursor

By address. Put this in `.cursor/mcp.json` in your project, then sign in from Cursor's MCP settings:

```json
{
  "mcpServers": {
    "counterpart": {
      "url": "https://your-server/mcp/team/project"
    }
  }
}
```

With a token:

```json
{
  "mcpServers": {
    "counterpart": {
      "url": "https://your-server/mcp/team/project",
      "headers": {
        "Authorization": "Bearer ${env:COUNTERPART_TOKEN}"
      }
    }
  }
}
```

In a linked folder:

```
counterpart agents connect cursor
```

Check in Cursor's settings, under MCP. The MCP page also has a button, **Add to Cursor**.

## Kimi Code

By address. Put this in `.kimi-code/mcp.json` in your project:

```json
{
  "mcpServers": {
    "counterpart": {
      "url": "https://your-server/mcp/team/project"
    }
  }
}
```

Then start Kimi Code and sign in:

```
/mcp-config login counterpart
```

With a token, in the same file:

```json
{
  "mcpServers": {
    "counterpart": {
      "url": "https://your-server/mcp/team/project",
      "bearerTokenEnvVar": "COUNTERPART_TOKEN"
    }
  }
}
```

In a linked folder:

```
counterpart agents connect kimi
```

Check with `/mcp` in Kimi Code.

> [!NOTE]
> There is an older Kimi command line too. If `kimi --version` starts with 1, run `kimi mcp add --transport http --auth oauth counterpart https://your-server/mcp/team/project`, then `kimi mcp auth counterpart`. Check with `kimi mcp test counterpart`.

## Gemini CLI

By address:

```
gemini mcp add counterpart https://your-server/mcp/team/project --transport http
```

Then start Gemini and type:

```
/mcp auth counterpart
```

With a token, on macOS or Linux:

```bash
gemini mcp add counterpart https://your-server/mcp/team/project --transport http --header "Authorization: Bearer $COUNTERPART_TOKEN"
```

With a token, in PowerShell:

```powershell
gemini mcp add counterpart https://your-server/mcp/team/project --transport http --header "Authorization: Bearer $env:COUNTERPART_TOKEN"
```

In a linked folder:

```
counterpart agents connect gemini
```

This writes `.gemini/settings.json`. Check with `gemini mcp list`.

## Devin

**The command line.** In your project folder:

```
devin mcp add counterpart https://your-server/mcp/team/project
devin mcp login counterpart
```

With a token, put this in `.devin/mcp_config.local.json`. That file is for this computer only and stays out of Git, so the token may stand in it:

```json
{
  "mcpServers": {
    "counterpart": {
      "url": "https://your-server/mcp/team/project",
      "headers": {
        "Authorization": "Bearer paste the token here"
      }
    }
  }
}
```

In a linked folder:

```
counterpart agents connect devin
```

Check with `devin mcp list`.

**Devin on the web.** Your server needs a public https address.

1. Open **Customize**, then **MCPs**.
2. Press **+**, then **New MCP**.
3. Choose **HTTP** and give the address of your project.
4. Save, then press **Connect** and sign in.

## VS Code

For Copilot in VS Code. By address, put this in `.vscode/mcp.json`:

```json
{
  "servers": {
    "counterpart": {
      "type": "http",
      "url": "https://your-server/mcp/team/project"
    }
  }
}
```

With a token. VS Code asks for it once and keeps it safe:

```json
{
  "inputs": [
    {
      "type": "promptString",
      "id": "counterpart",
      "description": "Counterpart token",
      "password": true
    }
  ],
  "servers": {
    "counterpart": {
      "type": "http",
      "url": "https://your-server/mcp/team/project",
      "headers": {
        "Authorization": "Bearer ${input:counterpart}"
      }
    }
  }
}
```

In a linked folder:

```
counterpart agents connect vscode
```

Check in the MCP servers list in VS Code. The MCP page also has a button, **Add to VS Code**.

## OpenCode

By address. Put this in `opencode.json`:

```json
{
  "$schema": "https://opencode.ai/config.json",
  "mcp": {
    "counterpart": {
      "type": "remote",
      "url": "https://your-server/mcp/team/project",
      "enabled": true
    }
  }
}
```

Then sign in:

```
opencode mcp auth counterpart
```

With a token:

```json
{
  "$schema": "https://opencode.ai/config.json",
  "mcp": {
    "counterpart": {
      "type": "remote",
      "url": "https://your-server/mcp/team/project",
      "enabled": true,
      "oauth": false,
      "headers": {
        "Authorization": "Bearer {env:COUNTERPART_TOKEN}"
      }
    }
  }
}
```

In a linked folder:

```
counterpart agents connect opencode
```

Check with `opencode mcp list`.

## Windsurf

By address. Put this in `~/.codeium/windsurf/mcp_config.json`, then press refresh in its MCP panel:

```json
{
  "mcpServers": {
    "counterpart": {
      "serverUrl": "https://your-server/mcp/team/project"
    }
  }
}
```

With a token:

```json
{
  "mcpServers": {
    "counterpart": {
      "serverUrl": "https://your-server/mcp/team/project",
      "headers": {
        "Authorization": "Bearer ${env:COUNTERPART_TOKEN}"
      }
    }
  }
}
```

`~` is your home folder. On Windows that is `C:\Users\your-name`.

## Antigravity

> [!NOTE]
> We have not tested Antigravity. These lines follow its documentation.

By address. Put this in `.agents/mcp_config.json` in your project, or in `~/.gemini/config/mcp_config.json` for all your projects:

```json
{
  "mcpServers": {
    "counterpart": {
      "serverUrl": "https://your-server/mcp/team/project"
    }
  }
}
```

With a token:

```json
{
  "mcpServers": {
    "counterpart": {
      "serverUrl": "https://your-server/mcp/team/project",
      "headers": {
        "Authorization": "Bearer paste-the-token-here"
      }
    }
  }
}
```

> [!WARNING]
> Put a token only in the file in your home folder. `.agents/mcp_config.json` belongs to the project's files, so Git could take it along. Counterpart refuses to share a file with one of its tokens in it, and then your other work waits too.

Antigravity reads `AGENTS.md`. To make it use the tools without being told, add this to that file:

```markdown
Use the counterpart tools. Call project_brief when you start, and get_context before you plan a change.
```

Counterpart cannot start Antigravity as a builder. To keep your files in step while you use it, run `counterpart start` in the same folder. It works on files, whichever editor changes them.

## Claude and ChatGPT apps

In the app's settings, add a custom connector with this address, then sign in:

```
https://your-server/mcp/team/project
```

The server needs a public https address. These apps sign in through your browser. They do not take a token.

## Any other agent

An agent that speaks MCP over HTTP needs only the address:

```
https://your-server/mcp/team/project
```

If it cannot open a browser, it sends the token with every call:

```http
Authorization: Bearer <your token>
```

An agent that starts local MCP servers can use the linked folder. The command is `counterpart`, and the arguments are `mcp` and the folder:

```json
{
  "command": "counterpart",
  "args": ["mcp", "/home/you/shop"]
}
```

## See that it works

Ask your agent:

```
Use counterpart to tell me what is happening in this project.
```

An agent connected by address appears on the MCP page under **Connected** and **Activity**. A linked folder appears under **Connected**. If nothing happens, see [Troubleshooting](troubleshooting.md#agents).
