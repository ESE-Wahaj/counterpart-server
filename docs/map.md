# The map

The map shows people, files, routes, requests and notes, and how they are connected.

![The project as glass balls over a galaxy](images/map.jpg)

| Do | To |
|---|---|
| Click anything | Open its code, history and links beside the map |
| Click a person | See what they are doing and what they built |
| Scroll, drag, double-click | Zoom, move, show everything |
| Click a name in the list | Hide or show that kind |
| Search above the map | Find something with the keyboard |
| Colour by person | See who last changed what |
| Calm background | Hide the galaxy, for reading longer |

Each kind has its own colour and sign, shown in the list. Files of one folder stay in one soft field. Something that pulses is being edited right now.

## Where the lines come from

The server reads the code itself. It finds imports, routes and names in these languages: TypeScript and JavaScript (also Vue and Svelte), Python, Go, Rust, Java, Kotlin, C#, Ruby, PHP, Dart and Swift.

It looks for patterns, and does not run the code. A route that is written in an unusual way appears only after a [promise](promises.md) has proven it. Very large and minified files are not read.
