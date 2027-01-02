# Production

See which version is live and which errors the running app has. One click sends an error to the server agent.

## Connect the running app

**1. Make a token.** Open **Tokens and secrets**, press **New token**, and tick only **Report what is live, and errors**. The person who makes it needs the role "Build and share" to report deployments.

**2. After each deployment, say what is live:**

```bash
curl -X POST https://your-server/api/projects/PROJECT_ID/deploys \
  -H "Authorization: Bearer $COUNTERPART_TOKEN" \
  -H "Content-Type: application/json" \
  -d '{"commit":"3f2a91c","place":"production","url":"https://shop.example.com"}'
```

Report staging the same way, with `"place":"staging"`. [Test computers](testing.md) then know where to test and which version, can start [after each release](testing.md#plan-runs), and this page shows whether the version that is live was tested.

**3. When the app catches an error, send it:**

```bash
curl -X POST https://your-server/api/projects/PROJECT_ID/errors \
  -H "Authorization: Bearer $COUNTERPART_TOKEN" \
  -H "Content-Type: application/json" \
  -d '{"message":"Cart is missing","stack":"at pay (src/cart.js:12:3)","commit":"3f2a91c"}'
```

The **Production** page shows both lines with your address and project already filled in.

## The fields

| Deployment | Meaning |
|---|---|
| `commit` or `version` | A Git commit, or a version number of Counterpart. One of them is required |
| `place` | Such as `production` or `staging`. Without it: `production` |
| `state` | `live`, `failed` or `running`. Without it: `live` |
| `url` | Where it runs |

| Error | Meaning |
|---|---|
| `message` | Required |
| `stack` | The stack trace. File names in it are linked to your files |
| `place`, `commit` | Where it happened, and in which commit |

Deployments made through GitHub appear by themselves when [GitHub](github.md) is connected.

## Hours without releases

Under **Settings**, **Hours without releases**, an admin names a place, hours and days, for example production from 19:00 to 23:00 every day, because restaurants are full.

In those hours every agent hears it in `get_context` and `production_status`, and none can order the server agent to release there. Counterpart does not hold your own build system back. A build can ask before it releases: `GET /production` lists what is `frozen` now.

## Errors

- The same error is counted once, also when numbers, ids or times in it differ.
- Values that look like real keys are hidden before they are stored.
- **Fix it** asks the server agent to find the cause, correct it, and add a test. It needs the [server agent](server.md).
- **Close** removes it from the list. It comes back if it happens again.

This is not a full monitoring system. It keeps no logs and no charts. It can [tell the team](testing.md#hear-about-it) when many errors come at once, and no more than that. Keep Sentry or a similar tool if you have one.
