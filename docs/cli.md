# Command line

Every command of the `counterpart` program. Commands that work on a project must run in a linked folder, or in a folder inside it.

## Install

```
npm install -g https://your-server/counterpart.tgz
```

## Set up

| Command | Does |
|---|---|
| `counterpart setup https://your-server/team/project` | Everything in one go: signs in, connects this folder and every AI agent on this computer, shows the project's commands, starts. Safe to run again |
| `counterpart login https://your-server` | Signs in on this computer, confirmed in your browser |
| `counterpart logout` | Signs out on this computer. Linked folders keep working |
| `counterpart link team/project` | Connects this folder to a project. Without a name, it lets you choose |
| `counterpart start` | Keeps this folder in step, and handles requests. Stop it with Ctrl C |
| `counterpart open` | Opens the project in your browser |
| `counterpart --version` | Prints the version of this program. `counterpart version` is the same |
| `counterpart agents` | Shows which AI agents are installed and connected |
| `counterpart agents connect cursor` | Connects one: `claude`, `codex`, `gemini`, `opencode`, `grok`, `kimi`, `devin`, `cursor`, `antigravity`, `vscode` |
| `counterpart agents use codex` | Chooses who builds for teammates: `claude`, `codex`, `gemini`, `opencode`, `grok`, `kimi`, `devin` |

| Option | For | Does |
|---|---|---|
| `--no-open` | `login`, `open` | Prints the address and opens no browser |
| `--fingerprint 3f9a...` | `login` | Accepts only a server whose certificate has this fingerprint |

## Day to day

| Command | Does |
|---|---|
| `counterpart status` | Your version, what is not shared yet, who is doing what, what waits for you |
| `counterpart share "What changed"` | Tests and shares your work now. `publish` is the same |
| `counterpart pull` | Gets the newest version |
| `counterpart pull --markers` | Also writes both versions of clashing lines into the files |
| `counterpart undo` | Puts files back as before the last sync, and pauses. Later edits are kept |
| `counterpart resume` | Goes on after `undo`, or follows the Git branch you are on |
| `counterpart restore 12` | Brings back version 12 for the whole team, after testing it |
| `counterpart trust` | Shows and accepts the commands in `counterpart.json` |

| Option | For | Does |
|---|---|---|
| `--allow-deletes` | `share` | Shares even if it deletes a large part of the project |

## Goals and memory

| Command | Does |
|---|---|
| `counterpart goal "Name" "What should be true"` | Sets a goal for the server agent |
| `counterpart goals` | Shows how far every goal is |
| `counterpart vault save my-vault` | Writes everything the team knows into a folder, for Obsidian |
| `counterpart vault add my-notes` | Brings in Markdown notes you already have |
| `counterpart report` | Times and results so far, measured from the record |
| `counterpart report --csv > results.csv` | The same, for a spreadsheet |

### Conversations

| Command | Does |
|---|---|
| `counterpart chats` | Says whether conversations with agents are kept |
| `counterpart chats on` | Keeps them from now on, only for you. With `--share`, for the whole project |
| `counterpart chats off` | Stops |

More: [Chats](chats.md).

## While you wait

```
counterpart standin --port 4800 --to http://127.0.0.1:3000
```

Answers the calls you asked a teammate for, as agreed. Everything else goes to the address after `--to`. Without `--port` it uses 4800. Without `--to`, other calls get 404.

## Secrets

| Command | Does |
|---|---|
| `counterpart secret set NAME` | Asks for the value, or reads it from a pipe |
| `counterpart secret grant NAME Sara` | Lets Sara use it, on every computer she has connected now |
| `counterpart secret revoke NAME Sara` | Takes it back |
| `counterpart secret list` | Names, owners and who can use them |
| `counterpart run -- npm start` | Runs a program with your secrets in its environment |

## Run a server

These need the source code. A copy installed from a server can only connect to servers.

| Command | Does |
|---|---|
| `counterpart server` | Starts a server for this computer only |
| `counterpart server --lan` | For your network too, always encrypted |
| `counterpart server --port 5000` | On another port. Normally 4747 |
| `counterpart server --open-signup` | Anyone can make an account |
| `counterpart server reset-link person@example.com` | A link for a forgotten password |
| `counterpart server make-admin person@example.com` | Makes someone admin of the server |

The server agent runs from any copy:

| Command | Does |
|---|---|
| `counterpart runner` | Starts the [server agent](server.md). Needs `COUNTERPART_URL` and `COUNTERPART_RUNNER_KEYS` |

## Used by agents, not by you

| Command | Does |
|---|---|
| `counterpart mcp /path/to/folder` | The local MCP server that `agents connect` sets up |
| `counterpart busy`, `counterpart idle` | Claude Code's hooks call these when it starts and stops working |

## Files it keeps

| Place | Holds |
|---|---|
| `.counterpart/` in your project | The connection of this folder, and its last 30 backups. Never shared. Do not copy it to another computer |
| `.counterpart/local.json` | Your settings for this folder. See [Agents](agents.md#limits-for-a-build) |
| `.counterpart/` in your home folder | Your sign-in, and separate copies during a build |
