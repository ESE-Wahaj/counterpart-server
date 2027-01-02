# The server agent

The server agent is a teammate without a person. It runs Claude Code, Codex, Gemini CLI, OpenCode, Grok Build, Kimi Code or Devin on a computer that is always on. Tell it what to change, and it answers with a tested change.

```mermaid
flowchart LR
  P[You, in the web app] -->|command| C[Counterpart server]
  M[Claude, ChatGPT, Cursor, any agent] -->|MCP| C
  C <-->|both ways| G[GitHub]
  C -->|work| R[Server agent]
  R -->|tested change| C
  G -->|deploys| L[Your running app]
  L -->|errors| C
```

For agents that find out, review or divide work, and need no computer of their own, see [Your own agents](your-agents.md).

## Set up the project's brain

| Step | Where | What |
|---|---|---|
| 1 | Your server | [Run it with Docker](deploy.md), with `SERVER_KEY` set |
| 2 | GitHub page | [Connect a repository](github.md) |
| 3 | Server agent page | Add the agent, make its key, start it, read and allow the project's commands |
| 4 | MCP page | [Connect your own agents](agent-setup.md) |
| 5 | Production page | [Report what is live, and errors](production.md) |

Each step works without the others.

## Start the server agent

1. In the project, open **Server agent**, press **Add the server agent**, then **Make its key**. Copy the key. It is not shown again.
2. Start it on a computer that stays on. It needs no open port.

With Docker, put the key and at least one AI key in `.env`:

```ini
COUNTERPART_RUNNER_KEYS=the-key-you-copied
ANTHROPIC_API_KEY=your-key
```

```
docker compose --profile agent up -d --build
```

Without Docker, on macOS or Linux:

```bash
COUNTERPART_URL=https://your-server COUNTERPART_RUNNER_KEYS=the-key-you-copied counterpart runner
```

Without Docker, in PowerShell:

```powershell
$env:COUNTERPART_URL="https://your-server"; $env:COUNTERPART_RUNNER_KEYS="the-key-you-copied"; counterpart runner
```

3. Back on the page, read the project's commands and press **I have read them, allow**. If they change later, it asks again.

One agent can serve several projects: separate their keys with commas. Without Docker, use a separate user account for it, because it runs the project's code.

| Setting on the page | Default | Range |
|---|---|---|
| Which AI builds | The first one it finds | Claude Code, Codex, Gemini CLI, OpenCode, Grok Build, Kimi Code, Devin. The first four are in our Docker image. Install the others yourself |
| Most it may spend on one build | 3 US dollars | 1 to 100. Claude Code obeys this. For others, the time limit applies |
| Minutes for one build | 20 | 1 to 120 |
| Builds at the same time | 2 | 1 to 6. Each one needs memory |

## Give a command

Type what should change, on the Overview or Server agent page, and press **Build it**. What happens next:

1. The server agent takes a clean copy of the newest code, and starts the AI in it.
2. If the change touches scripts, existing tests or packages, a person reads it before it runs.
3. The project's checks run, then every promise made to a teammate.
4. With GitHub connected you get a pull request with the evidence in it. Without GitHub, everyone receives it as a new version.
5. Merging gives it to everyone, and its example calls become a promise.

If the checks fail, the AI gets the result and tries again, three rounds at most.

| Who gives the command | What it needs |
|---|---|
| A person who may build, signed in | Nothing more. Saying it is the approval |
| An AI, or any token | A person's approval in the web app, unless a [rule](rules.md) allows it |

For work too big for one change, set a [goal](goals.md).

## Watch it work

Open a goal or a request while it is being built. You see each file the agent reads and changes, and what it says, about a second later. **Cancel** stops it. Things that look like keys are hidden. The last steps stay visible until the next build of that request.

Claude Code, Codex and OpenCode report their steps. Other agents show only that they are working.

![Watching the agent work](images/live.jpg)

## Memory that writes itself

Builds leave notes about choices that others must follow. See [Notes that write themselves](notes.md#notes-that-write-themselves).

## The locked box

On Linux with `bubblewrap` installed, the server agent runs your project's own code in a locked box. Inside, that code sees the system's programs and its own copy of the project. It cannot see the AI's sign-in, home folders, other projects or other running programs, and it can write only in its copy. It still has the network. The Server agent page shows whether the box is on.

| `COUNTERPART_BOX` | Does |
|---|---|
| `auto` (default) | Uses the box where it works, and says so where it does not |
| `required` | Refuses to start without it |
| `off` | Never. For projects whose tests need tools from your home folder |

In Docker, `bubblewrap` is in the image, but Docker's default rules usually stop it from working inside a container, and then the page says so. The simplest way to get the box is to run the agent on a Linux server directly, as its own user.
