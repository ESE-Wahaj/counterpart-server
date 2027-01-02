# Your account and team

One account can be in many teams. You see a project only if you were added to it, or if you manage the team it belongs to.

## Make an account

| The server | How you get in |
|---|---|
| Is open, such as [counter-part.org](https://counter-part.org/signup) | Press **Create an account** on the sign-in page. You get a space of your own. Nobody sees it until you invite them |
| Needs an invitation | Open the link a teammate sent you, and make the account there |
| Is brand new | The first account made on it becomes the admin of the server |

A password needs at least 10 characters.

| | On counter-part.org | On your own server or in the app |
|---|---|---|
| Google and GitHub | Yes | If the server [is set up for it](sign-in.md) |
| Your email address | You confirm it once with a link we send | Not checked, unless it is set up |
| Forgot your password | **Forgot your password?** on the sign-in page sends you a link | The admin of the server makes you a link |

**One email address is one account**, whichever way you sign in.

| You have | You try | What happens |
|---|---|---|
| Google | Your email and a password | The page tells you to use Google, or sends you a link to add a password |
| Google | Create an account with the same email | You are told that you have one, with the button to open it |
| A password | Google or GitHub with the same email | It opens the same account. You get an email that says so |
| Any of them | Forgot your password? | The link sets a password. Google and GitHub go on working |
| A Gmail address with a dot in it | The same one without the dot | The same account, because Gmail ignores dots |

Does your GitHub use **another** email address? Sign in the usual way first, then open **Account** and press **Connect** next to GitHub. From then on it opens the same account. If that GitHub already has its own Counterpart account, it cannot be connected.

## Teams and projects

A **team** is a group, class or company. It holds projects and people. A **project** is one piece of software.

Web addresses follow the same order: `https://your-server/team/project`.

## Invite people

1. Open **People** in the project and press **Invite**.
2. Type their email address. If the server can send email, Counterpart sends them the link. Without an address you get a link that anybody can use, so send it privately.
3. Choose what they can do and what they work on. You can also set a [rule for their AI](rules.md).

| Setting | Meaning |
|---|---|
| Their email | Only the account with this address can use the invitation, and only once |
| How many people can use it | For a link without an address: 1 to 200. Normally 1 |
| They can | What the person may do. See the table below |
| What they work on | Agents read this to know who to ask. Write "web and API", not "developer" |

The invitation works for 7 days. The person sees the role, the work and the rule before they join.

### When nobody came yet

Under **People** you see everybody who was invited and is not here yet. An invitation that ended or was refused stays there for 30 days.

| Button | What it does |
|---|---|
| Send again | Sends a new email with a new link, for 7 new days |
| New link | Gives you a new link to send yourself |
| Withdraw | Ends the invitation at once |

A new link always ends the old one. You can also press **Invite** again with the same address: the person then has one invitation, with your newest choices. One address gets at most a few emails a day. After that you still get the link.

An invitation also ends when the person who made it may not invite people any more. Another admin can send it again.

### When you are invited

Sign in with the invited address. The invitation is on your first page and under **Account**, also if you never got the email. You see who invites you and what you get, then press **Join** or **No, thanks**. The team sees if you said no.

After you join, **First steps** opens and leads you to a working AI, one step at a time. See [Connect your AI](connect.md#first-steps-for-each-member).

This needs a server that checks email addresses, such as counter-part.org. Elsewhere, open the link you were sent.

## Roles

| In a project | Can |
|---|---|
| Read and ask | Read everything, and make requests |
| Build and share | Also share code, build, and approve what is asked of them |
| Everything | Also manage people, rules, GitHub and the server agent, and delete the project |

| In a team | Can |
|---|---|
| Member | See the projects they were added to |
| Admin | Do everything in every project, invite people, read the audit log |
| Owner | The same, and make other owners |

Only an owner can make somebody an admin of the team. The app asks before anybody becomes an admin. **Settings**, **Who changed what** shows the project's admins every change to people, tools and rules, with name and time.

## Remove somebody

Open **People** and press **Remove**.

- Their computers and tokens stop working in the project at once.
- Requests they were building go back to the team. Requests they made are cancelled.
- Code that is already on their computer stays there. Change the secrets they knew.

## Your computers and browsers

Open **Account** to see every browser and computer that is signed in, and press **End** next to one you do not know or have lost.

| Kind of access | Ends after |
|---|---|
| Browser | 30 days |
| Terminal sign-in (`counterpart login`) | 90 days. Folders that are already linked go on working |
| Linked folder | When you end it, or leave the project |
| AI for many projects | The time you chose, or 30 days without use |

## Two-step sign-in

Then somebody who learns your password still cannot get in without your phone.

1. Open **Account** and press **Turn on** under **Two-step sign-in**.
2. Scan the picture with an app that makes codes. Google Authenticator, Microsoft Authenticator and most password managers can do it.
3. Type the six digits that the app shows.
4. Keep the ten spare codes somewhere that is not your phone. Each works once.

| | |
|---|---|
| When you are asked | Each time you sign in, also with Google or GitHub, and after you set a new password |
| When you are not asked | In the desktop app and the terminal. They let you in through a browser where you are signed in already |
| You have no phone with you | Type a spare code instead of the six digits |
| You lost the phone and the codes | The admin of the server opens the control room, **People**, and picks **Turn off two-step sign-in** for you. You get an email about it, if the server sends email |
| You have your own server | It needs `SERVER_KEY`. See [Run a server](deploy.md) |

### For the whole team

An owner can ask everyone for it: open the team, **Settings**, **Two-step sign-in for everyone**. You see who does not use it yet.

| Who | What happens |
|---|---|
| Uses it already | Nothing changes |
| Does not use it | The team stays closed for them, and for their computers and agents, until they turn it on. Nothing is deleted |
| Joins later | The same |
| You | You have to use it yourself first |

Test computers and the team's own agents keep working, because their keys belong to no person.

## Download the audit log

The log of a team holds who invited, changed, removed or opened what. Admins open the team, **Audit log**, and press **Download all**. You get a CSV file for Excel or for whoever checks your team. The download is written in the log too.

## Forgotten password

Press **Forgot your password?** on the sign-in page, and you get a link by email. If the server sends no email, ask the person who runs it. They make a link that works once, for one hour. A new password signs you out everywhere and disconnects every computer. See [The control room](server-admin.md).

## Your data, and deleting your account

Both are at the end of the **Account** page.

| You press | You get |
|---|---|
| **Download my data** | One file (JSON) with your account, teams, sign-ins, requests, goals, notes, messages, sheet rows, conversations and history. Code is not in it. No key or password is in it either |
| **Delete my account** | First a list of what goes and what stays. Then you confirm with your email address, your password, and the code from your phone if you use one |

| Goes | Stays |
|---|---|
| Your name, address, sign-ins and connected computers | What you gave to a team, as from "Someone who left" |
| Your conversations with agents | Teams with other people in them |
| Your own space with its projects, and teams where you are alone | Files on your own computer |

It cannot be undone. Two things have to be settled first: a team needs another **owner** if you are its only one, and nobody else may still work in a project in your own space. Whoever runs the server hands that over before leaving.
