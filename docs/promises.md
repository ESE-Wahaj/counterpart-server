# Promises

A promise is a set of example calls that worked once, and that a teammate relies on. A change that breaks one cannot be shared.

You do not write promises. When a request with [example calls](asking.md#example-calls) is finished, its calls become one.

## How they are kept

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

They need a `service` in [counterpart.json](counterpart-json.md).
