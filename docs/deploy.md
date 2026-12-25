# Run it with Docker

This puts a server with HTTPS on the internet. You need a computer with Docker, and a domain name that points to it, with ports 80 and 443 open.

## With Docker

**1. Get the source code**, and open a terminal in its folder.

**2. Make the settings file:**

```
cp .env.example .env
```

**3. Fill in three lines in `.env`:**

| Line | What to write |
|---|---|
| `DOMAIN` | Your domain name, without `https://` |
| `DATABASE_PASSWORD` | Letters and digits only. Make one with `openssl rand -hex 24` |
| `SERVER_KEY` | Make one with `openssl rand -hex 32`. Needed for GitHub. Keep a copy somewhere safe |

**4. Start it:**

```
docker compose up -d --build
```

**5. Open your domain and make your account at once.** The first account becomes the admin of the server, so do this before you share the address.

HTTPS certificates are fetched and renewed by themselves.

| Container | Does |
|---|---|
| `database` | PostgreSQL 17. Holds everything that lasts |
| `server` | Counterpart |
| `proxy` | Caddy. HTTPS, and sharing the load between copies of the server |
| `agent` | The [server agent](server.md). Only starts with `--profile agent` |

## Is it working?

```
docker compose ps
docker compose logs server
```

`https://your-domain/health` answers `ok` when the server and its database work.

## The server agent

In the project, open **Server agent**, add it and make its key. Put the key and at least one AI key in `.env`, then:

```
docker compose --profile agent up -d --build
```

One agent can serve several projects: separate their keys with commas. Its image has Node, Git and Python. If your tests need something else, add it to `deploy/agent.Dockerfile`. More in [The server agent](server.md).

## A small server with 1 GB of memory

Compiling needs more memory than that. Build the image on another computer, name it `counterpart-server:live`, load it on the server, then:

```
docker compose -f docker-compose.yml -f deploy/small.yml up -d
```

## What was tested

Every push builds these images on GitHub, starts the database, server and proxy together, and opens the app over HTTPS. It also runs on a small public server with its own HTTPS address: one Oracle VM with 1 GB of memory. How many people that one can serve at once has not been measured.

## Next

| Topic | Page |
|---|---|
| A server on your own network, or behind your own proxy | [Without Docker](without-docker.md) |
| Every setting | [Settings](settings.md) |
| Backups and new versions | [Backups and updating](backups.md) |
| Who may sign up, pausing, costs | [The control room](server-admin.md) |
| More people, and measured speed | [Growing](growing.md) |
