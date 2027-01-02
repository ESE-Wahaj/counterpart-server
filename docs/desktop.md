# The desktop app

Counterpart as one program for Windows, macOS and Linux. It has the complete interface, a server and a database inside. Sign in to your Counterpart account, keep projects on your computer only, or connect to your own server.

> [!NOTE]
> This page describes version 0.15, which is out for Windows as `Counterpart_x64-setup.exe`. The Microsoft Store, macOS and Linux get accounts, backups and the sign-in with Google and GitHub with their next version.

## Install

| Your computer | File |
|---|---|
| Windows 10 or 11, 64 bit | [Microsoft Store](https://apps.microsoft.com/detail/9nl31dr54wdt), or `Counterpart_x64-setup.exe` |
| Mac with an Apple chip, macOS 12 or newer | `Counterpart_mac-apple.dmg` |
| Mac with an Intel chip, macOS 12 or newer | `Counterpart_mac-intel.dmg` |
| Ubuntu 22.04, Debian 12 or newer | `Counterpart_linux_x64.deb` |
| Other Linux, 64 bit | `Counterpart_linux_x64.AppImage` |

### From the Microsoft Store

Windows does not warn about it, because Microsoft has checked and signed it, and the Store keeps it up to date. Open [Counterpart in the Store](https://apps.microsoft.com/detail/9nl31dr54wdt) and press **Install**. Or in PowerShell:

```
winget install --id 9NL31DR54WDT --source msstore
```

> [!WARNING]
> Windows deletes a Store app's data when you uninstall it, your projects too. [Back up](#where-things-are) first.

The Store app and the installer keep their data in different folders. Use one of them, not both.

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

The installer is one window. While the files are copied, the two halves of the Counterpart mark are built out of stars, as far as the installation really is. Falling stars can be caught with the mouse.

| | |
|---|---|
| **Options** | Another folder, and whether Counterpart goes on the desktop |
| An older version is there | The button says **Update**. Your projects stay as they are |
| Counterpart is open | It is asked to close first, so its database can finish |
| Sound | Off. The small speaker turns it on |
| Keyboard | Tab, Enter and Esc do everything |
| Screen reader or strong contrast | You get the ordinary Windows pages. To ask for them yourself: `$env:COUNTERPART_PLAIN = 1; .\Counterpart_x64-setup.exe` |
| Many computers | `Counterpart_x64-setup.exe /S` installs without a window |

#### Remove it

Open **Windows Settings**, then **Apps**, and uninstall Counterpart. Your projects, notes and conversations stay on the computer. To delete them too, tick **Also delete my projects** and hold the red button. Nobody can bring them back after that.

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

The app asks where you want to work. You can use all of them side by side.

| You choose | What happens |
|---|---|
| **Counterpart account** | The same projects as on counter-part.org, with your team. Continue with Google, GitHub, or your email and password |
| **On this computer** | Counterpart sets up its own database, about a minute, and opens. Make your account: it is the admin of this computer's Counterpart. Works without internet |
| **Your own server, or a teammate** | The address of [your server](deploy.md), or the invitation link of a teammate |

Next time it opens where you left off.

### Google and GitHub

Google does not let people sign in inside other programs. So the app opens your own browser:

1. Press **Continue with Google** or **Continue with GitHub** in the app.
2. Sign in, if your browser does not know you already. Check the name, then press **Open the app**.
3. The app is in front again, and signed in.

If nothing happens, copy the code from the browser into the app. It works once, for two minutes, and only in the app that asked.

## Accounts and places

Each account is listed by name: two Counterpart accounts, this computer, your server at work. Each keeps its own sign-in, so they never mix.

| To | Do this |
|---|---|
| Switch | The button **Switch account or place** at the bottom left, or the menu **Accounts**, or `Ctrl+1` to `Ctrl+9` |
| Add one more | `Ctrl+Shift+A`, then choose under **Add another** |
| Take one off the list | **Remove** beside its name. Your projects on the server stay as they are |

On a Mac, use `Cmd` in place of `Ctrl`. Before macOS 14, all entries for the same server share one sign-in there.

### Which address is which

| Place | Address | Who can reach it |
|---|---|---|
| Counterpart account | `https://counter-part.org` | You and your team, from anywhere |
| This computer | `http://127.0.0.1:4757` | Programs on this computer only. A link with this address never works for somebody else |
| Your own server | The address you gave it | Whoever can reach your server |

The pages **MCP** and **First steps** always show the right address for the place you are in. The app shows only Counterpart itself. Links to the website and to other sites open in your browser.

## Files on your computer

| To | Do this |
|---|---|
| Save notes and decisions | **Notes**, **Vault**, **Download the vault** |
| Save a whole project | **Notes**, **Vault**, **Download everything**: the vault, the code, sheets, your conversations, the team chat and the saved API calls. Keys and secrets are left out |
| Save a sheet | **Sheets**, open one, **CSV** |
| Bring files in | **Notes**, **Vault**, **Choose a vault**, or drop a folder or zip file there. You see first what would happen |
| Find what you saved | Everything goes to your downloads. Press **Show in folder**, or `Ctrl+J` |

### Move a project

For example from this computer to your Counterpart account:

1. Open the project and press **Download everything**.
2. Switch to the other place and make a new project.
3. There, **Notes**, **Vault**, **Choose a vault**, and pick the file. Notes, decisions and pictures come in.
4. For the code, unpack the file and link its folder `code`. **First steps** shows how.

Requests, tests, sheets and conversations stay in the file to read. They are not made again in the new project.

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

If nothing opens, they copy the link and paste it into their app, under **Your own server, or a teammate**. The website learns nothing from the link: everything after the `#` stays in the browser.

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
| `database` | Everything of this computer. Copy it only while Counterpart is closed |
| `accounts` | The sign-ins of your other accounts |
| `postgres` | The database program |
| `certificate`, `server-key`, `database-password` | Keys of this computer. Never send them to anyone |
| `server.log`, `team.log` | What the server says, to find a fault |

### Back up and bring back

Open **Accounts and places**. Under **On this computer**, open **Backup**, and press **Back up now**. The copy is in `Documents/Counterpart backups`, with everything that is on this computer. You can go on working meanwhile.

**Bring back** replaces what is on this computer with a copy. What was there is copied first. If a copy is damaged, nothing changes. To move to another computer, put the folder into `Documents/Counterpart backups` there.

A copy also holds `server-key`, which opens the secrets in your projects. Keep it to yourself. Counterpart accounts and other servers are not in it, because their projects are not on this computer.

Uninstalling the Store app deletes this folder. Uninstalling the others keeps it, unless you tick **Also delete my projects** on Windows.

Closing the window leaves Counterpart running, because teammates may be connected. **Quit** at the icon stops everything.

## A folder for Obsidian

Open a project, then **Notes**, **Vault**, **Make the folder**. The app keeps the project's notes, decisions, requests, tests and sheets as Markdown files in `Documents/Counterpart`, and follows every change both ways. See [the vault](notes.md#the-vault).

The app writes only below that folder. Teammates who connect to your computer cannot reach it.

## Ports

| Port | For | Reachable from |
|---|---|---|
| 4757 | You and your agents | This computer only |
| 4758 | Teammates, only while it is switched on | Your network, encrypted |
| 4759 | The way to a teammate's computer | This computer only |

Each teammate's computer gets a local address of its own, such as `127.88.12.7:4759`. On macOS it is `localhost:4759`. Browsers share sign-ins between the ports of one address, so this keeps your sign-in here away from their computer. Use the address your app shows when you connect an agent or run `counterpart login`.

To close Counterpart from a script, start the program again with `--quit`. On Windows that is `counterpart-desktop.exe --quit`.
