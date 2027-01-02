# Quick start

Pick the line that fits you.

| You are | Go to |
|---|---|
| Invited by a teammate | [Join a team](#join-a-team) |
| New, and you like pictures | [The complete guide](walkthrough.md) |
| New, with a project of your own | [Start a project](#start-a-project) |
| Curious, on your own computer | [Try the demo](#try-the-demo) |
| Setting up the server | [With Docker](deploy.md) or [without Docker](without-docker.md) |

## Which address

Counterpart runs in more than one place. Use your address wherever this page says `your-server`.

| You use | Your address |
|---|---|
| The online service | `counter-part.org` |
| Your team's own server | The one your team gave you |
| [The desktop app](desktop.md) | `127.0.0.1:4757`, with `http://` |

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
npm install -g --allow-remote=root https://your-server/counterpart.tgz
```

**3. Join, with the link you were sent.**

```
counterpart join https://your-server/invite/...
```

| It does | You do |
|---|---|
| Opens your browser | Sign in or make an account, check that it shows the same code as the terminal, then press once for the invitation and this computer |
| Makes a folder for the project, if the one you are in is already used | Nothing |
| Brings the newest version of every file | Nothing |
| Connects every AI agent on your computer | Nothing |
| Shows the commands that install, test and start the project, if it has any | Read them, then type `yes` |
| Starts | Leave it running while you work |

Tomorrow, `counterpart start` in the same folder is enough.

**4. Start your agent in that folder** and ask it:

```
Use counterpart to tell me what is happening in this project.
```

> [!NOTE]
> The folder already has your copy of the code? Go into that folder, then run `counterpart setup` with the project's address from your browser. If some files differ from the project, nothing is changed, and you are told which ones. See [Two people at the same time](two-people.md#the-same-lines).

### Only want your AI to know the project?

Then you need no program and no folder. Open the link, join, and follow **First steps** in the web app. It takes about two minutes. See [Connect your AI](connect.md).

## Start a project

1. Make an account. Online, that is [counter-part.org/signup](https://counter-part.org/signup). Then press **New project**.
2. In the folder that holds your code, run:

```
npm install -g --allow-remote=root https://your-server/counterpart.tgz
counterpart setup https://your-server/team/project
```

Before anything is shared, you see which files would go to the project, and are asked once. After a yes they become version 1.

3. Open the new file `counterpart.json`. Counterpart guessed your test and start commands. Correct them if needed. See [counterpart.json](counterpart-json.md).
4. In the web app open **People**, press **Invite**, and send the link. See [Your account and team](account.md).

## Something does not work

`counterpart doctor` checks everything that has to be right on your computer, and says how to correct what is not.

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
