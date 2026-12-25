# Asking for something

A request says what you need from another part of the project. A person agrees, an AI builds it, and it is tested before anyone receives it.

## Ask

Tell your own agent in plain words:

```
I need log in from Omar's side. Email and password in, a token back.
```

Or open **Requests** in the web app and press **Ask for something**.

A good request has:

| Part | Example |
|---|---|
| What and why | "People log in with email and password, so the app can show their orders" |
| What should happen when something goes wrong | "A wrong password gives 401 and a short message" |
| Example calls | The exact call your code will make, and the answer it needs |

Your agent looks in the real code first. It also shows open requests that look the same.

## Example calls

They are the test, and later the [promise](promises.md).

```json
{
  "name": "logs in",
  "method": "POST",
  "path": "/login",
  "body": { "email": "a@b.c", "password": "correct horse" },
  "expect": { "status": 200, "json": { "token": "<string>" } }
}
```

Where a value changes each time, write its type instead:

| Write | Matches |
|---|---|
| `"<string>"` | Any text |
| `"<number>"` | Any number |
| `"<boolean>"` | `true` or `false` |
| `"<array>"` | Any list |
| `"<object>"` | Any object |
| `"<any>"` | Anything, as long as the field is there |

Only the fields you write are compared. Extra fields in the answer are fine. A request can have at most 30 calls. They work for HTTP only. For other work, the project's own checks are the test.

## What the states mean

| State | Means | Whose turn |
|---|---|---|
| Waits for approval | Nobody has agreed yet | The teammate |
| Waits for earlier parts | It is part of a [goal](goals.md), and another part comes first | Nobody |
| Approved | Next in line. It starts when the builder's computer is on | Nobody |
| Building | The AI works in a separate copy | Nobody |
| Has a question | Something important is unclear | You |
| Needs reading | It changes scripts, existing tests or packages, so a person reads it before it runs | The teammate |
| Being checked | It works on their computer, and yours is testing it | Nobody |
| Ready to merge | The server agent opened a pull request | Whoever merges on GitHub |
| Working | Everyone has it | Nobody |
| Did not work | Your computer found a problem | Either of you |
| Build failed | The AI could not finish it, or the checks still failed after three rounds | The teammate |
| Declined, Cancelled | It ended | Nobody |

If you answer a question, the teammate approves again, because an answer can change what gets built.

## What you can do with a request

| Button | Who | Does |
|---|---|---|
| Approve | The person who is asked | Lets their AI build it |
| I have read it, run it | The person who is asked | Lets a build that needed reading run its checks |
| Ask for changes | The person who is asked | Sends the build back with your words |
| Decline | The person who is asked | Ends it. You can say why |
| Let my own AI build it | The person who asked | For when the teammate is away |
| Pass on | Either of you, or an admin | Gives it to somebody else |
| Check again on my computer | The person who asked | Repeats a check that failed on your side |
| Cancel | The person who asked, or an admin | Ends it, also while it is being built |

If you asked "anyone", the first person who approves it builds it. For the server agent, anyone who may build can approve.

A request that you build with your own AI is tested on one computer only. Its history says so.

## What always needs reading

An AI's work waits for a person when it changes one of these:

| Change | Why |
|---|---|
| The commands in `package.json` | They run on your computer |
| Packages or lock files | New code from the internet |
| An existing test, changed or deleted | A test could be made weaker |
| Scripts, Dockerfiles, Makefiles, `*.config.js` | They can run commands |
| Files outside the folders that a [rule](rules.md) allows | You set that limit |

New tests do not wait. A request can never change `counterpart.json`, `AGENTS.md`, `CLAUDE.md`, `GEMINI.md`, or files in `.github`, `.husky`, `.vscode`, `.cursor`, `.idea` and `.devcontainer`.

## While you wait

```
counterpart standin --port 4800 --to http://127.0.0.1:3000
```

Point your app at `http://127.0.0.1:4800`. Calls you asked for get the agreed answers. Everything else goes to your real app at the address after `--to`. New requests are picked up while it runs.

## Ask the server agent instead

Type it on the Overview page and press **Build it**. See [The server agent](server.md).
