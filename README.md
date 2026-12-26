# Counterpart

**The shared brain of a software project, for teams who build with AI agents.** This is the part you run yourself: the server, the command line program, the agent tools and the documentation.

Everyone on a team has an AI agent now. Each agent knows only its own person's folder. Counterpart joins them: one person's agent asks for something, the other person's agent builds it in a separate copy, both sides test it, and only working code reaches everyone.

| | |
|---|---|
| Keeps every folder on the newest working code | Checks run before anything is shared |
| Asks a teammate's side, with example calls | The calls become a promise: a later change that breaks them is not shared |
| Rules for each person's AI | Allow, ask first or never, with limits by day, folder and time |
| Remembers | Decisions, notes, requests, and the conversations behind each version |
| Works with | Claude Code, Codex, Grok Build, Cursor, Kimi Code, Antigravity, Devin, OpenCode, Gemini CLI, VS Code, and anything that speaks MCP |

## Start in five minutes

You need Docker, a domain that points to the computer, and ports 80 and 443.

```
git clone https://github.com/ESE-Wahaj/counterpart-server
cd counterpart-server
cp .env.example .env
docker compose up -d --build
```

Fill in `DOMAIN`, `DATABASE_PASSWORD` and `SERVER_KEY` in `.env` first. Then open your domain and make the first account: it is the admin of the server. Without a domain, or without Docker: [run it without Docker](docs/without-docker.md).

Then make a project in your browser. Each developer runs this in their project folder:

```
npm install -g https://your-server/counterpart.tgz
counterpart setup https://your-server/team/project
```

It signs them in, connects every AI agent on the computer, and keeps the folder in step. **[The complete guide, with a picture of every step](docs/walkthrough.md)**

Only want to try it? [The desktop app](docs/desktop.md) for Windows, macOS and Linux has the server and the database inside. One line installs it and checks the file first: `irm https://counter-part.org/install.ps1 | iex` in PowerShell, or `curl -fsSL https://counter-part.org/install.sh | sh` on macOS and Linux.

## How it fits together

```mermaid
flowchart LR
  subgraph You["Your computer"]
    A[Your agent] <--> F[Your folder] <--> C[counterpart]
  end
  subgraph Mate["A teammate's computer"]
    C2[counterpart] <--> F2[Their folder] <--> A2[Their agent]
  end
  C <-->|HTTPS| S[(Server and PostgreSQL)]
  C2 <-->|HTTPS| S
  B[Browser] <--> S
  S <--> G[GitHub, if you want]
```

The server stores code, notes and requests. It never runs your code and never calls an AI. [Architecture, with every part explained](docs/architecture.md).

## What is in here

| Folder | What | Language |
|---|---|---|
| `server/` | The server and its database changes | Rust, axum, sqlx |
| `src/` | Command line, sync, builders, agent tools | TypeScript, Node |
| `shared/` | Rules that both sides follow | JSON |
| `docs/` | The documentation, also served at `/docs` | Markdown |
| `test/` | Tests against a real server and database | TypeScript |
| `deploy/` | Docker files | |

The web interface comes ready to use with each release. Its source is not in this repository.

## Licence

Free for two people, with everything in it. A team of up to ten pays $25 once, and the key also works on a server without internet. [Licence and price](docs/licence.md).

This project is **source available**, not open source: you can read, run and change it under the [Business Source License 1.1](LICENSE), but not offer it as a service or build a competing product from it. Each version becomes Apache 2.0 four years after it came out.

The name Counterpart and its logo are not part of the licence. A changed version you give to others needs a name of its own.

## Take part

[Contributing](CONTRIBUTING.md) · [Report a security problem](SECURITY.md) · [Questions and ideas](https://github.com/ESE-Wahaj/counterpart-server/discussions)
