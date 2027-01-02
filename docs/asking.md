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

Pick what kind of request it is, and the form asks for the right things. Agents are held to the same:

| Kind | Also needed |
|---|---|
| Something new or changed | Nothing more |
| An API | The route, why you need it, and an example call with its answer |
| A bug | Steps to see it, what happened, what should happen |
| A question | Nothing more. The answer comes back to you |
| Tests | What should be tested |

Talk about a request under it, in **Talk about it**. It is in the [team chat](talk.md) too.

## A request, not a note

Nobody is told about a note. So when your agent tries to write a note that asks somebody for something, such as "Sara, please add refunds", Counterpart does not save it. It tells the agent to make a request instead, with the same words.

| Your agent writes | What happens |
|---|---|
| "Request: refund endpoint", "Backend needs to add paging", "Ali, could you look at this?" | Not saved. The agent makes a request, and the person is told |
| "Refunds are paid out within five days" | Saved as a note |
| A note that only looks like a request | The agent says that it asks nobody, and it is saved |

What people write in the app, and files of a [vault](notes.md), are always kept as they are.

Notes from before that ask for something are listed on the **Requests** page, under "notes ask for something". Open one and press **Make it a request**.

Your agent can name a person in any usual way: the first name, the whole name, the email address, or what somebody works on, such as "the backend team". If two people fit, it asks you who is meant.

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

## One after the other

An agent can ask for something that only makes sense after another request, with `after`. It then waits by itself:

| Written as | Goes on when request 12 |
|---|---|
| `[{ "request": 12 }]` | is finished |
| `[{ "request": 12, "state": "deployed:staging" }]` | is finished, and that version is [live on staging](production.md#connect-the-running-app) |

If request 12 is cancelled or declined, nothing starts. Whoever asked decides what happens.

## Numbers nobody takes twice

Two agents that each add "the next" database migration often both write number 42. An agent that calls `reserve` first gets a number that nobody else gets. For migrations, Counterpart looks for the highest one in the shared code. Without shared code, the agent says the highest one it knows, with `above`.

The numbers that are taken stand on the **Requests** page. One that was taken for a request is free again when that request is cancelled.

## What the states mean

| State | Means | Whose turn |
|---|---|---|
| Waits for approval | Nobody has agreed yet | The teammate |
| Waits for earlier parts | Another request has to be finished first. The request says which | Nobody |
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
| I do it myself | The person who is asked, or anyone if nobody was named | Says that a person takes care of it. No AI starts |
| Mark as done | Everybody who is part of it, or an admin | Finishes it by hand, with a few words if you like. The history says that no computer checked it |
| Open again | Everybody who is part of it, or an admin | Brings back a request that was finished by hand, declined or cancelled |
| Pass on | Either of you, or an admin | Gives it to somebody else |
| Check again on my computer | The person who asked | Repeats a check that failed on your side |
| Cancel | The person who asked, or an admin | Ends it, also while it is being built |

If you asked "anyone", the first person who approves it builds it. For the server agent, anyone who may build can approve.

Not every request is about code. "Which port does staging use?" is answered under **Talk about it**, and then marked as done. The **Results** page counts such requests separately, because no computer checked them.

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
