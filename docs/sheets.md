# Sheets

Shared tables that people, agents and test computers fill in together. Open **Sheets** in a project.

## The sheets that are there already

These fill themselves, and always show how things are now. Nobody has to copy anything.

| Sheet | One row for each |
|---|---|
| Requests | Request or command: its state, who asked, for whom |
| Test runs | Run of a [test computer](testing.md): passed, failed, blocked |
| Problems found | Thing that a run saw go wrong, and whether it is solved |

Click a row's name to open the request or run itself.

## Test cases

Press **Test cases** once. The sheet has a row for each thing that must work: its area, the steps, what is expected, its priority, and what it belongs to.

| Who | Does |
|---|---|
| A person | Writes and changes rows, like in any table |
| Any connected agent | Writes cases for what it builds. Ask: "Write test cases for the checkout" |
| The test computer | Reads the cases, goes through them, and reports each one as passed, failed or blocked |

The last result stands beside each case, with the run it came from. Open a case, such as `TC-3`, to see every result it ever had. A case that fails becomes a problem, so agents hear of it before they change that part.

A test computer adds cases, but changes only the ones it wrote.

## Your own sheets

Press **New sheet**, and choose the columns.

| Column | Takes |
|---|---|
| Text, Long text | Anything. A long text can have several lines |
| Number, Date, Web address | Only that |
| Choice | One of the words you list |
| Yes or no | A tick |
| Person | A name, with your team suggested |

- Click a cell to write in it. Enter goes down, Tab goes right, Esc leaves it as it was.
- If two people change one row at the same moment, the second is told, and nothing is lost.
- Every change is kept. Open a row by its number to see who wrote what.
- A column can get another name. What is in it stays.
- Only a person can delete a row or a sheet.

## Excel, LibreOffice and Google Sheets

**CSV** downloads a sheet. **Bring in CSV** makes a new sheet from a file, or adds its rows to one you have. A cell that looks like a formula leaves as plain text, so it cannot run on somebody else's computer.

## Limits

| Thing | Limit |
|---|---|
| Sheets in one project | 100 |
| Rows in one sheet | 5,000 |
| Columns in one sheet | 40 |
| Text in one cell | 8,000 characters |

A cell that contains what looks like a real key is refused, because everyone in the project reads sheets.
