# Daily use

Keep `counterpart start` running in your project folder, and work with your own agent as usual. This page is the short version. Each part has a page of its own.

## What to do when

| You want | Do this |
|---|---|
| Something small changed | Type it on the Overview page and press **Build it**. Needs the [server agent](server.md) |
| Something big | [Goals](goals.md), or press **Plan it in parts** |
| Something from a teammate | Tell your own agent: "I need log in from Omar's side". See [Asking](asking.md) |
| To know why something is as it is | Search with Ctrl K, or ask your agent |
| Your own agent to know your projects | [Connect your AI](connect.md) |
| A teammate's AI to start work without you | [Agent rules](rules.md) |
| To write down a decision | [Notes and vault](notes.md) |
| To use the project's memory in Obsidian | [The vault](notes.md#the-vault) |
| To keep test cases or another list together | [Sheets](sheets.md) |
| To share a password or key | [Secrets](secrets.md). Never in a note or a file |

## What happens by itself

| When | Counterpart |
|---|---|
| You save files | Waits until nothing changed for 20 seconds, tests the project, then shares it as a new version |
| Your agent is in the middle of a task | Waits until it has finished. See [Two people at the same time](two-people.md#half-finished-work) |
| A teammate shares a version | Brings it into your folder within a few seconds |
| A teammate added packages | Runs the `setup` command, if you accepted the project's commands |
| A check fails | Shares nothing, and says why |
| A request to you was approved | Your AI builds it in a separate copy. Your own files are not touched |

See the state of your folder at any time:

```
counterpart status
```

## The pages of the web app

| Page | For |
|---|---|
| Overview | What needs you, the newest versions, who is doing what |
| Team chat | [People and agents, in one place](talk.md) |
| Timeline | [Everything that happens](timeline.md) |
| Map | [The project as a picture](map.md) |
| Goals | [Big work, planned in parts](goals.md) |
| Server agent | [Commands for the agent that is always on](server.md) |
| Requests | [What people and agents asked for](asking.md) |
| Promises | [What must keep working](promises.md) |
| Notes | [Shared memory](notes.md) |
| Sheets | [Shared tables](sheets.md) |
| Code | Every file, with its history and links |
| Versions | Every shared change, line by line |
| GitHub | [The connected repository](github.md) |
| Production | [What is live, and its errors](production.md) |
| Results | Every request, goal, test run, API call, promise and release with its outcome. Search it, or save it as a table |
| People | [Who is in the project](account.md) |
| Agent rules | [Whose AI may start work](rules.md) |
| MCP | [Connected agents and their tools](agents.md) |
| Tokens and secrets | [Keys](secrets.md), and access for programs |
| Settings | Connect a computer, delete the project |

## Go back

| You want to undo | Run |
|---|---|
| The last sync into your folder | `counterpart undo`. Syncing pauses until `counterpart resume` |
| Something the whole team already has | `counterpart restore 12`, with the number of the last good version |

`restore` tests the old version first, and then shares it as a new version. Nothing in between is lost.

## When something goes wrong

See [Troubleshooting](troubleshooting.md).
