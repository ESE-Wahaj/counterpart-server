# The complete guide

From nothing to two people building together, with a picture of every step. It takes about fifteen minutes.

Ali and Sara make an app for a corner shop. Ali builds the server part with Claude Code. Sara builds the mobile app with Codex. Use your own agents: the steps are the same for [every agent](agent-setup.md).

| Part | You learn to |
|---|---|
| [1. Start](#1-start) | Make an account and a project |
| [2. Connect your computer](#2-connect-your-computer) | Bring your code and your AI agents |
| [3. Connect only an agent](#3-connect-only-an-agent) | Use Counterpart without installing anything |
| [4. Invite a teammate](#4-invite-a-teammate) | Send one link, and decide what it allows |
| [5. Set the rules](#5-set-the-rules) | Say what a teammate's AI may start |
| [6. Ask, approve, build, prove](#6-ask-approve-build-prove) | Get working code from a teammate's AI |
| [7. The project's memory](#7-the-projects-memory) | Keep decisions, and see everything on one map |
| [8. When you want more](#8-when-you-want-more) | Goals, GitHub, the server agent, bigger teams |
| [9. On your own computer](#9-on-your-own-computer) | Use the desktop app instead of the website |

## 1. Start

**1. Make your account.** Open [counter-part.org/signup](https://counter-part.org/signup). Your username becomes the address of your own space.

![The sign-up form with a name, a username, an email address and a password](images/guide/01-sign-up.jpg)

**2. Press New project.** Your space is empty and private. Nobody sees it until you invite them.

![The welcome page with three steps, and the New project button](images/guide/02-welcome.jpg)

**3. Describe it.** What you write here is also read by AI agents. **Your part of it** tells teammates' agents what to ask you for.

![The New project window with a name, a description and the person's part](images/guide/03-new-project.jpg)

**4. Look around.** The new project shows the two lines for the next step, with your own address already in them.

![The empty project with the lines to connect a computer](images/guide/04-first-look.jpg)

## 2. Connect your computer

You need [Node](https://nodejs.org) 22.18 or newer, [Git](https://git-scm.com), and an AI agent that is signed in.

**5. Copy the two lines into a terminal**, in the folder that holds your code. Your browser opens and shows a code. If it is the same as in the terminal, press the button.

![The page that compares the code in the browser with the one in the terminal](images/guide/05-allow-computer.jpg)

**6. That is all.** The second line signed you in, found the AI agents on your computer, connected them, and started. Your files are now version 1.

![The terminal after counterpart setup, connected with Claude Code](images/guide/06-setup.jpg)

Leave it running while you work. Tomorrow, type `counterpart start` in the same folder.

**7. Try it.** Start your agent in that folder and ask it:

```
Use counterpart to tell me what is happening in this project.
```

> [!TIP]
> Open the new file `counterpart.json`. It says how your project is tested and started. Counterpart guessed it from your files. If your project has tests, make sure they are named there. [How it works](counterpart-json.md)

## 3. Connect only an agent

Skip this part if you did part 2. It is for people who want to install nothing, and for agents that run somewhere else.

**8. Open MCP and pick your agent.** The page shows its exact lines.

![The MCP page with Claude Code, Codex, Grok Build, Cursor, Kimi Code and more](images/guide/07-agents.jpg)

**9. Say what it may do.** The agent opens your browser. Take away what it does not need, then press **Allow**.

![The page that asks whether Claude Code may read code, make requests and use notes](images/guide/08-allow-agent.jpg)

An agent can never approve a request, manage people or read secrets, whatever you tick here.

| | Linked folder, part 2 | Only the agent, part 3 |
|---|---|---|
| Knows the project and asks teammates | Yes | Yes |
| Your files stay in step with the team | Yes | No |
| Your AI can build for teammates | Yes | No |

## 4. Invite a teammate

**10. Open People and press Invite.**

![The People page with the Invite button](images/guide/09-people.jpg)

**11. Choose what the person may do**, and what their AI may do. You can change both later.

![The invitation with a rule for the new person's AI](images/guide/10-invite.jpg)

**12. Send the link.** It works for 7 days. If nobody came, send it again from the same page.

![The finished invitation link](images/guide/11-invite-link.jpg)

**13. Your teammate opens it.** They see what they get before they join.

![What Sara sees: she can read, ask, build and share, and works on the mobile app](images/guide/12-join.jpg)

**14. Your teammate connects a computer**, in an empty folder. They get every file. They also see the commands that the project runs to test work, and allow them once.

![Sara's terminal: five files received, the commands shown, and her yes](images/guide/13-sara-setup.jpg)

## 5. Set the rules

**15. Open Agent rules.** At first every request waits for a person. That is a good start. When you trust a teammate's AI, let it start work by itself, with a number of requests each day and only in some folders.

![The rules for every person's AI, in the project and on your own computer](images/guide/14-rules.jpg)

Two rules count together: the project's, and the one for your own computer. The stricter one wins. [All about rules](rules.md)

## 6. Ask, approve, build, prove

This is what Counterpart is for.

**16. Sara asks.** She tells her own agent what she needs, for example:

```
The app needs a way to cancel an order that was not sent yet. Ask Ali for it with counterpart.
```

Her agent writes the request and adds an example of the answer the app expects. She can also press **Ask for something** herself.

**17. Ali sees that something waits.**

![Ali's overview with one request from Sara under Needs you](images/guide/15-waiting-for-you.jpg)

**18. Ali reads it and approves.** Under **Must work exactly like this** is the call that has to work before anybody receives the code.

![Sara's request with the button to approve it](images/guide/16-request.jpg)

**19. Ali's AI builds it**, in a separate copy of the project. Ali can watch each step, or go on working.

![The steps of the build: files read, a search, and what the AI is thinking](images/guide/17-building.jpg)

**20. Both sides prove it.** The tests and the example call run on Ali's computer, then on Sara's. Only after both pass does everybody receive the code.

![The finished request with every step and the time of each](images/guide/18-done.jpg)

**21. See what changed.** Every version says who made it, whether it was checked, and which request it answers. You can bring an earlier one back.

![Version 2 with the changed lines in two files](images/guide/19-version.jpg)

**22. It stays working.** The call became a promise to Sara. A later change that would break it cannot be shared until she lets it go.

![The list of promises, with the call Sara relies on](images/guide/20-promises.jpg)

| It did not go like this? | Then |
|---|---|
| The AI has a question | The request shows it. Answer, and it goes on |
| The checks fail | The AI gets the error and tries again. If it still fails, nobody receives the code |
| It changes tests, scripts or packages | A person reads it first, before anything runs |
| Ali's computer is off | The request waits. Sara can also let her own AI build it |

## 7. The project's memory

**23. Write down decisions.** Put a file or another note in double square brackets to link it. Every agent reads the decisions that matter for its task. In this story, the AI kept the cancelled order in the list because of this note.

![The decision that orders are never deleted, linked to a file](images/guide/21-decision.jpg)

**24. Open the map.** People, files, web addresses, requests and decisions, and how they hang together. Click a point to open it.

![The map of the project as stars over a galaxy](images/guide/22-map.jpg)

**25. See what it brought.** The results are measured from the project's own record: how long it took from asking to working code, what was stopped, and what the AI cost.

![Results: one of one requests working, 23 seconds from asking to working code](images/guide/23-results.jpg)

## 8. When you want more

**Something big.** Set a goal, such as "Customers can pay by card". An AI makes a plan, you change and approve it, and several agents build the parts. [Goals](goals.md)

![A goal with its parts and how far each one is](images/goal.jpg)

**Nobody has to be there.** The server agent is a teammate without a person, on a computer that is always on. [The server agent](server.md)

![The page where the server agent is added](images/guide/24-server-agent.jpg)

**You use GitHub.** Connect a repository, and code flows both ways. [GitHub](github.md)

![The page that connects a GitHub repository](images/guide/25-github.jpg)

**Your team grows.** Four people are free. For up to ten, open your team, then **Licence**. [Licence and price](licence.md)

![The licence page with the free plan and the team plan](images/guide/26-licence.jpg)

**You want to limit your agents.** Switch single tools off, for everybody or for one agent. [MCP tools](mcp-tools.md)

![The list of tools with a switch for each](images/guide/27-tools.jpg)

## 9. On your own computer

Everything above also works in the [desktop app](desktop.md) for Windows, macOS and Linux. A server and a database are inside, so your code stays with you.

**Choose Start here** for a server of your own, or paste a teammate's link to join theirs. Then go on with step 1. In every line, your address is `http://127.0.0.1:4757`.

![The first screen of the desktop app](images/guide/28-desktop.jpg)

## If something does not work

| You see | Do this |
|---|---|
| `counterpart` is not found | Close the terminal and open a new one. Check `npm --version` |
| The agent does not know Counterpart | Restart the agent in the project's folder |
| Some files differ from the project | Nothing was changed. Use an empty folder, or see [the same lines](two-people.md#the-same-lines) |
| Something else | [Troubleshooting](troubleshooting.md) |

> [!NOTE]
> The pictures are real screens of version 0.10. Ali and Sara are invented, and a small program played their AI, so that the pictures can be taken again after every change.
