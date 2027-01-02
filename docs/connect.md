# Connect your AI, step by step

You connect your AI once. It then knows all your projects in Counterpart, finds the right one by itself, and sees only what you may see. This takes about two minutes.

The web app shows the same steps under **Connect your AI**, with your server's address filled in. There you also see the moment it works.

On your own server, replace `https://counter-part.org` with its address.

## The short way

Any app that takes an MCP server needs only an address. Your browser opens, you press **Allow**, and it works.

| You want | Give your AI |
|---|---|
| All your projects | `https://counter-part.org/mcp` |
| Only one project | The address your browser shows when that project is open, such as `https://counter-part.org/team/shop`. Any page inside the project works too |

To connect every agent on your computer at once, run this in any terminal. It finds Claude Code, Codex, Gemini and Grok, adds Counterpart to each, and opens your browser to allow it. It needs Node 22.18 or newer. Nothing stays installed, and you can run it again at any time.

```
npx -y --allow-remote=root https://counter-part.org/counterpart.tgz connect https://counter-part.org
```

For one project only, put its address at the end instead.

**Claude Code has a plugin.** It adds the connection, and the habit of looking things up and making requests by itself. In any terminal:

```
claude plugin marketplace add ESE-Wahaj/counterpart-server
claude plugin install counterpart@counterpart
```

Then start Claude Code, type `/mcp`, choose counterpart and sign in. Use the plugin or the address, not both.

**Gemini CLI has an extension.** Install it, start `gemini` and type `/mcp auth counterpart`:

```
gemini extensions install https://github.com/ESE-Wahaj/counterpart-gemini
```

**You are not in the project yet?** The page says so. Press **Ask to join**. The admins of the project see your name and email address on its **People** page, and can invite you.

## Which line fits you

