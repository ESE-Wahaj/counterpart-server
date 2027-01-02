# Run it without Docker

Two ways: on your own network for a team in one room, or behind your own HTTPS proxy.

## What you need

| Thing | Version |
|---|---|
| Node | 22.18 or newer |
| Git | Any recent one |
| Rust, with `cargo` | To build the server |
| PostgreSQL | 15 or newer |

## On your own network

In the folder with the source code:

```
npm install
npm run build
npm link
counterpart server --lan
```

- It uses `DATABASE_URL` if you set it. Otherwise it makes its own small database from the PostgreSQL on this computer, on port 4748, reachable only from this computer.
- It makes its own certificate, so everything is encrypted.
- It prints the exact line for your teammates, with the certificate's fingerprint:

```
counterpart login https://192.168.1.20:4747 --fingerprint 3f9a...
```

Their browser warns about the certificate, because no outside authority vouches for it.

> [!WARNING]
> `npm install -g --allow-remote=root https://...` may refuse this server's own certificate. We have not tested that step on such a network. If it fails, copy the file `app/dist/counterpart.tgz` to the other computer and run `npm install -g counterpart.tgz` there.

| Option | Does |
|---|---|
| `--lan` | Lets other computers on your network connect. Without it, only this computer can |
| `--port 4747` | Another port |
| `--open-signup` | Anyone who reaches it can make an account. Otherwise they need an invitation |

Its data is in the folder `.counterpart` in your home folder: `database`, `certificate`, `server-key`. Keep a [backup](backups.md).

## Behind your own HTTPS proxy

Build it with `npm run build`. Then start the server with its settings. On Linux:

```bash
export DATABASE_URL="postgres://counterpart:password@127.0.0.1:5432/counterpart"
export PUBLIC_URL="https://counterpart.example.com"
export SERVER_KEY="a-long-random-text-of-at-least-32-characters"
export WEB_DIR="$PWD/app/dist"
export TRUST_PROXY=1
server/target/release/counterpart-server
```

It listens on `127.0.0.1:4747`. Point your proxy there. Two things matter:

| Proxy setting | Why |
|---|---|
| Set `X-Forwarded-For` | With `TRUST_PROXY=1` the server uses it to slow down password guessing |
| Do not buffer answers | Live updates would arrive late. In Caddy: `flush_interval -1`. In nginx: `proxy_buffering off` |

The database's tables are made at the first start. All settings are in [Settings](settings.md).

## HTTPS without a proxy

Set `TLS_DIR` to a folder. The server makes a certificate there and serves HTTPS itself. You can also put your own `cert.pem` and `key.pem` in that folder.

## Commands for the person who runs it

| Command | Does |
|---|---|
| `counterpart-server reset-link person@example.com` | Makes a link for a new password |
| `counterpart-server second-step-off person@example.com` | Turns off two-step sign-in, for an admin who lost their phone and the spare codes |
| `counterpart-server make-admin person@example.com` | Makes someone admin of the server |

They need the same settings as the server, at least `DATABASE_URL` and `PUBLIC_URL`. With `counterpart server`, write `counterpart server reset-link person@example.com`.
