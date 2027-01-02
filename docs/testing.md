# Test computers

A computer of your own tests the project, with a script, an AI agent or both. Only the results come to Counterpart. The code stays with you.

You get these things:

| | |
|---|---|
| A history | Every run with the place and version it tested, what passed, what failed, what could not be tested, and pictures of each problem |
| An honest list | What is broken is kept apart from what the computer could not test, with the reason |
| A warning in time | An agent that calls `get_context` for the checkout hears what is broken in the checkout |
| Runs when you want them | You, or your agent, ask for staging, a branch or a pull request to be tested now. Or every night, or after each release |
| Nobody forgets a dead machine | The team is told when the computer has written nothing for too long |

It works in every project, also in one that keeps [notes only](notes.md#notes-only).

## Add one

An admin opens **Tests**, then **Add a test computer**, and gives it a name such as `Test PC`. The app then shows its key once, with every line to paste on that computer.

The test computer is not a person and takes no seat of your licence. Its name stands on everything it writes, with the label **Test computer**.

| It may | It may not |
|---|---|
| Read notes, decisions and test results | Read code, secrets, requests or conversations |
| Write notes, and change its own | Change a note that somebody else wrote |
| Propose a decision, for a person to accept | Accept anything, or ask a teammate for work |
| Report test runs | Ask for runs, or change settings |

Its key does not end by itself, because nobody sits there to renew it. **New key** ends the old one at once. **Remove** ends it for good and keeps what it wrote.

## Connect it

On the test computer, set two values. On Windows, in PowerShell, then open a new window:

```powershell
setx COUNTERPART_PROJECT "https://your-server/team/project"
setx COUNTERPART_TOKEN "paste the key here"
```

On macOS or Linux, in the file your shell reads, such as `~/.profile`:

```bash
export COUNTERPART_PROJECT="https://your-server/team/project"
export COUNTERPART_TOKEN="paste the key here"
```

Then connect its agent once.

**Claude Code**, in PowerShell. On macOS and Linux, write `$COUNTERPART_TOKEN` instead of `$env:COUNTERPART_TOKEN`:

```powershell
claude mcp add --scope user --transport http counterpart https://your-server/mcp/team/project --header "Authorization: Bearer $env:COUNTERPART_TOKEN"
```

**Codex**:

```
codex mcp add counterpart --url https://your-server/mcp/team/project --bearer-token-env-var COUNTERPART_TOKEN
```

## Let its agent work alone, safely

Nobody is there to press "yes" when an agent runs by itself. Allow the few tools it needs, by name. Do not switch all its checks off: then a page it opens could make it do anything on that computer.

**Claude Code.** Name the tools in the command. Whatever is not named is refused, and the agent goes on without it:

```
claude -p "Test every app as each role, then report with Counterpart" --permission-mode dontAsk --allowedTools "mcp__counterpart__*" "mcp__playwright__*"
```

**Codex.** Say in its settings, `~/.codex/config.toml`, that the browser's tools need no question:

```toml
[mcp_servers.playwright]
command = "npx"
args = ["@playwright/mcp@latest"]
default_tools_approval_mode = "approve"
```

```
codex exec "Test every app as each role, then report with Counterpart"
```

`approve` lets every tool of that one server run without a question. To allow fewer, list them under `enabled_tools`. Codex keeps the rest of its protection, and `codex exec` may only read files unless you add `--sandbox workspace-write`.

These are the settings of Claude Code and Codex as of December 2026. The example uses [Playwright](https://github.com/microsoft/playwright-mcp) as the browser. Any other works the same way, with its own name.

Three more habits keep it safe:

- Use a computer, or at least a user account, that holds nothing important.
- Use accounts made for testing. Never your own, and never a real customer's.
- Start it once by hand and watch, before you plan it for the night.

## Test cases

Write what must work into the sheet [Test cases](sheets.md#test-cases). The test computer's agent reads it with `read_sheet` and reports each case. The last result then stands beside each one.

## Report a run

An agent does it with the tool `report_tests`. It is told how when it connects, so "report with Counterpart" is enough.

A script does it with a file:

```
counterpart tester report result.json
```

```json
{
  "target": { "place": "staging", "url": "https://staging.example.com", "version": "ab12cd34ef56" },
  "passed": 412,
  "failed": 1,
  "blocked": 33,
  "blocked_cause": { "code": "no_browser", "text": "The browser tools asked for approval" },
  "minutes": 42,
  "summary": "Every app, as customer, seller and admin.",
  "areas": [
    { "area": "Checkout", "role": "customer", "passed": 38, "failed": 1 },
    { "area": "Reports", "role": "admin", "blocked": 12 }
  ],
  "problems": [
    { "key": "checkout/pay-button", "title": "Pay button does nothing", "area": "Checkout",
      "files": ["web/src/checkout/pay.tsx"],
      "detail": "As a customer: two things in the cart, open it, press Pay. Nothing happens.",
      "attachments": ["shots/pay.png", "logs/pay.log"] },
    { "title": "Export a report", "area": "Reports", "blocked": true }
  ]
}
```

| Field | Means |
|---|---|
| `passed`, `failed`, `blocked` | How many. Blocked could not be tested. At least one of the three is needed |
| `blocked_cause` | Why: `no_browser`, `login_expired`, `needs_approval`, `env_down` or `other`, with a few words. One problem can have its own, as `cause` |
| `target` | Where the app was running: `staging`, `production` or `preview`, with its address and version |
| `commit`, `branch`, `pull` | The code that was tested. Without `target`, `branch` and `pull` it is the main branch |
| `areas` | Which parts were tested, and as whom. They fill the map **What was tested** |
| `partial` | `true` if only a part was tested. Then nothing is said about the rest |
| `works_again` | Keys or titles of earlier problems that work now. Only needed in a partial run |
| `agent`, `minutes`, `summary`, `url` | Who tested, how long it took, a few sentences, and a page with more |
| `problems` | One for each problem. Only `title` is needed |

In a problem, `area` and `files` decide who hears about it. `note` is the title of a note with more, and `link` is a web address.

**Give each problem a `key`**, such as `checkout/pay-button`: small letters, digits and `- . _ /`. It is how the next run knows the same problem, also when an agent words the title differently. Without one, the title is compared, and only numbers in it may change.

Anything that looks like a key or password is blanked out.

### Where it tested

If your build [reports its deployments](production.md#connect-the-running-app), you only write `"target": "staging"`. Counterpart then knows which version was live there and since when, and shows it on the run. **Production** shows for each place whether the version that is live now was tested.

Staging, production and preview each have a history of their own. A good run on staging says nothing about production.

### Pictures and logs

Name the files under `attachments`. `counterpart tester` sends them after the result.

| | |
|---|---|
| Kinds | PNG, JPEG, WebP and GIF pictures, and plain text |
| Size | 2 MB each, 20 for each run |
| Kept | 30 days, then deleted |
| Hidden in text | Values that look like keys, and the [logins](#logins-for-test-accounts) this computer was given |
| Not checked | What a picture shows. That is one more reason to use test accounts only |

Add one later with `counterpart tester attach 12 checkout/pay-button shot.png`. An agent sees the names of the files and the last lines of a log. An admin can switch pictures and logs off at the bottom of the Tests page. That deletes the ones that are there.

## What counts as broken

A full run replaces the one before it, on the same branch and place. What it does not name any more works again. A partial run only adds what it found, and removes what it names under `works_again`.

**What could not be tested is not broken.** It stands in a list of its own, grouped by its reason, such as "33 tests: no browser". It cannot be pressed **Solved**, it opens no issue, and it hides no older failure: a run that could not test the checkout says nothing about the checkout.

**What fails only sometimes** stands apart too. If a problem has both passed and failed on the same version, it counts as broken only after two failures in a row. The small marks beside a problem are its last 30 runs, and **Since** names the first version that failed.

Somebody can press **Solved**. If a later run sees the problem again, it comes back.

Other branches and pull requests have their own history. Their problems count for seven days.

Agents hear about problems in `get_context`, `start_work` and `project_brief`, under `broken_on_last_test_run` or `last_test_run`. A problem belongs to a piece of work if it is in the same file or folder, the same area, or uses the same words. `get_context` also says when that part of the app last passed, on which place and version.

## Run tests when somebody asks

Start this on the test computer, in the folder with your tests, and keep it running:

```
npm install -g --allow-remote=root https://your-server/counterpart.tgz
counterpart tester --run "node run-tests.mjs"
```

Now press **Test something now** on the Tests page, or tell your own agent "have staging tested" or "have pull request 12 tested". The program starts your command and gives it these values:

| Value | Holds |
|---|---|
| `COUNTERPART_RUN` | The number of the run |
| `COUNTERPART_BRANCH` | The branch, or nothing for the main one |
| `COUNTERPART_PULL` | The number of the pull request, if it is one |
| `COUNTERPART_COMMIT` | The commit, if the server knows it |
| `COUNTERPART_BUILD` | The downloaded app, when the run is for a [finished app](#test-a-finished-app). Otherwise empty |
| `COUNTERPART_BUILD_NAME`, `COUNTERPART_BUILD_URL` | Which app it is, and where it came from |
| `COUNTERPART_TARGET` | `staging`, `production` or `preview`, or nothing for code of a branch |
| `COUNTERPART_TARGET_URL`, `COUNTERPART_TARGET_VERSION` | Its address and version, if they are known |
| `COUNTERPART_ONLY` | Keys of the problems to look at again, with commas between them, or nothing for everything |
| `COUNTERPART_SECRETS_DIR` | A folder with the [logins](#logins-for-test-accounts) for this run |
| `COUNTERPART_ASKED` | What to look at, in the words of the person who asked |
| `COUNTERPART_RESULT` | Where your command writes its result file, in the form above |

Your command gets the branch, runs the tests, and either writes the result file or lets its agent call `report_tests` with the number of the run. This is a whole `run-tests.mjs` for an agent and a pull request on GitHub:

```js
import { execSync } from "node:child_process";
const { COUNTERPART_PULL: pull, COUNTERPART_BRANCH: branch } = process.env;
const run = (line) => execSync(line, { stdio: "inherit" });
run("git fetch origin");
if (pull) run(`git fetch origin pull/${pull}/head`);
run(`git checkout --detach ${pull ? "FETCH_HEAD" : branch ? `origin/${branch}` : "origin/main"}`);
run(`claude -p "Test every app as each role. Look at COUNTERPART_ASKED for what matters, then report with Counterpart" --allowedTools "mcp__counterpart" "Bash"`);
```

- One run at a time. The others wait in line, and the page says which place each has. If two people ask for the same, both get the result of one run.
- **Stop** on the page stops the command.
- To show how far a run is, let your command print a line such as `counterpart: 12/40 Checkout as cashier`. No other line leaves the computer.
- **Run what failed again** on a run, or **Test again** on one problem, runs only that. Write a question beside it, such as "why does this fail? Try it as a manager". The computer's agent reads it, and its answer comes with the result.
- A command that ends without a result, or takes longer than two hours, shows as **No result**. Change the time with `--minutes 300`. What it printed stays on your computer.
- With `--no-wait` the program looks once and ends, for a computer that already has its own schedule.

### Who may start a run

People who can write in the project can. A run that an **agent** asks for waits until a person presses **Let it run**. An admin can change that for each test computer, separately for staging, preview, production and the code of a branch. A sensible start is staging without a question, and the rest with one.

Testing the code of a branch executes that code on your computer. Do not test pull requests from strangers on a computer that holds anything important.

## Plan runs

Press **Plan a run** on the Tests page.

| When | For example |
|---|---|
| At a time | Staging every night at two, in the time zone of your team |
| After each release | Staging as soon as your build reports it as live. Several quick releases become one run of the newest |

For production you can choose that a person says yes each time. If a planned run has not happened an hour later, the team is told once, with the reason. A time that a change to summer time skips is left out that day.

## Check that it can test

A run that finds no browser wastes a night. Give the program a short check of your own, and it asks it every half hour:

```
counterpart tester --run "node run-tests.mjs" --check "node ready.mjs"
```

The check gets the same `COUNTERPART_SECRETS_DIR` and writes this into the file `COUNTERPART_RESULT`:

```json
{ "capabilities": {
    "browser": true,
    "unattended": true,
    "accounts": ["staging"],
    "login_valid_until": { "staging": "2027-01-31" } } }
```

Leave out what you do not know. The Tests page then shows **Ready**, or what is wrong. Somebody who asks for a run that cannot work hears why at once, for example "it has no test accounts for production". `counterpart tester check --run "node ready.mjs"` runs it once.

## Test a finished app

For apps on a phone, or anything else that is built somewhere else. Your mobile team needs no branch in this repository.

1. Put the APK (or another file) where the test computer can download it, such as a release on GitHub or your build service.
2. On the Tests page press **Test something now** and choose **A finished app**. Give the link and the app's name, and pick the server it should talk to.
3. The test computer downloads it and starts your command. The file's path is in `COUNTERPART_BUILD`.

An agent does the same with `ask_for_tests`:

```json
{ "build": { "url": "https://example.com/rider-1.4.apk", "name": "rider" }, "target": "staging" }
```

Your command decides what happens then. For an Android emulator that is already running:

```
adb install -r "$COUNTERPART_BUILD" && node run-app-tests.mjs
```

On Windows, write `"%COUNTERPART_BUILD%"` instead.

- Each app has its own history, apart from your code.
- When an agent asks, a person **always** has to approve it, because a program from the internet is started.
- Give the file's SHA-256 if you have it. If the file is another one, it is not started.
- The link has to start with `https://`. Everyone in the project sees it, so use one without a password in it.
- Up to 1 GB. The file is deleted when the run ends. Counterpart does not start an emulator for you.

## Logins for test accounts

Do not write test logins into notes or messages to an agent. Press **Logins** beside the test computer, or use a command on a computer that is linked to the project:

```
counterpart secret set STAGING_LOGIN
counterpart secret grant STAGING_LOGIN --test-computer "Test PC"
```

| | |
|---|---|
| Who can open it | Only that test computer. It is locked before it leaves your browser or computer, so the server cannot read it |
| Where your tests find it | As a file with that name in `COUNTERPART_SECRETS_DIR`, for example `STAGING_LOGIN` |
| When | Only while a run or a check lasts. Then the folder is deleted |
| In what the run prints and sends | Hidden: the whole value, and everything in it that is named like a password, token or key |
| Taking it back | **Take away**, or `counterpart secret revoke STAGING_LOGIN --test-computer "Test PC"`. The next run does not get it |

Write it as lines such as `USER=…` and `PASSWORD=…`, or as JSON.

Know the limit: the tests must read the login to use it, so an agent that may open files on that computer could read it too. Let a script sign in and hand the agent an open browser, if that matters to you. And whatever was given once may be remembered, so change the password at its source after you take it away.

The computer keeps its lock in its own data folder. After a new installation of the computer, its logins have to be given again. The program says so.

## Keep the test scripts in one place

Send the folder with your tests once, and every test computer that starts with `--kit` runs that version:

```
counterpart tester kit push testlab/
counterpart tester --kit --run "node run-tests.mjs"
```

- A new version waits until an admin has looked at its files on the Tests page and switched it on. These programs run on your computer.
- Each run shows which version it used. **Use this one** goes back to an older one. The last five are kept.
- 300 files, 5 MB. `node_modules` and `.git` stay at home, and a file such as `.env` stops the whole thing.
- What your scripts install into the folder stays there between runs.

## On GitHub

If the project is connected to [GitHub](github.md):

- Each result stands at its commit and on its pull request, as `counterpart/test-pc` with the name of your computer. Make it required in GitHub if nothing may be merged without it.
- Switch on **Open an issue on GitHub for each new problem** at the bottom of the Tests page. There is one issue for each problem and place. It closes when the problem works again, and opens again if it comes back.

Issues need one more permission, **Issues: read and write**. A connection made before version 0.14 does not have it. The switch tells you if it is missing.

## Hear about it

Under **Settings**, **News for the team**, an admin chooses what goes to Slack and to email: a test that begins to fail, one that works again, and many errors at once in the running app. Choose the places and parts of the app that matter, and one summary a day if you like. A problem that stays open is told once, not every night.

WhatsApp has no address that Counterpart could write to. Teams, Discord and others work if they take messages in Slack's form.

## When it goes quiet

If the computer has written no note and no result for 26 hours, the team is told once, and once more when it writes again. Choose another time, or never, for each computer.

The message goes to the chat channel under **Settings**, **News for the team**, and by email to the project's admins, if you leave that on. It also stands on the Tests page and the overview. Being connected is not enough: a machine that waits but writes nothing is missed too.
