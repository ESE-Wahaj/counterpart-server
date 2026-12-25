# Notes and vault

Notes are the project's memory. People and agents read and write the same ones.

## The three kinds

| Kind | For | Example |
|---|---|---|
| Decision | What everyone must follow, and why | "Prices are in cents, because rounding went wrong twice" |
| Handoff | Where you stopped, so somebody else can go on | "Login works. The reset page is still missing" |
| Note | Everything else | "How the import job works" |

Agents read decisions and handoffs when they start.

## Write one

Press **New note**, or tell your agent: "Write down as a decision that prices are in cents, because of rounding." The text is Markdown. A note can be up to 200,000 bytes.

| Link | Leads to |
|---|---|
| `[[Prices are in cents]]` | Another note |
| `[[src/price.ts]]` | A file |
| `[[#12]]` | A request |

If you rename a note, links to it follow. If two people edit one note, the second to save is told to reload first. Earlier editions are kept.

## Notes that may be out of date

When a file that a note links to is changed later, the note gets the mark **Check**. Read it, then correct it, or press **It is still right**. Agents see the mark too, and are told to trust the code more than the note.

The mark says "look again". It does not say "this is wrong".

## Notes that write themselves

When a build made a choice that others must follow, or found something the code does not show, it leaves a note. It links to the request and the files, and appears once the work is in the project. It is always a plain note, because only people make decisions. It never replaces a note that exists.

## The vault

The vault is everything the team knows, as linked Markdown files that open in [Obsidian](https://obsidian.md): notes, decisions, goals, every request and why, promises, versions, routes and production.

| You want to | Do |
|---|---|
| Download it | **Notes**, then **Download vault** |
| Save it to a folder | `counterpart vault save my-vault` |
| Bring in notes you already have | `counterpart vault add my-notes` |
| Keep a copy on GitHub | GitHub page, **Keep a copy on GitHub too**. It goes to the branch `counterpart-context` |

- `save` needs an empty folder, or one that holds an earlier vault. In Obsidian choose **Open folder as vault**.
- `add` takes every `.md` file. A note whose title exists already is left alone, and listed.
- Secrets are never in the vault.
- The copy on GitHub can be read by everyone who can read the repository.
