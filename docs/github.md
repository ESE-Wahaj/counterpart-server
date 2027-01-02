# GitHub

Connect a repository, and code flows both ways. Everything works without GitHub too.

> [!NOTE]
> The way with an access token was tested with the real GitHub: code coming in, pull requests, merging, pushing, and the copy of the notes. The GitHub App and its instant news were tested only with a stand-in that follows GitHub's rules.

## Connect

The server needs a `SERVER_KEY` first, see [Settings](settings.md). It locks the access to GitHub. The repository needs at least one commit, for example a README. An admin of the project opens **GitHub** and picks one of two ways.

### With a GitHub App

It has short-lived access, and gets news at once.

1. Press **Make the app on GitHub**. Only the person with the first account on the server can, and only once for the whole server.
2. Press **Install on GitHub** and choose the repository.
3. Press **Sign in to GitHub** and pick the repository. You only see those you may change yourself.

### With an access token

1. On GitHub, make a **fine-grained personal access token** for this one repository.
2. Give it these permissions:

| Permission | Access |
|---|---|
| Contents | Read and write |
| Pull requests | Read and write |
| Commit statuses | Read and write |
| Issues | Read and write. Only if [test problems](testing.md#on-github) should become issues |
| Deployments | Read |

3. Paste it on the GitHub page, with the repository as `owner/name`.

The server then looks for news about every 20 seconds.

## Choose how your work arrives there

| Choice | Means |
|---|---|
| Waits in a pull request | All shared work gathers in one pull request that keeps itself current. Someone merges it |
| Goes straight to the branch | Fastest. It has already passed the checks here |

## What happens when

| Situation | What happens |
|---|---|
| Someone pushes to GitHub | It arrives here as a version, with the author's name in the message |
| Someone shares work here | It goes to the pull request or the branch, as you chose |
| Both changed different lines | Merged |
| Both changed the same lines | Neither side is overwritten. A person picks on the GitHub page |
| Anyone opens a pull request | The server agent tests what the branch would become, with every promise, and reports it on GitHub |
| It comes from a fork | Not run, because a stranger wrote it |
| It changes `counterpart.json` | Not run. A person has to look |
| It does not fit on the branch | Not tested until that is settled on GitHub |
| A command's pull request is merged | The request is finished, and its example calls become a promise |
| A command's pull request is closed | The request ends as "did not work" |

You can merge a pull request from here once its test has passed. The branch is never overwritten by force.

## What stays out

| Left out | Why |
|---|---|
| Changes to `.github/workflows` | GitHub's own workflows can only be changed on GitHub |
| Private files, such as `.env` | See [Secrets](secrets.md#what-is-never-shared) |
| Files with a real key in them | They are listed, with the reason |
| Files over 25 MB | Too large |
| History from before you connected | Only the files are brought in |

## Disconnect

Press **Disconnect**. Both sides keep their code. They stop following each other, and the server forgets its access.
