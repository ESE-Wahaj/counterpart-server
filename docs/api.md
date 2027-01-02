# API

All addresses start with `/api`. Send and receive JSON. Problems come back as `{"error": "a sentence for people"}` with a fitting status.

**Signing in:** programs send `Authorization: Bearer <token>`. Make a token under Tokens and secrets. Browsers use the cookie, and must add the header `x-counterpart: 1` to anything but GET.

```
curl -H "Authorization: Bearer cpa_..." https://your-server/api/projects/<id>/brief
```

"Person" below means a signed-in browser, never a token.

## Account

| Method | Address | Does |
|---|---|---|
| GET | `/about` | Version, whether anyone can sign up |
| POST | `/signup`, `/login`, `/logout`, `/reset` | |
| GET, PATCH | `/me` | You, your teams and projects |
| POST | `/login/second` | After a sign-in that answered `second: true`: `{code}`, from the phone or a spare one |
| GET | `/me/data` | A file with what the server keeps about you. Only from a browser |
| GET, POST | `/me/leave` | What goes and what stays if you delete your account. POST `{email, password, code}` deletes it. Only from a browser |
| GET, POST | `/me/second`, `/me/second/on`, `/me/second/codes`, `/me/second/off` | Two-step sign-in of your own account. Only from a browser |
| GET, DELETE | `/me/access`, `/me/access/{sessions or tokens}/{id}` | Browsers and computers with access |
| GET, POST | `/me/news` | What waits for you in all projects. POST `{ids}` or `{all: true}` marks as seen, `{mail: false}` stops the emails |
| GET, POST | `/me/push` | The server's public key, and a device that wants push messages: `{endpoint, name}` |
| PUT | `/me/connections/{id}` | Which projects a connection opens: `{every: true}`, `{projects: [ids]}` or `{add: id}` |
| POST | `/device`, `/device/finish` | Terminal sign-in |
| GET, POST | `/device/{code}` | Person: allow or refuse it |

## Teams

| Method | Address | Does |
|---|---|---|
| POST | `/orgs` | Create |
| GET | `/orgs/{org}`, `/orgs/{org}/audit`, `/orgs/{org}/audit/file` | People and invites, the last 200 lines of the log, the whole log as CSV |
| PUT | `/orgs/{org}` with `{twoSteps}` | Ask everyone in the team for two-step sign-in. Only an owner who uses it |
| PUT | `/orgs/{org}/members/{user}` | `{role}`, or null to remove |
| POST | `/orgs/{org}/projects` | `{name, about, area}` |
| POST | `/orgs/{org}/invites` | `{project, projectRole, role, uses, email, area, rule, send}`. The same email and place again renews the invitation that is there |
| POST, DELETE | `/orgs/{org}/invites/{id}` | A new link for 7 more days, `{send: true}` to email it. Withdraw |
| GET, POST, DELETE | `/invites/{code}` | Look at, accept, refuse |
| POST, DELETE | `/me/invitations/{id}` | Accept or refuse one for your own confirmed address. `GET /me` lists them |

## Project

All under `/projects/{id}`.

