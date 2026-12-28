# Backups and updating

Everything that lasts is in PostgreSQL. Back up that database, and keep `SERVER_KEY` somewhere else.

## Make a backup

With Docker, in the folder with `docker-compose.yml`:

```
docker compose exec -T database pg_dump -U counterpart -Fc counterpart > counterpart.dump
```

> [!WARNING]
> On Windows, run this in Git Bash or the Command Prompt. The PowerShell that comes with Windows changes the file while it writes it.

Without Docker, with your own `DATABASE_URL`:

```
pg_dump -Fc -f counterpart.dump "$DATABASE_URL"
```

| Also keep | Why |
|---|---|
| `SERVER_KEY`, or the file `server-key` | Without it, GitHub has to be connected again |
| `.env` | Your settings. It holds passwords, so keep it private |

Keep the key and the backup in different places.

## Put a backup back

This replaces what is in the database now. With Docker:

```
docker compose stop server
docker compose exec -T database pg_restore -U counterpart -d counterpart --clean --if-exists < counterpart.dump
docker compose start server
```

Run it in Git Bash, the Command Prompt or a Linux terminal.

Try this on a spare computer now and then. An untested backup is only a hope.

After a restore, people keep their files. If a computer has a newer version than the restored server, it stops and says: `This folder is ahead of the project. Its history may have been removed.` Connect a new folder with `counterpart link`, copy the newer files into it, and share them.

## Update the server

1. Make a backup.
2. Get the new source code.
3. Run:

```
docker compose up -d --build
```

If you use the server agent:

```
docker compose --profile agent up -d --build
```

The database is brought up to date when the server starts.

Without Docker, run `npm run build` and start the server again.

## Update people's computers

Each person installs the program again from the server, then restarts `counterpart start`:

```
npm install -g --allow-remote=root https://your-server/counterpart.tgz
```
