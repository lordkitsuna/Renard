# Installing rustpiped

rustpiped is a single Rust binary that talks to one PostgreSQL database.
Configuration comes from a single file passed with `--config`; there are
no environment variables and no per-option command-line flags.

## Prerequisites

- Rust toolchain (or use a prebuilt release binary)
- PostgreSQL 15 or newer
- nginx (optional, for serving over HTTPS and the media proxy)

## Build

```sh
cargo build --release
```

The binary is `target/release/rustpiped`. As measured on the build machine: a cold release build of the whole workspace took about 1.5 minutes and produced a ~35 MB binary; yours will differ.

## Install

```sh
# Binary
install -Dm755 target/release/rustpiped /usr/local/bin/rustpiped

# Service account. The service runs with StateDirectory=rustpiped, so
# its home/data directory is /var/lib/rustpiped.
useradd --system --home-dir /var/lib/rustpiped --no-create-home rustpiped

# Config: start from the example, then edit. Mode 0600: the [db]
# database_url in the file is a secret, and rustpiped reads the whole
# config only from this file.
install -Dm600 deploy/config.example.toml /etc/rustpiped/config.toml
chown rustpiped /etc/rustpiped/config.toml
chmod 600 /etc/rustpiped/config.toml
```

Edit `/etc/rustpiped/config.toml`:

- `public_url`: the origin users' browsers will use, e.g.
  `https://rustpiped.example.com`. The API embeds `<public_url>/proxy`
  into media URLs, so this must be reachable by your users.
- `listen`: `127.0.0.1:8080` behind a same-host reverse proxy (default,
  recommended) or `unix:/run/rustpiped/rustpiped.sock` for a Unix
  socket (then uncomment the `RuntimeDirectory=` lines in the unit and
  see the unix-socket note in `deploy/nginx.example.conf`).
- `[db] database_url`: your PostgreSQL connection string. Create the
  database and user first, e.g.:

  ```sql
  CREATE USER rustpiped WITH PASSWORD 'change-me';
  CREATE DATABASE rustpiped OWNER rustpiped;
  ```

- `data_dir`: leave the default; the unit sets the working directory to
  `/var/lib/rustpiped`, so the cache lands there.
- `[limits] trust_forwarded_for`: only takes effect for requests coming
  from a loopback or private proxy address, so a client that reaches
  rustpiped directly cannot spoof its address.

```sh
# Systemd unit
install -Dm644 deploy/rustpiped.service /etc/systemd/system/rustpiped.service
systemctl daemon-reload
systemctl enable --now rustpiped
```

Check: `journalctl -u rustpiped` should show `rustpiped database ready`
(if `[db]` is set) and then the listen line. `curl
http://127.0.0.1:8080/healthcheck` returns `200 OK` when healthy.

## First user

Accounts need the database. Create an admin:

```sh
sudo -u rustpiped /usr/local/bin/rustpiped \
  --config /etc/rustpiped/config.toml \
  create-user admin
```

The password is read from stdin (one line); pipe it in, e.g.
`echo 'secret' | ...`. Registration stays disabled until you set
`[accounts] registration_enabled = true` in the config and restart.

## Reverse proxy (nginx)

Copy `deploy/nginx.example.conf`, point `server_name`, the certificate
paths and the upstream at your setup, then validate with
`nginx -t`. The example passes every route at the site root (API, web
UI, media proxy) straight through. If you serve rustpiped from a path
prefix instead of the site root, also set `public_url` to that prefix.

The example uses a Unix-socket upstream, matching
`listen = "unix:/run/rustpiped/rustpiped.sock"` in the rustpiped config
(the recommended variant); the commented `server 127.0.0.1:8080` line is
the TCP alternative.

Key points the example encodes:

- `client_max_body_size 2000k` — rustpiped's largest accepted body is
  the subscription import (~2 MB); web forms are 4 KB.
- `proxy_buffering off` on the video route — playback must stream, not
  buffer; nginx caches only the image paths under `/proxy/`
  (`proxy_cache rustpiped_images`), never `videoplayback` or the
  rewritten manifests. The SSE route `/x/chat/twitch/{login}` carries
  `X-Accel-Buffering: no` itself, so nginx passes it through unbuffered
  without extra location blocks.
- The forwarded headers (`X-Real-IP`, `X-Forwarded-For`,
  `X-Forwarded-Proto`, `X-Forwarded-Host`) name the real client and are
  trusted by rustpiped only from a local proxy: a Unix-socket
  connection or a loopback TCP peer always counts; a non-loopback TCP
  peer needs `trust_forwarded_for = true` in the rustpiped config.
  Run nginx on the same host.

## Backups

Back up the database (accounts, persistent extractor cache, feeds) and
the config file. `data_dir` holds only the rustypipe storage cache and
can be recreated.

## Graceful stop / restart

The binary handles SIGTERM and SIGINT; `systemctl restart rustpiped` is
safe at any time.

## Troubleshooting

- **Service fails at start with "database connection failed"** — the
  config's `[db]` URL is wrong or PostgreSQL is not up. The unit orders
  after `network-online.target` and `postgresql.service`; check the
  journal for which one failed. The error never contains the URL.
- **Upstream throttling** — rustpiped has an outbound rate-limit
  breaker: on upstream 429/503 responses it backs off, doubling from
  `[rate_limit] backoff_initial_secs` (default 30 s) up to
  `backoff_max_secs` (default 900 s). If your deployment is throttled
  persistently, lower `requests_per_second`/`burst`.
- **Stale results after an extractor update** — in-memory extractor
  cache entries live up to their stale TTLs (streams 5.5 h, most others
  24 h). Restarting the service clears them; `[cache]` TTLs in the
  config control how long entries are kept.
- **Service fails under hardening** — if the journal shows permission
  errors, relax `MemoryDenyWriteExecute` or
  `SystemCallFilter=@system-service` in the unit first; the HTTP worker
  threads use large stacks (`LimitSTACK=infinity` is already set).

## Limits and what is not included

This is the Phase 6 deployment surface. Not included yet (Phase 7 and
later):

- No automatic TLS termination inside the binary; use a reverse proxy
  for HTTPS.
- No horizontal scaling story: the in-memory cache and feed loop assume
  one process.
- Feed refresh and cache sweep only run when `[db]` is configured.
- The web UI assumes the site root (or a `public_url` path prefix); no
  subpath rewrites inside the binary.
- SponsorBlock/DeArrow/RYD relays run inside rustpiped (outbound);
  there is no option to proxy them to external instances.
