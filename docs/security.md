# Security

## Signing in

| What | How |
|---|---|
| Passwords | At least 10 characters, stored with Argon2id. Slowed down per account and per address |
| Browser | A random cookie scripts cannot read, stored only as a fingerprint. Ends after 30 days, or at once from Account |
| Terminal | Shows a short code that you confirm in the browser, so no password is typed in a terminal |
| Two-step sign-in | Optional. A code from an app on your phone after the password, or after Google or GitHub. No code works twice, five wrong ones end the try, and more are slowed down. The key for it is encrypted with `SERVER_KEY`, and the ten spare codes are stored only as fingerprints |
| Reset | A one-time link made by whoever runs the server. It ends every session and token of that person |

## Tokens

| Kind | Starts with | Reaches | Ends |
|---|---|---|---|
| Terminal sign-in | `cpc_` | Connecting folders | After 90 days |
| Connected folder | `cpd_` | One project | When ended, or its person leaves |
| Access token | `cpa_` | One project, only the chosen abilities | On a date you set |
| Agent connected by address | `cpa_`, renewed with `cpr_` | One project, only what you allowed on the consent page | After an hour, renewed while used. Ending it stops all of it. Several windows of one app can share it: for 15 minutes after a renewal the older half still works. Used later than that, it counts as copied, and the connection ends for everybody |

Abilities: `code:read`, `code:write`, `requests`, `notes`, `production`. **No token can approve requests, manage people or make tokens.** Only a browser session can, so an agent holding a token cannot approve its own work, or change the rules it works under.

## Roles

| Organisation | Can |
|---|---|
| Owner, admin | Everything in every project, invites, audit log. Only owners make owners |
| Member | Projects they were added to |

| Project | Can |
|---|---|
| Admin | Manage people and tokens, erase content, delete the project |
| Write | Share code, build, approve what is addressed to them |
| Read | Read and ask |

| Server | Can |
|---|---|
| Server admin | Use the [control room](server-admin.md): see all teams, pause, stop, delete, change settings |

