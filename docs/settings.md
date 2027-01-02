# Settings

Every environment variable that Counterpart reads.

## The server

With Docker, set the ones marked **.env** in the file `.env`. `docker-compose.yml` fills in the others.

| Setting | Default | Meaning |
|---|---|---|
| `DATABASE_URL` | required | PostgreSQL 15 or newer, as `postgres://user:password@host:5432/name` |
| `PUBLIC_URL` | `http://127.0.0.1:4747` | The address people use. With https, cookies are locked to it |
| `LISTEN` | `127.0.0.1:4747` | Where to accept connections |
| `WEB_DIR` | `../app/dist` | The built web app |
| `OPEN_SIGNUP` **.env** | `0` | `1` lets anyone create an account. `0` needs an invitation |
| `WEBSITE_FIRST` **.env** | `0` | `1` shows the website on the first page to everyone, also when they are signed in, and lets search engines in. For a public service. The app is always at `/home` |
| `PROJECT_STORAGE_MB` **.env** | `2048` | Largest stored size of one project |
| `MAX_PROJECTS` **.env** | `0` | Most projects one person may create. `0` means no limit |
| `SERVER_STORAGE_MB` **.env** | `0` | Largest size of the whole database. `0` means no limit |
| `DB_CONNECTIONS` **.env** | `20` | Database connections for each copy of the server |
| `SERVER_KEY` **.env** | none | At least 32 random characters. Locks saved keys: the access to GitHub, the sign-in of a test server, hidden values for API calls, keys for language models, and the address for news. If it is lost, enter them again |
| `CALL_PRIVATE` **.env** | `0` | `1` lets the server call `http` and private addresses when it checks promises or sends news. Only for your own server, and only if you trust every admin of a project on it |
| `MCP_ORIGINS` **.env** | none | Websites that may call the MCP address from a browser, **separated by spaces**. Agents do not need this |
| `RESEND_KEY`, `MAIL_FROM` **.env** | none | Send invitations by email through [Resend](https://resend.com). See [Sign in and email](sign-in.md) |
| `MAIL_ORDERS` **.env** | none | Who gets an email when a team asks for a licence |
| `SUPABASE_URL`, `SUPABASE_KEY`, `SUPABASE_SECRET` **.env** | none | Confirmed email addresses, Google and GitHub. All three or none. See [Sign in and email](sign-in.md) |
| `TRUST_PROXY` | `0` | `1` only behind a proxy that sets `X-Forwarded-For` |
| `TLS_DIR` | none | Serve HTTPS directly, with a certificate made there |
| `GITHUB_URL` | `https://github.com` | For GitHub Enterprise |
| `GITHUB_API_URL` | `https://api.github.com` | For GitHub Enterprise |
| `LOG_FORMAT` | text | `json` for log collectors |
| `RUST_LOG` | `info,sqlx=warn` | How much is written to the log |

`OPEN_SIGNUP`, `PROJECT_STORAGE_MB` and `MAX_PROJECTS` can also be changed in the [control room](server-admin.md) while the server runs. What is saved there wins.

## Only for Docker

| Setting | Default | Meaning |
|---|---|---|
| `DOMAIN` **.env** | required | The name that points to this computer, without `https://` |
| `DATABASE_PASSWORD` **.env** | required | Letters and digits only |
| `AGENT_MEMORY` **.env** | `4g` | Most memory for the server agent's container |

## The server agent

| Setting | Default | Meaning |
|---|---|---|
| `COUNTERPART_URL` | required | The server's address. With Docker it comes from `DOMAIN` |
| `COUNTERPART_RUNNER_KEYS` **.env** | required | One or more keys from the Server agent page, separated by commas or spaces |
| `ANTHROPIC_API_KEY` **.env** | none | For Claude Code |
| `CLAUDE_CODE_OAUTH_TOKEN` **.env** | none | For Claude Code, instead of a key |
| `OPENAI_API_KEY` **.env** | none | For Codex |
| `GEMINI_API_KEY` **.env** | none | For Gemini CLI |
| `COUNTERPART_BOX` **.env** | `auto` | `auto`, `required` or `off`. See [The locked box](server.md#the-locked-box) |
| `COUNTERPART_AGENT_COMMAND` | none | Your own command as the builder. See [Another builder](agents.md#another-builder) |

It needs at least one AI that can sign in. Keys, tokens and passwords are removed from the surroundings of the project's own code before it runs.

## The `counterpart` program

| Setting | Default | Meaning |
|---|---|---|
| `COUNTERPART_DEFAULT_SERVER` | `https://counter-part.org` | Where `counterpart login` goes when nobody names a server |
| `COUNTERPART_HOME` | `.counterpart` in your home folder | Where the sign-in, separate copies and the server's own data are kept |
| `COUNTERPART_SERVER` | the built program | Another server program for `counterpart server` to start |

`counterpart server` also passes on every setting of the server above.

When you use a token, the setup lines put it in `COUNTERPART_TOKEN`. That name is only used by your agent, not by Counterpart itself.

## Given to your own app

| Setting | Given by | Meaning |
|---|---|---|
| `PORT` | Tests of example calls | The port your app must listen on. See [counterpart.json](counterpart-json.md) |
| Your secrets | `counterpart run` | One variable for each [secret](secrets.md) |
