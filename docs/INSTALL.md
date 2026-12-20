# Installing Renard

Renard is a single Rust binary that talks to one PostgreSQL database.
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

The binary is `target/release/renard`. As measured on the build machine: a cold release build of the whole workspace took about 1.5 minutes and produced a ~35 MB binary; yours will differ.

## Install

```sh
# Binary
install -Dm755 target/release/renard /usr/local/bin/renard

# Service account. The service runs with StateDirectory=renard, so
# its home/data directory is /var/lib/renard.
useradd --system --home-dir /var/lib/renard --no-create-home renard

# Config: start from the example, then edit. Mode 0600: the [db]
# database_url in the file is a secret, and renard reads the whole
# config only from this file.
install -Dm600 deploy/config.example.toml /etc/renard/config.toml
chown renard /etc/renard/config.toml
chmod 600 /etc/renard/config.toml
```

Edit `/etc/renard/config.toml`:

- `public_url`: the origin users' browsers will use, e.g.
  `https://renard.example.com`. The API embeds `<public_url>/proxy`
  into media URLs, so this must be reachable by your users.
- `[proxy] hash_secret`: **required**. Renard refuses to start when it
  is missing or empty. It signs every `/proxy` URL (`qhash`), so the media
  and image proxy serves only URLs this server handed out. Use a long
  random value, e.g. `openssl rand -hex 32`; changing it later breaks
  proxied URLs that clients still hold.
- `listen`: `unix:/run/renard/renard.sock` — a Unix socket behind
  nginx on the same host, the recommended variant and the one
  `deploy/nginx.example.conf` is written for (then uncomment the
  `RuntimeDirectory=` lines in the unit, which create `/run/renard`).
  `127.0.0.1:8080` is the alternative for a same-host TCP upstream: set it
  here and switch to the commented `server 127.0.0.1:8080` line in the
  nginx example. A loopback peer is trusted like the socket, so neither
  variant needs `trust_forwarded_for`.
- `[db] database_url`: your PostgreSQL connection string. Create the
  database and user first, e.g.:

  ```sql
  CREATE USER Renard WITH PASSWORD 'change-me';
  CREATE DATABASE Renard OWNER Renard;
  ```

- `data_dir`: leave the default; the unit sets the working directory to
  `/var/lib/renard`, so the cache lands there.
- `[limits] trust_forwarded_for`: only takes effect for requests coming
  from a loopback or private proxy address, so a client that reaches
  Renard directly cannot spoof its address.

```sh
# Systemd unit
install -Dm644 deploy/renard.service /etc/systemd/system/renard.service
systemctl daemon-reload
systemctl enable --now renard
```

Check: `journalctl -u renard` should show `renard database ready`
(if `[db]` is set) and then the listen line. `curl
http://127.0.0.1:8080/healthcheck` returns `200 OK` when healthy. Before
starting the service you can validate the file without touching the
database or a port: `renard --config /etc/renard/config.toml
check-config` prints `config OK` or the exact error. `renard
--version` prints the version the binary was built with. Logging is at
info level by default (`log_level` in the config, or `RUST_LOG` for a
one-off override); access lines, warnings for upstream failures and the
startup lines go to stderr, which the journal captures.

## Botguard for SABR (optional)

