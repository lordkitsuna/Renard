# Vendored yt-dlp-ejs solver (0.9.0)

YouTube's player JavaScript hides two transforms that every web-family client
(desktop `WEB`, mobile `MWEB`) needs: the `sig` (signature cipher) and `n`
(throttling) challenges. rustypipe 0.11.4 found them with regexes, which no
longer match YouTube's current player (yt-sabr-4b, 2026-12-06). These two files
are yt-dlp's maintained solver, run inside the QuickJS engine rustypipe already
links (`rquickjs`), so no new crate is involved. See
`vendor/rustypipe/PATCHES.md` (patch 10) for how rustypipe uses them.

| File | Contents | sha256 |
|---|---|---|
| `core.min.js` | the solver (`jsc`), Unlicense | `0d53402acfb7633a0cef0f7721a4c6afcaf535e69b9929b3735cd91d86b4d304` |
| `lib.min.js` | bundled meriyah 7.4.2 (ISC) + astring 1.9.0 (MIT), licence headers inside | `e6fe4b2737342acc9d89fa5f92d396327f70e4eb440502559dd10698db4eeb92` |
| `LICENSE` | the Unlicense text of yt-dlp-ejs | |

Source: the PyPI wheel `yt_dlp_ejs-0.9.0-py3-none-any.whl` (published
2026-12-05 from https://github.com/yt-dlp/ejs, wheel sha256
`26645e3c6ef8cf9fe1ecd99fbbc56c4e2571ee00d0e405bf042b8ceeed55659b`), files
`yt_dlp_ejs/yt/solver/core.min.js` and `lib.min.js`, unmodified.

## Updating
When YouTube changes its player and the live test
`net_botguard_sabr_player_path_mints_a_token` (or any web-client player fetch)
starts failing with a deobfuscation error, take the newest `yt-dlp-ejs` wheel
from PyPI, copy the two files over these unmodified, update the versions and
hashes in this table, and run that live test again. No Rust change is needed
unless the solver's input/output format changes (see `jsc` at the end of
`core.min.js`).
