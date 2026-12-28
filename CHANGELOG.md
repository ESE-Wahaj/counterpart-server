# Changes

The newest version is at the top. The full text, the files and their checksums are on the [releases page](https://github.com/ESE-Wahaj/counterpart-server/releases).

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
