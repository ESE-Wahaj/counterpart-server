# Architecture

How the parts fit together. Ali and Sara have the same three things on their computers; only the first one is drawn in full.

```mermaid
flowchart TB
  A1[Ali's own agent] -->|MCP tools| D1[Counterpart on Ali's computer]
  D1 <--> F1[Ali's project folder]
  D1 --> B1[Builder in a clean copy]
  D1 <--> P[HTTPS proxy]
  D2[Counterpart on Sara's computer] <--> P
  W[Web app] --> P
  P --> S1[Server, copy 1] & S2[Server, copy 2]
  S1 & S2 <--> DB[(PostgreSQL)]
```

| Part | Built with | Job |
|---|---|---|
| `server/` | Rust: axum, tokio, sqlx | Accounts, access, versions, requests, notes, search, map, live updates |
| Database | PostgreSQL | All lasting data, and passing live updates between servers |
| `app/` | React 19, TypeScript, Vite, WebGL 2 | Approvals, reading builds, notes, code, the map |
| `src/` | TypeScript on Node | Sync, checks, builds, command line, agent tools |
| `shared/` | JSON | Path and key rules, tested against both the server and the computers |

**Why this split?** The server handles many people at once and must never crash on odd input, which suits Rust. Work on each computer is mostly starting agents and Git, where Node is quick to change and needs no build step.

**The server never runs project code and never calls an AI.** Both happen on the team's own computers, or in the server agent, which is a separate program with its own key. That keeps it cheap to run for many people and limits what a break-in could do.

## Life of a request

```mermaid
sequenceDiagram
  participant S as Sara's computer
  participant H as Server
  participant A as Ali's computer
  S->>H: Need and example calls
  H-->>A: Waits for approval
  Note over A: Ali approves in the web app
  A->>A: AI builds in a clean copy
  A->>H: Draft (nobody else receives it)
  opt It changes scripts, tests or packages
    Note over A: Ali reads the changes first
  end
  A->>A: Checks, example calls, all promises
  A->>H: Works here
  H-->>S: Check it
  S->>S: Same checks, on the newest version
  S->>H: Share it as a version
  H-->>S: Everyone receives it
  Note over H: The example calls become a promise
```

The builder cannot sign off their own work: only the requester's computer can turn a draft into a version. The one exception is a request you build with your own AI, which one computer checks.

## Search by meaning

`server/src/meaning.rs` turns each passage of a text into 256 small numbers, without a trained model and without a download. Four things go into them:

| Part | Finds |
|---|---|
| The word, by a fixed code of its own | The same word |
| Its letters, three at a time | Other forms and typing mistakes |
| A list of ideas of our own, such as deploy, release, ship | Other words for the same thing |
| Words that often stand near it in this project | The team's own language |

A question goes the same way. Passages whose numbers point in a similar direction come first, together with an ordinary word search (BM25), the title, and how much of the question is covered. Below a fixed value the answer is "nothing found", so an agent is not given something that only looks right.

The numbers are kept in memory for each project, and made again when something changed. On a laptop, 5,000 notes of 250 words take 0.6 seconds to prepare and 1.2 MB for the numbers, and one question takes 2 milliseconds. PostgreSQL needs no extension, and nothing leaves the server.

We wrote 72 questions about our own documentation before we wrote the search. Half were used to adjust it, the other half only to measure:

| | Right page first | Among the first five |
|---|---|---|
| Before, by words and synonyms | 22% | 47% |
| Now | 72% | 81% |

Repeat it: `cargo test --manifest-path server/Cargo.toml meaning -- --nocapture`. Be open about it: the questions, the list of ideas and the search come from the same author, and a trained language model knows many more words. It would need a download of hundreds of megabytes, or sending the team's notes to somebody.

## Rules

When a request arrives, `server/src/rules.rs` decides whether it waits. It takes the project's rule for the asker and the builder's own rule for the asker, falls back to "everyone else", and lets the stricter one win: never, then ask, then allow. Without a rule the answer is ask.

- The decision and the daily count happen in the transaction that creates the request, with the project's row locked.
- When a draft arrives, the server itself compares the changed files with the allowed folders and adds what has to be read.
- The history says that a rule approved it, and who set that rule.

## Sync

