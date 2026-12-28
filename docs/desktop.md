# The desktop app

Counterpart as one program for Windows, macOS and Linux. It has the complete interface, a server and a database inside. Your code, notes and conversations stay on your computer, and it works without internet.

## Install

| Your computer | File |
|---|---|
| Windows 10 or 11, 64 bit | `Counterpart_x64-setup.exe` |
| Mac with an Apple chip, macOS 12 or newer | `Counterpart_mac-apple.dmg` |
| Mac with an Intel chip, macOS 12 or newer | `Counterpart_mac-intel.dmg` |
| Ubuntu 22.04, Debian 12 or newer | `Counterpart_linux_x64.deb` |
| Other Linux, 64 bit | `Counterpart_linux_x64.AppImage` |

### One line

It fetches the app, makes sure that it is exactly the file we released, installs it and opens it. It changes no security setting.

Windows, in PowerShell:

```
irm https://counter-part.org/install.ps1 | iex
```

macOS and Linux:

```
curl -fsSL https://counter-part.org/install.sh | sh
```

Read them first if you like: [install.ps1](https://counter-part.org/install.ps1), [install.sh](https://counter-part.org/install.sh). There is no warning about an unknown publisher this way, because only browsers mark downloaded files. So the line compares the file's fingerprint itself. A virus scanner can still refuse a program without a paid certificate.

### Or download the file

Get the file from the [releases](https://github.com/ESE-Wahaj/counterpart-server/releases). We do not have paid signing certificates yet, so your computer may warn you. The release page lists the SHA-256 of every file. Compare it before you go on.

### Windows

```
Get-FileHash .\Counterpart_x64-setup.exe
```

If it is the same, open the file. At **Windows protected your PC** choose **More info**, then **Run anyway**. It installs for you alone and needs no administrator.

### macOS

```
shasum -a 256 Counterpart_mac-*.dmg
```

1. If it is the same, open the file and drag **Counterpart** into **Applications**.
2. Open it. macOS says that it cannot check the app. Close that message.
3. Open **System Settings**, then **Privacy & Security**. Scroll down and choose **Open Anyway**. This is needed once.

### Linux

```
sha256sum Counterpart_linux_x64.*
```

On Ubuntu and Debian:

```
sudo apt install ./Counterpart_linux_x64.deb
```

On others:

```
chmod +x Counterpart_linux_x64.AppImage
./Counterpart_linux_x64.AppImage
```

> [!NOTE]
> Some Linux desktops, such as GNOME, hide the small icons of running programs. Then open Counterpart again to bring its window back, and stop it with `counterpart-desktop --quit`.

### Check the signature

Every app file is signed with [Sigstore](https://www.sigstore.dev), a free, open source signing service, under the name of our public repository. The entry is in a public list that nobody can change later. With [GitHub's command line](https://cli.github.com), signed in:

```
gh attestation verify Counterpart_x64-setup.exe -R ESE-Wahaj/counterpart-server --predicate-type https://counter-part.org/signed-release/v1
```

Use the name of your own file. The answer says that the file belongs to our release and was not changed.

| Why does my computer still warn me? | |
|---|---|
| Windows | It only trusts certificates that are paid for, or apps from the Microsoft Store |
| macOS | It only trusts Apple's own developer programme, which costs money each year |
| Free certificates for open source | They exist, but only for projects where every part is open source. Counterpart is source available |

## The first start

| You choose | What happens |
|---|---|
| **Start here** | Counterpart sets up its own database, about a minute, and opens. Make your account: it is the admin of this computer's Counterpart |
| **With a teammate, or on a server** | Paste an invitation link, or the address of a server |

Next time it opens where you left off. To change it, use the small Counterpart icon: next to the clock on Windows and Linux, in the menu bar on macOS. Choose **Start page**.

## Connect your agent

Your agents run on this computer, so nothing goes over the internet to Counterpart.

By address, without installing anything else:

```
claude mcp add --transport http counterpart http://127.0.0.1:4757/mcp/team/project
```

Or link your project folder, so it stays in step and your agent can build for teammates. It needs Node and Git:

```
npm install -g --allow-remote=root http://127.0.0.1:4757/counterpart.tgz
counterpart setup http://127.0.0.1:4757/team/project
```

The exact lines for each agent are in the app, under **MCP**.

## Let teammates connect

1. In the app, open your project, then **People**, then **Invite**.
2. The first time, press **Let teammates connect**. Windows and macOS ask once whether to allow it. On Windows choose private networks.
3. Make the link and send it. It starts with `https://counter-part.org/join/`.
4. Your teammate opens it and presses **Open in Counterpart**. Their app shows where it leads, and connects when they say yes.

If nothing opens, they copy the link and paste it into the start page of their app, under **With a teammate, or on a server**. The website learns nothing from the link: everything after the `#` stays in the browser.

```mermaid
flowchart LR
  A[Your app] --> S[Your server and database]
  M[A teammate's app] -->|encrypted, only your certificate| S
```

The link holds the fingerprint of your computer's certificate. Your teammate's app accepts only that one, so nobody in the network can read along or pretend to be you.

| Question | Answer |
|---|---|
| Does my computer have to be on? | Yes. The data is on it. Teammates keep working in their own folders and catch up later |
| Does it work over the internet? | Not by itself. Put the project on [counter-part.org](https://counter-part.org/start/) or your own server. Or put both computers into one private network, for example with Tailscale |
| Can a teammate use a browser? | Yes, but it warns about the certificate, because no outside authority vouches for your computer |
| Did my address change? | At another Wi-Fi it may. Switch sharing off and on, then send a new link |

## Where things are

Open the menu of the small icon, then **Where my data is**.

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

Each teammate's computer gets a local address of its own, such as `127.88.12.7:4759`. On macOS it is `localhost:4759`. Browsers share sign-ins between the ports of one address, so this keeps your sign-in here away from their computer. Use the address your app shows when you connect an agent or run `counterpart login`.

To close Counterpart from a script, start the program again with `--quit`. On Windows that is `counterpart-desktop.exe --quit`.
