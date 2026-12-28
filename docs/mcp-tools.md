# MCP tools

These are the tools an agent gets. You do not call them yourself. Say what you want in plain words, and the agent picks one.

No tool can approve a request, change a rule, manage people or read a secret.

## By address

| Tool | Permission | What it does |
|---|---|---|
| `project_brief` | `requests` | People, open requests, decisions, routes, and calls that must keep working |
| `get_context` | `requests` | Everything that matters for one task: notes, code, earlier work, promises, production errors. Always with the list of all decisions |
| `search` | any of `requests`, `notes`, `code:read` | Finds files, code, notes and requests by words. For notes it also knows common other words: "ship" finds "deploy". It does not use AI |
| `fetch` | `requests` | Opens one thing that `search` found |
| `list_files` | `code:read` | Lists the files of the project or of one folder |
| `read_file` | `code:read` | Reads a file from the newest version, with what uses it |
| `why_file` | `code:read` | Every change to a file, who made it, and the notes about it |
| `what_changed` | `code:read` | Versions shared since a given one |
| `read_note` | `notes` | Reads one note |
| `write_note` | `notes` | Saves a note or handoff. A decision waits until a person accepts it. To replace a text, the agent must have read the newest one |
| `search_chats` | `notes` | Finds earlier conversations with agents, by word, file or version |
| `read_chat` | `notes` | Reads one, with the versions and requests it led to |
| `save_chat` | `notes` | Keeps the important part of this conversation, only for you until you share it |
| `give_command` | `requests` | Asks the server agent to build or fix something |
| `plan_goal` | `requests` | Sets a goal for the server agent to plan |
| `goal_status` | `requests` | A goal, its plan, and how far each part is |
| `ask_teammate` | `requests` | Asks a teammate's side to build something |
| `request_status` | `requests` | One request, its history and test results |
| `answer_question` | `requests` | Answers a question about your request |
| `start_work` | `requests` | Says what will change, shows who is close, and which calls must keep working |
| `finish_work` | `requests` | Says it is done, and names the versions that came out of it |
| `production_status` | `production` | What is live, and open errors |

`write_note`, `give_command`, `plan_goal`, `ask_teammate`, `answer_question`, `save_chat`, `start_work` and `finish_work` change something. All others only read.

In a project that keeps [notes only](notes.md#notes-only), agents get `project_brief`, `get_context`, `search`, `fetch`, `read_note`, `write_note`, `search_chats`, `read_chat` and `save_chat`.

## In a linked folder

| Tool | What it does |
|---|---|
| `project_brief` | As above, and what is new since your last brief |
| `get_context`, `plan_goal`, `goal_status`, `give_command`, `production_status` | As above |
| `find_in_project` | Searches the real shared code, and open requests, before asking |
| `ask_teammate`, `request_status`, `answer_question` | As above |
| `start_work` | Says what will change, shows who is close, and holds back half-finished work |
| `finish_work` | Tests and shares the finished work |
| `search_notes`, `read_note`, `write_note` | Shared memory |
| `search_chats`, `read_chat` | As above |
| `ask_for_secret` | Asks for access to a secret. The agent never sees the value |
| `share_now` | Gets the newest version, tests, and shares now |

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
