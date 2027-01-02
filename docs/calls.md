# Try your API

Send any call, read the answer, test every key, and keep the calls for the team. It does the work of Postman inside your project, and your agents use the same calls.

![A saved call with its answer and passed tests](images/calls.jpg)

## Try it without a server

Press **Start with sample calls**. You get a small made-up shop with eight calls, such as signing in and placing an order. Open one and press **Send**.

They run in the environment **Examples**. Nothing is sent there. You get the expected answer that is saved with the call.

## Send your first call

1. An admin opens **Promises**, then **API and keys**, and adds an environment: a name and the address before every path, such as `https://staging.example.com/api`.
2. Pick a method, type a path such as `/orders`, and press **Send**.
3. Press **Save** to keep it for the team.

To try something that is not your own API, choose **Any address** and type the whole address. This is for people only. No hidden value or key of the team goes along. An address on your own computer, such as `http://localhost:3000`, is called by your browser, so that server has to allow calls from Counterpart's page (CORS).

## Bring in a whole API

Press **Bring in a whole API**.

| From | What happens |
|---|---|
| **Postman account** | An admin pastes a key from Postman (your picture, **Settings**, **API keys**). You see your collections and pick some or all. The key is encrypted and never shown again |
| **Address** | A running API that describes itself with OpenAPI or Swagger. The usual places, such as `/openapi.json` and `/v3/api-docs`, are tried by themselves |
| **Our own code** | Every route in the shared code becomes a call, and Postman or OpenAPI files in it are read too |
| **A file** | A Postman collection (version 2) or an OpenAPI file, JSON or YAML |

Folders, headers, bodies and expected answers come along. Keys and passwords do not: they become names such as `{{token}}`, and you are told which values are still needed.

A Postman account and an address can stay up to date by themselves. Counterpart looks once an hour. A call that somebody in your team changed is left as it is, and nothing is deleted. The report lists both.

## Keys

Under **Keys** you give each kind of user a key, such as Rider, Driver and Admin. Every call can then be sent as any of them.

![Three keys. Two work, one was refused](images/keys.webp)

| Kind | Sent as |
|---|---|
| Token | `Authorization: Bearer ...` |
| API key in a header | A header you name, such as `X-Api-Key` |
| API key in the address | A value you name, such as `?api_key=...` |
| Name and password | HTTP Basic |
| OAuth client | Counterpart fetches a token with the client's name and secret, and a new one when it ends |
| A sign-in call | One of your saved calls signs in, and the token from its answer is used |

**Test all keys** asks a path you choose twice, once with the key and once without:

| Result | Means |
|---|---|
| Works | It answers with the key, and refuses without it |
| Refused | The key is wrong or has ended |
| Not proven | It answers without the key too, so this path proves nothing. Choose another one |
| No answer | The server could not be reached |

**Send with every key** sends one call without a key and with each of them. You see at once who may do what, for example that a rider cannot open the admin list.

One key is the usual one. A call can choose another, or none. With **Type one now** you try a key once, and it is not saved.

## Environments

An environment is one place your API runs, such as Staging or Preview. Only admins change them.

| Part | What it does |
|---|---|
| Values | Used in a call as `{{name}}`. The team can read them |
| Hidden values | For keys and test passwords. Encrypted, put in on the server, and never shown again. If the API repeats one in its answer, it is replaced by `[hidden]` |
| Calls may change data | Off at first. Without it only GET, HEAD and OPTIONS are sent |
| AI agents may send calls here too | Off at first |

Everybody who may write in the project can use hidden values in a call to that environment. So use a test account. If you change the address to another server, enter the hidden values again.

