# Goals

A goal is for work that is too big for one change, such as "customers can pay online". The AI plans the parts, you approve the plan, and the parts are built in the right order.

Goals need the [server agent](server.md).

## Set one

Open **Goals** and fill in two fields:

| Field | Example |
|---|---|
| Name | Take payments online |
| What should be true when it is finished? | Customers can pay for an order by card and get a receipt. Shop owners see which orders are paid. Do not store card numbers |

Or in the terminal:

```
counterpart goal "Take payments" "Customers can pay by card and get a receipt"
```

Or type it in the command box on the Overview page and press **Plan it in parts**. A goal set by an AI or in the terminal waits until a person allows the planning, unless a [rule](rules.md) allows it.

## What happens

```mermaid
flowchart TB
  A[You say what should be true] --> B[AI reads the project and plans]
  B --> C{You read and approve}
  C -->|other plan| B
  C --> D[Part 1]
  D --> E[Part 2]
  D --> F[Part 3]
  E --> G[Finished]
  F --> G
```

1. The AI reads the project and proposes 1 to 12 parts. **It only reads.** Nothing is built yet.
2. If something only you can decide is open, it asks.
3. You read the plan. You can rewrite a part, add one, remove one, or change what waits for what.
4. You approve. Only a person can do this. No rule can.
5. Parts that do not need each other are built at the same time. The next ones start by themselves.

Every part is an ordinary [request](asking.md): the same separate copy, the same reading of risky changes, the same checks and promises.

## Choose how the parts arrive

With [GitHub](github.md) connected:

| Choice | Means |
|---|---|
| Share each part as soon as it passes | The parts follow each other without waiting for you |
| One pull request for each part | You merge each one. Parts that need it start after that |

## Watch

Open the goal. Click a part to see each file the agent reads and changes, about a second later. Claude Code, Codex and OpenCode report their steps. Other agents only show that they are working.

## When a part fails

Only the parts that need it wait. Open the part, then try again, change it, or cancel it. If you cancel a part that others wait for, the goal asks you what to do with those.

Cancelling the whole goal stops everything that is not finished. Parts that already work stay in the project.

## See all goals in the terminal

```
counterpart goals
```
