# Notes and vault

Notes are the project's memory. People and agents read and write the same ones.

## The three kinds

| Kind | For | Example |
|---|---|---|
| Decision | What everyone must follow, and why | "Prices are in cents, because rounding went wrong twice" |
| Handoff | Where you stopped, so somebody else can go on | "Login works. The reset page is still missing" |
| Note | Everything else | "How the import job works" |

Agents read decisions and handoffs when they start. In every task they also get the list of all decisions, whether or not a word of it fits the task.

## Write one

Press **New note**, or tell your agent: "Write down as a decision that prices are in cents, because of rounding." The text is Markdown. A note can be up to 200,000 bytes.

| Link | Leads to |
|---|---|
| `[[Prices are in cents]]` | Another note |
| `[[src/price.ts]]` | A file |
| `[[#12]]` | A request |

If a link leads to nothing, you are told when you save, and the note shows it.

If you rename a note, links to it follow. If two people edit one note, the second to save is told to reload first. Earlier editions are kept.

A new note can start from a template: a decision, a bug report, how something works, a handoff, or a first day for a developer, tester or designer.

A note that contains what looks like a real key or password is refused. Keep it as a [secret](secrets.md) instead.

## Who puts a decision in force

Every agent follows decisions, so an agent cannot make or change one by itself.

| Who | What happens |
|---|---|
| A person writes or changes a decision in the app | It counts at once |
| An agent, or a linked folder, writes one | It is **Proposed**. No agent follows it yet |
| An agent changes one that counts | The old text stays in force. The new one waits beside it, and you see the difference |

A person opens it and presses **Accept** or **Refuse**. What waits is on the Overview, and at the top of the list in Notes.

| You want to | Do |
|---|---|
| End a decision, but keep it for the record | **Retire**. Agents no longer follow it |
| Be reminded to look at it again | Set a date at the bottom of the note |
| Hear about changes | **Settings**, then **News for the team**: a Slack channel, email, or both |
| See who changed what | The team's **Audit log** |

## Pin what everyone should read first

Press **Pin** on a note. Agents get it at the start of every task, and cannot change it without a person.

## Notes only

Some teams keep their code elsewhere and want only the shared memory. Choose **Notes only** when you make the project, or later under **Settings**. The code pages disappear, and agents get only the [tools that need no code](mcp-tools.md). You can still ask each other for things: a request is then done by a person, who marks it as done. Promises still work, because they can be [checked on a running app](promises.md#check-on-a-running-app). Switching deletes nothing.

## Notes that may be out of date

When a file that a note links to is changed later, the note gets the mark **Check**. Read it, then correct it, or press **It is still right**. Agents see the mark too, and are told to trust the code more than the note.

The mark says "look again". It does not say "this is wrong".

## What nobody has written down yet

When an agent looks for something and finds no note, the question appears at the top of **Notes**, with how often it was asked. Write the answer from there, or say that it is not needed. A question goes away by itself when a note answers it.

Each note also says how often agents read it. **Not read for 60 days** shows the ones that nobody uses: they are wrong, hard to find, or not needed any more.

## Decisions for agents that are not connected

Some agents only read files in the repository, for example on a build server. **For AGENTS.md** on the Notes page gives you all accepted decisions as text. In a linked folder, `counterpart decisions --write` puts them into the file for you.

## Notes that write themselves

When a build made a choice that others must follow, or found something the code does not show, it leaves a note. It links to the request and the files, and appears once the work is in the project. It is always a plain note, because only people make decisions. It never replaces a note that exists.

## Find one

Type a question or a word into the field above the notes. It finds what you mean, not only what you typed: "how do we ship to production" finds "How a change goes live". Requests, test cases, problems and rows of [sheets](sheets.md) that fit are listed below. `#idea` shows the notes with that tag.

The search runs on your own server, or inside the app on your computer. It needs no internet, no AI service and no download.

## Folders, tags and other names

The button beside the search field shows notes in folders. When you write a note you can give it a folder and tags. A note without a folder lies in `Notes`, `Decisions` or `Handoffs`.

## The vault

The vault is everything the team knows, as a folder of linked Markdown files that opens in [Obsidian](https://obsidian.md) and in any text editor.

| Folder | What is in it | Change it there? |
|---|---|---|
| `Notes`, `Decisions`, `Handoffs`, and your own folders | The team's memory | Yes |
| `Attachments`, or where you keep them | Pictures and files that notes show | Yes |
| `Requests`, `Goals`, `Tests`, `Sheets` | What was asked, planned and tested | No, in Counterpart |
| `Code` | One page for each file | No, it is read from the code |
| `Tables` | Lists that Obsidian fills by itself (its Bases) | Make your own beside them |

### A folder that follows by itself

In the [desktop app](desktop.md): **Notes**, **Vault**, **Make the folder**. It is made in your documents, under `Counterpart`. **Show the folder** opens it. In Obsidian choose **Open folder as vault** and pick it.

It works both ways. Save a file, and your team has it a few seconds later. When somebody changes a note in Counterpart, the file changes.

On other computers, the program does the same in a linked folder:

```
counterpart vault sync my-vault --watch
```

### Bring in a vault you have

Press **Vault**, then **Choose a vault**, or drop the folder on the Notes page. You see first what would happen.

| In your vault | In Counterpart |
|---|---|
| Folders, tags, aliases | Stay |
| Other properties | Stay, and are written back when the note goes out again |
| `[[Note]]`, `[[Folder/Note]]`, `[[Note#Heading]]`, `[text](Note.md)` | Lead to the same note |
| Pictures, sound, video, PDF, canvas and base files, up to 20 MB each | Come along |
| A picture with the path of one that is here already | Yours is left out, and listed |
| Two notes with one name in different folders | The second gets its folder behind the name |
| A note in a folder `Decisions`, or with `kind: decision` | Is a decision |
| `.obsidian`, `.trash` and other hidden folders | Are not sent |
| A file with what looks like a real key | Is refused, and listed |

### All ways

| You want to | Do |
|---|---|
| Download it | **Vault**, then **Download the vault** |
| Download the whole project | **Vault**, then **Download everything**: also the code, sheets, your conversations, the team chat and the saved API calls |
| Save it to a folder | `counterpart vault save my-vault` |
| See what would be brought in | `counterpart vault add my-notes --dry-run` |
| Bring it in | `counterpart vault add my-notes` |
| Both ways, once | `counterpart vault sync my-vault` |
| Keep a copy on GitHub | GitHub page, **Keep a copy on GitHub too**. It goes to the branch `counterpart-context` |

### When two people change the same note

| What happened | What you get |
|---|---|
| Different lines were changed | Both changes, in one note |
| The same lines were changed | Both texts. Yours is saved as "Name (another version)" |
| You changed a file, and the vault is saved again | Your file stays as it is, and is named |
| You deleted a file | It comes back. Delete the note in Counterpart, so everyone sees it |

- Each file has a property `counterpart`. It says which note the file is, so leave it there. You can rename or move the file.
- A decision that you bring in with the app counts at once. One that arrives through a folder or the program waits until a person accepts it, because an agent could have written it.
- Secrets are never in the vault.
- The copy on GitHub can be read by everyone who can read the repository.