| Method | Address | Ability | Does |
|---|---|---|---|
| GET | `/brief` | requests | What an agent needs to know first |
| GET | `/graph` | code:read | The map: `{nodes, links}` |
| GET | `/find?q=` | code:read | Code and open requests that match a need |
| GET | `/search?q=` | any of requests, notes, code:read | Files, names, notes and requests |
| GET | `/events` | requests | Live updates (server-sent events): `code`, `requests`, `people`, `notes`, `secrets`, `github`, `production`, `goals`, `live`, `talk`, `news`, `calls`, `crew` |
| GET | `/versions?before=`, `/versions/{n}` | code:read | History |
| POST | `/versions` | code:write | Share a version |
| GET | `/changes?from=&to=` | code:read | Difference between two versions |
| GET | `/file?path=` | code:read | Content, history, links, notes |
| POST | `/blobs/missing`, `/blobs/read`, `/blobs/write` | code | Contents in batches |
| GET, DELETE | `/blobs/{hash}` | code:read, person | Read one, erase for good |
| GET, POST | `/requests` | requests | List, ask: `{to, title, need, contract, kind}`. `kind` is `change`, `api`, `bug`, `question` or `tests` |
| GET | `/asked-in-notes` | requests | Notes by agents that ask for something and are no request yet |
| GET | `/knocks` | admin | Who asked to join in the last 30 days. Somebody asks with `POST /api/knock`, `{project: "team/project"}`. The answer is always `{ok: true}`, so it never says whether a project exists |
| GET | `/requests/{n}` | requests | With history and draft |
| POST | `/requests/{n}/approve` | person | |
| POST | `/requests/{n}/{decline, cancel, takeover, reassign, rebuild, recheck}` | person | `{reason}`, or `{to}` for reassign |
| POST | `/requests/{n}/{mine, done, reopen}` | person | Finished by a person. `{text}` for `done` and `reopen` |
| POST | `/requests/{n}/answer` | requests | `{text}`. Only for the person who asked |
| POST | `/requests/{n}/{claim, progress, question, draft, deliver, fail, reject}` | computer | Used while building |
| POST | `/promises/{n}/release` | person | Let go, or ask to |
| POST | `/promises/import` | requests | `{from, groups: [{title, contract}]}` |
| GET, PUT | `/staging` | requests, person | Where promises are checked: `{url, header, value, writes}` |
| POST | `/promises/check` | requests | Starts a check on that address |
| POST | `/promises/checked` | requests | `{results: [{id, ok, detail}]}`, from a computer that made the calls itself |
| POST | `/requests/{n}/propose` | computer | The server agent opens a pull request |
| GET | `/context?task=&files=` | requests | What matters for one task |
| GET | `/vault`, `/vault?as=json` | code:read, requests, notes, production | Everything as Markdown and pictures, zipped |
| GET | `/vault?all=1` | the same | One zip with the vault, the newest code, sheets as CSV, your conversations, the team chat and the saved calls. Up to 300 MB |
| POST | `/vault`, `/vault?dry=1` | notes | Bring in a vault: a zip file, or `{files: {path: text}}`. With `dry` nothing changes. The answer lists what is `added`, `changed`, `put_together`, `both_kept`, `left_alone` and `skipped` |
| GET, POST | `/vault/folder` | person | The folder that follows, in the desktop app: `{on}` |
| GET | `/attachments`, `/attachments/{path}` | notes | Pictures and files of the vault |
| DELETE | `/attachments/{path}` | person | |
| GET, POST | `/sheets` | notes | List, make one: `{title, about, columns: [{name, type, options}]}`, or `{kind: "cases"}` |
| GET, PUT, DELETE | `/sheets/{n}` | notes, person | One sheet, by number, or `cases`, `requests`, `runs`, `problems` |
| POST | `/sheets/{n}/rows` | notes | `{rows: [{row, edition, cells: {column: value}}]}`, all or none, at most 1,000 |
| GET, DELETE | `/sheets/{n}/rows/{row}` | notes, person | Its history and test results |
| GET | `/sheets/{n}/csv` | notes | |
| POST | `/sheets/bring` | notes | `{csv, title}` for a new one, `{csv, sheet}` for more rows |
| GET, POST | `/goals` | requests | List, set one: `{title, need}` |
| GET | `/goals/{n}` | requests | Plan, parts, cost |
| POST | `/goals/{n}/{plan, start, cancel}` | person | Plan (again) with `{say}`, approve with `{plan, deliver}` |
| POST | `/goals/next`, `/goals/{n}/{progress, planned, fail}` | server agent | Used while planning |
| GET, POST | `/live/{request or goal}/{n}` | requests, computer | What the agent is doing |
| GET, PUT | `/agent` | requests, person | The server agent: `{uses, budget, minutes, parallel}` |
| POST | `/agent/key`, `/agent/allow` | person | New key, allow the project's commands |
| GET | `/production` | production | What is live, deployments, open errors |
| POST | `/deploys` | production | `{commit or version, place, state, url}` |
| POST | `/errors` | production | `{message, stack, place, commit}` |
| POST | `/errors/{id}/{fix, close}` | person | |
| GET, POST | `/github` | code:read, person | State, connect: `{repo, branch, token, mode, vault}` |
| POST | `/github/do/{sync, set, settle, disconnect}` | person | |
| POST | `/github/pulls/{n}/merge` | person | Only when its test passed |
| GET, POST | `/notes` | notes | `{title, body, kind, number, edition}`. The answer has `state`, `waits` and `missing`, the links that lead to nothing |
| GET, DELETE | `/notes/{n}`, `/notes/{n}/editions/{e}` | notes, person | Read, delete |
| POST | `/notes/{n}/right` | person | Confirm a note that may be out of date |
| POST | `/notes/{n}/accept`, `/refuse`, `/retire` | person | Decide about a decision, or about a change an agent proposed |
| POST | `/notes/{n}/pin`, `/review` | person | `{on}`, and `{at}` in milliseconds |
| GET, POST | `/hooks` | person | [Webhooks](webhooks.md) of the project: `{name, url, events}`. The answer has the key, once |
| PUT, DELETE, POST | `/hooks/{id}` | person | Change `{events, active}`, delete, or send a test. `{post}` sends one of the last messages again |
| GET, PUT | `/alerts` | person | News for the team: `{hook, mail, events}`. `events` is `{on, areas, targets, mail, digest: {hour, tz}}`, and `on` holds `test.new_failure`, `test.works_again` or `production.error_spike` |
| GET | `/tests`, `/tests/{n}` | requests, notes | Runs, test computers and what is broken now, or one run with its problems |
| POST | `/tests` | test computer | Report a run. The fields are in [Test computers](testing.md#report-a-run) |
| POST | `/tests/next` | test computer | Take the next run: `{wait, minutes, kit}`. `wait` is up to 45 seconds. The answer names the `target`, and with `only` the problems to look at |
| POST | `/tests/ask` | requests | Ask for a run: `{target: {place, url, version}, only: [keys], branch, pull, build: {url, name, sha256}, what, computer}` |
| POST | `/tests/{n}/{approve, cancel, solved}` | person | `{key}` of the problem for solved |
| POST | `/tests/{n}/lost` | test computer | A run that ended without a result: `{why}` |
| POST | `/tests/{n}/doing` | test computer | How far it is: `{done, total, text}` |
| POST | `/tests/{n}/files?problem=&name=` | test computer | One picture or log, as raw bytes. `problem` is its key or its number |
| GET | `/test-files/{id}` | requests, notes | That file |
| POST | `/tests/ready`, `/tests/lock` | test computer | What it can do: `{capabilities}`, and the public key of its lock |
| GET | `/tests/logins` | test computer | Its logins, still locked |
| POST | `/testers/{id}/login` | person, computer | Give one: `{name, publicKey, sealed}`. Without `sealed` it is taken away |
| POST, DELETE | `/tests/plans`, `/tests/plans/{id}` | person | `{kind: time or deploy, tester, cron, tz, place, what, ask}` |
| GET, POST | `/tests/kit?version=`, `/tests/kit` | test computer or person, requests | The test scripts: `{files: {path: base64}}` |
| POST | `/tests/kit/{n}/{on, refuse}` | person | Decide about a version |
| PUT | `/tests/settings` | person | `{files, issues}` |
| GET, POST | `/reservations` | requests | Numbers that are taken. Take one: `{kind, scope, what, above, request}` |
| POST | `/reservations/release` | requests | Give one back: `{kind, scope, number}` |
| POST | `/testers` | person | Add a test computer: `{name, hours, mail, agents}`. Answers with its key, once. `agents` lists what agents may start without a question: `staging`, `preview`, `production`, `code` |
| PUT, DELETE | `/testers/{id}` | person | Change or remove one |
| POST | `/testers/{id}/key` | person | A new key. The old one ends |
| GET | `/secrets`, `/secrets/{name}` | requests | Names and who has them, or the state of one |
| GET | `/secrets/mine` | computer | Locked values for this computer |
| POST | `/secrets/take` | computer | The same when a program starts: `{names}`. Counts the starts |
| POST | `/secrets/browser` | person | A browser's public key: `{publicKey, name}` |
| POST | `/secrets/{name}/set` | computer or person | `{sealed, keep, purpose, remindDays}`. `sealed` has one locked value for each computer |
| POST | `/secrets/{name}/grant` | owner | `{user, sealed, every, once, days, uses}` |
| POST | `/secrets/{name}/{ask, copies, about, open, revoke, delete}` | | `open` works one time |
| GET, POST | `/calls` | requests | Saved [API calls](calls.md) and environments. Save one, or `{calls: [...]}` |
| DELETE | `/calls/{n}` | requests | Delete one |
| POST | `/calls/send` | requests | `{call, env, vars, once}`. `call.auth` names a key. For a person, `env: "any"` with `url` |
| POST | `/calls/check` | requests | `{env, names}`. Tests keys |
| POST | `/calls/each` | requests | `{env, call, vars}`. One call with every key |
| POST | `/calls/whole` | requests | `{from: content, address, source, files or code, dry}` |
| POST | `/calls/postman` | admin | `{key}`. Lists its collections |
| POST, DELETE | `/calls/sources`, `/calls/sources/{id}` | admin | `{kind, name, key or address, collections, auto}` |
| PUT, DELETE | `/envs`, `/envs/{id}` | person | `{id, name, url, vars, hidden, writes, agents, auths}` |
| GET | `/crew` | requests | Your [own agents](your-agents.md), their keys without the values, and the newest tasks |
| PUT, DELETE | `/crew/keys`, `/crew/keys/{id}` | person | `{name, provider, key, url}`. The key is tried first |
| PUT, DELETE | `/crew/agents`, `/crew/agents/{id}` | person | `{id, name, job, prompt, key, model, effort, tools, leads, helpers, steps, budget, open}` |
| POST | `/crew/runs` | person | `{agent, task}` |
| GET | `/crew/runs/{id}` | requests, notes and code:read | Steps, helpers and result |
| POST | `/crew/runs/{id}/say`, `/crew/runs/{id}/stop` | person | `{text}` to answer or go on |
| GET, POST | `/talk` | notes | Read with `?thread=&about=&q=&before=&most=`, write `{text, thread, about}` |
| PUT | `/talk/{id}` | person | `{text}` or `{gone: true}` |
| POST | `/talk/{id}/make` | person | `{as: "request", "decision", "handoff" or "note", title, to}` |
| GET | `/timeline` | requests and notes | `?kinds=&who=&agents=&formal=&area=&before=&after=&most=` |
| GET | `/glance` | person | The line on top of the page |
| POST | `/looked/{talk or timeline}` | person | You have read it until now |
| GET | `/for-you` | requests | What waits for this person |
| GET, POST, PUT, DELETE | `/tokens`, `/tokens/{id}` | person | PUT with `{tools}` leaves one connection fewer tools |
| GET, PUT | `/rules` | person | Rules for AI agents: `{owner: "project" or "me", who, mode: "auto", "ask", "never" or null, reading: "risky" or "all", paths, perDay, days, kinds}`. An empty `who` means everyone else |
| GET, POST, DELETE | `/invites`, `/invites/{id}` | person | Invitations to this project that nobody used yet. POST makes a new link |
| GET, PUT | `/mcp` | person | Tools, connections and newest calls. Change with `{off, say, apart}` |
| GET | `/start` | person | Your first steps in the project. Admins also get the team |
| POST | `/start/{user}` | admin, person | Email somebody the way to their first steps |
| POST | `/mcp/try` | person | Run a reading tool: `{tool, arguments}` |
| PUT | `/members/{user}` | person | `{role, area}` |
| GET | `/insights` | requests | Times and results |
| DELETE | `` | person | Delete the project, with `{name}` to confirm |

Answers that mix several kinds, such as `/brief`, `/graph` and `/search`, leave out the parts a token has no ability for.

## Control room

Server admins only, from a signed-in browser. A token is refused.

| Method | Address | Does |
|---|---|---|
| GET | `/admin`, `/admin/people`, `/admin/projects`, `/admin/work`, `/admin/log` | What each page shows |
| POST | `/admin/people/{id}/{action}` | `pause`, `resume`, `signout`, `reset`, `promote`, `demote` |
| POST | `/admin/projects/{id}/{action}` | `pause`, `resume`, `enter`, `delete` |
| POST | `/admin/work/{project}/{kind}/{number}/stop` | Stop a request or goal |
| PUT | `/admin/settings` | Sign-up, storage, building, message |
| GET | `/admin/events` | Which project changed, as it happens |

## Outside `/api`

| Address | For |
|---|---|
| `/mcp`, `/mcp/{team}/{project}` | Agents, see [Agents](agents.md) |
| `/.well-known/oauth-protected-resource`, `/.well-known/oauth-authorization-server` | How agents find the sign-in |
| `/oauth/register`, `/oauth/token`, `/oauth/revoke` | Sign-in for agents |
| `/github/webhook` | Signed messages from GitHub |

An example call in `contract`:

```json
{ "name": "logs in", "method": "POST", "path": "/login", "body": { "email": "a@b.c" },
  "expect": { "status": 200, "json": { "token": "<string>" } } }
```

Only the fields you list are compared, so extra fields never break a promise.
