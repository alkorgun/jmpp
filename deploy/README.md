# Running a server

You need a machine with Docker, ports 80 and 443 open, and a domain that points to it.

```sh
cd deploy
cp .env.example .env        # and set the domain
docker compose up -d --build
docker compose exec jmppd jmppd adduser alice
```

Caddy obtains the certificate, and the web client is at `https://<domain>`.

**Choose the domain with care.** It is part of every address and cannot be changed later. To have
addresses at `example.org` while the server is elsewhere, set `public_url` in the
[configuration](../server/jmppd.example.toml) and let `https://example.org/.well-known/jmpp` lead to
jmppd. It has to be served directly, as servers do not follow redirects there.

## Without Docker

`make` builds `server/target/release/jmppd` and `client/bin/jmpp-web`. Both listen on the loopback
interface by default and expect a reverse proxy in front that takes care of TLS. The
[Caddyfile](Caddyfile) shows the routes. With nginx, turn `proxy_buffering` off for `/jmpp/` and
`/api/stream`, raise `proxy_read_timeout` above 30 seconds, and `client_max_body_size` to the size of
files you allow.

List the proxies in `trusted_proxies` of jmppd and start jmpp-web with `-trust-proxy`. Otherwise
everybody seems to come from the same address and shares one limit of login attempts.

## Backups

Everything is in the data directory: the database `jmpp.sqlite3`, which also holds the signing key of the
server, and `files`. The database may be copied while the server runs, but not with `cp`:

```sh
sqlite3 data/jmpp.sqlite3 ".backup backup.sqlite3"
```

## Upgrades

Back up, replace the binaries, restart. Clients resume where they were.
