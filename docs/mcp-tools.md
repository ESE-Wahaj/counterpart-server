# MCP tools

These are the tools an agent gets. You do not call them yourself. Say what you want in plain words, and the agent picks one.

No tool can approve a request, change a rule, manage people or read a secret.

## By address

| Tool | Permission | What it does |
|---|---|---|
| `project_brief` | `requests` | People, open requests, decisions, routes, and calls that must keep working |
| `get_context` | `requests` | Everything that matters for one task: notes, code, earlier work, promises, production errors. Always with the list of all decisions |
| `search` | any of `requests`, `notes`, `code:read` | Finds notes, requests, test cases, problems, sheets, files and code by meaning, best answer first, and says which part answers. It runs on the server itself and sends nothing to an AI service |
| `fetch` | `requests` | Opens one thing that `search` found |
| `list_files` | `code:read` | Lists the files of the project or of one folder |
| `read_file` | `code:read` | Reads a file from the newest version, with what uses it |
| `why_file` | `code:read` | Every change to a file, who made it, and the notes about it |
| `what_changed` | `code:read` | Versions shared since a given one |
| `read_note` | `notes` | Reads one note |
| `write_note` | `notes` | Saves a note or handoff. A text that asks somebody for something is not saved: the agent is told to use `ask_teammate`. With `asks_nobody` it says that the text asks nobody. A decision waits until a person accepts it. To replace a text, the agent must have read the newest one |
| `read_sheet` | `notes` | Reads a shared [sheet](sheets.md), or lists them: test cases with their last result, requests, runs, problems, and your own |
| `write_rows` | `notes` | Adds or changes rows, all or none. Can make a new sheet |
| `search_chats` | `notes` | Finds earlier conversations with agents, by word, file or version |
| `read_chat` | `notes` | Reads one, with the versions and requests it led to |
| `save_chat` | `notes` | Keeps the important part of this conversation, only for you until you share it |
| `give_command` | `requests` | Asks the server agent to build or fix something |
| `plan_goal` | `requests` | Sets a goal for the server agent to plan |
| `goal_status` | `requests` | A goal, its plan, and how far each part is |
| `ask_teammate` | `requests` | Makes a [request](asking.md): to build, change, fix, test or answer something. `to` takes a name, an email, or what somebody works on |
| `request_status` | `requests` | One request, its history and test results |
| `answer_question` | `requests` | Answers a question about your request |
| `list_requests` | `requests` | What is open, waits for this person, was asked by them, or is done |
| `withdraw_request` | `requests` | Takes back this person's own request, before anybody builds it |
| `agent_status` | `requests` | The [server agent](server.md): online or not, what it builds, and what waits |
| `watch_work` | `requests` | What an agent does right now on a request or goal |
| `list_agents` | `requests` | The team's [own agents](your-agents.md), and which may be started |
| `run_agent` | `requests` | Gives one of them a task. An admin has to allow it for that agent |
| `agent_run` | `requests` | How far it is, and the result |
| `list_calls` | `requests` | The team's saved [API calls](calls.md) and environments |
| `send_call` | `requests` | Sends a call to a test environment that allows agents |
| `save_call` | `requests` | Saves a call, with what must come back |
| `run_calls` | `requests` | Sends a folder of calls and checks every answer |
| `import_api` | `requests` | Brings in a [whole API](calls.md#bring-in-a-whole-api): the connected Postman account, an OpenAPI address, files, or the routes in the code |
| `check_keys` | `requests` | Tests the [keys](calls.md#keys) of an environment, each with and without. Never shows them |
| `start_work` | `requests` | Says what will change, shows who is close, and which calls must keep working |
| `finish_work` | `requests` | Says it is done, and keeps what the agent learned. Names the versions that came out of it, and the notes that may be wrong now |
| `post_message` | `notes` | Writes in the [team chat](talk.md), answers, and names people |
| `read_messages` | `notes` | Reads the chat, one thread, or what was said about a note or request |
| `whats_new` | `notes` and `requests` | What waits for this person, and what happened in the last hours |
| `secret_status` | `requests` | Whether this person can use a [secret](secrets.md), and whose it is. Never the value |
| `ask_for_secret` | `requests` | Asks the owner for it |
| `test_runs` | `requests` | What the [test computers](testing.md) found: what is broken now, what could not be tested and why, and every run |
| `ask_for_tests` | `requests` | Has staging, a branch, a pull request or a [finished app](testing.md#test-a-finished-app) tested now, or only what failed. A person approves it first, unless an admin allowed it |
| `reserve` | `requests` | Takes the next free number that nobody else may take, such as a [database migration](asking.md#numbers-nobody-takes-twice) |
| `production_status` | `production` | What is live and whether it was tested, hours without releases, and open errors |

`write_note`, `write_rows`, `give_command`, `plan_goal`, `ask_teammate`, `ask_for_tests`, `reserve`, `answer_question`, `withdraw_request`, `run_agent`, `send_call`, `save_call`, `run_calls`, `import_api`, `post_message`, `ask_for_secret`, `save_chat`, `start_work` and `finish_work` change something. All others only read.

A [connection for all your projects](connect.md) also has `list_projects`, and every tool takes `project`: the address of the folder's Git repository, or `team/project`. `search` without it looks in all projects. With only one project it can be left out.

A tool that an admin switched off stays in the agent's list, marked as switched off. If the agent calls it, the admins see that on the first page of the project and on **MCP**, and get an email. A request to a teammate is kept, and is made as soon as the tool is on.

In a project that keeps [notes only](notes.md#notes-only), agents get `ask_teammate`, `request_status`, `list_requests`, `answer_question`, `withdraw_request`, `list_calls`, `send_call`, `save_call`, `run_calls`, `import_api`, `check_keys`, `list_agents`, `run_agent`, `agent_run`, `project_brief`, `get_context`, `search`, `fetch`, `read_note`, `write_note`, `read_sheet`, `write_rows`, `search_chats`, `read_chat`, `save_chat`, `test_runs`, `ask_for_tests`, `post_message`, `read_messages`, `whats_new`, `secret_status`, `ask_for_secret` and `reserve`.

A [test computer](testing.md) gets `project_brief`, `get_context`, `search`, `fetch`, `read_note`, `write_note`, `read_sheet`, `write_rows` and `test_runs`, and two tools that nobody else has: `next_test` takes a run that somebody asked for, and `report_tests` records a result.

## In a linked folder

| Tool | What it does |
|---|---|
| `project_brief` | As above, and what is new since your last brief |
| `get_context`, `plan_goal`, `goal_status`, `give_command`, `production_status` | As above |
| `find_in_project` | Searches the real shared code, and open requests, before asking |
| `ask_teammate`, `request_status`, `answer_question` | As above |
| `start_work` | Says what will change, shows who is close, and holds back half-finished work |
| `finish_work` | Tests and shares the finished work, and keeps what was learned |
| `search_notes`, `read_note`, `write_note` | Shared memory |
| `read_sheet`, `write_rows` | As above |
| `search_chats`, `read_chat` | As above |
| `test_runs`, `ask_for_tests`, `reserve` | As above |
| `post_message`, `read_messages`, `whats_new` | The [team chat](talk.md), and what happened |
| `secret_status`, `ask_for_secret` | Whether its person can use a secret, and asking the owner. The agent never sees the value |
| `list_requests`, `withdraw_request`, `agent_status`, `watch_work` | As above |
| `list_agents`, `run_agent`, `agent_run` | The team's [own agents](your-agents.md) |
| `list_calls`, `send_call`, `save_call`, `run_calls`, `import_api`, `check_keys` | The team's [API calls](calls.md) and keys |
| `share_now` | Gets the newest version, tests, and shares now |

## Ready-made prompts

Your agent's app can show these, often as commands. In Claude Code, type `/` and look for `counterpart`.

| Prompt | The agent then |
|---|---|
| Start a task | Gathers decisions, code and problems that touch it, and shows you a plan before it changes anything |
| Finish and pass on | Saves what was learned, corrects notes that are wrong now, and adds missing test cases |
| Tidy the memory | Looks for notes that are old, double or contradict each other |
| Write test cases | Writes them into the shared sheet |
| Explain a part | Explains how something works, with the notes and files it took that from |
| Hand over | Writes down where the work stands, so somebody else can go on |

## How the memory stays current

| When | What happens |
|---|---|
| An agent starts | It gets the decisions, and only the parts of long notes that matter for its task |
| It finishes | It passes on what it learned, and hears which notes speak about files that were changed |
| It finds nothing | The question is kept, and shown on the Notes page until somebody answers it |

## Example calls in a tool

`ask_teammate` takes `example_calls`. By address, `give_command` does too. They look like this:

```json
{
  "title": "Log in with email",
  "need": "The app sends email and password and needs a token. A wrong password gives 401.",
  "to": "Omar",
  "example_calls": [
    { "name": "logs in", "method": "POST", "path": "/login",
      "body": { "email": "a@b.c", "password": "correct horse" },
      "expect": { "status": 200, "json": { "token": "<string>" } } },
    { "name": "refuses a wrong password", "method": "POST", "path": "/login",
      "body": { "email": "a@b.c", "password": "wrong" },
      "expect": { "status": 401 } }
  ]
}
```

In a linked folder, `ask_teammate` first shows similar code that exists already. The agent reads it, and calls again with `checked_existing: true` if it does not fit. See [Asking](asking.md#example-calls).

## Tell every agent something

An admin can add up to 4,000 characters on the MCP page, under **Tools**. Every agent reads them when it connects. For example: "Prices are in cents. Never edit files in legacy."

## Limits

| Limit | Value |
|---|---|
| Calls by address, for one person | 120 at once, then 600 a minute |
| Size of one message | 2 MB |
| Access given in the browser | Renewed while it is used |