- A **version** stores only what changed. File contents are stored once per project by fingerprint, compressed.
- Sharing must start from the newest version, so nobody can overwrite anybody. Turns are handed out so that several people sharing at once do not make each other test again and again.
- Edits to different parts of a file are merged with Git's own merge. When the same lines clash, nothing in the folder changes until a person decides.
- Every sync first saves what it replaces, so it can be undone. Unusually large deletions stop and ask.
- Switching Git branch pauses sync, so one branch never spills into another.
- While an agent is in the middle of a task, its half-finished work is held back.

## GitHub

The server remembers the last state both sides agreed on, file by file. Comparing GitHub and Counterpart with that state shows who changed what: one side only is copied over, both sides are merged line by line, and overlapping lines wait for a person. The remembered state moves only after the other side has really accepted the change, so an interruption at any point is safe to repeat.

A command's pull request is one commit on top of the branch. When it is merged, the request is finished and its example calls become a promise. When it is closed, the request ends as "did not work".

A project is synced by one server at a time. It says so in the database every 15 seconds, so another server can take over within a minute if it stops.

## Server agent

It is a member of the project with the role "build", and the same program that runs on a person's computer, without a person's folder. That is why commands get the same clean copy, reading step, checks and promises as everything else. It asks the server for work, so it needs no open port. It works on several requests at once, each in its own copy. Two that finish together cannot overwrite each other, because sharing always starts from the newest version.

## Goals

A goal holds a plan, and each approved part is an ordinary request with a list of requests it waits for. A part may only wait for earlier parts, so a plan can never go in circles. When a request ends, the same transaction frees the parts that waited only for it. That is all the scheduling there is, so nothing is lost when a server restarts. The server never calls an AI: the server agent claims the goal, plans in a clean copy with tools that can only read, and hands back data that is checked before it is stored.

The steps of the live view are kept in one row per build, in a table PostgreSQL may lose in a crash.

## Notes that may be out of date

Each note remembers the version at which someone last wrote or confirmed it. If a later version changed a file it links to, it is marked. Changes its author made within an hour do not count. This says "look again", not "this is wrong".

## Context for a task

`get_context` ranks notes, code, earlier requests and errors by how well they match the task (the same words, and a list of common other words for them, without an AI), adds the files connected to the hits, and stops at a size an agent can read at once.

## Promises

Every active promise is tested in its own copy of the project before anything is shared. The server refuses a version whose sender did not report every active promise as checked, including ones made in the meantime. Only the person relying on a promise can let it go, unless they left or have been away for a week.

## Live updates

A change writes to PostgreSQL and announces "project X: requests changed" in the same transaction. Each server passes that on to its connected browsers and computers, which then load what they need. Announcements carry no content, so a missed one costs nothing: after a reconnect everything is loaded again.

## The map

The server finds imports, routes and exported names in 13 languages by pattern. The browser lays the graph out in a background thread and draws it with WebGL. The view keeps every star in place when new ones arrive, and draws nothing while nothing moves.

## Limits

- Routes written in unusual ways appear only after a promise has proven them.
- Example calls test HTTP only. Other work relies on the project's own checks.
- Each active promise starts the app once per share. Twenty of them make sharing noticeably slower.
- Two database migrations with the same number are not noticed.
- Files over 5 MB are not synced. History from before GitHub was connected is not brought in; the files are.

## The galaxy

It is on the sign-in page, behind the map and on the website, from one file: `app/src/galaxy.ts`.

| Question | Answer |
|---|---|
| Is it a video or a picture? | Neither. The graphics card draws about 75,000 points for each frame, on the sign-in page |
| Why does it look real? | It follows how spiral galaxies work. The arms are waves of density: stars circle at their own speed, crowd together and light up where an arm is, and move on. So the arms never wind up |
| What are the colours? | Old warm stars in the middle, young blue ones in the arms, pink clouds where stars are born, dark dust along the arms |
| Does it slow the computer down? | It ran at 60 frames a second on a laptop's built-in graphics. A slower computer gets fewer pixels. It stops when it is out of sight, and stands still for people who ask their system for less motion |

## The website

Each part has its own colours, taken from the galaxy: deep blue for how it works, ember for promises, green for memory, light for the problem and the facts, gold for the start. The galaxy itself appears three times, and reacts in the promise demo.

`app/site/` is a separate small page, built into the app and served at `/about/`. Its text is finished HTML before any script runs, the galaxy and animations load afterwards, and pictures load when they are needed. The files in `app/dist/about` also work on any web host. Change it with `npm --prefix app run dev:site`.
