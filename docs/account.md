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
2. Choose what they can do and what they work on. You can also set a [rule for their AI](rules.md).
3. Send the link yourself, privately. If the server can send email, you can type the person's address and Counterpart sends it.

| Setting | Meaning |
|---|---|
| They can | What the person may do. See the table below |
| What they work on | Agents read this to know who to ask. Write "web and API", not "developer" |
| How many people can use it | 1 to 200. Normally 1 |
| Only for this email | The account that uses the link must have this address |

The link works for 7 days. The person sees the role, the work and the rule before they join. Open invitations are listed under **People**, where you can withdraw them.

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

## Forgotten password

Press **Forgot your password?** on the sign-in page, and you get a link by email. If the server sends no email, ask the person who runs it. They make a link that works once, for one hour. A new password signs you out everywhere and disconnects every computer. See [The control room](server-admin.md).
