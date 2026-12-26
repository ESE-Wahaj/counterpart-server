# More names for one server

`DOMAIN` in `.env` is the server's one real address. To send other names there, for example `www` or an address you used before, put a file here that ends in `.caddy`:

```
www.example.com, old.example.com {
	redir https://example.com{uri} 308
}
```

Each name has to point to this server. Then run `docker compose restart proxy`. Computers and agents that were connected by the old address have to connect again, because a sign-in belongs to one address.

A file that ends in `.rules` adds rules to the main address itself, in the language of a [Caddyfile](https://caddyserver.com/docs/caddyfile).
