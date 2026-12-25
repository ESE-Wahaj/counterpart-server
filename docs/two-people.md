# Two people at the same time

Ali uses Claude Code. Sara uses Codex. Both change the same project at the same moment. This page says exactly what happens.

It makes no difference which agents they use. Agents change files. Counterpart compares files, tests them, and carries them between the folders.

## The short answer

| What they do | What happens | Who has to act |
|---|---|---|
| Change different files | Both changes reach both folders | Nobody |
| Change the same file, in different places | Merged, line by line | Nobody |
| Change the same lines | The first one to share goes ahead. The second one is told, and nothing in their folder changes until they decide | The second person |
| Both make exactly the same change | Counts as no difference | Nobody |
| Their changes fit as text but not as a program | The second one's checks fail on the combined code, so it is not shared | The second person |
| One needs something the other has not built | A [request](asking.md) | The person who is asked approves it |
| One breaks something the other uses | A [promise](promises.md) stops it | The person who broke it |

## How one change travels

```mermaid
sequenceDiagram
  participant A as Ali's folder
  participant S as Server
  participant B as Sara's folder
  Note over A: Nothing changed for 20 seconds
  A->>S: What is new?
  S->>A: Newest version, merged into the folder
  A->>A: Checks and all promises
  A->>S: Share, built on version 41
  Note over S: Accepts it only if 41 is still the newest
  S-->>B: Version 42 is there
  B->>S: Get it
  Note over B: Merged with Sara's own edits
```

Two rules make this safe:

1. **You can only share on top of the newest version.** The server refuses anything else, so nobody can overwrite somebody's work by accident.
2. **What was tested is what is shared.** If a file changes while the checks run, the checks run again.

## Different files

Ali changes `api/login.js`. Sara changes `web/cart.js`.

| Step | Ali's folder | Sara's folder |
|---|---|---|
| Ali's checks pass first | Shares version 42 | Receives `api/login.js`. `web/cart.js` stays as Sara left it |
| Sara's checks pass | Receives `web/cart.js` | Shares version 43, tested together with Ali's change |

If both try to share in the same second, one is first. The other gets the new version, **tests again with it**, and then shares. When this happens, the server hands out turns, so that a person with slow tests is not overtaken again and again.

## The same file, different places

Counterpart uses Git's own three-way merge: your file, your teammate's file, and the version you both started from.

- There must be at least one unchanged line between the two changes. Changes on lines directly next to each other count as the same place.
- Your line endings (Windows or Linux) are kept. A difference in line endings alone is not a change.
- The terminal says how many files were merged with your edits.

## The same lines

Ali and Sara both change line 12 of `api/price.js`. Ali shares first. On Sara's side:

- **Nothing in her folder changes.** Not that file, and no other file of the new version either.
- She sees: `Needs you: api/price.js changed here and by a teammate. Run: counterpart pull --markers`
- Until she settles it, her folder receives no newer versions, and her work is not shared. The rest of the team goes on.

To settle it:

```
counterpart pull --markers
```

This writes both versions into the file:

```
<<<<<<< yours
return price * 0.9
=======
return Math.round(price * 0.95)
>>>>>>> teammate
```

Keep what is right, delete the three marker lines, and save. Or tell your agent: "Settle the conflict markers in api/price.js. Both changes must keep working." After 20 quiet seconds it is tested and shared. A file that still has markers is never shared.

| Special case | What happens with `--markers` |
|---|---|
| A picture or another file that is not text | Your file stays. Your teammate's is put beside it, as `logo.teammate.png`. Keep the right one as `logo.png` and delete the other. Nothing is shared before that |
| You changed a file, your teammate deleted it | Your file stays, and is shared again with your next version |
| You deleted a file, your teammate changed it | Their file comes back |

Did it go wrong? `counterpart undo` puts the files back as they were before the sync.

## It merges, but does not work together