The first account on a server becomes its admin. See [what an admin can and cannot see](server-admin.md#what-an-admin-can-see).

Asking for a project you cannot see gives the same answer as one that does not exist.

## Invitations

| Question | Answer |
|---|---|
| What does the server keep? | Only a fingerprint of the link. So nobody can read a link out of it, and a lost one is replaced, not shown again |
| Who can use one? | With an email address: only the account with that address, once. Without: whoever has the link, as often as you chose |
| Who sees one without the link? | Only the person whose address it is for, after that address was confirmed. Everybody else gets the answer "does not exist" |
| When does it end? | After 7 days, when it is used, refused, withdrawn or replaced, and when the person who made it may not invite any more |
| Can somebody who was removed come back? | Not with a link from before. Invitations that wait for them are withdrawn at the same time |
| Who can send one again? | A team's admins, and a project's admins for their own project. Nobody can pass on more than they may give themselves |
| Is it written down? | Making, sending again, accepting, refusing and withdrawing are in the audit log, with a shortened address |

## Secrets

- A value is locked on the owner's computer or in their browser, for each receiving computer and browser (X25519, HKDF, AES-256-GCM). The server keeps only locked copies.
- A browser's private key is made so that no page can read it out, and it stays in that browser.
- Only the owner can give a secret on. No agent can read one or open one, and no token can.
- A secret that is opened once is deleted for that person in the same step, so it cannot be opened twice.
- The number of starts is counted under a lock. Many starts at the same moment do not get past it.
- The limit: the server says which computers belong to whom, and sends the web page that locks. Whoever controls the server could misuse both. See [Secrets](secrets.md#good-to-know).

## Chat and notifications

- What an agent writes always carries the agent's name. It cannot write as the person.
- Messages with a real key in them are refused.
- A push message is empty. It goes only to the push services of Google, Mozilla, Apple and Microsoft.
- An email never approves anything, and shows no address from somebody else's title.
- Kinds of requests are chosen by the agent that asks. A rule for one kind is a convenience, not a wall, so keep the daily number low.

## Running other people's code

- Commands in `counterpart.json` never run until that person has accepted them, and again after every change.
- A build that changes scripts, tests, packages or build settings waits until its owner has read it.
- Requests cannot change `counterpart.json`, CI files or Git settings.
- Files that look like they contain a real key are refused, by the computer and again by the server.
- Private paths such as `.env` and `.git` are refused on both sides, with the same tested rules.

## Rules for AI agents

- Nothing starts without a person until somebody sets a rule.
- For work on a person's computer both the project's rule and that person's own must allow it. The stricter one wins.
- The daily number is counted in the database under a lock, so asking many times at once does not get past it.
- Work outside the allowed folders is not run before a person has read it. The server decides this from the changed files, not from what the agent says.
- An allowed request can still spend the builder's AI allowance and produce unwanted code. Allow few a day, few folders, and for a while.
- Someone who can only read the project never starts anything without a person.

## Agents that connect by address

- Sign-in follows the MCP rules: OAuth with PKCE (S256), exact return addresses, codes that work once, and tokens bound to this server. A token opens one project, or the projects its owner chose. Every call checks the person's role again, so a token never opens more than its owner may see.
- A browser's sign-in is never accepted at the MCP address, and other websites are refused.
- No tool can approve anything or read a secret.
- A new agent may read code, read and write notes, and make requests, unless you change that. Seeing production is off. You choose how long the connection lasts: from 1 day to one year, normally 90 days. One that is not used for 30 days ends by itself.
- An admin can keep connections for many projects out of a project. An AI that sees this project then sees no other one through the same connection.
- You get an email when an agent was connected in your name, if the server can send email.
- Notes and errors come from people and programs. Agents are told to treat them as information, not orders. That lowers the risk of planted instructions, and does not remove it. What removes the worst of it is that a command from an AI waits for a person, unless you allowed that person's AI beforehand. With such a rule, planted instructions could start a build. The checks and the reading of risky changes still apply.

## GitHub

- Access is encrypted with `SERVER_KEY` (ChaCha20-Poly1305), tied to its project, and never shown again. The database alone does not reveal it.
- With the GitHub App, access lasts an hour and covers one repository. You can only pick repositories you may change yourself.
- Messages from GitHub are checked by signature.
- The branch is never overwritten by force. Code from forks is never run.

## The server agent

- It runs apart from the server and the database, with its own key for one project.
- It runs the project's commands only after an admin allowed exactly that text. Changed commands need a new yes.
- The AI's keys are removed from the surroundings of the project's own code before it runs.
- With `bubblewrap` on Linux, the project's code runs in a [locked box](server.md#the-locked-box): no view of home folders, sign-ins, other projects or other programs. The AI itself runs outside it, because it needs its sign-in, and is limited to reading and changing files.
- A plan is data. It can only become requests, after a person approved it, and never commands.
- Notes an agent writes are plain notes, marked with its name. A person decides what becomes a decision.
- Which program builds is picked from a fixed list. A web page can never set a command for it.

## Your own agents and API calls

| Question | Answer |
|---|---|
| How are model keys and hidden values kept? | Encrypted with `SERVER_KEY`, and used only on the server. No page, tool or token returns one |
| Can a key be sent to another address? | No. It belongs to the address it was entered with |
| What may an [agent of the team](your-agents.md) do? | What its admin ticked, and never more than the person who started it. It does not count as a person, so it approves nothing |
| What does it see of private things? | Nothing. Secrets, private conversations and news for one person are left out, because the team can read its answers |
| Where does its input go? | To the maker of the model your admin chose |
| Can a [call](calls.md) reach into the server's own network? | No. The address is looked up and checked first, and redirects are not followed |

## Known limits

Say these openly.

- **On people's own computers, checks are not in a locked box.** Source code an AI wrote for you runs there with your rights. This is the same trust as `git pull` and `npm test`.
- **The server agent has the locked box only on Linux with `bubblewrap`,** and usually not inside Docker. The box does not cut off the network, and has had no outside review. Set `COUNTERPART_BOX=required` if you do not want to run without it.
- Without the box, project code runs as the same user as the agent. Removing the AI's keys from its surroundings stops accidents, not a determined attacker who reads the agent's memory or files. Use a key with a spending limit.
- The live view shows what the agent does to everyone who may see requests. Keys are recognised by their shape, so an unusual one could slip through.
- Anyone who can write to the repository on GitHub can bring code in here, as with any GitHub project.
- An agent that can run any command on your computer can do what you can, including reading your browser's data.
- The server trusts each computer's report that checks passed. This guards against mistakes, not against a teammate who cheats.
- Whoever runs the server could hand out a false key for a new computer. Teams that need more should compare fingerprints in person.
- Whoever has the server's database can read the code and notes in it, whatever the control room shows. Only secrets are locked. Run your own server if that matters.
- Someone who was removed keeps what is already on their computer. Change the secrets they knew.
- Email addresses are not checked, because the server sends no email. With open accounts somebody can sign up with an address that is not theirs. An invitation can be tied to an address, but on an open server that proves little, so send the link privately. Such a server never shows people the invitations for their address. With Supabase every address is confirmed first, and then it does.
- The sign-in and sign-up pages tell a visitor that an address has an account, and which way opens it. See [Sign in and email](sign-in.md).
- Slow-downs for wrong passwords are counted by each server copy separately.
- No outside expert has reviewed this.
