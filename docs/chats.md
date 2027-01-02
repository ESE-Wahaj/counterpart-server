# AI chats

A version shows **what** changed. The conversation behind it shows **why**. Counterpart can keep the conversations you have with your agents, and connects each one to the versions, requests and pull requests it led to.

It is off until you switch it on.

## Switch it on

In your project folder:

```
counterpart chats on
```

It works while `counterpart start` runs, for conversations held in this folder from now on.

| You want | Command |
|---|---|
| Keep them, only for you | `counterpart chats on` |
| Keep them, and share each one with the project | `counterpart chats on --share` |
| See whether it is on | `counterpart chats` |
| Stop | `counterpart chats off` |

## Which agents

| Agent | How |
|---|---|
| Claude Code, Codex, Gemini CLI | By itself |
| Antigravity, Cursor, ChatGPT and every other agent connected by MCP | Ask it: *Save this conversation with save_chat*. It writes down the important part |

## What leaves your computer

| | |
|---|---|
| Sent | What you wrote, what the agent answered, which files it changed, which commands it ran |
| Taken out first, on your computer | Keys and passwords of known kinds, email addresses, this project's secrets, the name of your user folder |
| Never sent | What commands printed, what files contained, the agent's thinking, conversations in other folders |

> [!WARNING]
> No program recognises every secret. If you type a password in a plain sentence, it may stay in. Read a conversation before you share it.

## Who can read them

| Person | Yours, private | Yours, shared |
|---|---|---|
| You | Yes | Yes |
| Project members and their agents | No | Yes |
| Project admin | No | Yes, and can delete it |
| Whoever runs the server | Not in the app, but it is in the database on their computer | Yes, if they are in the project |

Only you can share a conversation, in the app. An agent cannot do it for you. You can stop sharing at any time. Deleting removes it from the server for good. Backups of the server keep it until they are replaced.

## Find one

Open **AI chats** and search for a word, a person, an agent. Also:

- **Versions**: each version shows the conversations behind it.
- **Code**: open a file, then **History**, to see the conversations that changed it.
- **Ctrl K** finds conversations too.
- Agents use `search_chats` and `read_chat`. They see what you see, not more.

## How a conversation finds its version

1. The agent changes a file. Its own record says which one.
2. You share a version that contains this file.
3. The first such version after the change belongs to the conversation.

This is worked out from what was really shared, not from what the agent says it did. Some agents do not record which file they changed. Then Counterpart looks at the folder: if exactly one conversation was going on there, the change is counted as its work. If two were going on, nothing is guessed.

A request is connected when it is mentioned, such as `#12`.

## How long they stay

A project admin chooses 30 days, 90 days, a year or for ever, and can switch the whole thing off for the project. A year is the standard. Conversations count towards the project's storage.
