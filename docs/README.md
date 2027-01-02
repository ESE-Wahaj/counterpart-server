# What Counterpart is

Counterpart is the shared brain of a software project, for teams who build with AI agents. It keeps everybody's folder on the newest working code, lets one person's agent ask for something from another person's side, and remembers what was decided and why.

You keep your own editor and your own AI agent. Counterpart runs beside them.

## What it does

| You have this problem | Counterpart does this |
|---|---|
| "Is the login done? What does it return?" | Your agent looks in the real shared code. If it is missing, it asks the teammate's side |
| You push, they pull, and it does not fit | Code that passes its checks reaches every folder by itself |
| A change breaks something a teammate uses | Their example calls are tested before every share. A change that breaks one is not shared |
| Every agent starts from zero | Decisions, notes, requests and reasons are in one place that people and agents read |
| A piece of work is too big for one change | You set a goal, the AI plans the parts, you approve, and it builds them |

## The four pieces

```mermaid
flowchart LR
  A[Your folder and your agent] <--> S[Counterpart server]
  B[A teammate's folder and agent] <--> S
  W[Web app] <--> S
  S <--> R[Server agent]
  S <--> G[GitHub]
```

| Piece | What it is | Do you need it? |
|---|---|---|
| Server | Stores the code, the notes and the requests. It never runs your code and never calls an AI | Yes, one for the team |
| Web app | Where people approve, read and watch. The server serves it | Yes, it comes with the server |
| `counterpart` program | Keeps a folder in step, tests, and builds for teammates. Runs on each person's computer | For everyone who writes code |
| Server agent | A teammate without a person. It builds on a computer that is always on | Only for commands, goals and tests of pull requests |

## Words used here

| Word | Means |
|---|---|
| Project | One piece of software and everything known about it |
| Version | One shared change. Versions are numbered 1, 2, 3 |
| Request | "I need this from your side", with example calls |
| Promise | Example calls that worked once and must keep working |
| Check | A command that tests the project, such as `npm test` |
| Linked folder | A folder on your computer that is connected to a project |
| By address | An agent that connects to the server without a linked folder |
| MCP | The standard way for an AI agent to use outside tools |

## Where to go next

| You want to | Read |
|---|---|
| Try it, or join a team | [Quick start](quick-start.md) |
| Know what to do each day | [Daily use](guide.md) |
| Understand what happens when two people edit at once | [Two people at the same time](two-people.md) |
| Connect Claude, Codex, Cursor or another agent, once for all projects | [Connect your AI](connect.md) |
| Connect an agent to one project only | [Set up each agent](agent-setup.md) |
| Run your own server | [With Docker](deploy.md) or [without Docker](without-docker.md) |
| Have a computer of your own test the project | [Test computers](testing.md) |
| Keep test cases, records or any list as a shared table | [Sheets](sheets.md) |
| Look up a command | [Command line](cli.md) |
| Fix a problem | [Troubleshooting](troubleshooting.md) |
