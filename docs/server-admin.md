# The control room

For the person who runs a Counterpart server. Open **Control room** in the sidebar, or `/control`.

The first account made on a server is its admin. An admin can make others admin too. There is always at least one.

![The control room](images/control.jpg)

## What is where

| Page | Shows | You can |
|---|---|---|
| Overview | People, projects, builds, AI cost, 30 days of activity, problems, and events as they happen | Stop all AI building |
| People | Everyone, when they were last here, their projects | Pause, sign out everywhere, make a password link, make admin |
| Projects | Size, cost, GitHub and agent state | Pause, enter, delete |
| Work | Every request and goal, by state | Stop one |
| History | Everything admins did | |
| Settings | | Open or close sign-up, storage for each project, projects for each person, a message to everyone, AI building on or off |

Pausing deletes nothing. A paused person cannot use the server until you resume them, and their folder stays on their computer. A paused project can still be read, but nobody can change it or build in it until you resume it.

## What an admin can see

| | Seen at once | After entering the project | Never |
|---|---|---|---|
| Names, titles, states, sizes, costs | Yes | | |
| Code, notes, what a request says | | Yes, and the team's audit log shows it | |
| Secrets | | | They are locked for the computers that may read them |

This is what the app allows. A person with access to the database itself can read what is stored there, except secrets.

## When anyone can create an account

Each new person gets a space of their own and sees nothing of anybody else. Set limits before you open it:

| Setting | Limits |
|---|---|
| `MAX_PROJECTS` | Projects one person may create. Also under Settings |
| `PROJECT_STORAGE_MB` | Size of one project. Also under Settings |
| `SERVER_STORAGE_MB` | Everything together. When it is reached, nobody can share more, but all can read |

A value saved under Settings wins over the one in the server's environment. New accounts are slowed down for each address. Email addresses are not checked.

## Protection

- Only a signed-in browser can use it. A token, and so an AI agent, is refused.
- Entering or deleting a project, making or removing an admin, and password links need your password again.
- Each action is written to History.

## If every admin is gone

On the server's computer, with the server's settings in place:

```
server/target/release/counterpart-server make-admin person@example.com
```

With Docker:

```
docker compose exec server counterpart-server make-admin person@example.com
```

The person needs an account already.
