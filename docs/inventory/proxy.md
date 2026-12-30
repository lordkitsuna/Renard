# Inventory: proxy

piped-proxy request flow (10 lines, `reference/piped-proxy/src/`):

1. `finalize_url()` filters out `qhash`, `range`, `rewrite` from the query map and re-appends `qhash` if present (utils.rs:13-54).
2. `localize_url(url, host)` extracts the host, inserts a `host` param, calls `finalize_url()` (utils.rs:57-81).
3. CORS on every response: `Access-Control-Allow-Origin/-Headers/-Methods: *` (main.rs:148-150).
4. Header policy (deny-list, main.rs:154-177): never forwarded either way: `access-control*`, host, content-length, set-cookie, alt-svc, accept-ch, report-to, strict-transport-security, user-agent, range, transfer-encoding, x-real-ip, origin, referer, x-title. Our proxy uses an allow-list instead (2.1).
5. `qhash` query param is required and must be exactly 8 chars in piped-proxy (main.rs:298-303); ours is 32 hex chars (128 bits, audit-1 `53ab68c`).
6. `host` query param is required (main.rs:358-363).
7. Target domain is validated against `ALLOWED_DOMAINS` (main.rs:377-378; list at main.rs:135: youtube.com, googlevideo.com, ytimg.com, ggpht.com, googleusercontent.com, lbryplayer.xyz, odycdn.com, ajay.app).
8. `ump` query param marks UMP-format streams (main.rs:402).
9. Allowed request headers are forwarded to upstream, allowed response headers forwarded back (main.rs:464-486).
10. `range` + upstream `content-length` trigger a 200→206 correction with Content-Range (main.rs:491-492); DASH/HLS manifest URLs and thumbnails are rewritten through `localize_url()` (main.rs:588-592).

Query params read: qhash (8-char), range, rewrite, ump, host, c (ANDROID/WEB), expire, mime, clen.

HTTP method handling (`reference/piped-proxy/src/main.rs`):

| file:line | HTTP method handled | request/response body |
|-----------|---------------------|-----------------------|
| main.rs:276-286 | client: OPTIONS, GET, HEAD only; any other method (incl. POST) → 405 MethodNotAllowed | client request body is never read |
| main.rs:381, 398 | — | `video_playback` = path `/videoplayback`; `is_web` = `c=WEB` query param |
| main.rs:447-453 | upstream: `Method::POST` when `is_web && video_playback`, else mirrors the client method | — |
| main.rs:457-459 | upstream POST (web videoplayback only) | request body replaced with fixed `Body::from("x\0")`; nothing streamed from the client |
| main.rs:659, 663 | response | streamed back via `response.streaming(resp.bytes_stream())` |

So: POST is NOT accepted from clients, but the proxy sends a fixed-body (`x\0`) POST upstream for web videoplayback; only the response body is streamed. Our proxy adds true client→upstream POST passthrough for SABR/UMP (phase 2.5).

Images (2.2.1): piped-proxy has no image path list; any path, host from `host`, domain allowlist (main.rs:358-360, :377-379; only /videoplayback special, :381). Ours: every path except /videoplayback goes to the image handler; host must be under ytimg.com, ggpht.com or googleusercontent.com. Backend URL shape: {IMAGE_PROXY_PART}/{path}?host={host} (+qhash if secret set), URLUtils.java:55-156. avif/webp transcoding: piped-proxy features `avif`/`webp` (Cargo.toml:42-48); later option, not planned.

Manifests (2.3): rewrite decided by upstream `content-type` (`application/x-mpegurl`/`vnd.apple.mpegurl` → HLS at main.rs:574-576, `video/vnd.mpeg.dash.mpd`/`application/dash+xml` → DASH at main.rs:599); HLS rewrites `URI="([^"]+)"` attrs (regex main.rs:99) then non-comment non-empty plain URL lines line-by-line via localize (main.rs:574-597); DASH rewrites `BaseURL>(https://[^<]+)</BaseURL` with XML-escape (main.rs:100-101, escape_xml utils.rs:77-93). Localized URL shape `/{path}?{query-in-order}&host={host}` (localize_url utils.rs:57-75). hls/dash manifest sources: extractor convert.rs:60-61 (`hls: player.hls_manifest_url`, `dash: player.dash_manifest_url`); backend shape Piped-Backend CollectionUtils.java:83-84 `rewriteVideoURL(getHlsUrl/getDashMpdUrl)`, URLUtils.java:51-53.

Checks (2.4):
- qhash: verification main.rs:292-360 (secret from `HASH_SECRET`; byte order: query pairs except `qhash`/`range`/`rewrite`, decoded (form_urlencoded / qstring), sorted (key,value) + deduplicated, each key-then-value, then request path truncated at `/range/` if present, then secret; first 8 hex of BLAKE3; missing/wrong → 400) and generation Piped-Backend URLUtils.java:121-131 (BLAKE3-256, same order, substring(0,8)); both agree. qstring parse: `QString::from(req.query_string())` main.rs:290 (crate source NOT IN REGISTRY, decode behavior taken from the two reference implementations). (our own rule; byte-compatibility with Piped-Backend is not a goal) Phase 3 URL signing must call proxy's query_hash, not reimplement it.
- expire: main.rs:384-396, `/videoplayback` only; `parse::<i64>()?` (garbage → 400); `now > expiry` → 400 "Expire time in past".
- rewrite: main.rs:365, `query.get("rewrite") != Some("false")` — off only for exactly `rewrite=false`; skips manifest rewriting, body returned unchanged.

POST (2.5): piped-proxy: client POST → 405 (main.rs:281-287); upstream POST only when `video_playback && c=WEB` (`is_web`, main.rs:398, 449-450) with a fixed `Body::from("x\0")` (main.rs:459); request headers forwarded by allow-list (main.rs:464-472); UMP responses are transformed by `UmpTransformStream` (ump_stream.rs:57) at main.rs:638. Ours: true client→upstream passthrough on `/videoplayback` and `/videoplayback/{*rest}` — client body streamed via `reqwest::Body::wrap_stream(body.into_data_stream())` (video_playback_post.rs), only `content-type`/`accept` request headers forwarded (allow-list), no UMP transform (the browser SABR adapter parses UMP itself); end-to-end SABR check deferred to phase 5 (needs rustypipe SABR fields).

## Range and redirect answers (decisions-b2, 12-30)

- `bytes=-N` (suffix) is served as `START-(clen-1)` when the URL carries
  `clen`, forwarded upstream as it is otherwise; `bytes=-0` is 416.
- A start at or past `clen`, or an end before the start, is 416 with
  `Content-Range: bytes */CLEN` (no header without `clen`).
- An upstream 3xx (other than 304) that the client would get as is (the
  allowlist redirect policy stops at it, and `Location` is not passed on)
  is 502 on every route; `/twitchvod` refusing redirects is 502 too (was
  400).
- Bulk signing (decisions-f2): `PrefixedQueryHash` gives `query_hash` for
  many paths with the same pairs and path start; the SABR manifest's
  `SabrUrlSigner` writes each URL straight into the manifest buffer. A
  `/range/` marker in the prefix, or one that reaches into a tail, takes the
  general path, so the hash stays byte-identical. Debug build, 30,000 URLs
  with qhash: old recipe 155-190 ms, signer 60-70 ms (the rest is BLAKE3
  itself, unoptimized in debug); without qhash 57-76 ms to 13-15 ms.
