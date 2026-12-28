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
| Hear about changes | **Settings**, then **News about decisions**: a Slack channel, email, or both |
| See who changed what | The team's **Audit log** |

## Pin what everyone should read first

Press **Pin** on a note. Agents get it at the start of every task, and cannot change it without a person.

## Notes only

Some teams keep their code elsewhere and want only the shared memory. Choose **Notes only** when you make the project, or later under **Settings**. The code pages disappear, and agents get only the nine tools for notes, search and conversations. Promises still work, because they can be [checked on a running app](promises.md#check-on-a-running-app). Switching deletes nothing.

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

## The vault

The vault is everything the team knows, as linked Markdown files that open in [Obsidian](https://obsidian.md): notes, decisions, goals, every request and why, promises, versions, routes and production.

| You want to | Do |
|---|---|
| Download it | **Notes**, then **Download vault** |
| Save it to a folder | `counterpart vault save my-vault` |
| See what would be brought in | `counterpart vault add my-notes --dry-run` |
| Bring in notes you already have | `counterpart vault add my-notes` |
| Keep a copy on GitHub | GitHub page, **Keep a copy on GitHub too**. It goes to the branch `counterpart-context` |

- `save` needs an empty folder, or one that holds an earlier vault. In Obsidian choose **Open folder as vault**.
- `add` takes every `.md` file. A note whose title exists already is left alone, and listed. Decisions wait until a person accepts them. Notes shows them at the top of its list, with a button that accepts all of them at once.
- Secrets are never in the vault.
- The copy on GitHub can be read by everyone who can read the repository.
