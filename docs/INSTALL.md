# Installing Renard

Renard is one program (`renard`) plus one PostgreSQL database. nginx sits
in front of it for HTTPS. This guide installs all three on one Debian 12,
Ubuntu 22.04/24.04 or Arch Linux machine, step by step. Where the commands
differ, a step has a **Debian/Ubuntu** and an **Arch** variant; run only
the one for your system. A container setup (Docker or
Podman with Compose) is described further down, under
[Container](#container).

Commands that start with `sudo` change the system; everything else runs
as your normal user. Lines in `ALL_CAPS` such as `RENARD_HOST` are values
you choose.

## What you need

- A Debian 12, Ubuntu 22.04/24.04 or Arch Linux machine (x86-64 or
  arm64) with `sudo`. About 4 GB of RAM and 5 GB of disk for the build; running needs
  much less (a few hundred MB).
- A domain name pointing at that machine, for example
  `renard.example.com`, with ports 80 and 443 reachable from the
  internet (Let's Encrypt checks port 80 when it issues the certificate).
- About 30 minutes.

Throughout this guide, replace `renard.example.com` with your domain.

## 1. Install the packages

**Debian/Ubuntu:**

```sh
sudo apt update
sudo apt install -y build-essential pkg-config libssl-dev git curl nano \
    postgresql nginx certbot
```

Renard needs a recent Rust compiler (the one in Debian's packages is too
old). Install it with rustup, as your normal user, and accept the
defaults:

```sh
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
. "$HOME/.cargo/env"
```

**Arch:** Arch's own Rust package is recent enough. (If you already use
`rustup`, leave `rust` out of the list: the two packages conflict.)

```sh
sudo pacman -Syu --needed base-devel git curl openssl nano rust \
    postgresql nginx certbot
```

Arch does not set up PostgreSQL's data folder or start it for you; do
that once:

```sh
sudo -iu postgres initdb -D /var/lib/postgres/data \
    --locale=C.UTF-8 --encoding=UTF8 \
    --auth-local=peer --auth-host=scram-sha-256
sudo systemctl enable --now postgresql
```

## 2. Download and build Renard

```sh
git clone https://github.com/lordkitsuna/renard.git
cd renard
cargo build --release --locked -p server
```

The build takes a few minutes. The result is `target/release/renard`.
Install it:

```sh
sudo install -Dm755 target/release/renard /usr/local/bin/renard
renard --version
```

Stay in the `renard` folder for the next steps: they copy files from it.

## 3. Create the database

Make a random password for the database (hex only, so it needs no
escaping inside the connection URL) and keep it for step 4:

```sh
openssl rand -hex 24
```

Create the database user and the database. `sudo -u postgres psql` opens
the PostgreSQL prompt; paste the two lines, with your password in place of
`DB_PASSWORD`, then type `\q` to leave:

```sh
sudo -u postgres psql
```

```sql
CREATE USER renard WITH PASSWORD 'DB_PASSWORD';
CREATE DATABASE renard OWNER renard;
```

Renard creates its tables itself when it first starts.

## 4. Create the service user and the config file

```sh
sudo useradd --system --home-dir /var/lib/renard --no-create-home renard
```

Make two more random values, one for each secret below:

```sh
openssl rand -hex 32
openssl rand -hex 32
```

Write the config file. It holds the database password, so only the
`renard` user may read it:

```sh
sudo install -d -m 700 -o renard /etc/renard
sudo -u renard nano /etc/renard/config.toml
```

Paste this, then fill in your domain and the three values:

```toml
# Renard talks to nginx over this socket file.
listen = "unix:/run/renard/renard.sock"

# The address people type in their browser.
public_url = "https://renard.example.com"

[proxy]
# The first `openssl rand -hex 32` value. Signs the video and image links
# Renard hands out; changing it later breaks links that apps still hold.
hash_secret = "FIRST_RANDOM_VALUE"

[db]
database_url = "postgres://renard:DB_PASSWORD@localhost:5432/renard"

[twitch]
# The second `openssl rand -hex 32` value. Encrypts linked Twitch
# accounts and saved YouTube cookies; changing it later means everyone
# has to link them again.
token_key = "SECOND_RANDOM_VALUE"
```

Every other setting has a sensible default. `deploy/config.example.toml`
lists them all with an explanation (cache times, rate limits, session
length and so on); copy any line you want to change into your file.

Check the file:

```sh
sudo chmod 600 /etc/renard/config.toml
sudo -u renard renard --config /etc/renard/config.toml check-config
```

It prints `config OK`, or names the line that is wrong. It does not touch
the database yet.

## 5. Start the service

```sh
sudo install -Dm644 deploy/renard.service /etc/systemd/system/renard.service
sudo systemctl daemon-reload
sudo systemctl enable --now renard
```

nginx has to reach Renard's socket, which belongs to the `renard`
group, so add nginx's user to that group. The user is `www-data` on
Debian/Ubuntu and `http` on Arch:

```sh
sudo usermod -aG renard www-data    # Debian/Ubuntu
sudo usermod -aG renard http        # Arch
```

Check that Renard is up:

```sh
sudo systemctl status renard
sudo journalctl -u renard -n 20
sudo curl --unix-socket /run/renard/renard.sock http://localhost/healthcheck
```

The log should show `renard database ready` and `renard listening on
/run/renard/renard.sock`; the
last command prints `OK`. If the service keeps restarting, the log says
why (see [Troubleshooting](#troubleshooting)).

## 6. HTTPS and nginx

Get a certificate from Let's Encrypt. certbot needs port 80 for a moment,
so nginx is stopped while it runs (also on each automatic renewal):

```sh
sudo systemctl stop nginx
sudo certbot certonly --standalone -d renard.example.com \
    --pre-hook "systemctl stop nginx" --post-hook "systemctl start nginx"
sudo systemctl enable --now nginx
```

Certificates last 90 days. On Debian/Ubuntu, the certbot package already
renews them on a timer. **Arch** has no such timer; add one:

```sh
sudo tee /etc/systemd/system/certbot-renew.service >/dev/null <<'UNIT'
[Unit]
Description=Renew Let's Encrypt certificates

[Service]
Type=oneshot
ExecStart=/usr/bin/certbot renew --quiet
UNIT
sudo tee /etc/systemd/system/certbot-renew.timer >/dev/null <<'UNIT'
[Unit]
Description=Check twice a day whether certificates need renewing

[Timer]
OnCalendar=*-*-* 00,12:00:00
RandomizedDelaySec=1h
Persistent=true

[Install]
WantedBy=timers.target
UNIT
sudo systemctl daemon-reload
sudo systemctl enable --now certbot-renew.timer
```

**Arch** only: Arch's nginx has no `sites-available`/`sites-enabled`
folders. Create them and make nginx read the second one (run the `sed`
line only once):

```sh
sudo mkdir -p /etc/nginx/sites-available /etc/nginx/sites-enabled
sudo sed -i 's|^http {|http {\n    include /etc/nginx/sites-enabled/*;|' /etc/nginx/nginx.conf
```

Install the site, with your domain in place of `renard.example.com`
(the first line makes the folder for nginx's thumbnail cache):

```sh
sudo mkdir -p /var/cache/nginx
sudo cp deploy/nginx.example.conf /etc/nginx/sites-available/renard
sudo sed -i 's/renard\.example\.com/YOUR_DOMAIN/g' /etc/nginx/sites-available/renard
sudo ln -s /etc/nginx/sites-available/renard /etc/nginx/sites-enabled/renard
sudo nginx -t
sudo systemctl restart nginx
```

`nginx -t` must say `syntax is ok` and `test is successful` (on Arch a
warning about `types_hash` is harmless). A restart
(not a reload) is needed once, so nginx picks up its new `renard` group.

Open `https://renard.example.com` in a browser: you should see Renard's
home page with a search box.

The example config compresses Renard's text answers (scripts, styles,
JSON, video manifests, playlists, feeds) with gzip. Brotli compresses
better for the browsers that support it; it needs nginx's brotli module
(`libnginx-mod-http-brotli-filter` on Debian/Ubuntu, which loads itself;
`nginx-mod-brotli` on Arch, which also needs
`load_module /usr/lib/nginx/modules/ngx_http_brotli_filter_module.so;` at
the top of `/etc/nginx/nginx.conf`; `pacman -Ql nginx-mod-brotli` shows
the file). With the module loaded, uncomment the
`brotli` lines in
`/etc/nginx/sites-available/renard`, then `sudo nginx -t && sudo systemctl
reload nginx`. Leave video, images and `text/event-stream` (live chat)
out of both lists: they are already compressed, or must reach the browser
at once.

Optional, recommended: keep sign-in tokens out of nginx's access log. Some
apps (LibreTube and other Piped apps) put the token in the address
(`?authToken=…`), and nginx logs full addresses by default. To log
addresses without the part after `?`, add this to the `http { }` block of
`/etc/nginx/nginx.conf`:

```nginx
log_format renard_noquery '$remote_addr - $remote_user [$time_local] '
                          '"$request_method $uri $server_protocol" '
                          '$status $body_bytes_sent "$http_referer" '
                          '"$http_user_agent"';
```

and this inside the `server { }` block that has `listen 443` in
`/etc/nginx/sites-available/renard`:

```nginx
access_log /var/log/nginx/renard.access.log renard_noquery;
```

Then `sudo nginx -t && sudo systemctl reload nginx`. Treat older logs that
contain `authToken=` as secrets, or delete them.

## 7. Create the accounts

There is no sign-up page: you create an account for each person with the
`create-user` command. Make yourself an admin (admins also get an
"Instance overview" link in Settings, with memory use, database size and
so on):

```sh
read -rs PW && printf '%s\n' "$PW" | sudo -u renard renard \
    --config /etc/renard/config.toml create-user YOUR_NAME --admin; unset PW
```

Type the password (it is not shown) and press Enter. For everyone else,
the same without `--admin`:

```sh
read -rs PW && printf '%s\n' "$PW" | sudo -u renard renard \
    --config /etc/renard/config.toml create-user THEIR_NAME; unset PW
```

People can then sign in at `https://renard.example.com/ui/login`.

Anyone with an account in a Piped app such as LibreTube can also register
from the app if you set `registration_enabled = true` under `[accounts]`
in the config and restart Renard. It is off by default; leave it off
unless you want strangers to be able to sign up.

### Optional: only signed-in people may use Renard

A private household instance should not serve strangers: heavy use from
one address is what makes YouTube block it. With

```toml
[accounts]
login_required = true
```

nobody gets anything without a Renard account (not a YouTube one):

- the web UI sends visitors to the sign-in page, and back to the page they
  wanted afterwards;
- API requests without a credential get a 401. A credential is the web
  session cookie, a login token in the `Authorization` header (or the
  `authToken` URL parameter the Piped feed uses), or an API key
  (`Authorization: Key ...`, made under Settings);
- still open: `/healthcheck`, `/config`, the login routes, the UI's static
  files, and the `/proxy/...` media URLs, which are signed and only handed
  out inside answers to signed-in requests.

Needs the database (Renard refuses to start without one). Apps must send
their login token on every request: stock LibreTube sends it only for the
feed and subscriptions, so videos and search fail in it; use a client
that sends it everywhere.

## 8. Try it out

A short walk through the main features, to check the install works:

1. **Without signing in:** search for a video, open it, let it play for
   a minute and seek forward. Open a channel and switch between its
   Videos, Shorts and Live sections. Open a playlist and press Play all.
2. **Sign in** at `/ui/login`. Subscribe to two or three channels (the
   button under a video or on the channel page). The Feed page fills with
   their newest videos within a few minutes.
3. **Watch history:** watch part of a video, then open History; it
   should be there, and reopening the video continues where you stopped.
4. **Settings:** set the default quality and subtitle language, and in
   Skip settings under a video choose what happens with sponsor segments.
5. **Twitch:** open `https://renard.example.com/ui/tw/CHANNEL_NAME`. A live channel
   plays with chat; an offline one shows its past broadcasts. Twitch
   channels you add under Subscriptions appear in "Live now" at the top of
   the Feed while they are on air.
6. **Phone:** open the site on a phone and repeat a search and a video.
7. **LibreTube** (Android, optional): Settings → Instance → add an
   instance, with your `https://renard.example.com` as the API URL; pick
   it, then sign in with your Renard account under Settings → Instance →
   Login/Register. Search, play, subscribe.

Note anything that is slow, confusing or broken, with the page address and
what you did; `sudo journalctl -u renard --since "10 min ago"` shows the
server's side.

## Recommended: signed-in playback

YouTube more and more often answers guest playback from server
addresses with "Sign in to confirm you're not a bot", and then no video
plays. A Renard that plays as real, signed-in YouTube accounts rarely
meets that page: it fetches and streams each video the way YouTube's own
page does for that account. Renard is meant as a personal player, not an
anonymising proxy, so YouTube does see what each account watches, and the
account's YouTube history fills. We strongly recommend this setup for
every install. It takes three parts:

1. **Botguard** ([Botguard for SABR](#botguard-for-sabr)). It mints the
   tokens YouTube's web player sends; signed-in requests are only made
   with it.
2. **The session keeper** ([The session keeper](#the-session-keeper)). A
   signed-in YouTube session renews its cookies about every 10 minutes
   and YouTube refuses the old ones, so pasted cookies stop working quickly.
   The keeper holds each saved session open in a real Chromium and keeps
   it renewed. It needs Chromium, Xvfb and the database.
3. **Each person saves their YouTube cookies** in Renard under Settings →
   YouTube account (the keeper section says how to export them). Use a
   private window, so no other browser keeps using the same session, and
   preferably a spare YouTube account: YouTube may limit or block an
   account used this way.

Then check it:

- `renard --config /etc/renard/config.toml check-config` runs one
  botguard test token;
- the log at start says `botguard enabled` and `session keeper enabled`,
  and soon `keeping user …'s session` for each saved session;
- under Settings → YouTube account, "Test my cookies" answers "Working:
  YouTube played the test video as you";
- a video opened while signed in to Renard plays. (The log may still
  show `Sign in to confirm you're not a bot` for a guest fetch Renard
  tried first; what matters is that the video plays.)

People without saved cookies (and visitors, if you allow them) still
watch as guests. When YouTube refuses a saved session for one video,
Renard plays that video as a guest too. The attestor
([visitor attestor](#optional-the-visitor-attestor-web-client-sabr-that-keeps-playing))
helps guests only; signed-in playback does not need it.

The same signed-in playback reaches every client: the web player, the
Android app, and programs that use an API key (Settings → API keys): a
key acts as the person who made it.

## Optional extras

- **Twitch account:** in Settings, "Twitch chat" links a person's Twitch
  account so they can write in chat, and "Twitch ad-free viewing" plays
  streams without ads when their account has Turbo or subscribes to the
  channel.
- **YouTube account:** in Settings, "YouTube account" lets a person paste
  their YouTube cookies so requests are made as them. Cookies are stored
  encrypted with `token_key`. Without the session keeper they stop working
  within minutes: see [Recommended: signed-in
  playback](#recommended-signed-in-playback).
- **API keys:** under Settings, a person can make keys for other programs
  (`Authorization: Key ...`). A key acts as that person, signed-in YouTube
  playback included, but cannot manage keys, cookies or the account.

## Container

The same setup with Docker (or Podman) and Compose: one container for
Renard, one for PostgreSQL. nginx and HTTPS stay on the host, as in
step 6. You need Docker with the Compose plugin (`docker compose`) or
Podman with `podman-compose` (packages — Ubuntu: `docker.io` and
`docker-compose-v2`; Debian 12: `podman` and `podman-compose`, since its
`docker-compose` package is the old version 1; Arch: `docker` and
`docker-compose`, or `podman` and `podman-compose`), plus `git`, `nginx`
and `certbot` on the
host. The image is built on your machine (about 4 GB of RAM, a few
minutes).

On Arch, start Docker first with `sudo systemctl enable --now docker`
(Podman needs no service).

```sh
git clone https://github.com/lordkitsuna/renard.git
cd renard/deploy
cp config.container.toml config.toml
```

Make three random values: `openssl rand -hex 24` for the database
password, and `openssl rand -hex 32` twice for the two secrets. Edit
`config.toml` and replace every `REPLACE` value: your domain in
`public_url`, the two secrets, and the database password inside
`database_url`. Then put the same database password in a file named
`.env` next to it, and give the config file to the container's user
(uid 10001):

```sh
printf 'RENARD_DB_PASSWORD=%s\n' 'DB_PASSWORD' > .env
chmod 600 .env
sudo chown 10001 config.toml && sudo chmod 600 config.toml
# rootless Podman instead: podman unshare chown 10001 config.toml
```

Build and start (with Podman, type `podman-compose` wherever this section
says `docker compose`):

```sh
docker compose up -d --build
docker compose logs renard
curl http://127.0.0.1:8080/healthcheck
```

The log shows `renard database ready`; the last command prints `OK`.
Renard is reachable on the host at `127.0.0.1:8080` only. For nginx,
follow step 6 with one change: in `/etc/nginx/sites-available/renard`,
in the `upstream renard { }` block, comment out the
`server unix:/run/renard/renard.sock;` line and uncomment
`server 127.0.0.1:8080;`. (Skip the `usermod` line from step 5.)

Create accounts (step 7) with:

```sh
read -rs PW && printf '%s\n' "$PW" | docker compose exec -T renard \
    renard --config /etc/renard/config.toml create-user YOUR_NAME --admin; unset PW
```

Backups: `docker compose exec -T db pg_dump -U renard renard | gzip >
renard-$(date +%F).sql.gz`. Updates: `git pull`, then `docker compose up
-d --build`. Botguard, Chromium and Xvfb are not included in the image,
so the [recommended signed-in playback](#recommended-signed-in-playback)
needs the step-by-step install on the host for now.

## Botguard for SABR

Part of the [recommended signed-in
playback](#recommended-signed-in-playback). SABR playback can carry a PO
token minted by the external
[`rustypipe-botguard`](https://codeberg.org/ThetaDev/rustypipe-botguard) sidecar,
and signed-in requests are only made with it.
It is off unless configured: the server NEVER auto-detects the binary, and
nothing about plain `/streams` playback changes when it is off.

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
   # Prefer SABR for web playback.
   # prefer = true
   ```

3. Allow it under systemd. Botguard runs a JavaScript engine that needs
   memory that is both writable and executable, which the unit's
   `MemoryDenyWriteExecute=true` forbids: with that rule on, every token
   request crashes. Turn off that one rule (all other protections stay):

   ```sh
   sudo systemctl edit renard
   ```

   and add, between the comment lines it shows:

   ```ini
   [Service]
   MemoryDenyWriteExecute=false
   ```

   then `sudo systemctl restart renard`.
4. Check it: `renard --config /etc/renard/config.toml check-config` prints the
   SABR player client and, when botguard is configured, runs the binary and
   requests one test token — or prints a clear "configured but unusable" line
   with the reason. Startup runs the same check and, when it fails, carries on
   without botguard and says so in the log (`check-config` runs outside
   systemd, so only the startup check sees the unit's rules). The snapshot
   file is created inside the data directory (never `$HOME`).

Tokens are secrets: they appear only inside SABR requests to Google, never in
logs, API JSON, or error messages. If the sidecar is missing, hangs or fails,
the server warns once and SABR keeps working exactly as before (no-token IOS
path); plain streaming is never affected.

### Optional: the visitor attestor (web-client SABR that keeps playing)

With botguard alone, YouTube accepts a web-client SABR stream for about a
minute and then refuses it: it only trusts a visitor whose watch page ran
YouTube's own check in a real browser. The attestor does exactly that: every
15 minutes it starts Chromium, opens one short watch page ("Me at the zoo"), waits
until that page's own playback is trusted, and hands the page's visitor ID to
Renard's player requests. It runs only while guests watch over SABR: after an
hour without one it starts no browser, and the next guest wakes it (that
first video plays from plain links while the attestor runs). It is off
unless configured, needs botguard, and signs in to nothing.

Chromium is driven over a pipe only Renard holds (no DevTools port), and
its Xvfb screen admits only clients with a random cookie from an
Xauthority file in the private profile directory, so other users on the
server can neither connect to the browser nor look at or type into its
screen. The `xauth` tool is not needed.

1. Install Chromium and Xvfb (a virtual screen; headless Chromium is mostly
   refused by YouTube, a normal Chromium on Xvfb was trusted every time):
   Arch `sudo pacman -S chromium xorg-server-xvfb ttf-liberation`, Debian
   `sudo apt install chromium xvfb fonts-liberation`. On Ubuntu
   `apt install chromium` installs a snap (`/snap/bin/chromium`), which may
   not start from a system service; use Google Chrome's .deb
   (`/usr/bin/google-chrome`) or a Debian-packaged Chromium instead.
   Each run takes a few seconds to half a minute and peaks at 700-900 MB of
   memory; between runs nothing is running.
2. Enable it:

   ```toml
   [youtube.attestor]
   chromium = "/usr/bin/chromium"
   xvfb = "/usr/bin/Xvfb"
   ```

3. Under systemd, install the drop-in with the few extra rules Chromium
   needs (each is explained in the file; all other protections stay):

   ```sh
   sudo install -Dm644 deploy/renard-attestor.conf \
     /etc/systemd/system/renard.service.d/attestor.conf
   sudo systemctl daemon-reload
   ```

4. Restart and check the log: `attestor: visitor attested` means it works.
   Each run uses a throwaway browser profile in `<data_dir>/attestor` that is
   deleted afterwards. When YouTube shows its "confirm you're not a bot" page
   to your address, the log says so and the attestor waits an hour before it
   tries again (more page loads only prolong such a block). Without a fresh
   attested visitor SABR falls back to plain links, as before.

### The session keeper

Part of the [recommended signed-in
playback](#recommended-signed-in-playback): saved YouTube cookies that
keep working.

A signed-in browser renews its YouTube cookies about every 10 minutes, and
Google then refuses the old ones, so cookies pasted into Settings stop
working within minutes. The session keeper fixes that: Renard runs one
Chromium for as long as it runs, gives every user who saved cookies a
private browser context with one YouTube page open, and that page keeps the
session renewed. Every 3 minutes Renard stores the current cookies again
(sealed, like the pasted ones), so a restart picks the sessions up where
they were. If YouTube signs a session out, the user's cookie status in
Settings says "expired" and they paste new cookies.

1. Chromium and Xvfb as for the attestor (step 1 above). One browser runs
   all the time: about 360 MB with one saved session (measured 12-24),
   plus one YouTube tab for each further one.
2. Enable it (the attestor's drop-in from step 3 above covers it too):

   ```toml
   [youtube.keeper]
   chromium = "/usr/bin/chromium"
   xvfb = "/usr/bin/Xvfb"
   ```

3. Get the cookies from a session nothing else uses: sign in to YouTube in
   a private (incognito) window, export the youtube.com cookies, close the
   window without signing out, then paste them in Settings. A session that
   your everyday browser keeps using is renewed there too, and the two
   copies then knock each other out.
4. Restart and check the log for `session keeper enabled`. Its browser
   profile lives in `<data_dir>/session-keeper` and is cleared at every start.
   A browser that does not answer within 30 seconds is killed and started
   again with every saved session.

With the keeper, a user whose session it holds watches every video as
themselves in the web player (over SABR, which a signed-in session gets
without `prefer_sabr` and without the attestor). Their watch history on
YouTube fills accordingly. If YouTube refuses the session for a video, the
video plays the way it would for a guest.

If Chromium fails to start, the log shows the reason. A warning that
Renard "runs as process 1" means a container or unit runs it without an
init: Chromium's leftover helper processes then pile up (set
`PrivatePIDs=no`, or run the container with `--init`).

When a web-player SABR session delivers less than the plain links would
(no audio yet, or only the lowest qualities), Renard serves the plain links
for that video instead and logs why (`falls back to plain stream links`).

## Backups

Back up the database (accounts, subscriptions, history, playlists, feeds)
and the config file. The data folder (`/var/lib/renard`) holds only a
cache and can be recreated.

```sh
# Back up:
sudo -u postgres pg_dump renard | gzip > renard-$(date +%F).sql.gz

# Restore into an empty database (drop and re-create it first, step 3):
gunzip -c renard-2026-12-20.sql.gz | sudo -u postgres psql -d renard
```

Keep one dump plus the config file and you can rebuild the machine from
this guide.

## Updating

Take a backup first, then, in the `renard` folder:

```sh
git pull
cargo build --release --locked -p server
sudo install -Dm755 target/release/renard /usr/local/bin/renard
sudo systemctl restart renard
```

Database changes apply automatically at startup. They only go forward, so
going back to an older version means restoring the backup taken before the
update together with the older binary. `systemctl restart renard` is safe
at any time: Renard stops cleanly.

### Moving an install from the old name (rustpiped → Renard)

The project was called rustpiped until 2026-12-19. The binary, unit, paths
and service user now carry the name `renard`; the database, its contents
and the config format are unchanged, and stored Twitch tokens, YouTube
cookies and sessions keep working. An existing install keeps running under
the old names until you move it; to move it:

```sh
sudo systemctl disable --now rustpiped
sudo install -Dm755 target/release/renard /usr/local/bin/renard
sudo install -d -m700 /etc/renard
sudo mv /etc/rustpiped/config.toml /etc/renard/config.toml
# In the config: data_dir and a unix: listen path that name rustpiped
# (e.g. /var/lib/rustpiped, /run/rustpiped/rustpiped.sock) → renard.
sudo mv /var/lib/rustpiped /var/lib/renard
sudo useradd --system --home-dir /var/lib/renard --no-create-home renard
sudo chown -R renard: /var/lib/renard /etc/renard
sudo install -Dm644 deploy/renard.service /etc/systemd/system/renard.service
sudo systemctl daemon-reload && sudo systemctl enable --now renard
sudo usermod -aG renard www-data    # Arch: http instead of www-data
# nginx: point the upstream at the new socket (/run/renard/renard.sock),
# then restart nginx.
```

Keep the database name and role as they are (the `database_url` in the
config names them). Remove the old unit, binary and user once the new
service runs.

## Troubleshooting

- **`check-config` names a line:** fix that line. Secrets
  (`hash_secret`, `token_key`) must be at least 32 characters; use the
  `openssl rand -hex 32` values.
- **The service keeps restarting with "database connection failed":**
  the password or database name in `database_url` does not match step 3,
  or PostgreSQL is not running (`sudo systemctl status postgresql`). The
  error never prints the URL.
- **The browser shows "502 Bad Gateway":** nginx cannot reach Renard.
  Check that Renard runs (`sudo systemctl status renard`), that
  nginx's user is in the `renard` group (`id www-data`, on Arch
  `id http`) and that nginx was
  restarted after the `usermod`. In the container setup, check
  `docker compose ps` and the `server 127.0.0.1:8080;` upstream line.
- **certbot fails:** the domain must point at this machine and port 80
  must be reachable from the internet (router port forwarding, firewall).
- **Videos don't play, and the log says "Sign in to confirm you're not a
  bot":** YouTube refuses guest playback from this server's address. Set
  up [signed-in playback](#recommended-signed-in-playback) and have each
  person save their YouTube cookies. If videos still don't play for a
  person who saved cookies, have them press "Test my cookies" under
  Settings → YouTube account; if it says "Expired", they paste fresh
  cookies.
- **Videos stop loading after a while ("throttled"):** YouTube is slowing
  this server's address down. Renard backs off on its own (from
  `[rate_limit] backoff_initial_secs`, 30 s, up to `backoff_max_secs`,
  15 min). If it happens often, lower `requests_per_second` and `burst`
  under `[rate_limit]`.
- **Old results after an update:** cached pages live for up to a day;
  `sudo systemctl restart renard` clears them.
- **The service fails with permission errors under systemd:** relax
  `MemoryDenyWriteExecute` or `SystemCallFilter=@system-service` in
  `/etc/systemd/system/renard.service`, then `sudo systemctl
  daemon-reload && sudo systemctl restart renard`.

Logs: `sudo journalctl -u renard -f` shows each request (path only) and
every upstream failure. Query strings, passwords and tokens are never
logged.

## Limits

- Renard does not do HTTPS itself; nginx does.
- One Renard process per database: the cache and the feed refresh assume
  a single process.
- Without a `[db]` section Renard still serves search and playback, but
  there are no accounts, subscriptions or feeds.
- Serving from a sub-path (`https://example.com/renard/`) needs that path
  in `public_url` as well.
- SponsorBlock, DeArrow and Return YouTube Dislike are fetched by Renard
  itself; it cannot hand them off to other instances.
- YouTube no longer publishes dislike counts, so with `[relay]
  ryd_enabled = true` (the default) Renard asks the Return YouTube Dislike
  API about every video it plays: that service sees each video id (from the
  server's address, not who watched it). `ryd_enabled = false` stops it.
