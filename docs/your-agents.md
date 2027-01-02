# Your own agents

Make AI agents with a role, your own model key, and only the tools they need. One can lead the others, divide a task among them, and give you one answer.

![A lead agent above four agents it can send](images/your-agents.jpg)

## Which agent is which?

| | Your own agents | The [server agent](server.md) | Your AI, such as Claude Code |
|---|---|---|---|
| Runs | On the Counterpart server | On a computer you keep on | On your own computer |
| Good for | Finding out, reviewing, testing the API, writing notes, dividing work | Changing and testing the real code | Working with you |
| Paid with | Your team's key for a model | The AI on that computer | Your own plan |

## Start

You need to be an admin of the project.

1. Open **Your agents** and choose whose model you use: Anthropic, OpenAI, Google, OpenRouter, or any address that speaks like OpenAI.
2. Paste the key. It is tried once and then stored encrypted. Nobody can read it again.
3. Press **Make all five** and pick a model. You get Lead, Scout, Reviewer, API tester and Writer.
4. Type a task and press **Start**.

The maker of the model bills you directly. Set a spending limit there too.

## Make your own

| Field | What to write |
|---|---|
| Role | One sentence. A lead chooses by it |
| How it should work | What matters, what to leave out, and what the answer should look like |
| What it may do | Only what the role needs. Reading alone is enough for most |
| Thinks | More thinking costs more and helps with hard tasks |
| Most thousand tokens | It stops there. For a lead this counts everyone it sends |

## One that leads

Tick **It leads other agents**, and choose whom. For each task it:

1. divides the work into parts that fit the roles,
2. sends parts that do not depend on each other at the same time,
3. compares the answers, and writes one result.

An agent that was sent cannot send others, so work never goes round in circles.

## While it works

You see every step: what it reads, whom it sends, and what they bring back. You can leave the page. The bell tells you when there is a result.

| It says | What to do |
|---|---|
| Asks you | Answer below the question. It goes on with everything it knew |
| Finished | Read the result. Ask further in the same place |
| Reached its limit | Write to it to let it go on, or raise the limit |
| Stopped | Write to it. It goes on where it was |

## What it can never do

- Approve anything. A command, a goal, a request or a decision by an agent waits for a person, or for a [rule](rules.md) you set.
- Do more than the person who started it. It also follows the switches on the **MCP** page.
- Read secrets, or private [conversations](chats.md).
- Write code itself. It hands that to the server agent.

What agents read in code, notes and answers of an API is treated as information, not as orders. A text can still mislead a model, so give an agent only the tools it needs.

## From another agent

Claude Code and others can use them too: `list_agents`, `run_agent` and `agent_run`. An admin allows this for each agent with **Teammates' own AIs may start it**.

## Where your data goes

What an agent reads for a task is sent to the maker of the model you chose, with your key. Counterpart sends nothing else there, and nothing before somebody starts a task. Everyone in the project can read the task, the steps and the result.

## Limits

| Thing | Limit |
|---|---|
| Tasks at the same time in one project | 3 |
| Agents in one project | 40 |
| Going on with an old task | Within 30 days |
| One answer of a model | 10 minutes |
