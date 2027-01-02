# Secrets

Give a teammate a key without putting it in a chat, a note or a file. Your browser or your computer locks the value. The server keeps only locked copies that it cannot open.

## Give a key to somebody

Ben has the live key of the rider app. Maya needs it to build the app. Ben does not use a terminal.

**1. Ben adds it.** Under **Tokens and secrets** he presses **Add a secret**, writes the name `RIDER_KEY` and pastes the value. It is hidden while he types, and locked in his browser before it is sent.

**2. Ben gives it to Maya.** He presses **Give to somebody** and picks Maya. He gives it to a person, not to a computer.

**3. Maya builds.** She gets a message, "Ben shared a secret with you", and starts her program with it:

```
counterpart run --as-define RIDER_KEY -- flutter run
```

Maya never sees the value. It is hidden in what the program prints too. Ben sees when it was last used.

![Tokens and secrets, with a key given to a teammate](images/secrets.webp)

## What you can decide

| Choice | What it does |
|---|---|
| Run programs with it | They never see the value. It is put into the programs they start |
| Open it one time | For something they keep themselves. See [below](#let-somebody-open-it-once) |
| Also on computers they connect later | A new laptop gets it by itself. Your browser or your `counterpart start` locks the copy, so one of them has to be open at some point |
| Ends after 1, 7, 30 or 90 days | Then all their copies are deleted |
| How many starts | For example 20. Each `counterpart run` that names the secret counts as one. A start that does not name it leaves it out |

You can take a secret back at any time. Someone who had the value may still have it, so change it at its source too.

## The same from a terminal

| Command | Does |
|---|---|
| `counterpart secret set RIDER_KEY --for "test builds"` | Asks for the value and does not show it |
| `counterpart secret give RIDER_KEY "Maya Lind"` | For all their computers, also later ones |
| `counterpart secret give RIDER_KEY Maya --days 30 --uses 20` | With an end |
| `counterpart secret give RIDER_KEY Maya --these` | Only for the computers they have now |
| `counterpart secret give ENV_KEY Maya --once` | To open one time |
| `counterpart secret grant STAGING_LOGIN --test-computer "Test PC"` | Gives a login to a [test computer](testing.md#logins-for-test-accounts) |
| `counterpart secret list` | Names, who has them, and when they were last used |
| `counterpart secret revoke RIDER_KEY Maya` | Takes it back |
| `cat key.txt \| counterpart secret set RIDER_KEY` | Reads the value from a pipe |

Names have capital letters, digits and `_`, and start with a letter.

## Use it in a program

**In the environment.** This is the safest way, and most programs can read it:

```
counterpart run -- npm start
```

**As a `--dart-define`**, for Flutter. If the app calls it something else, write both names:

```
counterpart run --as-define APP_RIDER_KEY=RIDER_KEY -- flutter run
```

**Anywhere in a command.** Write `{{NAME}}` where the value goes:

```
counterpart run -- mytool --key={{RIDER_KEY}} build
```

These are the same in PowerShell, in `cmd` and in bash. `$RIDER_KEY` and `%RIDER_KEY%` are not: your own shell replaces them before Counterpart starts, when there is no value yet.

> [!NOTE]
> A value inside a command can be seen by other programs on the same computer, in the list of what is running. In the environment it is harder to see. On Windows a value with a space or one of `" % & | < > ^ !` is refused inside a command, because Windows would change it.

`counterpart run --with RIDER_KEY -- npm start` stops with a clear message if that secret is not there. It is also how you name a secret that has a number of starts.

## Let somebody open it once

For a value that a person has to keep, such as a password for a console.

**1.** Choose **Open it one time** when you give it.

**2.** They press **Open it once**, or type `counterpart secret reveal ENV_KEY` in a terminal. The value goes to their clipboard, which is emptied after 30 seconds.

**3.** Every copy for them on the server is destroyed in that moment. You get a message: who opened it, on which computer, and when.

No AI agent can do this. The command needs a person at a keyboard, and there is no tool for it.

## Replace a value

Press **New value**. Everybody who has the secret gets the new one, with the same end and number of starts. To leave somebody out, take it back first, or remove the tick. In a terminal, `--only-me` does that.

Under **Change purpose or reminder** you can be reminded after 30, 90, 180 or 365 days.

## Ask for one

Press **Ask for it** next to a secret, or let your agent do it. The owner gets a message and answers with one press.

| Tool | What an agent learns |
|---|---|
| `secret_status` | Whether its person can use a secret: available, waiting, to be opened once, opened, not shared or unknown. And whose it is |
| `ask_for_secret` | That the owner was asked |

An agent never sees a value.

## What is written down

Setting, giving, using, opening, taking back and deleting a secret are in the [timeline](timeline.md), with names and times and never with a value. Use is written once a day for each secret.

## Good to know

| Fact | What it means for you |
|---|---|
| A value is locked for each computer and browser | A browser gets its own key the first time you open **Tokens and secrets**. The private half cannot be taken out of that browser |
| This browser does not have the value | You saved it somewhere else. Keep `counterpart start` running there for a moment, or type the value again |
| A program that gets a secret could show it | `counterpart run` hides the value in the output, but a program can send it elsewhere. Give secrets only to people you trust with them |
| The web page comes from the server | Whoever runs the server could change that page, or add a computer that is not yours. If you do not trust them with a key, do not put it there. Or [run your own server](deploy.md) |
| Only the owner can give it on | The owner is the person who first saved it |

## What is never shared

Counterpart leaves these out by itself, on your computer and again on the server:

- `.env`, `.env.local` and the like. `.env.example` and `.env.sample` are shared.
- `.git`, `node_modules`, `.npmrc`, `.netrc`, private keys such as `id_rsa`, `*.pem` and `*.key`.
- The settings of agents: `.claude`, `.codex`, `.gemini`, `.grok`, `.kimi`, `.kimi-code`, `.devin`, `.mcp.json`, `mcp.json`, `opencode.json`.
- Everything your `.gitignore` names.

A file that seems to contain a real key (AWS, GitHub, Stripe, OpenAI, Anthropic and others) is refused, with the name of the file. So is a message in the chat, and a note.

> [!WARNING]
> A key was shared by mistake? Change the key at its source first. Then remove it from the file and share that. An admin of the project can erase the old content for good, see [API](api.md#project).
