# The app for Windows

Counterpart as one program on your own computer. It has the complete interface, a server and a database inside. Your code, notes and conversations stay on your computer, and it works without internet.

## Install

1. Download `Counterpart_x64-setup.exe` from the [releases](https://github.com/ESE-Wahaj/counterpart-server/releases).
2. Open it. It installs for you alone and needs no administrator.
3. Windows may say **Windows protected your PC**, because the file is not signed with a paid certificate. The release page lists its SHA-256. Compare it in PowerShell before you go on:

```
Get-FileHash .\Counterpart_x64-setup.exe
```

If it is the same, choose **More info**, then **Run anyway**.

## The first start

| You choose | What happens |
|---|---|
| **Start here** | Counterpart sets up its own database, about a minute, and opens. Make your account: it is the admin of this computer's Counterpart |
| **With a teammate, or on a server** | Paste an invitation link, or the address of a server |

Next time it opens where you left off. To change it: right-click the icon next to the clock, then **Start page**.

## Connect your agent

Your agents run on this computer, so nothing goes over the internet to Counterpart.

By address, without installing anything else:

```
claude mcp add --transport http counterpart http://127.0.0.1:4757/mcp/team/project
```

Or link your project folder, so it stays in step and your agent can build for teammates. It needs Node and Git:

```
npm install -g http://127.0.0.1:4757/counterpart.tgz
counterpart login http://127.0.0.1:4757
counterpart link
counterpart start
```

The exact lines for each agent are in the app, under **MCP**.

## Let teammates connect

1. Switch on **Let teammates connect**, on the start page or at the icon next to the clock. Windows asks once whether to allow it: choose private networks.
2. In the app, open your project, then **People**, then **Invite**.
3. Send the link. Your teammate pastes it into the start page of their own Counterpart app.

```mermaid
flowchart LR
  A[Your app] --> S[Your server and database]
  M[A teammate's app] -->|encrypted, only your certificate| S
```

The link holds the fingerprint of your computer's certificate. Your teammate's app accepts only that one, so nobody in the network can read along or pretend to be you.

| Question | Answer |
|---|---|
| Does my computer have to be on? | Yes. The data is on it. Teammates keep working in their own folders and catch up later |
| Does it work over the internet? | Not by itself. Put both computers into one private network, for example with Tailscale, or use a server |
| Can a teammate use a browser? | Yes, but it warns about the certificate, because no outside authority vouches for your computer |
| Did my address change? | At another Wi-Fi it may. Switch sharing off and on, then send a new link |

## Where things are

Right-click the icon next to the clock, then **Where my data is**.

| Folder or file | What |
|---|---|
| `database` | Everything. Copy it only while Counterpart is closed |
| `postgres` | The database program |
| `certificate`, `server-key`, `database-password` | Keys of this computer. Never send them to anyone |
| `server.log`, `team.log` | What the server says, to find a fault |

To back up: quit Counterpart, then copy the whole folder. Uninstalling the app keeps this folder.

Closing the window leaves Counterpart running, because teammates may be connected. **Quit** at the icon stops everything.

## Ports

| Port | For | Reachable from |
|---|---|---|
| 4757 | You and your agents | This computer only |
| 4758 | Teammates, only while it is switched on | Your network, encrypted |
| 4759 | The way to a teammate's computer | This computer only |

Each teammate's computer gets a local address of its own, such as `127.88.12.7:4759`. Browsers share sign-ins between the ports of one address, so this keeps your sign-in here away from their computer. Use the address your app shows when you connect an agent or run `counterpart login`.

To close Counterpart from a script: `counterpart-desktop.exe --quit`.
