# Command line

Every command of the `counterpart` program. Commands that work on a project must run in a linked folder, or in a folder inside it.

## Install

```
npm install -g --allow-remote=root https://your-server/counterpart.tgz
```

**Without npm, or when npm refuses.** The program is one file and needs nothing but Node. Download it, compare its fingerprint, and start it:

```
curl -O https://your-server/counterpart.tgz
curl https://your-server/counterpart.tgz.sha256
tar -xzf counterpart.tgz
node package/cli.js help
```

The fingerprint of your copy: `sha256sum counterpart.tgz` on Linux, `shasum -a 256 counterpart.tgz` on a Mac, `Get-FileHash counterpart.tgz` in PowerShell. To have the short command `counterpart` too, install the file you checked: `npm install -g ./counterpart.tgz`.

npm 12 and newer install from a web address only when you allow it. `--allow-remote=root` allows it for this one program and nothing else. Older versions ignore it, at most with a warning.

## Set up

| Command | Does |
|---|---|
| `counterpart connect [address]` | Connects every AI agent on this computer by address, without a folder. With a project's address only that one, without an address all your projects. Your browser asks you to allow it. `--no-open` only prints what to do. Safe to run again |
| `counterpart setup https://your-server/team/project` | Everything in one go: signs in, connects this folder and every AI agent on this computer, shows the project's commands, starts. Safe to run again |
| `counterpart join https://your-server/invite/...` | From a teammate's link to working agents: signs in, accepts the invitation with one yes in the browser, fetches the code, connects every AI agent here. In a folder that is in use it makes a new one next to the other files |
| `counterpart doctor` | Checks Node, Git, the server, your sign-in, the clock and your agents, and says how to correct each problem |
| `counterpart login` | Signs in on this computer, confirmed in your browser. Without an address it uses the folder's server, then the one you used last, then counter-part.org. For your own server: `counterpart login https://your-server` |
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
| `--here` | `join` | Puts the code into this folder, even if it is not empty |
| `--no-open` | `join`, `login`, `open` | Prints the address and opens no browser |
| `--fingerprint 3f9a...` | `login` | Accepts only a server whose certificate has this fingerprint |

## Day to day

| Command | Does |
|---|---|
| `counterpart status [--json]` | Your version, what is not shared yet, who is doing what, what waits for you. With `--json`, one JSON object for scripts and status bars, with `project`, `version`, `newestVersion`, `guard`, `unshared`, `tooLarge`, `members` and `waiting` |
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
| `counterpart decisions` | Prints the decisions of your team. With `--write` it puts them into `AGENTS.md`, between two marks, and leaves the rest of the file alone. For agents that are not connected |
| `counterpart vault save my-vault` | Writes everything the team knows into a folder, for Obsidian. A file you changed there is left alone, and named |
| `counterpart vault add my-notes` | Brings in an Obsidian vault, with folders, properties, links and pictures. With `--dry-run` it only says what would happen |
| `counterpart vault sync my-vault` | Both ways: your changes go to the team, theirs come to you. With `--watch` it goes on by itself |
| `counterpart report` | Times and results so far, measured from the record |
| `counterpart report --csv > results.csv` | The same, for a spreadsheet |

### Test computers

These run on a [test computer](testing.md), with `COUNTERPART_PROJECT` and `COUNTERPART_TOKEN` set.

| Command | Does |
|---|---|
| `counterpart tester --run "node run-tests.mjs"` | Waits until somebody asks for a run, then starts your command. `--minutes 300` changes how long it may take, and `--no-wait` looks once and ends |
| The same with `--check "node ready.mjs"` | Also asks your own check now and then [whether it can test](testing.md#check-that-it-can-test) |
| The same with `--kit` | Runs inside the team's shared [test scripts](testing.md#keep-the-test-scripts-in-one-place), always the newest version |
| `counterpart tester check --run "node ready.mjs"` | Only that check, once |
| `counterpart tester report result.json` | Sends the result of a run, with the pictures and logs it names |
| `counterpart tester attach 12 checkout/pay shot.png` | Adds a picture or log to a problem of run 12 |
| `counterpart tester kit push testlab/` | Sends test scripts. From your own linked folder, not from the test computer |

### Promises

| Command | Does |
|---|---|
| `counterpart promises` | What must keep working, and how the last check went |
| `counterpart promises import shop.postman_collection.json` | Adds the calls of a Postman collection or an OpenAPI file. With `--dry-run` it only shows them |
| `counterpart promises check --url https://staging.example.com` | Makes the calls on a running app. No code is needed. Ends with an error if one is broken, so a build can stop |

| Option | For | Does |
|---|---|---|
| `--header "Name: value"` | `check` | Sends this with every call, for example to sign in. Can be used more than once |
| `--writes` | `check` | Also makes calls that change data |

These also run on a build machine without a linked folder. See [Promises](promises.md#in-your-build).

### Conversations

| Command | Does |
|---|---|
| `counterpart chats` | Says whether conversations with agents are kept |
| `counterpart chats on` | Keeps them from now on, only for you. With `--share`, for the whole project |
| `counterpart chats off` | Stops |

More: [AI chats](chats.md).

## While you wait

```
counterpart standin --port 4800 --to http://127.0.0.1:3000
```

Answers the calls you asked a teammate for, as agreed. Everything else goes to the address after `--to`. Without `--port` it uses 4800. Without `--to`, other calls get 404.

## Secrets

| Command | Does |
|---|---|
| `counterpart secret set NAME` | Asks for the value, or reads it from a pipe. Everybody who had the old value gets the new one. `--only-me` prevents that. Also `--for "what it is for"` and `--remind 90` |
| `counterpart secret give NAME Sara` | Lets Sara use it, on all computers Sara connects. `--these`: only the ones there now. `--days 30`, `--uses 20`, `--once` |
| `counterpart secret reveal NAME` | Opens what you were given once. It is on your clipboard for 30 seconds |
| `counterpart secret grant NAME --test-computer "Test PC"` | Gives it to a [test computer](testing.md#logins-for-test-accounts), only while a run lasts. `revoke` takes it back |
| `counterpart secret revoke NAME Sara` | Takes it back |
| `counterpart secret list` | Names, owners, who can use them and when they last did |
| `counterpart run -- npm start` | Runs a program with your secrets in its environment |
| `counterpart run --as-define KEY=NAME -- flutter run` | Adds `--dart-define=KEY=value`. With one name, both are the same |
| `counterpart run -- tool --key={{NAME}}` | Puts the value there |
| `counterpart run --with NAME -- npm start` | Stops if that secret is not there |

More: [Secrets](secrets.md). `secret grant` from earlier versions still works, for the computers somebody has now.

## Run a server

These need the source code. A copy installed from a server can only connect to servers.

| Command | Does |
|---|---|
| `counterpart server` | Starts a server for this computer only |
| `counterpart server --lan` | For your network too, always encrypted |
| `counterpart server --port 5000` | On another port. Normally 4747 |
| `counterpart server --open-signup` | Anyone can make an account |
| `counterpart server reset-link person@example.com` | A link for a forgotten password |
| `counterpart server second-step-off person@example.com` | Turns off two-step sign-in, for an admin who lost their phone and the spare codes |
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
