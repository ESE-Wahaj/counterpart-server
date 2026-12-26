# Secrets

Share passwords and keys with teammates without putting them in a file, a chat or a note. The server stores only locked copies that it cannot open.

## Use them

**1. Save a secret.** You are asked for the value, and it is not shown while you type.

```
counterpart secret set STRIPE_KEY
```

**2. Give it to a teammate.** Use the name they have in Counterpart.

```
counterpart secret grant STRIPE_KEY Sara
```

**3. Run a program with your secrets.** They are in its environment, and hidden in what it prints.

```
counterpart run -- npm start
```

| Also | Command |
|---|---|
| See all names and who can use them | `counterpart secret list` |
| Take one back | `counterpart secret revoke STRIPE_KEY Sara` |
| Read the value from a pipe | `cat key.txt \| counterpart secret set STRIPE_KEY` |

Names have capital letters, digits and `_`, and start with a letter.

## Ask for one

Open **Tokens and secrets** and press **Ask to use it**. Or let your agent ask with `ask_for_secret`. The owner sees the exact command to allow it. An agent never sees the value.

## Good to know

| Fact | What it means for you |
|---|---|
| A value is locked for each computer | A computer that Sara connects later needs its own `grant` |
| Only the owner can grant | The owner is the person who first saved it |
| A new value withdraws all old copies | Grant it again to everyone who needs it |
| Taking it back does not erase memory | Someone who had the value may still know it. Change it at its source |

## What is never shared

Counterpart leaves these out by itself, on your computer and again on the server:

- `.env`, `.env.local` and the like. `.env.example` and `.env.sample` are shared.
- `.git`, `node_modules`, `.npmrc`, `.netrc`, private keys such as `id_rsa`, `*.pem` and `*.key`.
- The settings of agents: `.claude`, `.codex`, `.gemini`, `.grok`, `.kimi`, `.kimi-code`, `.devin`, `.mcp.json`, `mcp.json`, `opencode.json`.
- Everything your `.gitignore` names.

A file that seems to contain a real key (AWS, GitHub, Stripe, OpenAI, Anthropic and others) is refused, with the name of the file.

> [!WARNING]
> A key was shared by mistake? Change the key at its source first. Then remove it from the file and share that. An admin of the project can erase the old content for good, see [API](api.md#project).