| You use | Go to |
|---|---|
| Claude on the web, on your computer or on your phone | [The Claude app](#the-claude-app) |
| Claude in a company or class, for everybody at once | [Claude for a team](#claude-for-a-team) |
| Claude Code | [Claude Code](#claude-code) |
| Codex, Cursor, Gemini or another | [Other agents](#other-agents) |

## The Claude app

1. Open [claude.ai/customize/connectors](https://claude.ai/customize/connectors) and sign in.
2. Press **Add**, then **Add custom connector**.
3. As the name write `Counterpart`. As the address, use this one:

```
https://counter-part.org/mcp
```

4. Press **Continue**. If it asks for a sign-in method, leave it on **OAuth**. Press **Add**, then **Connect**.
5. Counterpart opens. Leave **All my projects** on, or choose some. Press **Allow**.
6. In a chat, press **+**, then **Connectors**, and see that Counterpart is switched on.

The connector belongs to your Claude account, so it is on your phone and your other computers too. The free plan of Claude allows one custom connector.

## Claude for a team

An owner of the Claude Team or Enterprise plan does the first part, once.

1. Open [claude.ai/admin-settings/connectors](https://claude.ai/admin-settings/connectors).
2. Press **Add**, then **Custom**, then **Web**. As the name write `Counterpart`, and as the address:

```
https://counter-part.org/mcp
```

Then every member does this, once:

1. Open [claude.ai/customize/connectors](https://claude.ai/customize/connectors), find **Counterpart** and press **Connect**.
2. Sign in to Counterpart with the address your team invited, and press **Allow**.

Everybody uses the same address. What each person sees depends on who they are in Counterpart. Somebody who was invited to no project sees nothing.

## Claude Code

```
claude mcp add --transport http --scope user counterpart https://counter-part.org/mcp
claude mcp login counterpart
```

The second line opens the browser, where you sign in. For your own server, use its address instead.

## Other agents

| Agent | Do this once |
|---|---|
| Codex | `codex mcp add counterpart --url https://counter-part.org/mcp` |
| Gemini CLI | `gemini mcp add counterpart https://counter-part.org/mcp --transport http --scope user`, then `/mcp auth counterpart` inside Gemini |
| Grok Build | `grok mcp add --transport http --scope user counterpart https://counter-part.org/mcp`, then `/mcps` inside Grok |
| Devin | `devin mcp add -s user counterpart https://counter-part.org/mcp`, then `devin mcp login counterpart` |
| Cursor, VS Code | Press the button under **Connect your AI** in the web app |
| ChatGPT | Settings, apps or connectors, add a custom one with the address |

For Kimi Code, OpenCode, Antigravity and Windsurf, the web app shows the text and the file it belongs in. [Set up each agent](agent-setup.md) has every line for one project.

## See that it works

Ask your AI:

```
Which of my projects does Counterpart know, and what is happening in them?
```

**Connect your AI** in the web app then says **Working**.

## One yes instead of many

AI apps ask before they use a tool, and they ask once for **each** tool. Counterpart has 45 of them. Say yes to all in one go:

| Your AI | What to do |
|---|---|
| Any, in a linked folder | `counterpart allow` in that folder. `counterpart setup` also asks you this |
| Claude Code, in every folder | `counterpart allow --everywhere` |
| Claude Code, without the program | In `~/.claude/settings.json`, add the three lines below |
| Codex | In `~/.codex/config.toml`, under Counterpart's heading: `default_tools_approval_mode = "approve"` |
| Gemini CLI | In `~/.gemini/settings.json`, inside `counterpart`: `"trust": true` |
| Claude app | Open your connectors, choose Counterpart, set its tools to **Always allow** |
| Claude for a team | An owner does it: the organization's connectors, Counterpart, **Tools**. Members cannot change it |
| VS Code | Run **Chat: Manage Tool Approval** from the command list |
| OpenCode | Nothing. It does not ask unless your settings say so |
| Others | When it asks, choose the answer that allows the whole server |

```json
{
  "permissions": {
    "allow": ["mcp__counterpart__*", "mcp__plugin_counterpart_counterpart__*", "mcp__claude_ai_Counterpart__*"]
  }
}
```

Three lines, because Claude Code gives the same tools another name when they come from a plugin or from the Claude app. A yes for one name does not count for the others.

This is only for Counterpart's own tools. Your AI still asks before it runs commands or changes your files. Requests, commands and decisions still wait for a person in Counterpart. An AI cannot run `counterpart allow` for itself. To undo it: `counterpart allow --off`.

## It uses Counterpart by itself

You do not have to mention Counterpart. In a folder with Git, the agent asks Counterpart whether it knows the folder's repository. For that, [connect the project with GitHub](github.md), or name the project once. If it is one of yours, the agent looks up what the team decided before it changes anything, says what it works on, and writes down what others should know. If it is not, it leaves Counterpart alone.

If your agent still waits to be asked, copy the text under **Let it use Counterpart by itself** into its own instructions. In Claude these are your personal preferences. The owner of an organization can set them for everybody.

## First steps for each member

When somebody joins a project, **First steps** opens. Each step ticks itself off when it really happened.

| Step | Done when |
|---|---|
| Say what you work on | It is written down |
| Connect your AI | A connection opens this project |
| See it work | Your AI used Counterpart in this project |
| Link your project folder | A folder is linked. This one is optional |
| Leave something for the others | You wrote a note, asked for something or shared a version |
| Invite your team | Only for admins: somebody joined or was invited |

Admins see below it who is ready and who is not, and can send a person the way to these steps by email, once a day at most.

## One connection or one for each project

| | One for all projects | For one project |
|---|---|---|
| Address | `/mcp` | `/mcp/team/project` |
| Best for | You, on your own computer and in the Claude app | A server, a test computer, or an AI that must not see anything else |
| Set up under | **Connect your AI** | The project, **MCP**, **Only this project** |

You can have both. In a folder with a connection of its own, the agent uses that one.

Under **Connect your AI**, press **Projects** next to a connection to choose what it opens, or **End** to stop it at once.

## What stays safe

- The connection can do no more than you, and never approve anything, manage people or open secrets.
- It checks your role on every call. If you leave a project, it closes there at once.
- An admin sees the connections that open the project, can take tools away or end them there, and can allow only connections made for this project: **MCP**, **Tools**, **Connections for all projects**.
- It ends after the time you chose, or after 30 days without use.

## When something is wrong

| You see | Do this |
|---|---|
| `No project here matches ...` | Ask for the list of projects. If one is missing, press **Projects** next to the connection, or ask an admin whether such connections are allowed there |
| `Say which project` | Name the project, or connect it with GitHub so the folder is recognised |
| `This connection does not reach that project` | The same: add it under **Projects** |
| It asks for a sign-in again | The connection ended. In Claude Code: `/mcp`. In the Claude app: **Connect** |
| The Claude app cannot connect to your own server | It needs a public `https` address on port 443. An address that only works inside your own network, or on your computer, does not work there |
| Codex says `url is not supported for stdio` | Install the program again, as under **Link your project folder**, then run `counterpart agents connect codex` in the folder |
