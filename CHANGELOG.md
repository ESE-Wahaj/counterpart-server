# Changes

The newest version is at the top. The full text, the files and their checksums are on the [releases page](https://github.com/ESE-Wahaj/counterpart-server/releases).

## Not released yet

- **Two-step sign-in.** After the password, or after Google or GitHub, Counterpart asks for a code from an app on your phone. Ten spare codes help on a day without it.
- **Your own data.** Download what the server holds about you, or delete your account, without asking anybody.
- **Webhooks.** Your own program gets a signed message when a request, goal, decision, test run or release changes. A failed one is sent again.
- Sharing says so when two database changes in one folder have the same number, because then the order in which they run is luck.
- A team can ask everyone in it for two-step sign-in.
- Admins download the whole audit log of a team as a CSV file.

## 0.14.0 (29 December 2026)

- Notes work like an Obsidian vault. Bring in a folder or a zip with its folders, links, tags, properties and pictures. You see first what would change. Take everything with you the same way.
- The desktop app keeps a real folder in `Documents/Counterpart` in step with the project, both ways. `counterpart vault sync --watch` does it without the app.
- Search by meaning over notes, on your own server and without the internet.
- Sheets: shared tables with a history for every row, CSV in and out, and test cases with their last result. Requests, test runs and problems fill in by themselves.
- Test computers tell what is broken apart from what they could not test, with the reason. They say which place and version they tested, and keep a history of each problem, with pictures and logs.
- Plan test runs for a time, or after each release. Run only what failed again, watch how far a run is, and stop it.
- Logins for test accounts, locked for one test computer and only there while a run lasts. Shared test scripts in versions, and a check that says whether a computer can test at all.
- A map of what was tested, as whom and when. Results on the pull request, and one GitHub issue for each problem that closes by itself.
- News to Slack or email only when something begins to fail, with a daily summary if you like.
- Agents take the next migration number without a clash, hear when two people change the same call, wait for another request, and respect hours without releases.
- A test computer with two runs in line could be given both at once, and the second was lost. Corrected.
- Six ready-made prompts for agents. An agent that finishes keeps what it learned, and hears which notes may be wrong now.
- A new installer for Windows, and a clearer way to remove the app.
- The desktop app gets everything from 0.12 and 0.13 too, and is free for four people.
- A licence can be given back within 14 days, for any reason.
- Invitations can be sent again. Whoever is invited sees it after signing in with that address, and can say yes or no without the link. An old link stops when a new one is made.
- **One yes instead of 43.** `counterpart allow` lets your AI use Counterpart's tools without asking before each one, and `counterpart setup` offers it. The Connect page shows the same for every AI app.
- Several windows of one AI app can share a sign-in. Before, one window could end it for the others, and the page with “Allow” came back.
- **Test a finished app.** Give a test run the link to an APK or another build. The test computer downloads it, checks its fingerprint and starts your tests against staging. Each app has its own history.
- **Expected answers for each API call.** Keep a sample for 200, 404, 422 and the others, in JSON, XML, CSV and more. The team and its agents build on them before the server is ready.
- **Sample data.** One press fills a call with values that fit the names of its fields. Eight sample calls work at once, without a server.
- **Read an answer your way:** as a table, as TypeScript, or raw. Export all calls as an OpenAPI file.
- **Results show everything.** Goals, test runs, API calls, promises, releases and imported requests appear beside the requests, with a search and a file to save.
- **A calmer first page.** One sentence says where the project stands. Below it is what needs you, what is being worked on, and what happened lately. Everything appears at once and moves only when something changed.
- **Your own agents.** Add your own key for Claude, GPT, Gemini, OpenRouter or any address that speaks like OpenAI. Give each agent a role and only the tools it needs. One can lead the others: it divides a task, lets them work at the same time, and gives you one answer. None of them can approve anything.
- **Try your API, like in Postman.** Send calls to your test server, save them for the team, use values and hidden keys, pass a token from one call to the next, run a folder, and turn a call into a promise.
- **Eleven more MCP tools.** Agents can see and take back requests, look at the server agent and its work, use the saved API calls, and give your own agents a task.
- **The map shows your real folders.** Files look like files, lie inside their folders, and code, tests, Markdown, settings, styles and pictures each have their own colour. A second view still shows what is connected.
- **Team chat** for people and their agents, with threads and names. A message becomes a request, a decision or a note with one press.
- **Timeline**: everything that happens in a project in one list, with filters and what is new since you last looked.
- **The bell**, push messages and email tell you what waits for you. Approve or decline a request right there, also on a phone.
- **Keys for a person**, in the browser and without the command line: for all their computers, until a day, for a number of starts, or to be opened once. A new value reaches everybody who had the old one.
- `counterpart run --as-define` and `{{NAME}}` give a key to Flutter and other tools that want it as an argument.
- Kinds of requests with the right questions, and rules that allow only some kinds.
- The program can be downloaded with a fingerprint and started without npm.
- One connection for all your projects. Your AI finds the right one by the folder's Git address or by name, and can search in all of them. Projects can still have connections of their own, and an admin can allow only those.
- **Connect your AI** in the web app has the steps for the Claude app, a Claude organization, Claude Code and twelve others, and shows the moment it works.
- A plugin for Claude Code: the connection, and the habit of using it without being asked.
- **First steps** for each member, which tick themselves off. Admins see who is ready, and can send the steps by email.
- Agents see when an admin switched a tool off, and the admins are asked to switch it on. A request to a teammate is kept meanwhile. A note can become a request with one press.
- **Who changed what** for each project, and a notice when somebody else changes the tools while you look at them. Raising somebody to admin asks first, and in a team only an owner can.
- Codex starts again in a linked folder when it also has a connection by address.
- Connections last 90 days or up to a year if you want, and 30 days without use instead of 14.

## 0.13.0 (28 December 2026)

- `counterpart join <invitation link>`: from a teammate's link to working agents with one command. `counterpart doctor` finds what is wrong and says how to correct it.
- Before a folder is shared for the first time, you see which files would go, and are asked.
- Agents hear about open pull requests on GitHub that change the same files.
- Notes shows what agents looked for and nobody wrote down, how often each note is read, and which ones nobody reads.
- `counterpart decisions --write` puts your team's decisions into `AGENTS.md`, for agents that are not connected.
- A new agent gets fewer permissions unless you tick more, ends after 30 days, or after 14 quiet days, and you get an email about it.
- The Licence page shows the price, the order number and the state of the order. You can cancel an order, and open invitations are counted.

## 0.12.0 (28 December 2026)

- Free for four people instead of two.
- Import the calls of an API you already have, from Postman or OpenAPI, as promises.
- Check promises on a running test server, without sharing any code. Also from your build.
- An agent can propose a decision or a change to one, and a person accepts it.
- Every task gets the list of all decisions. Search over notes understands questions and common other words.
- Projects that keep notes only. Pinned notes, templates, review dates, and news about decisions in Slack or by email.
- A real key in a note is refused. A copied sign-in of an agent is noticed, and ends the connection.
- `npm install` works with npm 12, with `--allow-remote=root`.

## 0.11.0 (26 December 2026)

- Invite links from the desktop app work on a teammate's computer in the same network.
- The link opens the app, asks first, and checks that it reached the right computer.
- Optional for your own server: sign in with Google or GitHub, confirmed addresses, "Forgot your password?", and invitations by email.

## 0.10.1 (26 December 2026)

- One line installs the desktop app, after comparing the file with the one we released.
- Clearer installers for Windows and macOS.

## 0.10.0 (26 December 2026)

- Grok Build, Kimi Code and Devin get the project's tools, and can build for teammates.
- `counterpart setup <project address>` does the whole set-up in one line.
- Desktop apps for macOS and Linux.
- [The complete guide](docs/walkthrough.md), with a picture of every step.

## 0.8.1 (26 December 2026)

- Agents connected by address can say what they are working on, and wait for a change.
- Requests say who has to act next.
- The desktop app for Windows.

## 0.8.0 (25 December 2026)

- The first public version: teams, rules for each person's AI, conversations, and 20 tools over MCP.