The environment **Examples** is always there. It answers with the [expected answers](#expected-answers) you saved.

## Expected answers

A call can answer in several ways. Under **Answers** you keep one sample for each, so the frontend can be built before the backend is ready.

![The expected answers of a call, one for each status](images/calls-answers.jpg)

- **Add the usual answers** makes the ones a call like this normally has, such as 200, 401, 404 and 422. Change the wording to yours.
- Each has a status, a format (JSON, form, XML, CSV, text or HTML), the text that comes back, and when it happens.
- **Show it as an answer** lets you see how your team would get it.
- **Expect this one in the test** turns it into a test.
- After a real call, **Keep as an expected answer** saves what came back. Values whose names sound like a key or password are taken out, and long lists are cut to five entries. Look it over before you save.

An import brings the answers along that are in the Postman or OpenAPI file.

## Sample data

Under **Body**, press **Fill with sample data**. It looks at the names of the fields and puts in values that fit. Each call gets new ones.

| Write | You get, for example |
|---|---|
| `{{$name}}`, `{{$first_name}}`, `{{$last_name}}` | Ada Berg |
| `{{$email}}`, `{{$phone}}` | ada.512@example.com, +12025550123 |
| `{{$company}}`, `{{$street}}`, `{{$city}}`, `{{$country}}` | Blue Bakery, 12 Example Street, Lisbon, PT |
| `{{$product}}`, `{{$price}}`, `{{$currency}}`, `{{$count}}` | Coffee mug, 12.50, EUR, 3 |
| `{{$date}}`, `{{$tomorrow}}`, `{{$date_time}}`, `{{$now}}` | 2026-12-31, 2027-01-01, 2026-12-31T12:00:00Z, seconds since 1970 |
| `{{$id}}`, `{{$uuid}}`, `{{$random}}`, `{{$bool}}` | 4711, a new long id, 0 to 999999, true |
| `{{$text}}`, `{{$url}}` | This is only a test., https://example.com/77 |

None of them belongs to a real person.

## Read an answer

| View | Good for |
|---|---|
| Easy to read | JSON with colours and lines |
| Table | A list, with one row for each entry |
| TypeScript | Types to copy into your app |
| Raw | Exactly what came back |

You can copy each of them or save it as a file.

## Tests

Under **Tests** you say what must come back.

| Test | Example |
|---|---|
| Status | `200` |
| Longest time | `500` ms |
| Text in the answer | `"paid"` |
| Shape of the answer | `{"id": "<number>", "name": "<string>"}` |

**Expect this from now on** fills them in from the answer you see.

## Use an answer in the next call

Under **Tests**, name a value to keep and where it is, such as `token` from `data.token`. Later calls write it as `{{token}}`. That way one call signs in and the others use its token.

## Run a folder

Press the round button next to a folder. Its calls are sent one after the other, and you see which work. Values pass from one to the next.

## Make it a promise

**Make it a promise** turns a call that works into something every agent is told to keep working. See [Promises](promises.md).

## As code

The code button shows the call for curl, JavaScript and Python. Hidden values appear as names of environment variables.

## Take your calls with you

**Export as OpenAPI** saves all calls with their expected answers as one file. Postman, Swagger and most other tools can read it. Hidden values are not in it.

## With an agent

| Say | Tool |
|---|---|
| "Which API calls do we have?" | `list_calls` |
| "Send the login call to staging" | `send_call` |
| "Run all order calls and tell me what broke" | `run_calls` |
| "Save this call with its answers for 200, 404 and 422" | `save_call` |
| "Bring our whole Postman API into Counterpart" | `import_api` |
| "Do all our test keys still work?" | `check_keys` |
| "Send this as Rider, then as Admin" | `send_call` with a `key` |
| "Build the order page from the expected answers" | `send_call` with the environment `Examples` |

An agent knows the names of the keys and never sees a hidden value. It can only reach environments that allow agents, and it cannot use **Any address**. For Postman, an admin connects the account once in the app. After that `import_api` fetches everything again whenever you ask.

## What is kept

- The list **Sent lately** holds who sent what, the status and the time. Not the answers.
- A call that contains what looks like a real key is not saved. Use a hidden value.

## Limits

| Thing | Limit |
|---|---|
| Waiting for an answer | 20 seconds |
| Addresses | `https://`, reachable from the internet. Private networks are refused, unless whoever runs the server allows them |
| Redirects | Shown, not followed |
