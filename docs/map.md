# The map

The map shows everything in your project as a tree: parents on the left, what they hold on the right.

![The code of a project as a tree over a galaxy](images/map-tree.webp)

| Tab | Shows |
|---|---|
| **Knowledge base** | Decisions, notes in their folders, handoffs, requests, and the people |
| **Code base** | Folders inside folders, their files, and the routes a file offers |

| Do | To |
|---|---|
| Click a folder | Open or close it |
| Click a file, note, request or person | Open it beside the map. The way to it lights up, and dashed lines lead to what it uses |
| Press the small **i** on a folder | See what is in it: kinds of files, who changed it last |
| Press **Ask a teammate about this** | Start a request about it, without leaving the map |
| Scroll, drag, pinch | Zoom and move |
| Use the arrow keys | Walk through the tree. Enter opens |
| Press the buttons at the lower right | Open everything, close everything, or see it all |
| Search above the map | Find something, however deep it lies |
| Click a name in the list | Hide or show that kind |
| Colour by person | See who last changed what |
| Calm background | Hide the galaxy, for reading longer |

A dot that glows on a file means somebody is editing it right now. In a large project only the first levels are open, and a very long folder shows its first 60 entries.

Two more views are in the list beside the map. **Boxes** lays every folder out as a box with its files inside. **Links** shows what belongs together, wherever it lies.

## The colours

| Colour | Files |
|---|---|
| Blue | Code |
| Turquoise | Tests |
| Violet | Markdown and text |
| Grey | Settings and data |
| Pink | Styles |
| Green | Pictures and media |

The ending, such as TS or MD, is written on the sheet, so you never need the colour alone. Routes, requests, notes, decisions and handoffs each have a sign of their own.

## Where the lines come from

The server reads the code itself. It finds imports, routes and names in these languages: TypeScript and JavaScript (also Vue and Svelte), Python, Go, Rust, Java, Kotlin, C#, Ruby, PHP, Dart and Swift.

It looks for patterns, and does not run the code. A route that is written in an unusual way appears only after a [promise](promises.md) has proven it. Very large and minified files are not read.
