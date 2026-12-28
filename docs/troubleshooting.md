# Troubleshooting

Start with this in your project folder. It says what is wrong in most cases:

```
counterpart status
```

## Installing

| You see | Why | Do |
|---|---|---|
| `EALLOWREMOTE`, or `Fetching packages of type "remote" have been disabled` | npm 12 and newer do not install from a web address unless you allow it | `npm install -g --allow-remote=root https://your-server/counterpart.tgz`. This allows it for this one program and nothing else |

## Sharing and receiving

| You see | Do this |
|---|---|
| `Needs you: ... changed here and by a teammate` | `counterpart pull --markers`, then correct the marked lines. See [The same lines](two-people.md#the-same-lines) |
| `... still has conflict markers` | Remove the lines that start with `<<<<<<<`, `=======` and `>>>>>>>` |
| `The commands in counterpart.json are new or changed` | Read them, then `counterpart trust` |
| `Not shared yet. Checks are failing.` | Read the lines below it. Correct the code. It is tested again by itself |
| `This breaks "...", which Sara relies on` | Correct it, or open **Promises** and press **Ask to change it** |
| `Your agent is working. Sharing waits until it finishes.` | Wait, or let the agent finish. After 15 minutes without an edit it goes on by itself |
| `Paused. To continue: counterpart resume` | You ran `undo`. When you are ready: `counterpart resume` |
| `You switched Git branch from ...` | Switch back, or `counterpart resume` to follow this branch |
| `This would delete ... of the team's ... files` | If you mean it: `counterpart share --allow-deletes` |
| `... seems to contain a real ...` | Move the key to a [secret](secrets.md) |
| `Larger than 5 MB, so not shared` | Keep large files somewhere else |
| `Counterpart is already running for this folder` | It runs in another window. Use that one |
| `This computer was disconnected from the project` | Somebody ended this connection. `counterpart login`, then `counterpart link` |
| A sync you did not want | `counterpart undo`, later `counterpart resume` |
| The team's code got worse | Open **Versions**, find the last good one, then `counterpart restore 12` with its number |

## Requests

| You see | Do this |
|---|---|
| It stays on **Approved** | `counterpart start` must be running on the computer of the person who builds |
| **Build failed**, "stopped responding" | That computer went to sleep or lost its connection. Press **Build it again** |
| `counterpart.json has no service to start` | Add a [service](counterpart-json.md), so that example calls can run |
| `The app stopped before it was ready` | Run the `start` command by hand and read the error |
| `The app did not start listening at ...` | Your app must use the port in `PORT` |
| `The AI could not finish` | Start your agent once by hand. It may need to sign in |
| `Nobody else in this project can build things yet` | Invite somebody, or add the [server agent](server.md) |

## Agents

| You see | Do this |
|---|---|
| The agent does not know the tools | Restart it. Then look at its own list of MCP servers |
| `This folder is not connected to a project yet` | Start the agent inside the linked folder |
| `This token belongs to a different project` | Copy the address from the MCP page of the right project |
| `This token is wrong, expired or was removed` | Sign in again, or make a new token |
| `An admin of this project switched this tool off` | Ask an admin, or look under **MCP**, **Tools** |
| `... is not plain JSON, so it was left alone` | The settings file has comments in it. Add the counterpart lines yourself, see [Set up each agent](agent-setup.md) |

## Signing in

| You see | Do this |
|---|---|
| `Only a server on this computer may be used without encryption` | Use the `https://` address |
| `This server uses its own certificate` | Compare the fingerprint with the person who runs the server. Type `yes` only if it is exactly the same |
| `New accounts need an invite here` | Ask a teammate for an invitation |
| `That code is wrong or has expired` | Codes last 10 minutes. Run `counterpart login` again |
| `Too many tries. Wait a minute.` | Wait a minute |
| Forgotten password | The person who runs the server makes a link: `counterpart-server reset-link person@example.com`. With Docker: `docker compose exec server counterpart-server reset-link person@example.com` |
| Lost laptop | **Account**, then **End** next to that computer. Then change the secrets that were on it |

## The server

| You see | Do this |
|---|---|
| `The server program is not here` | You have the copy for connecting. A server needs the [source code](without-docker.md) |
| `Set DATABASE_URL to a PostgreSQL database, or install PostgreSQL` | Do one of the two, or use [Docker](deploy.md) |
| `SERVER_KEY must be at least 32 characters` | Make one with `openssl rand -hex 32` |
| `This server has no SERVER_KEY yet` | Set it, start the server again, then connect GitHub |
| `GitHub's credentials cannot be opened` | `SERVER_KEY` changed. Put the old one back, or connect GitHub again |
| `... has no branch called ... yet` | Make a first commit on GitHub, for example a README |
| `This project has used all of its storage` | The admin of the server can raise it in the [control room](server-admin.md) |
| No HTTPS certificate | The domain must point to this computer, and ports 80 and 443 must be open. See `docker compose logs proxy` |

## A key was shared by mistake

1. **Change the key at its source.** Do this first. Everybody in the project may have a copy.
2. Remove it from the file, and share that version.
3. An admin of the project can erase the old content for good: `DELETE /api/projects/{id}/blobs/{hash}`, see [API](api.md#project).
