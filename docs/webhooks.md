# Webhooks

Your own program gets a message when something happens in a project. For example: put new requests on a board, post finished test runs in Discord, or start a script when a release goes live.

For Slack you need no webhook. Use **News for the team** on the same page.

## Make one

1. Open **Settings** in the project. You have to be an admin of it.
2. Press **New webhook**, and give it a name and an address that starts with `https://`.
3. Choose what it hears about.
4. Copy the key that starts with `whsec_`. It is shown only once.
5. Press **Open**, then **Send a test**.

| Event | When |
|---|---|
| `request.created` | Somebody, or their agent, asks for something |
| `request.changed` | A request is approved, built, finished or declined, or goes to somebody else |
| `goal.changed` | A goal is made, or moves on |
| `decision.changed` | A decision is proposed, accepted, changed or retired |
| `version.shared` | Somebody shares code |
| `test.finished` | A test run ends, or its computer went silent |
| `release.changed` | A release begins, goes live or fails |
| `test` | You pressed **Send a test** |

## What arrives

A `POST` with JSON. It has titles and states. It never has code, the text of a note, or a secret.

```json
{
  "type": "request.changed",
  "timestamp": 1798876800000,
  "project": { "id": "9f2c…", "name": "Shop", "url": "https://counter-part.org/shop-team/shop" },
  "data": {
    "number": 12, "title": "Cancel an order", "before": "approved", "state": "building",
    "from": "Maya", "to": "Ben", "url": "https://counter-part.org/shop-team/shop/requests/12"
  }
}
```

Fields without a value are left out. New fields can be added later, so ignore what you do not know.

## Check that it is from Counterpart

Messages are signed as described by [Standard Webhooks](https://www.standardwebhooks.com/), which has libraries for most languages.

| Header | Holds |
|---|---|
| `webhook-id` | The number of the message. It stays the same when a message is sent again |
| `webhook-timestamp` | When it was sent, in seconds |
| `webhook-signature` | `v1,` and the signature |

Without a library, in Node.js:

```js
import { createHmac, timingSafeEqual } from "node:crypto";

export function fromCounterpart(headers, body, key) { // body: the text exactly as it arrived
  const id = headers["webhook-id"], at = headers["webhook-timestamp"];
  if (Math.abs(Date.now() / 1000 - Number(at)) > 300) return false; // older than five minutes
  const ours = Buffer.from("v1," + createHmac("sha256", Buffer.from(key.replace("whsec_", ""), "base64")).update(`${id}.${at}.${body}`).digest("base64"));
  const theirs = Buffer.from(headers["webhook-signature"] ?? "");
  return ours.length === theirs.length && timingSafeEqual(ours, theirs);
}
```

## When something goes wrong

Answer with any status from 200 to 299 within 10 seconds, and do slow work afterwards.

| What happens | What Counterpart does |
|---|---|
| No answer, or an error | Tries again after 1, 5 and 30 minutes, and after 2, 8 and 16 hours. Then it gives up on this message |
| 30 failed tries one after another | Switches the webhook off. You see it in **Settings** |
| You answer `410` | Switches it off at once |
| A redirect | Counts as an error. Give the final address |
| The server was restarted | Nothing is lost. Messages are stored with what happened |

Messages can arrive twice or in another order. Use `webhook-id` to notice one that you have already, and `timestamp` for the order. Under **Open** you see the last 15, and can send one again. They are kept for seven days.

## Limits

- A project can have 10 webhooks.
- The address has to be public. A server of your own can call addresses in its own network with `CALL_PRIVATE=1`. See [Settings](settings.md).
- While a webhook is switched off, nothing is stored for it.
- The server needs `SERVER_KEY`, because address and key are encrypted.
