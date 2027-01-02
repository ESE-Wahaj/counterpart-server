# Sign in and email

For whoever runs a server. Both parts are optional. Without them people sign in with an email address and a password, and you send links yourself.

| You want | You need | Cost for a small team |
|---|---|---|
| Invitations by email | An account at [Resend](https://resend.com) and your own domain | Free |
| Confirmed addresses, "forgot password", Google and GitHub | A [Supabase](https://supabase.com) project | Free |

Your projects, teams and sign-ins stay in your own database. Supabase only answers one question: who is this person?

## Invitations by email

1. Add your domain at Resend, and the records it shows at your domain's provider.
2. Make a key that may only send.
3. Put both into `.env`, then `docker compose up -d`:

```
RESEND_KEY=re_...
MAIL_FROM=Counterpart <hello@example.com>
```

The invite dialog now offers to send the link. Under **People** you can send it again.

## Google, GitHub and confirmed addresses

1. Make a Supabase project. Under **Authentication**, keep **Confirm email** switched on. Without it nobody can make an account, because anybody could use any address.
2. Under **URL Configuration**, set **Site URL** to your server, for example `https://counterpart.example.com`. Add `https://counterpart.example.com/api/auth/back` to the redirect addresses.
3. Under **SMTP**, enter a mail service, for example Resend. Supabase's own one sends only a few emails an hour.
4. Change the email templates, so that the links lead to your server:

| Template | The link in it |
|---|---|
| Confirm signup | `{{ .SiteURL }}/confirm#type=email&hash={{ .TokenHash }}` |
| Reset password | `{{ .SiteURL }}/confirm#type=recovery&hash={{ .TokenHash }}` |

5. For Google and GitHub, make an OAuth app there and enter its values under **Providers**. The buttons appear by themselves within two minutes.
6. Put the address and the two keys into `.env`, then `docker compose up -d`:

```
SUPABASE_URL=https://your-project.supabase.co
SUPABASE_KEY=sb_publishable_...
SUPABASE_SECRET=sb_secret_...
```

> [!WARNING]
> `SUPABASE_SECRET` opens everything in the Supabase project. It belongs only into `.env` on the server.

## One person, one account

Counterpart recognises people by their Supabase identity first, then by their confirmed address. Two addresses that reach the same Gmail inbox count as one.

> [!NOTE]
> Somebody who tries a password on an account without one is told which button to use. So a stranger who types an address can learn that it has an account here. We chose the clearer help. Tries are limited to a few a minute for each address.

## People who already have an account

| They | What happens |
|---|---|
| Sign in with their old password | Works as before |
| Use Google or GitHub with the same address | They get their old account, with everything in it |
| Press "Forgot your password?" | They get a link, and their account moves over |

The first time somebody proves that an address is theirs, every older sign-in, password and connected computer of that account ends. So nobody who used the address before them can stay in.
