# Security

## Report a problem

Please do not open a public issue. Use **Security, Report a vulnerability** in this repository. Only the maintainers can read it.

Say what you did, what happened, and which version. We answer within a week, tell you what we found, and name you in the release if you like.

## Which versions get fixes

The newest release. Updating is one command, see [backups and updating](docs/backups.md).

## What counts

| Yes | No |
|---|---|
| Reading another team's code, notes or conversations | A server run without HTTPS on purpose |
| An agent or token doing more than it was allowed | Someone with the server's own password reading its database |
| Code that runs on a teammate's computer without a person's approval | Missing headers without a way to use them |
| Getting past the licence check without changing the code | Changing your own copy of the code |

How it is built: [security](docs/security.md).
