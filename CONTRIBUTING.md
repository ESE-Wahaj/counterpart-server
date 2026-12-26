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

## Find something to do

Issues with the label `good first issue` are small, name the files to look at, and need no knowledge of the rest. Write a short comment before you start, so two people do not do the same work. If nothing happens for two weeks, somebody else may take it.

## Where things are

| You want to change | Look in | Its tests |
|---|---|---|
| What the server answers, permissions, the database | `server/src`, `server/migrations` | `test/server.test.ts`, `test/teams.test.ts`, and `#[cfg(test)]` in Rust |
| How folders stay in step | `src/client` | `test/sync.test.ts`, `test/share.test.ts` |
| A command of the terminal program | `src/cli.ts` | `test/programs.test.ts` |
| The tools agents get | `src/mcp.ts`, `server/src` | `test/mcp.test.ts` |
| How requests are built and tested | `src/runner.ts`, `src/client` | `test/builds.test.ts`, `test/promises.test.ts` |
| The documentation | `docs` | Read it aloud once |

The web interface arrives ready to use, and its source is not here. Report faults in it as issues.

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

The [code of conduct](CODE_OF_CONDUCT.md) counts for everybody, maintainers included.