SABR playback can carry a PO token minted by the external
[`rustypipe-botguard`](https://codeberg.org/ThetaDev/rustypipe-botguard) sidecar.
This is entirely opt-in: the server NEVER auto-detects the binary, and nothing
about plain `/streams` playback changes when it is off.

1. Obtain the binary yourself (the server never downloads or installs it) and make
   it executable by the service user. Tested release: v0.1.2,
   `rustypipe-botguard-v0.1.2-x86_64-unknown-linux-gnu.tar.xz`, sha256
   `4f2ec561e8f9fadece7deadc6ce0624fbdedd852222c3eb194c22153b1323129`
   (yt-sabr-4b, 2026-12-06).

   **Status (yt-sabr-4d):** with botguard on, SABR playback through `/x/dash`
   works end to end for both web clients (`mweb` and `desktop`), verified
   live from a stable IP. From an egress IP googlevideo distrusts (seen from
   a cloud container) SABR requests get HTTP 403 and `/x/dash` falls back to
   the plain manifest. Plain `/streams` keeps working (it stays on the
   IOS/TV clients). The first web-client player request of a new YouTube
   player version runs the bundled JS solver once (about 5 s of CPU).
2. Enable it in the config:

   ```toml
   [youtube.botguard]
   bin = "/opt/renard/rustypipe-botguard"
   # Optional; defaults to <data_dir>/rustypipe/bg_snapshot.bin
   # snapshot_file = "/var/lib/renard/bg_snapshot.bin"

   [proxy.sabr]
   # Which client fetches the SABR player response while botguard is on:
   # "mweb" (default) or "desktop". Ignored while botguard is off.
   player_client = "mweb"
   ```

3. Check it: `./renard check-config` prints the SABR player client and, when
   botguard is configured, probes the binary once and reports its version — or a
   clear "configured but unusable" line. The same probe runs at startup.
   The snapshot file is created inside the data directory (never `$HOME`).

Tokens are secrets: they appear only inside SABR requests to Google, never in
logs, API JSON, or error messages. If the sidecar is missing, hangs or fails,
the server warns once and SABR keeps working exactly as before (no-token IOS
path); plain streaming is never affected.

## First user

Accounts need the database. Registration is disabled by default, so the
very first account must be created with the CLI — use `--admin` so it
can create or remove other users:

```sh
sudo -u renard /usr/local/bin/renard \
  --config /etc/renard/config.toml \
  create-user admin --admin
```

The password is read from stdin (one line); pipe it in, e.g.
`echo 'secret' | ...`. Registration stays disabled until you set
`[accounts] registration_enabled = true` in the config and restart.

Admin accounts also see an instance overview at `/ui/admin` (linked from
Settings): version, uptime, memory, open chat relays and SABR sessions,
stored rows and the database size. The same figures are JSON at
`GET /x/admin/overview` (admin credentials; 404 for anyone else).

## Reverse proxy (nginx)

Copy `deploy/nginx.example.conf`, point `server_name`, the certificate
paths and the upstream at your setup, then validate with
`nginx -t`. The example passes every route at the site root (API, web
UI, media proxy) straight through. If you serve Renard from a path
prefix instead of the site root, also set `public_url` to that prefix.

The example uses a Unix-socket upstream, matching
`listen = "unix:/run/renard/renard.sock"` in the Renard config
(the recommended variant); the commented `server 127.0.0.1:8080` line is
the TCP alternative.

Key points the example encodes:

- `client_max_body_size 2000k` — Renard's largest accepted body is
  the subscription import (~2 MB); web forms are 4 KB.
- `proxy_buffering off` on the video route — playback must stream, not
  buffer; nginx caches only the image paths under `/proxy/`
  (`proxy_cache renard_images`), never `videoplayback` or the
  rewritten manifests. The SSE route `/x/chat/twitch/{login}` carries
  `X-Accel-Buffering: no` itself, so nginx passes it through unbuffered
  without extra location blocks.
- The forwarded headers (`X-Real-IP`, `X-Forwarded-For`,
  `X-Forwarded-Proto`, `X-Forwarded-Host`) name the real client and are
  trusted by Renard only from a local proxy: a Unix-socket
  connection or a loopback TCP peer always counts; a non-loopback TCP
  peer needs `trust_forwarded_for = true` in the Renard config.
  Run nginx on the same host.

Access logs and session tokens: Piped clients (LibreTube and others) send
the session token in the query string, `?authToken=<token>`, on `/feed`
and `/feed/rss`, and Renard also accepts it on `/x/feed`,
`/x/feed/items` and `/x/live`. nginx's default `combined` log format
writes `$request`, which includes the query string, so those tokens end
up in the access log. Configuring nginx is up to you; to keep tokens out
of the log, log the path without the query string, for example:

```nginx
log_format renard_noquery '$remote_addr - $remote_user [$time_local] '
                             '"$request_method $uri $server_protocol" '
                             '$status $body_bytes_sent "$http_referer" '
                             '"$http_user_agent"';
access_log /var/log/nginx/renard.access.log renard_noquery;
```

(`log_format` belongs in the `http` block; `access_log` in the `server`
block.) Treat existing logs that contain `authToken=` as secrets, or
delete them.

## Backups

Back up the database (accounts, persistent extractor cache, feeds) and
the config file. `data_dir` holds only the rustypipe storage cache and
can be recreated.

```sh
# Back up (run as a role that can read the renard database):
sudo -u postgres pg_dump renard | gzip > /backup/renard-$(date +%F).sql.gz

# Restore into an empty database (drop and re-create it first):
gunzip -c /backup/renard-2026-11-30.sql.gz | \
  sudo -u postgres psql -d renard
```

The database URL the app uses is in `[db] database_url` in the config;
the dump only needs read access, the restore needs a role that can
create tables. Keep one dump plus the config file and you can rebuild a
host from the binary alone.

## Upgrade / rollback

Migrations apply automatically at startup, in order. Upgrading is
replacing the binary and restarting: `systemctl restart renard`.
Migrations are forward-only, so a rollback means taking the two steps
back together: stop the service, restore the dump taken before the
upgrade, and start the previous binary. Take the dump before every
upgrade.

### Moving an install from the old name (rustpiped → Renard)

The project was called rustpiped until 12-19. The binary, unit, paths and
service user now carry the name `renard`; the database, its contents and
the config format are unchanged, and stored Twitch tokens, YouTube cookies
and sessions keep working. An existing install keeps running under the old
names until you move it; to move it:

```sh
systemctl disable --now rustpiped
install -Dm755 target/release/renard /usr/local/bin/renard
install -d -m700 /etc/renard
mv /etc/rustpiped/config.toml /etc/renard/config.toml
# In the config: data_dir and a unix: listen path that name rustpiped
# (e.g. /var/lib/rustpiped, /run/rustpiped/rustpiped.sock) → renard.
mv /var/lib/rustpiped /var/lib/renard
useradd --system --home-dir /var/lib/renard --no-create-home renard
chown -R renard: /var/lib/renard /etc/renard
install -Dm644 deploy/renard.service /etc/systemd/system/renard.service
systemctl daemon-reload && systemctl enable --now renard
# nginx: point the upstream at the new socket (/run/renard/renard.sock),
# then reload nginx.
```

Keep the database name and role as they are (the `database_url` in the
config names them); renaming them is optional and not needed. Remove the
old unit, binary and user once the new service runs.

## Graceful stop / restart

The binary handles SIGTERM and SIGINT; `systemctl restart renard` is
safe at any time.

## Troubleshooting

- **Service fails at start with "database connection failed"** — the
  config's `[db]` URL is wrong or PostgreSQL is not up. The unit orders
  after `network-online.target` and `postgresql.service`; check the
  journal for which one failed. The error never contains the URL.
- **Upstream throttling** — Renard has an outbound rate-limit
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
- SponsorBlock/DeArrow/RYD relays run inside Renard (outbound);
  there is no option to proxy them to external instances.
