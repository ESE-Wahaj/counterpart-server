# counterpart.json

This file in the root of your project tells Counterpart how to install, test and start it. It is shared with the team, like any other file.

```json
{
  "setup": "npm ci",
  "checks": ["npm test"],
  "service": {
    "start": "npm start",
    "url": "http://127.0.0.1:{port}",
    "readyPath": "/health"
  }
}
```

| Field | Meaning | Without it |
|---|---|---|
| `setup` | Installs packages. Runs when package files change, and in separate copies | Nothing is installed |
| `checks` | Commands that must all succeed before anything is shared. One text, or a list | Nothing is tested before sharing |
| `service.start` | Starts your app for example calls | Example calls and promises cannot run |
| `service.url` | Where it answers. It must be on this computer | Required with `service` |
| `service.readyPath` | An address that answers when the app is ready | `/` |

## Rules

- Your app must listen on the port in the environment variable `PORT`. You can also write `{port}` in `start` and `url`.
- It gets 60 seconds to start. Each example call gets 10 seconds. A check gets 15 minutes.
- A check passes when the command ends with exit code 0.
- For each set of example calls, the app starts fresh in its own copy of the files. Files that are not shared, such as a local database, are not in that copy. Let your app make its own test data when it starts.
- `node_modules`, `.venv` and `venv` are borrowed from your folder.

## Reading and accepting

These commands run on your computer, so you decide:

```
counterpart trust
```

It shows them and remembers that you accepted exactly these. If a teammate changes them, nothing runs until you read them again. A build by an AI can never change this file. The server agent has the same rule: an admin accepts them on its page.

## Examples

Python with FastAPI:

```json
{
  "setup": "pip install -r requirements.txt",
  "checks": ["python -m pytest"],
  "service": {
    "start": "uvicorn app.main:app --port {port}",
    "url": "http://127.0.0.1:{port}",
    "readyPath": "/docs"
  }
}
```

Go:

```json
{
  "checks": ["go vet ./...", "go test ./..."],
  "service": { "start": "go run ./cmd/api", "url": "http://127.0.0.1:{port}" }
}
```

A project without an HTTP app:

```json
{ "setup": "npm ci", "checks": ["npm run typecheck", "npm test"] }
```