Ali renames the function `total` to `sum` in one file. Sara adds a new call to `total` in another. No line clashes.

Sara's folder receives Ali's change first. Then her checks run on the **combined** code, and they fail. Her change is not shared, and she sees which check failed. She or her agent corrects the call, and the checks run again.

> [!WARNING]
> This only works as well as your checks. With no `checks` in [counterpart.json](counterpart-json.md), nothing is tested, and such a mistake does reach the team.

## Half-finished work

Your agent often changes five files, and the project works only after the fifth. Counterpart waits for the end of a piece of work.

| How it knows | Works with |
|---|---|
| The agent says when it starts and stops, through hooks that `counterpart link` sets up | Claude Code |
| The agent calls the tools `start_work` and `finish_work`. Its instructions tell it to | Every agent in a linked folder |
| Nothing changed for 20 seconds | Everything, also editing by hand |

If an agent crashes and never says that it finished, sharing goes on after 15 minutes without an edit.

Agents that are connected only [by address](agents.md#two-ways-to-connect) have no folder, so none of this applies to them.

## Seeing each other early

When an agent calls `start_work` with the files it is going to change, the server answers:

| Answer | Means |
|---|---|
| `same` | A teammate is editing, or has announced, one of these files |
| `nearby` | A teammate is in a file that uses one of these files, or is used by it |
| Nobody else is working on these files | Go ahead |

The agent is told to say so to you and to stay away from those places. It is a warning, not a lock. Nobody is ever blocked from editing a file.

In the web app, **Overview** and the **Map** show who is editing what right now.

## One needs what the other has not built

Sara's app needs `POST /login`. Ali has not built it.

1. Sara's agent calls `find_in_project`. It searches the real shared code, and the open requests. Nothing fits.
2. It calls `ask_teammate` with the exact calls Sara will make.
3. Ali approves. Or a [rule](rules.md) already allows it.
4. Ali's AI builds it on Ali's computer, in a separate copy. Ali's own unfinished files are not in that copy and are not touched.
5. If the project moved on meanwhile, the newest version is merged into the copy, and tested again.
6. Sara's computer tests the result too, on the newest version. Only then does everybody receive it.

Sara does not have to wait. A stand-in gives the agreed answers until the real thing arrives:

```
counterpart standin --port 4800 --to http://127.0.0.1:3000
```

See [Asking](asking.md#while-you-wait).

## A change breaks a promise

Later, Ali's agent changes the answer of `POST /login`. Sara's app depends on it.

1. Before sharing, Ali's computer starts the project and makes Sara's calls.
2. One gives the wrong answer. Ali sees: `This breaks "Log in with email", which Sara relies on (request #12).`
3. The change stays in Ali's folder. Nobody else receives it. Ali still receives everyone else's work.

| Ali can | How |
|---|---|
| Keep the old behaviour | Correct the code. It is tested again by itself |
| Agree on a change | **Promises**, **Ask to change it**. Sara presses **Let go** when her side is ready |
| Wait for somebody who is away | After a week without a sign of the person, anyone who may build can release it |

If a new promise is made while Ali's checks are running, the server refuses the version, and it is tested again with the new promise.

## Other things that can happen

| Situation | What happens |
|---|---|
| You are offline | Work on. When you are back, you get everything that is new, merged with your edits |
| You switch to another Git branch | Syncing stops, so one branch never spills into another. `counterpart resume` follows the new branch |
| A Git merge or rebase is in progress | Syncing waits until it is finished |
| You delete more than 10 files, and more than 30% of the project | Nothing is shared until you run `counterpart share --allow-deletes` |
| Two people edit one note | The second to save is told to reload it first. Nothing is overwritten |
| Someone pushes to GitHub at the same time | The same line-by-line merge. If the same lines clash, a person picks on the [GitHub page](github.md) |
| Five people share at once | They take turns. An automatic test covers this with five folders on one computer |

A run with two people on two separate computers has not been done yet.
