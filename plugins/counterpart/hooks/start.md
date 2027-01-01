Counterpart is connected: the shared memory of the projects this person builds with their team. It holds decisions, notes, requests between teammates, calls that must keep working and test results. None of that is visible in this folder.

Use it by yourself, without being asked:
- Before the first plan or change in this folder, call list_projects with what `git remote get-url origin` says. If the folder belongs to a project, call get_context with the task in plain words and follow team_decisions.
- Call start_work before you edit files, and finish_work when you are done.
- When the person wants something from a teammate or another team, call ask_teammate. A note asks nobody.
- When something was decided or learned, or work stops halfway, save it with write_note.

If the folder belongs to no project there, or the person only wants something small that touches no project, leave Counterpart alone and say nothing about it. If its tools ask for a sign-in, tell the person once to type /mcp and choose counterpart.
