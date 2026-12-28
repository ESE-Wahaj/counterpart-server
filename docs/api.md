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
| GET, DELETE | `/me/access`, `/me/access/{sessions or tokens}/{id}` | Browsers and computers with access |
| POST | `/device`, `/device/finish` | Terminal sign-in |
| GET, POST | `/device/{code}` | Person: allow or refuse it |

## Teams

| Method | Address | Does |
|---|---|---|
| POST | `/orgs` | Create |
| GET | `/orgs/{org}`, `/orgs/{org}/audit` | People and invites, log |
| PUT | `/orgs/{org}/members/{user}` | `{role}`, or null to remove |
| POST | `/orgs/{org}/projects` | `{name, about, area}` |
| POST, DELETE | `/orgs/{org}/invites`, `/invites/{id}` below it | `{project, projectRole, role, uses, email, area, rule}` |
| GET, POST | `/invites/{code}` | Look at, accept |

## Project

All under `/projects/{id}`.

| Method | Address | Ability | Does |
|---|---|---|---|
| GET | `/brief` | requests | What an agent needs to know first |
| GET | `/graph` | code:read | The map: `{nodes, links}` |
| GET | `/find?q=` | code:read | Code and open requests that match a need |
| GET | `/search?q=` | any of requests, notes, code:read | Files, names, notes and requests |
| GET | `/events` | requests | Live updates (server-sent events): `code`, `requests`, `people`, `notes`, `secrets`, `github`, `production`, `goals`, `live` |
| GET | `/versions?before=`, `/versions/{n}` | code:read | History |
| POST | `/versions` | code:write | Share a version |
| GET | `/changes?from=&to=` | code:read | Difference between two versions |
| GET | `/file?path=` | code:read | Content, history, links, notes |
| POST | `/blobs/missing`, `/blobs/read`, `/blobs/write` | code | Contents in batches |
| GET, DELETE | `/blobs/{hash}` | code:read, person | Read one, erase for good |
| GET, POST | `/requests` | requests | List, ask: `{to, title, need, contract}` |
| GET | `/requests/{n}` | requests | With history and draft |
| POST | `/requests/{n}/approve` | person | |
| POST | `/requests/{n}/{decline, cancel, takeover, reassign, rebuild, recheck}` | person | `{reason}`, or `{to}` for reassign |
| POST | `/requests/{n}/answer` | requests | `{text}`. Only for the person who asked |
| POST | `/requests/{n}/{claim, progress, question, draft, deliver, fail, reject}` | computer | Used while building |
| POST | `/promises/{n}/release` | person | Let go, or ask to |
| POST | `/promises/import` | requests | `{from, groups: [{title, contract}]}` |
| GET, PUT | `/staging` | requests, person | Where promises are checked: `{url, header, value, writes}` |
| POST | `/promises/check` | requests | Starts a check on that address |
| POST | `/promises/checked` | requests | `{results: [{id, ok, detail}]}`, from a computer that made the calls itself |
| POST | `/requests/{n}/propose` | computer | The server agent opens a pull request |
| GET | `/context?task=&files=` | requests | What matters for one task |
| GET | `/vault`, `/vault?as=json` | code:read, requests, notes, production | Everything as Markdown, zipped |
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
| GET, PUT | `/alerts` | person | News about decisions: `{hook, mail}` |
| GET, POST | `/secrets`, `/secrets/mine`, `/secrets/{name}/{set, ask, grant, revoke, delete}` | computer | Locked values only |
| GET, POST, PUT, DELETE | `/tokens`, `/tokens/{id}` | person | PUT with `{tools}` leaves one connection fewer tools |
| GET, PUT | `/rules` | person | Rules for AI agents: `{owner: "project" or "me", who, mode: "auto", "ask", "never" or null, reading: "risky" or "all", paths, perDay, days}`. An empty `who` means everyone else |
| GET, DELETE | `/invites`, `/invites/{id}` | person | Open invitations to this project |
| GET, PUT | `/mcp` | person | Tools, connections and newest calls. Change with `{off, say}` |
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
