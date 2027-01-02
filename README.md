<p align="center"><a href="https://counter-part.org"><img src="docs/images/banner.png" alt="Counterpart: build software together, when everyone has an AI agent" width="100%"></a></p>

<h1 align="center">Counterpart</h1>

<p align="center"><b>The shared brain of a software project, for teams who build with AI agents.</b></p>

<p align="center"><a href="https://counter-part.org">Website</a> · <a href="https://docs.counter-part.org">Documentation</a> · <a href="https://counter-part.org/download/">Desktop app</a> · <a href="https://counter-part.org/pricing/">Pricing</a> · <a href="https://github.com/ESE-Wahaj/counterpart-server/discussions">Questions</a></p>

<p align="center"><a href="https://github.com/ESE-Wahaj/counterpart-server/releases/latest"><img src="https://img.shields.io/github/v/release/ESE-Wahaj/counterpart-server?label=version&labelColor=0a0d12&color=ffc94d" alt="Newest version"></a> <a href="https://github.com/ESE-Wahaj/counterpart-server/actions/workflows/check.yml"><img src="https://img.shields.io/github/actions/workflow/status/ESE-Wahaj/counterpart-server/check.yml?label=checks&labelColor=0a0d12" alt="Checks"></a> <a href="LICENSE"><img src="https://img.shields.io/badge/licence-source_available-8fd3ee?labelColor=0a0d12" alt="Source available"></a> <a href="docs/licence.md"><img src="https://img.shields.io/badge/free-for_four_people-ffc94d?labelColor=0a0d12" alt="Free for four people"></a> <a href="https://mcpservers.org/servers/ese-wahaj/counterpart-server"><img src="https://img.shields.io/badge/listed_on-mcpservers.org-8fd3ee?labelColor=0a0d12" alt="Listed on mcpservers.org"></a></p>

This repository is the part you run yourself: the server, the command line program, the agent tools and the documentation.

Everyone on a team has an AI agent now. Each agent knows only its own person's folder. Counterpart joins them: one person's agent asks for something, the other person's agent builds it in a separate copy, both sides test it, and only working code reaches everyone.

| | |
|---|---|
| Keeps every folder on the newest working code | Checks run before anything is shared |
| Asks a teammate's side, with example calls | The calls become a promise: a later change that breaks them is not shared |
| Rules for each person's AI | Allow, ask first or never, with limits by day, folder and time |
| Remembers | Decisions, notes, requests, and the conversations behind each version |
| Works with | Claude Code, Codex, Grok Build, Cursor, Kimi Code, Antigravity, Devin, OpenCode, Gemini CLI, VS Code, and anything that speaks MCP |

<p align="center"><a href="https://youtu.be/_Jo_IWozWsg"><img src="docs/images/film.jpg" alt="Watch: two teammates and their agents build a feature in Counterpart" width="80%"></a><br><sub>Watch it on YouTube, two minutes</sub></p>

| The whole project on one page | The project as a map: every part, its links and its history |
|---|---|
| ![Overview of a project](docs/images/overview.jpg) | ![Map of a project](docs/images/map.jpg) |

## Connect your AI with one address

```
https://counter-part.org/mcp
```

Give this to any app that takes an MCP server. Your browser opens, you press **Allow**, and your AI knows all your projects. For one project only, use the address your browser shows when that project is open.

In Claude Code, `/plugin install counterpart --marketplace ESE-Wahaj/counterpart-server` does the same. Every agent on your computer at once: `npx -y --allow-remote=root https://counter-part.org/counterpart.tgz connect https://counter-part.org`

[Step by step, for each app](https://docs.counter-part.org/connect/)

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
npm install -g --allow-remote=root https://your-server/counterpart.tgz
counterpart setup https://your-server/team/project
```

It signs them in, connects every AI agent on the computer, and keeps the folder in step. **[The complete guide, with a picture of every step](docs/walkthrough.md)**

Only want your AI to know your projects? Connect it once for all of them, without installing a program: [Connect your AI](docs/connect.md). In Claude Code, the plugin does it, and makes Claude look things up by itself:

```
/plugin install counterpart --marketplace ESE-Wahaj/counterpart-server
```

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

Free for four people, with everything in it. A team of up to ten pays $25 once, and the key also works on a server without internet. [Licence and price](docs/licence.md).

This project is **source available**, not open source: you can read, run and change it under the [Business Source License 1.1](LICENSE), but not offer it as a service or build a competing product from it. Each version becomes Apache 2.0 four years after it came out.

The name Counterpart and its logo are not part of the licence. A changed version you give to others needs a name of its own.

## Take part

Counterpart is new, and small contributions change it a lot. You do not need to write code: a clear report of what confused you is just as useful.

| You have | Good first step |
|---|---|
| Ten minutes | Run it, and [tell us where you got stuck](https://github.com/ESE-Wahaj/counterpart-server/discussions) |
| An hour | Pick a [good first issue](https://github.com/ESE-Wahaj/counterpart-server/issues?q=is%3Aissue%20state%3Aopen%20label%3A%22good%20first%20issue%22). Each one names the files to look at |
| An agent we have not tested much | Try it with a small request, and report what happened. [What is tested so far](docs/agents.md#what-works-with-which-agent) |
| An idea | Open an [issue](https://github.com/ESE-Wahaj/counterpart-server/issues/new/choose) before you write much code |

[Contributing](CONTRIBUTING.md) · [Getting help](SUPPORT.md) · [Changes](CHANGELOG.md) · [Known limits](docs/limits.md) · [Code of conduct](CODE_OF_CONDUCT.md) · [Report a security problem](SECURITY.md)

Website: [counter-part.org](https://counter-part.org) · [Blog](https://counter-part.org/blog/) · [YouTube](https://www.youtube.com/channel/UC3u0LrX3ylV36QU02FufYzQ) · [X](https://x.com/Counterpartorg), [LinkedIn](https://www.linkedin.com/company/counterpartorg/)
