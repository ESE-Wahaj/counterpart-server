# Quick start

Pick the line that fits you.

| You are | Go to |
|---|---|
| Invited by a teammate | [Join a team](#join-a-team) |
| The first person, with a server that already runs | [Start a project](#start-a-project) |
| Curious, on your own computer | [Try the demo](#try-the-demo) |
| Setting up the server | [With Docker](deploy.md) or [without Docker](without-docker.md) |

## What you need

| Thing | Check it with |
|---|---|
| Node 22.18 or newer | `node --version` |
| Git | `git --version` |
| An AI agent that is signed in | For example `claude --version` |

## Join a team

**1. Open the link you were sent.** It shows what you will be able to do before you join. Make your account there.

**2. Install the program.** It comes from your team's own server. Replace `your-server` with its address:

```
npm install -g https://your-server/counterpart.tgz
```

**3. Sign in.** Your browser opens. Check that it shows the same code as the terminal, then allow it.

```
counterpart login https://your-server
```

**4. Connect an empty folder.** Replace `team/project` with the two names in the project's web address.

```
mkdir shop
cd shop
counterpart link team/project
```

You get the newest version of every file. Agents on your computer are connected too.

**5. Read the project's commands and accept them.** These are the commands that install, test and start the project.

```
counterpart trust
```

**6. Start.** Leave this running while you work.

```
counterpart start
```

**7. Start your agent in that folder** and ask it:

```
Use counterpart to tell me what is happening in this project.
```

> [!NOTE]
> The folder already has your copy of the code? Connect it the same way. If some files differ from the project, nothing is changed, and you are told which ones. See [Two people at the same time](two-people.md#the-same-lines).

## Start a project

1. Sign in to the web app and press **New project**.
2. In the folder that holds your code, run:

```
npm install -g https://your-server/counterpart.tgz
counterpart login https://your-server
counterpart link team/project
```

3. Open the new file `counterpart.json`. Counterpart guessed your test and start commands. Correct them if needed. See [counterpart.json](counterpart-json.md).
4. Share version 1:

```
counterpart start
```

5. In the web app open **People**, press **Invite**, and send the link. See [Your account and team](account.md).

## Try the demo

The demo starts a pretend team of four, a server agent and a stand-in for GitHub on your computer. It uses a little of your AI allowance. You also need Rust, and PostgreSQL 15 or newer. In a copy of the Counterpart source code:

```
npm install
npm run build
npm run demo
```

It prints an address and sign-in details. To use another agent than Claude Code:

```
npm run demo -- --agent codex
```

Then:

1. Sign in as Ali and open **Requests**. Approve "Place an order" from Sara, and watch it being built.
2. Open **Goals** and set one, for example: *Discount codes: the API says what a code is worth, the website and the mobile app show it*.
3. Read the plan, change what you like, and approve it.
4. Open the **Map** and click around.
