# Promises

A promise is a set of example calls that a teammate relies on. Every agent is told to keep them working.

To try calls by hand first, see [Try your API](calls.md). There are three ways to get a promise:

| Where it comes from | How it is checked |
|---|---|
| A request with [example calls](asking.md#example-calls) that is finished | Before every share. A change that breaks it cannot be shared |
| An API you already have, [imported](#import-an-api-you-already-have) from Postman or OpenAPI | On a running copy of your app, [when you ask](#check-on-a-running-app) or in your build |

The third way: press **Make it a promise** on a [saved call](calls.md) that works.

## Import an API you already have

Open **Promises**, then **Import from Postman or OpenAPI**, and choose the file.

| File | Works |
|---|---|
| Postman collection, version 2.0 or 2.1 | Yes |
| OpenAPI 3 and Swagger 2, as JSON or YAML | Yes |

1. Tick the calls your team relies on. Each folder or tag becomes one promise.
2. Fill in what the file leaves open, such as `{id}`. Use something that exists on your test server.
3. Look at the calls marked as a guess. A file does not always say what comes back.
4. Press **Add**.

- The file is read in your browser. Only the calls you tick are sent.
- Sign-in headers, cookies, keys and passwords are left out.
- Answers are kept by type: a number stays a number, whatever its value.
- Calls that send a form or a file are left out, and listed.
- Importing the same file again adds only what is new.

## Check on a running app

Counterpart can call a test server and compare the answers. It does not need your code.

An admin opens **Promises** and fills in **Check on a running app**:

| Field | What to put there |
|---|---|
| Address | What comes before every path, for example `https://staging.example.com/api` |
| Header for signing in | If the app needs one, for example `Authorization`. The value is encrypted and never shown again |
| Also make calls that change data | Off. Switch it on only if that server holds test data |

Then press **Check now**. Click a result to see each call.

- Use a test server and a test account, not the one your customers use.
- The address must start with `https://` and be reachable from the internet.
- Counterpart never calls addresses inside a private network. If yours is one, check from a computer that can reach it, as below.

### In your build

Make a token under **Tokens and secrets** with the permission for requests, and keep it as a secret of your build machine.

```
COUNTERPART_PROJECT=https://counter-part.org/your-team/your-project
COUNTERPART_TOKEN=...
counterpart promises check --url https://staging.example.com
```

It ends with an error if a promise is broken, so the build stops. The result shows on the Promises page.

## How promises from requests are kept

Before anything is shared, the computer that shares it:

1. runs the `checks` of the project,
2. makes a fresh copy of the project for each promise and starts the app in it,
3. makes the calls and compares the answers.

If one is wrong, nothing is shared. The message says which promise broke, who relies on it, and what came back.

The server refuses a version if one active promise was not reported as checked. This also counts for a promise that was made a moment ago.

> [!NOTE]
> Each promise starts the app once for each share. With twenty promises, sharing is noticeably slower. Let go of those nobody needs.

## Change something that was promised

| You are | Do |
|---|---|
| The person who relies on it | **Promises**, then **Let go**. Or ask for the new shape in a request that replaces the old one |
| Somebody else | **Promises**, then **Ask to change it**. The person sees your question |
| Waiting for somebody who is away | After a week without a sign of them, or when they left the project, **Ask to change it** releases it at once |

An agent can ask for a replacement with the `replaces` field of `ask_teammate`, but only for promises made to its own user. The old promise then ends when the new request works.

## What promises do not cover

- Only HTTP calls. For screens, jobs and libraries, write ordinary tests and add them to `checks`.
- Only the fields that are in the example. Extra fields never break a promise.
- Whether it is fast.

Promises from requests need a `service` in [counterpart.json](counterpart-json.md). Imported ones do not.
