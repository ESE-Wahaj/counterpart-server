# Limits

What Counterpart does not do, and the numbers it keeps to. For limits of its protection, see [Security](security.md#known-limits).

## Sizes and numbers

| Thing | Limit |
|---|---|
| One file shared from a computer | 5 MB. Larger ones stay at home and are listed |
| One file from GitHub | 25 MB |
| Files in one share | 20,000 |
| Length of a path | 400 characters |
| Stored size of one project | 2,048 MB, unless the admin sets another number |
| Example calls in one request | 30 |
| Parts in one goal | 12 |
| Rounds the AI gets to correct a build | 3 |
| Text of a request | 12,000 characters |
| One note | 200,000 bytes |
| A folder's backups for `undo` | The last 30 |

## Times

| Thing | Time |
|---|---|
| Quiet time before your work is shared | 20 seconds |
| One check | 15 minutes |
| Your app, to start for example calls | 60 seconds |
| One example call | 10 seconds |
| One run of the AI | 20 minutes, can be changed |
| An invitation | 7 days |
| Access for an agent by address | 1 hour, renewed while used |
| The log of tool calls | 7 days |

## What it does not do

- Example calls test HTTP only. Other work relies on the project's own checks.
- Each active promise starts the app once per share. Twenty of them make sharing noticeably slower.
- Routes written in unusual ways appear on the map only after a promise has proven them.
- Two database migrations with the same number are not noticed.
- Two files whose names differ only in capital letters are refused, because they break on Windows and macOS.
- History from before GitHub was connected is not brought in. The files are.
- Without Git on the computer, a folder cannot be linked.
- The server sends email only when you [connect a mail service](sign-in.md).
- There is no two-step sign-in. Google and GitHub need [a Supabase project](sign-in.md) on your own server.

## What is not proven yet

- A run between two people on two separate computers.
- The GitHub App. The way with an access token was tested with the real GitHub, the app only with a stand-in that follows its rules.
- A real team using it for a longer time, and how much time it saves.
- Codex, Gemini, Cursor, VS Code, OpenCode, Grok Build, Kimi Code, Devin, Windsurf, Antigravity and the Claude and ChatGPT apps by address.
