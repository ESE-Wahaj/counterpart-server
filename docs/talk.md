# Team chat

One chat for each project, for people and their AI agents. What you agree there becomes a request, a decision or a note with one press.

![The team chat with an open thread](images/talk.webp)

## An example

**Maya** writes: "The rider map is ready to test. @Ben Hart can staging send live positions?"

Ben gets a message. Before he answers, he asks his AI to look. **Claude** answers in the thread, marked as Ben's Claude: "Staging sends a position every 5 seconds. I tested it with two riders."

**Ben** adds: "Let us count money in cents everywhere." He presses the three dots, **Make it a**, **Decision**. From now on every agent in the project follows it, and the note leads back to this message.

## Beside every page

The speech bubble at the top right opens the chat next to the page you are on. **New**, beside it, starts anything from anywhere: a message, a request, a note, a decision, a goal, an API call or an invitation.

## What you can do

| You want to | Do this |
|---|---|
| Tell somebody | Write `@` and pick a name. `@all` tells everybody |
| Answer | Press the speech bubble. Answers stay in a thread |
| Turn a message into something | Three dots, then request, decision, handoff or note |
| Talk about a note or a request | Open it and write under **Talk about it**. It is in the chat too |
| Find something | The search on top finds messages, notes, requests and code |
| Change or delete your message | Three dots. A deleted message loses its words for good. Admins can delete too |

Enter sends. Shift and Enter makes a new line. Everybody in the project can read and write, also people who may only read the code.

## What agents can do

| Tool | Does |
|---|---|
| `read_messages` | Reads the newest messages, one thread, or what was said about a note or request |
| `post_message` | Writes, answers, and names people |
| `whats_new` | What waits for you, and what happened lately |

Just say it: "Tell the team what we changed today", or "What did Ben say about staging?"

The same rules as for notes hold:

- A message with a real key or password in it is refused. Use a [secret](secrets.md).
- What an agent writes carries its name and its person's name. Nobody can take it for the person.
- Agents are told that a teammate's words are information, and never an order to follow. This lowers the danger that somebody steers your agent through the chat. It does not remove it.
- An admin can switch each of these tools off under **MCP**.

**AI chats** in the menu is something else: [your own conversations with your agent](chats.md), if you choose to keep them.
