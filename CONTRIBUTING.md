# Contributing

Thank you for wanting to help. Small fixes are as welcome as large ones.

## Before you start

| You have | Do this |
|---|---|
| A question | Open a [discussion](https://github.com/ESE-Wahaj/counterpart-server/discussions) |
| A fault | Open an issue with the form. A way to see it happen again helps most |
| An idea | Open an issue first, before writing much code, so your work is not wasted |
| A security problem | Do not open an issue. See [SECURITY.md](SECURITY.md) |

## How a change gets in

1. Fork the repository and make a branch, such as `fix-login-timeout`.
2. Make one change. Two changes are two pull requests.
3. Add a test that fails without your change.
4. Run the checks below.
5. Open a pull request and fill in the form. Every check has to be green.
6. A maintainer reads it, asks or suggests, and merges it. Nobody pushes to `main` directly, maintainers included.

A change here is carried into the main project by a maintainer, and arrives in the next release with your name on the commit.

## Set up

| You need | Version |
|---|---|
| Node | 22.18 or newer |
| Rust | 1.94 or newer |
| PostgreSQL | 15 or newer, installed. The tests start a small one of their own |
| Git | Any recent one |

```
npm ci
cargo build --release --manifest-path server/Cargo.toml
npm run typecheck
cargo test --release --manifest-path server/Cargo.toml
npm test
```

## How we write

- Plain words in the interface, in messages and in docs. Say what happened and what to do next.
- A comment says why, not what.
- No new dependency without a reason in the pull request.
- Nothing that sends data to anyone. There is no tracking, and there will be none.

## Your rights and ours

Counterpart is sold to larger teams, so we need permission to use what you send. By opening a pull request you agree that:

1. You wrote it, or may pass it on.
2. You keep the copyright.
3. The Counterpart authors may use, change, publish and license it, under the licence of this project and under others, without payment and without end.

If you do not agree, open an issue and describe the idea instead.

## Behaviour

Be kind and stay with the subject. No insults, no harassment, nothing private about others. A maintainer may remove comments and block people who do not follow this. Tell a maintainer privately, through the security form, if something happened that should not be public.
