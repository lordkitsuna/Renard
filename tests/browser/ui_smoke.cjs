"use strict";
/* Headless-browser smoke test for the Renard web UI (step 5k).
 *
 * Usage:
 *   run.sh tests/browser/ui_smoke.cjs <base-url> \
 *     [--login <user> <password-file>] [--shots <dir>]
 *
 * Runs a fixed set of checks against a running server and prints ONE JSON
 * line per check: {"check": "...", "ok": true|false, "detail": "..."}.
 * Exits 1 if any required check failed. Every check fails on any console
 * error, pageerror or CSP violation seen during its window; the CSP
 * listener is installed in the page context via addInitScript.
 *
 * Report-only findings never flip "ok". Product bugs found here are
 * reported, not fixed, in this step.
 */

const fs = require("fs");
const path = require("path");
const { chromium } = require("playwright");

const VIDEO_ID = "dQw4w9WgXcQ";
const WATCH_URL = "/ui/watch?v=" + VIDEO_ID;
const SEARCH_URL = "/ui/search?q=rick+astley";
const PLAY_PAUSE_KEY = "k";
const POSITION_KEY = "rp:pos:" + VIDEO_ID;

function parseArgs(argv) {
  const args = { base: null, loginUser: null, loginPassFile: null, signedIn: false, shots: null };
  for (let i = 0; i < argv.length; i++) {
    const arg = argv[i];
    if (arg === "--login" || arg === "--signed-in") {
      /* --login signs in for the history check at the end; --signed-in
         signs in before the first check, so every page is fetched with
         the account's YouTube session (guests are often bot-walled). */
      args.loginUser = argv[++i];
      args.loginPassFile = argv[++i];
      args.signedIn = arg === "--signed-in";
    } else if (arg === "--shots") {
      args.shots = argv[++i];
    } else if (!args.base) {
      args.base = arg.replace(/\/+$/, "");
    } else {
      throw new Error("unexpected argument: " + arg);
    }
  }
  if (!args.base) {
    throw new Error("missing base url");
  }
  const localBase =
    args.base.indexOf("http://127.0.0.1") === 0 ||
    args.base.indexOf("http://localhost") === 0;
  if (!localBase) {
    throw new Error("only local base urls are allowed: " + args.base);
  }
  if (!args.loginUser || !args.loginPassFile) {
    args.loginUser = null;
    args.loginPassFile = null;
  }
  return args;
}

async function main() {
  const args = parseArgs(process.argv.slice(2));

  const browser = await chromium.launch();
  const context = await browser.newContext({
    viewport: { width: 1280, height: 800 },
  });
  /* CSP violations surface through console.error in the page context; the
     console listener below catches them like any other console error. */
  await context.addInitScript(() => {
    window.addEventListener("securitypolicyviolation", (event) => {
      console.error(
        "[CSP] violated directive " +
          event.violatedDirective +
          ", blocked " +
          event.blockedURI
      );
    });
  });
  const page = await context.newPage();

  const errors = [];
  /* Chromium artifact (see the mini_player check): relocating a live MSE
     <video> during a boosted swap makes the element re-run resource
     selection, and the single-use MediaSource blob URL fails with
     ERR_FILE_NOT_FOUND while the pipeline keeps playing. During the
     mini_player window only, that exact error on a blob: URL is counted
     separately (mseRelocates) instead of failing the check. */
  let miniWindow = false;
  let mseRelocates = 0;
  page.on("console", (msg) => {
    if (msg.type() === "error") {
      const loc = (msg.location() && msg.location().url) || "";
      if (
        miniWindow &&
        msg.text().indexOf("Failed to load resource: net::ERR_FILE_NOT_FOUND") !== -1 &&
        loc.indexOf("blob:") === 0
      ) {
        mseRelocates += 1;
        return;
      }
      errors.push("console: " + msg.text());
    }
  });
  page.on("pageerror", (err) => {
    errors.push("pageerror: " + String((err && err.message) || err));
  });
  /* Diagnostic only: URLs of failed requests, reported in errSummary but
     not treated as check failures (media range fetches abort routinely). */
  const failedResources = [];
  /* Diagnostic only: same-origin responses with an error status. */
  const badResponses = [];
  page.on("response", (res) => {
    if (res.status() >= 400) {
      let tail = "";
      try {
        const params = new URL(res.url()).searchParams;
        tail = " [host=" + params.get("host") + " lang=" + params.get("lang") + " kind=" + params.get("kind") + " fmt=" +
          params.get("fmt") + " tlang=" + params.get("tlang") + " pot=" + (params.get("pot") ? "yes" : "no") + "]";
      } catch (err) {
        tail = "";
      }
      const entry = res.status() + " " + res.url().replace(/^https?:\/\/[^/]+/, "").slice(0, 60) + tail;
      badResponses.push(entry);
      const index = badResponses.length - 1;
      res.text().then(
        (body) => { badResponses[index] = entry + " body=" + JSON.stringify(body.slice(0, 120)); },
        () => {}
      );
    }
  });
  page.on("requestfailed", (req) => {
    const failure = req.failure();
    failedResources.push(
      req.url().replace(args.base, "") + " " +
        (failure ? failure.errorText : "failed")
    );
  });
  const sponsorsRequests = [];
  const historyPosts = [];
  page.on("response", (resp) => {
    const url = resp.url();
    if (url.indexOf("/sponsors/") !== -1) {
      sponsorsRequests.push({
        url: url.replace(args.base, ""),
        status: resp.status(),
      });
    }
    if (resp.request().method() === "POST" && url.indexOf("/ui/history") !== -1) {
      historyPosts.push({ url: url.replace(args.base, ""), status: resp.status() });
    }
  });

  const results = [];
  function record(check, ok, detail, required) {
    const line = { check: check, ok: ok === true, detail: String(detail) };
    console.log(JSON.stringify(line));
    results.push(Object.assign({ required: required !== false }, line));
    miniWindow = false;
  }
  function errSummary() {
    const base = errors.length === 0
      ? "no console/page/CSP errors"
      : "errors: " + errors.join(" | ").slice(0, 400);
    return failedResources.length === 0
      ? base
      : base +
        "; failedResources: " +
        failedResources.slice(-3).join(" | ").slice(0, 200);
  }
  async function poll(pageArg, fn, timeoutMs, intervalMs, ...fnArgs) {
    const deadline = Date.now() + timeoutMs;
    for (;;) {
      const value = await pageArg.evaluate(fn, ...fnArgs).catch(() => null);
      if (value) {
        return value;
      }
      if (Date.now() >= deadline) {
        return null;
      }
      await pageArg.waitForTimeout(intervalMs || 250);
    }
  }
  /* Poll until the video's currentTime has advanced by more than `min` s. */
  async function advanceBy(minDelta, timeoutMs) {
    const start = await page
      .evaluate(() => {
        const v = document.querySelector("video");
        return v ? v.currentTime : null;
      })
      .catch(() => null);
    if (start == null) {
      return null;
    }
    /* Playwright passes exactly one argument to page.evaluate (unlike
       Puppeteer's multi-arg style), so bundle the inputs into one object. */
    const value = await poll(
      page,
      (state) => {
        const v = document.querySelector("video");
        if (!v) {
          return null;
        }
        const delta = v.currentTime - state.start;
        return delta > state.min ? delta : null;
      },
      timeoutMs,
      null,
      { start: start, min: minDelta }
    );
    return value == null ? null : value;
  }
  async function playMuted(timeoutMs) {
    const result = await poll(
      page,
      () => {
        const v = document.querySelector("video");
        if (!v) {
          return null;
        }
        v.muted = true;
        v.play().catch(function () {
          /* autoplay may be blocked; polled below */
        });
        return v.readyState >= 2 && !v.paused ? true : null;
      },
      timeoutMs
    );
    return result === true;
  }
  async function pressPlayPause() {
    await page
      .evaluate(() => {
        const el = document.activeElement;
        if (el && typeof el.blur === "function") {
          el.blur();
        }
        const target = document.body || document.documentElement;
        if (target && typeof target.focus === "function") {
          target.focus();
        }
      })
      .catch(() => {});
    await page.keyboard.press(PLAY_PAUSE_KEY);
  }

  /* Fills the login form; true once the page has left /ui/login. */
  async function logIn() {
    const password = fs.readFileSync(args.loginPassFile, "utf8").trim();
    await page.goto(args.base + "/ui/login", { waitUntil: "domcontentloaded", timeout: 60000 });
    await page.fill('input[name="username"]', args.loginUser).catch(() => {});
    await page.fill('input[name="password"]', password).catch(() => {});
    return Promise.all([
      page
        .waitForURL(
          (u) => new URL(u).pathname !== "/ui/login",
          { timeout: 30000 }
        )
        .then(() => true, () => false),
      page.keyboard.press("Enter"),
    ])
      .then((pair) => pair[0])
      .catch(() => false);
  }

  /* ---- 0. signed_in (only with --signed-in) ------------------------------ */
  /* Every later page is fetched as the account. The watch reports its
     pages send are answered here, never passed on to YouTube: the smoke
     plays the same video many times. */
  if (args.signedIn) {
    errors.length = 0;
    const loggedIn = await logIn();
    record("signed_in", loggedIn, "logged in=" + loggedIn + "; " + errSummary(), true);
    if (!loggedIn) {
      await browser.close();
      process.exit(1);
    }
    await page.route("**/x/watch-report", (route) => route.fulfill({ status: 204, body: "" }));
  }

  /* ---- a. search_page -------------------------------------------------- */
  errors.length = 0;
  const searchCards = await page
    .goto(args.base + SEARCH_URL, { waitUntil: "domcontentloaded", timeout: 60000 })
    .then(() => page.waitForSelector("article.card", { timeout: 30000 }))
    .then(() => page.$$eval("article.card", (els) => els.length))
    .catch(() => 0);
  record(
    "search_page",
    searchCards >= 5 && errors.length === 0,
    searchCards + " cards; " + errSummary(),
    true
  );

  /* ---- a2. hover_prefetch (prefetch-1) ---------------------------------- */
  /* Resting the pointer on a video card asks the server to warm it: one
     GET /ui/prefetch?v=<id> answered 204; hovering the same card again
     sends nothing more. */
  errors.length = 0;
  const prefetches = [];
  const onPrefetch = (res) => {
    if (res.url().indexOf("/ui/prefetch?v=") !== -1) {
      prefetches.push(res.status());
    }
  };
  page.on("response", onPrefetch);
  const firstCard = "a[href^='/ui/watch?v=']";
  await page.hover(firstCard, { timeout: 5000 }).catch(() => {});
  const prefetchSeen = await (async () => {
    const deadline = Date.now() + 8000;
    while (Date.now() < deadline && prefetches.length === 0) {
      await page.waitForTimeout(100);
    }
    return prefetches.length;
  })();
  await page.mouse.move(5, 5);
  await page.waitForTimeout(300);
  await page.hover(firstCard, { timeout: 5000 }).catch(() => {});
  await page.waitForTimeout(800);
  page.off("response", onPrefetch);
  record(
    "hover_prefetch",
    prefetchSeen === 1 && prefetches.length === 1 && prefetches[0] === 204 && errors.length === 0,
    "prefetch responses=" + JSON.stringify(prefetches) + "; " + errSummary(),
    true
  );

  /* ---- b. watch_scripts_loaded ----------------------------------------- */
  errors.length = 0;
  await page.goto(args.base + WATCH_URL, { waitUntil: "domcontentloaded", timeout: 60000 });
  const slotExists = await page
    .waitForSelector("#player-slot", { timeout: 10000 })
    .then(() => true, () => false);
  const playerReady = await page
    .waitForFunction(
      () => window.rpPlayer !== undefined,
      null,
      { timeout: 10000, polling: 200 }
    )
    .then(() => true, () => false);
  const videoExists = await poll(
    page,
    () => {
      const v = document.querySelector("video");
      return v ? v.tagName : null;
    },
    15000
  );
  const playPath = await page
    .evaluate(() => {
      const v = document.querySelector("video");
      if (!v) {
        return "no <video> element yet";
      }
      const src = v.currentSrc || v.src || "";
      if (src.indexOf("blob:") === 0) {
        return "Shaka (video currentSrc is a blob: MediaSource URL)";
      }
      let shown = src;
      try {
        shown = new URL(src, location.origin).pathname;
      } catch (e) {
        /* keep raw */
      }
      return "native (" + (shown === "" ? "no src set yet" : "direct media URL " + shown) + ")";
    })
    .catch(() => "unknown");
  record(
    "watch_scripts_loaded",
    slotExists && playerReady && videoExists !== null && errors.length === 0,
    "slot=" + slotExists +
      " rpPlayer within 10s=" + playerReady +
      " video=" + (videoExists !== null) +
      " path: " + playPath +
      "; " + errSummary(),
    true
  );

  /* ---- c. watch_plays --------------------------------------------------- */
  errors.length = 0;
  const playing = await playMuted(30000);
  const advanced = await advanceBy(1, 15000);
  let trackInfo = "not exposed";
  try {
    const mpd = await context.request.get(
      args.base + "/x/dash/" + VIDEO_ID + ".mpd",
      { timeout: 30000 }
    );
    const mpdStatus = mpd.status();
    const mpdText = mpdStatus === 200 ? (await mpd.text()).slice(0, 400000) : "";
    if (mpdStatus === 200 && mpdText !== "") {
      const variants = mpdText.split("<Representation").length - 1;
      const codecs = mpdText
        .match(/codecs="([^"]+)"/g)
        .slice(0, 6)
        .map((c) => c.replace(/codecs="/, "").replace(/"/g, ""));
      const resolutions = mpdText
        .match(/height="(\d+)"/g)
        .slice(0, 8)
        .map((h) => h.replace(/height="/, "").replace(/"/g, ""));
      trackInfo =
        "MPD: " + variants + " representations; codecs=" + codecs.join(",") +
        "; resolutions=" + resolutions.join(",");
    } else {
      trackInfo = "MPD status " + mpdStatus;
    }
  } catch (e) {
    trackInfo = "MPD fetch failed: " + String(e && e.message);
  }
  record(
    "watch_plays",
    playing === true && advanced !== null && advanced > 1 && errors.length === 0,
    "readyState>=2=" + playing +
      " advanced=" + (advanced == null ? "no" : advanced + "s") +
      "; tracks: " + trackInfo +
      "; " + errSummary(),
    true
  );

  /* ---- d. watch_seek ---------------------------------------------------- */
  errors.length = 0;
  await page.evaluate(() => {
    const v = document.querySelector("video");
    if (v) {
      v.currentTime = 60;
    }
  }).catch(() => {});
  const seeked = await poll(
    page,
    () => {
      const v = document.querySelector("video");
      if (!v) {
        return null;
      }
      const t = v.currentTime;
      return t >= 58 && t <= 75 ? t : null;
    },
    15000
  );
  const continues = seeked != null ? await advanceBy(0.5, 8000) : null;
  record(
    "watch_seek",
    seeked != null && continues !== null && errors.length === 0,
    "currentTime after seek to 60: " +
      (seeked == null ? "outside 58..75 in 15s" : Math.round(seeked * 10) / 10 + "s") +
      "; continues=" + (continues == null ? "no" : continues + "s advanced") +
      "; " + errSummary(),
    true
  );

  /* ---- d2. transcript_seek ---------------------------------------------- */
  /* "Show transcript" swaps the lines in through htmx; clicking a line's
     timestamp seeks the playing video in place (player.js data-seek), so
     the address does not change and the video jumps to that time. */
  errors.length = 0;
  const urlBefore = page.url();
  await page.click("a.transcript-open", { timeout: 5000 }).catch(() => {});
  const lineCount = await poll(
    page,
    () => {
      const n = document.querySelectorAll(".transcript-lines a.transcript-time").length;
      return n > 5 ? n : null;
    },
    20000
  );
  const target = lineCount
    ? await page
        .evaluate(() => {
          const links = Array.from(
            document.querySelectorAll(".transcript-lines a.transcript-time")
          );
          const link = links.find((a) => {
            const s = parseFloat(a.getAttribute("data-seek"));
            return s >= 20 && s <= 150;
          });
          if (!link) {
            return null;
          }
          link.setAttribute("data-smoke-target", "1");
          return parseFloat(link.getAttribute("data-seek"));
        })
        .catch(() => null)
    : null;
  if (target != null) {
    await page.click("a[data-smoke-target]", { timeout: 5000 }).catch(() => {});
  }
  const seekedTo =
    target != null
      ? await poll(
          page,
          (want) => {
            const v = document.querySelector("video");
            return v && v.currentTime >= want - 1 && v.currentTime <= want + 8
              ? v.currentTime
              : null;
          },
          15000,
          null,
          target
        )
      : null;
  const sameUrl = page.url() === urlBefore;
  /* The fragment swap must leave the video in the page's player (not
     move it to the mini-player). */
  const inSlot = await page
    .evaluate(() => Boolean(document.querySelector("#player-slot video")))
    .catch(() => false);
  /* Diagnostic only: what the panel shows when it has no lines. */
  const transcriptNote = lineCount != null ? "" : await page
    .evaluate(() => {
      const panel = document.querySelector("#transcript");
      return panel ? panel.textContent.replace(/\s+/g, " ").trim().slice(0, 120) : "no panel";
    })
    .catch(() => "unreadable");
  record(
    "transcript_seek",
    lineCount != null && seekedTo != null && sameUrl && inSlot && errors.length === 0,
    "lines=" + String(lineCount) + (transcriptNote ? " (panel: " + transcriptNote + ")" : "") + "; target=" + String(target) + "s; currentTime=" +
      (seekedTo == null ? "not reached" : Math.round(seekedTo * 10) / 10 + "s") +
      "; url unchanged=" + sameUrl + "; video still in the slot=" + inSlot + "; " + errSummary(),
    true
  );

  /* ---- d3. player_extras ------------------------------------------------ */
  /* The sleep timer / audio-only row mounts; "Audio only" hides the
     picture (slot class) and caps Shaka at 144p; the timer announces when
     it will pause. Both are switched off again for the later checks. */
  errors.length = 0;
  const extrasShown = await poll(
    page,
    () => {
      const box = document.querySelector("[data-player-extras]");
      return box && !box.hidden && box.getAttribute("data-mounted") === "1" ? "yes" : null;
    },
    10000
  );
  const playedBefore = await page
    .evaluate(() => {
      const v = document.querySelector("#player-slot video");
      return v ? v.currentTime : 0;
    })
    .catch(() => 0);
  await page.click("[data-player-extras] [data-audio-only]", { timeout: 5000 }).catch(() => {});
  const audioState = await poll(
    page,
    () => {
      const slot = document.getElementById("player-slot");
      const shaka = window.rpPlayer && window.rpPlayer.currentShaka && window.rpPlayer.currentShaka();
      // Under Shaka the reload leaves the video track out: no variant has
      // a picture, and the element decodes none.
      let videoTracks = null;
      try {
        videoTracks = shaka
          ? shaka.getVariantTracks().filter((t) => t.videoId != null || t.height > 0).length
          : null;
      } catch (err) {
        videoTracks = -1;
      }
      const media = slot && slot.querySelector("video");
      if (videoTracks != null && (videoTracks !== 0 || !media || media.videoWidth !== 0)) {
        return null;
      }
      // The bar with the browser's controls stays on screen: the slot
      // must keep a height once the 16:9 box is dropped.
      const video = slot && slot.querySelector("video");
      const height = video ? Math.round(video.getBoundingClientRect().height) : 0;
      const shown = slot ? Math.round(slot.getBoundingClientRect().height) >= 40 : false;
      return slot && slot.classList.contains("audio-only")
        ? { videoTracks: videoTracks, height: height, shown: shown }
        : null;
    },
    10000
  );
  await page.selectOption("[data-player-extras] [data-sleep]", "15").catch(() => {});
  const sleepText = await poll(
    page,
    () => {
      const el = document.querySelector("[data-sleep-status]");
      return el && el.textContent.indexOf("Pausing at") === 0 ? el.textContent : null;
    },
    5000
  );
  await page.selectOption("[data-player-extras] [data-sleep]", "0").catch(() => {});
  await page.click("[data-player-extras] [data-audio-only]", { timeout: 5000 }).catch(() => {});
  const audioOff = await poll(
    page,
    (before) => {
      const slot = document.getElementById("player-slot");
      if (!slot || slot.classList.contains("audio-only")) {
        return null;
      }
      // Under Shaka the video tracks come back, and playback goes on from
      // where it was (switching back before the first reload finished
      // must not restart the video, paused, at 0 s).
      const shaka = window.rpPlayer && window.rpPlayer.currentShaka && window.rpPlayer.currentShaka();
      if (!shaka) {
        return "off";
      }
      const v = slot.querySelector("video");
      const tracks = shaka.getVariantTracks().filter((t) => t.height > 0).length;
      return tracks > 0 && v && !v.paused && v.currentTime >= before
        ? "off, " + tracks + " video tracks, at " + Math.floor(v.currentTime) + " s"
        : null;
    },
    10000,
    null,
    playedBefore
  );
  /* Volume normalisation (only on loud videos): on sets the gain to
     10^(-dB/20), off restores 1. */
  const normalize = await page
    .evaluate(() => {
      const button = document.querySelector("[data-player-extras] [data-normalize]");
      const box = document.querySelector("[data-player-extras]");
      return button ? box.getAttribute("data-loudness-db") : null;
    })
    .catch(() => null);
  let normalizeNote = "no loudness data";
  let normalizeOk = true;
  if (normalize !== null) {
    await page.click("[data-player-extras] [data-normalize]", { timeout: 5000 }).catch(() => {});
    const expected = Math.pow(10, -parseFloat(normalize) / 20);
    const gainOn = await poll(
      page,
      (want) => {
        const g = window.rpPlayerExtras && window.rpPlayerExtras.gain();
        return typeof g === "number" && Math.abs(g - want) < 0.01 ? g : null;
      },
      5000,
      null,
      expected
    );
    await page.click("[data-player-extras] [data-normalize]", { timeout: 5000 }).catch(() => {});
    const gainOff = await poll(
      page,
      () => (window.rpPlayerExtras && window.rpPlayerExtras.gain() === 1 ? 1 : null),
      5000
    );
    const advancing = await advanceBy(0.3, 8000);
    normalizeOk = gainOn != null && gainOff != null && advancing !== null;
    normalizeNote =
      "loudness " + normalize + " dB: gain on=" + String(gainOn) + " off=" + String(gainOff) +
      " still playing=" + (advancing !== null);
  }

  /* Storyboard: a seek shows the preview frame cut from a sheet. */
  const storyboard = await page
    .evaluate(
      () =>
        new Promise((resolve) => {
          const v = document.querySelector("#player-slot video");
          if (!v) {
            resolve("no video");
            return;
          }
          const timer = setTimeout(() => resolve("no seeking event"), 5000);
          v.addEventListener(
            "seeking",
            () => {
              setTimeout(() => {
                clearTimeout(timer);
                const box = document.querySelector(".player-storyboard");
                const frame = document.querySelector(".player-storyboard-frame");
                resolve(
                  box && !box.hidden && frame && frame.style.backgroundImage.indexOf("url(") === 0
                    ? "shown " + frame.style.width + "x" + frame.style.height
                    : "not shown"
                );
              }, 0);
            },
            { once: true }
          );
          v.currentTime = 30;
        })
    )
    .catch(() => "error");
  record(
    "player_extras",
    extrasShown != null && audioState != null &&
      audioState.shown && audioState.height >= 40 &&
      sleepText != null && audioOff != null && String(storyboard).indexOf("shown ") === 0 &&
      normalizeOk && errors.length === 0,
    "mounted=" + String(extrasShown) + "; audio-only=" + JSON.stringify(audioState) +
      "; sleep=" + JSON.stringify(sleepText) + "; off again=" + String(audioOff) +
      "; storyboard=" + storyboard + "; normalize: " + normalizeNote + "; " + errSummary(),
    true
  );

  /* ---- d4. player_prefs (prefs-3) --------------------------------------- */
  /* A guest's preferences live in localStorage: a 360p cap, VP9, a 30 s
     buffer and English subtitles apply on the next load (cap on the picker
     and the playing variant, Shaka configuration, the subtitles picker on
     English with an active English track); a quality pick is saved as the
     new default. The defaults are restored for the later checks. */
  errors.length = 0;
  /* Signed in, the preferences are the account's: set on the settings
     page (the form a user saves), the old values put back afterwards. */
  const prefsFields = ["quality", "codec", "bufferSeconds", "subtitles"];
  async function saveSettings(values) {
    await page.goto(args.base + "/ui/settings", { waitUntil: "domcontentloaded", timeout: 60000 });
    const before = {};
    for (const name of prefsFields) {
      const field = '.prefs-form [name="' + name + '"]';
      before[name] = await page.inputValue(field, { timeout: 5000 }).catch(() => null);
      if (name === "bufferSeconds") {
        await page.fill(field, values[name], { timeout: 5000 }).catch(() => {});
      } else {
        await page.selectOption(field, values[name], { timeout: 5000 }).catch(() => {});
      }
    }
    await Promise.all([
      page.waitForNavigation({ timeout: 30000 }).catch(() => {}),
      page.click('.prefs-form button[type="submit"]', { timeout: 5000 }).catch(() => {}),
    ]);
    return before;
  }
  const prefPosts = [];
  const notePrefPost = (req) => {
    if (req.method() === "POST" && new URL(req.url()).pathname === "/ui/prefs") {
      prefPosts.push(req.postData() || "");
    }
  };
  let savedSettings = null;
  if (args.signedIn) {
    savedSettings = await saveSettings({ quality: "360", codec: "vp9", bufferSeconds: "30", subtitles: "en" });
    page.on("request", notePrefPost);
    await page.goto(args.base + WATCH_URL, { waitUntil: "domcontentloaded", timeout: 60000 });
  } else {
    await page.evaluate(() => {
      localStorage.setItem(
        "rp:uiPrefs",
        JSON.stringify({ quality: 360, codec: "vp9", bufferSeconds: 30, subtitles: "en" })
      );
    });
    await page.reload({ waitUntil: "domcontentloaded" });
  }
  const prefsState = await poll(
    page,
    () => {
      const shaka = window.rpPlayer && window.rpPlayer.currentShaka && window.rpPlayer.currentShaka();
      const picker = document.querySelector("#player-controls .player-quality");
      if (!shaka || !picker || picker.value === "auto") {
        return null;
      }
      let active = null;
      let config = null;
      let text = null;
      try {
        active = (shaka.getVariantTracks() || []).find((track) => track.active) || null;
        config = shaka.getConfiguration();
        text = (shaka.getTextTracks() || []).find((track) => track.active) || null;
      } catch (err) {
        return null;
      }
      const subtitles = document.querySelector("#player-controls .player-subtitles");
      if (!subtitles || !text) {
        return null; // the test video has English captions: wait for the track
      }
      return {
        picker: picker.value,
        height: active ? active.height : null,
        videoCodec: active ? active.videoCodec : null,
        buffer: config.streaming.bufferingGoal,
        codecPref: config.preferredVideo && config.preferredVideo[0] ? config.preferredVideo[0].codec : null,
        subtitlesPicker: subtitles.value !== "",
        textLanguage: text ? text.language : null,
      };
    },
    20000
  );
  const textDiag = prefsState != null ? "" : await page
    .evaluate(async () => {
      const shaka = window.rpPlayer && window.rpPlayer.currentShaka && window.rpPlayer.currentShaka();
      let tracks = null;
      try {
        tracks = shaka ? (shaka.getTextTracks() || []).map((t) => t.language + ":" + t.active) : null;
      } catch (err) {
        tracks = String(err);
      }
      const picker = document.querySelector("#player-controls .player-quality");
      let first = null;
      let addError = null;
      try {
        const payload = await (await fetch("/streams/" + window.rpPlayer.videoId())).json();
        const entry = (payload.subtitles || [])[0] || null;
        first = entry ? { url: String(entry.url).slice(0, 80), mime: entry.mimeType, code: entry.code } : null;
        if (entry && shaka) {
          await shaka.addTextTrackAsync(entry.url, entry.code || "und", "subtitles", entry.mimeType || "text/vtt")
            .then(() => { addError = "ok"; }, (err) => { addError = String(err && (err.code || err.message || err)); });
        }
      } catch (err) {
        addError = "threw " + String(err && (err.code || err.message || err));
      }
      return " diag: textTracks=" + JSON.stringify(tracks) + " picker=" + (picker && picker.value) +
        " first=" + JSON.stringify(first) + " add=" + addError;
    })
    .catch(() => " diag: unavailable");
  await page
    .selectOption("#player-controls .player-quality", "auto", { timeout: 5000 })
    .catch(() => {});
  const savedAfterPick = args.signedIn
    ? await (async () => {
        for (let waited = 0; waited < 5000; waited += 250) {
          if (prefPosts.some((body) => /(^|&)quality=auto(&|$)/.test(body))) {
            return "auto saved to the account";
          }
          await page.waitForTimeout(250);
        }
        return null;
      })()
    : await poll(
        page,
        () => {
          try {
            const saved = JSON.parse(localStorage.getItem("rp:uiPrefs") || "{}");
            return saved.quality === null ? "auto saved" : null;
          } catch (err) {
            return null;
          }
        },
        5000
      );
  if (args.signedIn) {
    page.off("request", notePrefPost);
    const restore = {};
    for (const name of prefsFields) {
      restore[name] = savedSettings[name] == null ? "" : savedSettings[name];
    }
    await saveSettings(restore);
    await page.goto(args.base + WATCH_URL, { waitUntil: "domcontentloaded", timeout: 60000 });
  } else {
    await page.evaluate(() => localStorage.removeItem("rp:uiPrefs"));
    await page.reload({ waitUntil: "domcontentloaded" });
  }
  await poll(page, () => (document.querySelector("#player-slot video") ? true : null), 15000);
  const playingAgain = await advanceBy(0.3, 20000);
  const prefsOk =
    prefsState != null &&
    parseInt(prefsState.picker, 10) <= 360 &&
    prefsState.height != null && prefsState.height <= 360 &&
    prefsState.buffer === 30 &&
    prefsState.codecPref === "vp09" &&
    prefsState.subtitlesPicker === true &&
    String(prefsState.textLanguage || "").toLowerCase().indexOf("en") === 0 &&
    savedAfterPick != null &&
    playingAgain !== null &&
    errors.length === 0;
  record(
    "player_prefs",
    prefsOk,
    "applied=" + JSON.stringify(prefsState) + textDiag + "; pick saved=" + String(savedAfterPick) +
      "; defaults restored and playing=" + (playingAgain !== null) + "; bad responses: " +
      JSON.stringify(badResponses.slice(-4)) + "; " + errSummary(),
    true
  );

  /* ---- d5. autoplay_next (prefs-4) -------------------------------------- */
  /* With the Autoplay switch on, the end of the video counts down over
     the picture; Cancel stops it (the page stays), and an uncancelled
     countdown opens the row's data-next-url. Reset afterwards. */
  errors.length = 0;
  const nextUrl = await poll(
    page,
    () => {
      const box = document.querySelector("[data-player-extras]");
      const button = box && box.querySelector("[data-autoplay]");
      return button && box.getAttribute("data-mounted") === "1" ? box.getAttribute("data-next-url") : null;
    },
    10000
  );
  await page.click("[data-player-extras] [data-autoplay]", { timeout: 5000 }).catch(() => {});
  const pressed = await poll(
    page,
    () => {
      const button = document.querySelector("[data-player-extras] [data-autoplay]");
      return button && button.getAttribute("aria-pressed") === "true" ? true : null;
    },
    5000
  );
  async function seekToEnd() {
    await page
      .evaluate(() => {
        const v = document.querySelector("#player-slot video");
        if (v && isFinite(v.duration)) {
          v.currentTime = Math.max(0, v.duration - 1.5);
          v.play().catch(() => {});
        }
      })
      .catch(() => {});
    return poll(page, () => (document.querySelector(".player-next") ? true : null), 20000);
  }
  const firstCountdown = await seekToEnd();
  await page.click(".player-next button", { timeout: 5000 }).catch(() => {});
  await page.waitForTimeout(6500);
  const stayed = await page
    .evaluate(() => !document.querySelector(".player-next") && location.search.indexOf("dQw4w9WgXcQ") !== -1)
    .catch(() => false);
  const secondCountdown = await seekToEnd();
  const autoplayArrived = await poll(
    page,
    (want) => (location.pathname + location.search === want ? true : null),
    15000,
    null,
    nextUrl
  );
  await page.evaluate(() => localStorage.removeItem("rp:uiPrefs")).catch(() => {});
  await page.goto(args.base + WATCH_URL, { waitUntil: "domcontentloaded" });
  await poll(page, () => (document.querySelector("#player-slot video") ? true : null), 15000);
  await advanceBy(0.3, 20000);
  record(
    "autoplay_next",
    nextUrl != null && pressed === true && firstCountdown === true && stayed === true &&
      secondCountdown === true && autoplayArrived === true && errors.length === 0,
    "next=" + String(nextUrl) + "; switch on=" + String(pressed) + "; countdown=" +
      String(firstCountdown) + "; cancel kept the page=" + String(stayed) +
      "; second countdown=" + String(secondCountdown) + "; arrived=" + String(autoplayArrived) +
      "; " + errSummary(),
    true
  );

  /* ---- e. keyboard_toggle ----------------------------------------------- */
  errors.length = 0;
  const pauseBefore = await page
    .evaluate(() => {
      const v = document.querySelector("video");
      return v ? v.paused : null;
    })
    .catch(() => null);
  await pressPlayPause();
  /* Playwright hands page.evaluate a single argument only: pass the observed
     pause state in, and return a truthy sentinel (poll() treats falsy as
     "not yet", so returning v.paused itself could never observe false). */
  const toggledTo =
    pauseBefore !== null
      ? await poll(
          page,
          (before) => {
            const v = document.querySelector("video");
            return v && v.paused !== before ? "toggled" : null;
          },
          5000,
          null,
          pauseBefore
        )
      : null;
  await pressPlayPause();
  const toggledBack =
    pauseBefore !== null
      ? await poll(
          page,
          (before) => {
            const v = document.querySelector("video");
            return v && v.paused === before ? "back" : null;
          },
          5000,
          null,
          pauseBefore
        )
      : null;
  record(
    "keyboard_toggle",
    toggledTo !== null && toggledTo !== undefined && toggledBack !== null &&
      toggledBack !== undefined && errors.length === 0,
    "key '" + PLAY_PAUSE_KEY + "': paused " +
      String(pauseBefore) + " -> " + String(toggledTo == null ? "no change" : toggledTo) +
      " -> " + String(toggledBack == null ? "no change" : toggledBack) +
      "; " + errSummary(),
    true
  );

  /* ---- f. resume_position ------------------------------------------------ */
  errors.length = 0;
  const wasPaused = await page
    .evaluate(() => {
      const v = document.querySelector("video");
      return v ? v.paused : null;
    })
    .catch(() => null);
  if (wasPaused === false) {
    await pressPlayPause();
  }
  /* savePosition fires on the video's pause event; poll a little instead of
     assuming a fixed 500 ms wait. */
  const savedPos = await poll(
    page,
    (key) => {
      const v = window.localStorage.getItem(key);
      return v === null ? null : v;
    },
    8000,
    null,
    POSITION_KEY
  );
  const saved = savedPos;
  const exists = saved !== null;
  await page.goto(args.base + WATCH_URL, { waitUntil: "domcontentloaded", timeout: 60000 });
  const resumedAt = await poll(
    page,
    () => {
      const v = document.querySelector("video");
      return v && v.readyState >= 2 ? v.currentTime : null;
    },
    20000
  );
  const resumeNote =
    resumedAt == null
      ? "video did not become ready after reload"
      : "currentTime after reload: " + Math.round(resumedAt * 10) / 10 + "s";
  record(
    "resume_position",
    exists && errors.length === 0,
    "saved position under " + POSITION_KEY + " = " +
      (saved == null ? "MISSING" : saved + "s") +
      "; " + resumeNote + " (resumption is report-only)" +
      "; " + errSummary(),
    true
  );

  /* ---- f2. stream_recovery (fix-pause-resume) ---------------------------- */
  /* A paused SABR session is dropped after 120 s idle; on resume its
     segments answer 404. Simulated here by refusing segment requests: a
     few refusals must be recovered at the same position, playing; refusing
     everything must end in the Retry message with the position kept, and
     Retry must resume there. "Failed to load resource" console lines are
     the refusals themselves and do not fail the check. */
  errors.length = 0;
  let refuse = 0;
  let refused = 0;
  const SEGMENTS = /\/proxy\/(videoplayback|sabr\/)/;
  const refuseRoute = (route) => {
    if (refuse > 0) {
      refuse -= 1;
      refused += 1;
      return route.fulfill({ status: 404, body: "this stream link is no longer valid" });
    }
    return route.continue();
  };
  await page.route(SEGMENTS, refuseRoute);
  const seekAndPlay = (at) =>
    page.evaluate((target) => {
      const v = document.querySelector("video");
      if (!v) {
        return false;
      }
      v.muted = true;
      v.currentTime = target;
      v.play().catch(function () { /* polled below */ });
      return true;
    }, at).catch(() => false);
  const recoveryNotes = [];
  let recovered = false;
  let diedKept = false;
  let retried = false;
  if (await playMuted(30000)) {
    refuse = 6;
    await seekAndPlay(150);
    const state = await poll(
      page,
      () => {
        const v = document.querySelector("video");
        if (document.querySelector(".player-message")) {
          return "message";
        }
        return v && v.readyState >= 2 && !v.paused && v.currentTime >= 148 ? "playing" : null;
      },
      60000
    );
    recovered = state === "playing" && refused >= 2;
    recoveryNotes.push("few refusals: " + state + " after " + refused + " refused");
    refuse = 100000;
    refused = 0;
    await seekAndPlay(60);
    const retry = await poll(page, () => document.querySelector(".player-retry") !== null, 90000);
    const kept = await page.evaluate((key) => window.localStorage.getItem(key), POSITION_KEY).catch(() => null);
    diedKept = retry === true && kept !== null && Math.abs(parseInt(kept, 10) - 60) <= 3;
    recoveryNotes.push("all refused: retry=" + (retry === true) + " saved=" + kept);
    refuse = 0;
    if (retry === true) {
      await page.click(".player-retry").catch(() => {});
      const at = await poll(
        page,
        () => {
          const v = document.querySelector("video");
          return v && v.readyState >= 2 ? v.currentTime : null;
        },
        60000
      );
      retried = at !== null && Math.abs(at - 60) <= 5;
      recoveryNotes.push("after Retry at " + (at === null ? "never ready" : Math.round(at) + "s"));
    }
  } else {
    recoveryNotes.push("did not start playing");
  }
  await page.unroute(SEGMENTS, refuseRoute);
  const realErrors = errors.filter((e) => e.indexOf("Failed to load resource") === -1);
  record(
    "stream_recovery",
    recovered && diedKept && retried && realErrors.length === 0,
    recoveryNotes.join("; ") + "; " +
      (realErrors.length === 0 ? "no other errors" : "errors: " + realErrors.join(" | ").slice(0, 300)),
    true
  );
  errors.length = 0;
  await page.goto(args.base + WATCH_URL, { waitUntil: "domcontentloaded", timeout: 60000 });

  /* ---- f3. volume_rate_saved (fix-shaka-prefs) --------------------------- */
  /* Volume and speed set on the Shaka player survive a reload. */
  errors.length = 0;
  await poll(page, () => {
    const v = document.querySelector("video");
    return v && v.readyState >= 1 ? true : null;
  }, 30000);
  await page.evaluate(() => {
    const v = document.querySelector("video");
    if (v) {
      v.volume = 0.37;
      v.playbackRate = 1.5;
    }
  }).catch(() => {});
  await page.waitForTimeout(300);
  await page.goto(args.base + WATCH_URL, { waitUntil: "domcontentloaded", timeout: 60000 });
  const restored = await poll(page, () => {
    const v = document.querySelector("video");
    return v && v.readyState >= 1 && Math.abs(v.volume - 0.37) < 0.01 && v.playbackRate === 1.5
      ? { volume: v.volume, rate: v.playbackRate }
      : null;
  }, 30000);
  const after = restored || (await page.evaluate(() => {
    const v = document.querySelector("video");
    return v ? { volume: v.volume, rate: v.playbackRate } : null;
  }).catch(() => null));
  record(
    "volume_rate_saved",
    restored !== null && errors.length === 0,
    "after reload: " + JSON.stringify(after) + "; " + errSummary(),
    true
  );
  /* Back to the defaults for the checks below. */
  await page.evaluate(() => {
    const v = document.querySelector("video");
    if (v) {
      v.volume = 1;
      v.playbackRate = 1;
    }
  }).catch(() => {});

  /* ---- f4. lasting_refusal_not_retried (fix-kept-once) ------------------ */
  /* A lasting refusal ("private") is asked once and shows the message; a
     plain 500 is still retried automatically. */
  errors.length = 0;
  let streamsAsked = 0;
  let refusal = "private";
  const STREAMS_ROUTE = "**/streams/" + VIDEO_ID;
  const refuseStreams = (route) => {
    streamsAsked += 1;
    return route.fulfill({
      status: 500,
      contentType: "application/json",
      body: JSON.stringify({ error: "unavailable", message: "This video is private", reason: refusal }),
    });
  };
  await page.route(STREAMS_ROUTE, refuseStreams);
  await page.goto(args.base + WATCH_URL, { waitUntil: "domcontentloaded", timeout: 60000 });
  const lastingShown = await poll(page, () => document.querySelector(".player-retry") !== null, 20000);
  await page.waitForTimeout(4000);
  const lastingAsked = streamsAsked;
  streamsAsked = 0;
  refusal = null;
  await page.goto(args.base + WATCH_URL, { waitUntil: "domcontentloaded", timeout: 60000 });
  await poll(page, () => document.querySelector(".player-retry") !== null, 20000);
  const plainAsked = streamsAsked;
  await page.unroute(STREAMS_ROUTE, refuseStreams);
  const refusalErrors = errors.filter((e) => e.indexOf("Failed to load resource") === -1);
  record(
    "lasting_refusal_not_retried",
    lastingShown === true && lastingAsked === 1 && plainAsked === 4 && refusalErrors.length === 0,
    "private: asked " + lastingAsked + " (message " + (lastingShown === true) + "); plain 500: asked " +
      plainAsked + "; " + (refusalErrors.length === 0 ? "no other errors" : refusalErrors.join(" | ").slice(0, 300)),
    true
  );
  errors.length = 0;
  await page.goto(args.base + WATCH_URL, { waitUntil: "domcontentloaded", timeout: 60000 });

  /* ---- f5. error_page_shown (fix-error-pages) ---------------------------- */
  /* A boosted click whose page answers an error (here a 400 for a bad id)
     shows that page instead of doing nothing. */
  errors.length = 0;
  await page.goto(args.base + "/ui/watch?v=bad", { waitUntil: "domcontentloaded", timeout: 60000 });
  await page.evaluate(() => {
    const link = document.createElement("a");
    link.id = "rp-smoke-error-link";
    link.href = "/ui/watch?v=alsobad";
    link.textContent = "error page";
    document.body.appendChild(link);
    if (window.htmx) {
      window.htmx.process(link);
    }
    window.rpSmokeMarker = 1;
  }).catch(() => {});
  await page.click("#rp-smoke-error-link").catch(() => {});
  const errorShown = await poll(page, () =>
    window.location.search === "?v=alsobad" && window.rpSmokeMarker === 1 ? true : null, 10000);
  const errorPageErrors = errors.filter((e) => e.indexOf("Failed to load resource") === -1);
  record(
    "error_page_shown",
    errorShown === true && errorPageErrors.length === 0,
    "boosted error page swapped in: " + (errorShown === true) + "; " +
      (errorPageErrors.length === 0 ? "no other errors" : errorPageErrors.join(" | ").slice(0, 300)),
    true
  );
  errors.length = 0;
  await page.goto(args.base + WATCH_URL, { waitUntil: "domcontentloaded", timeout: 60000 });

  /* ---- f6. watch_reports_sent (yt-watch-reports) ------------------------ */
  /* A page fetched signed in (here: the attribute added on the way in)
     reports play, a tick, seek with the position before it, and pause to
     /x/watch-report; the reports are answered here, never sent on. A page
     without the attribute reports nothing. */
  errors.length = 0;
  const reportBodies = [];
  const REPORT_ROUTE = "**/x/watch-report";
  const recordReport = (route) => {
    try {
      reportBodies.push(JSON.parse(route.request().postData() || "{}"));
    } catch (err) {
      reportBodies.push({ unparsable: true });
    }
    return route.fulfill({ status: 204, body: "" });
  };
  const markSignedIn = async (route) => {
    const response = await route.fetch();
    const html = (await response.text()).replace(
      'id="player-slot"',
      'id="player-slot" data-watch-reports="1"'
    );
    return route.fulfill({ response, body: html });
  };
  await page.route(REPORT_ROUTE, recordReport);
  /* A guest page reports nothing; signed in there is no guest page (the
     viewer's page may be either). */
  if (!args.signedIn) {
    await page.goto(args.base + WATCH_URL, { waitUntil: "domcontentloaded", timeout: 60000 });
    await poll(page, () => {
      const v = document.querySelector("video");
      return v && v.readyState >= 1 ? true : null;
    }, 30000);
    await page.evaluate(() => {
      const v = document.querySelector("video");
      if (v) {
        v.muted = true;
        v.play().catch(() => {});
      }
    }).catch(() => {});
    await page.waitForTimeout(7000);
  }
  const guestReports = reportBodies.length;
  const watchPage = (url) => url.pathname === "/ui/watch" && url.search === "?v=" + VIDEO_ID;
  /* No saved position: a resume would seek on its own before the check's
     seek (the earlier steps played this video past 5 s). Signed in, the
     server keeps one too (web-resume): the history page forgets it. */
  if (args.signedIn) {
    await page.goto(args.base + "/ui/history", { waitUntil: "domcontentloaded", timeout: 60000 });
    const remove = page.locator(
      'form.history-remove:has(input[name="video_id"][value="' + VIDEO_ID + '"]) button'
    );
    if (await remove.count().catch(() => 0)) {
      await Promise.all([
        page.waitForNavigation({ timeout: 30000 }).catch(() => {}),
        remove.first().click({ timeout: 5000 }).catch(() => {}),
      ]);
    }
  }
  /* Signed in too: the server serves a signed-in viewer as a guest when
     the guest fetch works (no kept session here), and that page does not
     report. */
  /* This browser's own saved position goes too (the guest run has no
     server one): the player would resume there, past the check's seek.
     Cleared from a page without a player: a watch page still open writes
     its position again on pagehide, after any earlier removal. */
  await page.goto(args.base + "/", { waitUntil: "domcontentloaded", timeout: 60000 });
  await page.evaluate((key) => {
    try {
      localStorage.removeItem(key);
    } catch (err) {
      /* no storage: nothing saved */
    }
  }, "rp:pos:" + VIDEO_ID).catch(() => {});
  await page.route(watchPage, markSignedIn);
  await page.goto(args.base + WATCH_URL, { waitUntil: "domcontentloaded", timeout: 60000 });
  await page.unroute(watchPage, markSignedIn);
  await poll(page, () => {
    const v = document.querySelector("video");
    return v && v.readyState >= 1 ? true : null;
  }, 30000);
  reportBodies.length = 0;
  await page.evaluate(() => {
    const v = document.querySelector("video");
    if (v) {
      v.muted = true;
      v.play().catch(() => {});
    }
  }).catch(() => {});
  const pastSix = await poll(page, () => {
    const v = document.querySelector("video");
    return v && !v.paused && v.currentTime > 6 ? true : null;
  }, 30000);
  /* What the video was doing when the check seeks (a failed run names it). */
  const beforeSeek = await page.evaluate(() => {
    const videos = document.querySelectorAll("video");
    const v = videos[0];
    return v
      ? "videos=" + videos.length + " paused=" + v.paused + " t=" + v.currentTime.toFixed(1) +
          " ready=" + v.readyState + " rate=" + v.playbackRate + " net=" + v.networkState +
          " error=" + (v.error ? v.error.code : "none")
      : "no video";
  }).catch(() => "unreadable");
  await page.evaluate(() => {
    const v = document.querySelector("video");
    if (v) {
      v.currentTime = 60;
    }
  }).catch(() => {});
  await page.waitForTimeout(3000);
  await page.evaluate(() => {
    const v = document.querySelector("video");
    if (v) {
      v.pause();
    }
  }).catch(() => {});
  await page.waitForTimeout(1000);
  await page.unroute(REPORT_ROUTE, recordReport);
  const events = reportBodies.map((b) => b.event);
  const seek = reportBodies.filter((b) => b.event === "seek").pop();
  const shapeOk = reportBodies.every((b) =>
    b.videoId === VIDEO_ID && typeof b.position === "number" &&
    typeof b.volume === "number" && b.muted === true);
  const reportsOk = guestReports === 0 &&
    events.indexOf("play") !== -1 && events.indexOf("tick") !== -1 &&
    events.indexOf("pause") !== -1 && seek !== undefined &&
    seek.from > 5 && seek.from < 50 && shapeOk;
  record(
    "watch_reports_sent",
    reportsOk,
    (args.signedIn ? "no guest page" : "guest page sent " + guestReports) + "; signed-in page sent " + events.join(",") +
      "; seek from " + (seek ? Math.round(seek.from) : "none") + "; shapes ok " + shapeOk +
      "; past 6 s " + (pastSix === true) + " (" + beforeSeek + ")",
    true
  );
  errors.length = 0;
  await page.goto(args.base + WATCH_URL, { waitUntil: "domcontentloaded", timeout: 60000 });

  /* ---- f7. hold_note_shown (sabr-hold) --------------------------------- */
  /* While the manifest is pending and the server says YouTube holds the
     video for an ad break, the player shows a countdown; it goes once the
     video plays. Both answers are made up here: nothing reaches YouTube
     for them. */
  errors.length = 0;
  const HOLD_ROUTE = "**/x/sabr-hold/*";
  const DASH_ROUTE = "**/x/dash/*";
  const answerHold = (route) => route.fulfill({
    status: 200,
    contentType: "application/json",
    body: JSON.stringify({ holdMs: 6000, adBreak: true }),
  });
  const slowDash = async (route) => {
    await new Promise((resolve) => setTimeout(resolve, 4000));
    /* The page may have moved on (the note was seen, the route undone,
       the request cancelled) while this waited: nothing left to pass on. */
    return route.continue().catch(() => {});
  };
  await page.route(HOLD_ROUTE, answerHold);
  await page.route(DASH_ROUTE, slowDash);
  await page.goto(args.base + WATCH_URL, { waitUntil: "domcontentloaded", timeout: 60000 });
  const holdText = await poll(page, () => {
    const note = document.querySelector(".player-hold");
    return note ? note.textContent : null;
  }, 15000);
  await page.unroute(DASH_ROUTE, slowDash);
  await page.unroute(HOLD_ROUTE, answerHold);
  await page.evaluate(() => {
    const v = document.querySelector("video");
    if (v) {
      v.muted = true;
      v.play().catch(() => {});
    }
  }).catch(() => {});
  const holdGone = await poll(page, () => {
    const v = document.querySelector("video");
    return v && !v.paused && v.currentTime > 0.5 && !document.querySelector(".player-hold") ? true : null;
  }, 60000);
  const holdErrors = errors.filter((e) => e.indexOf("Failed to load resource") === -1);
  record(
    "hold_note_shown",
    typeof holdText === "string" && holdText.indexOf("ad break") !== -1 && /\d+ s$/.test(holdText) &&
      holdGone === true && holdErrors.length === 0,
    "note " + JSON.stringify(holdText) + "; gone once playing " + (holdGone === true) + "; " +
      (holdErrors.length === 0 ? "no other errors" : holdErrors.join(" | ").slice(0, 300)),
    true
  );
  errors.length = 0;
  await page.goto(args.base + WATCH_URL, { waitUntil: "domcontentloaded", timeout: 60000 });

  /* ---- g. sponsorblock_loaded -------------------------------------------- */
  errors.length = 0;
  await page.waitForFunction(() => window.rpPlayer !== undefined, null, {
    timeout: 10000,
    polling: 200,
  }).catch(() => {});
  const sbLoaded = await poll(
    page,
    () =>
      performance
        .getEntriesByType("resource")
        .some((r) => r.name.indexOf("player-sb") !== -1),
    10000
  );
  const sbDeadline = Date.now() + 15000;
  while (sponsorsRequests.length === 0 && Date.now() < sbDeadline) {
    await page.waitForTimeout(250);
  }
  const sbRequest = sponsorsRequests[0] || null;
  const sbReqOk = sbRequest !== null && (sbRequest.status === 200 || sbRequest.status === 404);
  let segmentCount = "unknown";
  let secondVideoNote = "not attempted";
  try {
    const resp = await context.request.get(
      args.base + "/sponsors/" + VIDEO_ID,
      { timeout: 30000 }
    );
    const data = (await resp.json().catch(() => ({}))) || {};
    const segments = Array.isArray(data.segments) ? data.segments : [];
    segmentCount = String(segments.length);
    const search = await context.request.get(
      args.base + "/search?q=linus+tech+tips&filter=videos",
      { timeout: 30000 }
    );
    const searchData = (await search.json().catch(() => ({}))) || {};
    const items = Array.isArray(searchData.items) ? searchData.items.slice(0, 10) : [];
    let found = null;
    for (let i = 0; i < items.length; i++) {
      const id = items[i] && items[i].id;
      if (!id) {
        continue;
      }
      const seg = await context
        .request.get(args.base + "/sponsors/" + id, { timeout: 30000 })
        .catch(() => null);
      if (!seg) {
        continue;
      }
      const segData = (await seg.json().catch(() => ({}))) || {};
      const segList = Array.isArray(segData.segments) ? segData.segments : [];
      if (segList.length > 0) {
        found = { id: id, title: items[i].title || id, start: segList[0].start || 0 };
        break;
      }
    }
    if (found) {
      await page.goto(args.base + "/ui/watch?v=" + found.id, {
        waitUntil: "domcontentloaded",
        timeout: 60000,
      });
      await poll(page, () => {
        const v = document.querySelector("video");
        return v && v.readyState >= 2 ? v.currentTime : null;
      }, 30000);
      await page.evaluate(() => {
        const v = document.querySelector("video");
        if (v) {
          v.muted = true;
          v.currentTime = 1;
          v.play().catch(function () {});
        }
      }).catch(() => {});
      await page.waitForTimeout(3000);
      const markers = await page
        .evaluate(() =>
          document.querySelectorAll("[class*='marker'], [class*='segment']").length
        )
        .catch(() => -1);
      secondVideoNote =
        "video " + found.id + " (" + found.title +
        "), seeked to " + Math.round(found.start) + "s, marker-like elements: " + markers;
    } else {
      secondVideoNote = "none of the first 10 linus videos had segments";
    }
  } catch (e) {
    secondVideoNote = "failed: " + String(e && e.message);
  }
  record(
    "sponsorblock_loaded",
    sbLoaded === true && sbReqOk && errors.length === 0,
    "player-sb.js loaded=" + sbLoaded +
      "; request " +
      (sbRequest ? sbRequest.url + " -> " + sbRequest.status : "none seen") +
      "; segments for " + VIDEO_ID + ": " + segmentCount +
      "; optional: " + secondVideoNote +
      "; " + errSummary(),
    true
  );

  /* ---- h. mini_player ----------------------------------------------------- */
  errors.length = 0;
  mseRelocates = 0;
  miniWindow = true;
  await page.goto(args.base + WATCH_URL, { waitUntil: "domcontentloaded", timeout: 60000 });
  await playMuted(30000);
  let navHow = "link";
  const navLink = await page.$('a[href^="/ui/search"]');
  let beforeNav = null;
  if (navLink) {
    beforeNav = await page.evaluate(() => {
      const v = document.querySelector("video");
      return v ? v.currentTime : null;
    }).catch(() => null);
    await navLink.click().catch(() => {});
  } else {
    navHow = "boosted search form";
    beforeNav = await page.evaluate(() => {
      const v = document.querySelector("video");
      return v ? v.currentTime : null;
    }).catch(() => null);
    await page.fill('form.site-search input', "rick astley").catch(() => {});
    await page.keyboard.press("Enter");
  }
  const arrived = await page
    .waitForURL("**/ui/search*", { timeout: 30000 })
    .then(() => true, () => false);
  const videoMoved = await poll(
    page,
    () => {
      const v = document.querySelector("video");
      const mini = document.getElementById("mini-player");
      return v && mini && mini.contains(v) ? true : null;
    },
    15000
  );
  const miniAdvanced =
    videoMoved === true ? await advanceBy(0.5, 6000) : null;
  const miniVisible = await poll(
    page,
    () => {
      const mini = document.getElementById("mini-player");
      if (!mini || mini.hidden) {
        return null;
      }
      const rect = mini.getBoundingClientRect();
      return !mini.hidden && rect.height > 0 && mini.querySelector("video") ? true : null;
    },
    5000
  );
  record(
    "mini_player",
    arrived && miniVisible === true && miniAdvanced !== null && errors.length === 0,
    "nav via " + navHow +
      "; arrived=" + arrived +
      "; video in #mini-player=" + miniVisible +
      "; advanced " + (miniAdvanced == null ? "no" : miniAdvanced + "s") +
      " after 3s+; suppressed " + mseRelocates +
      " blob: ERR_FILE_NOT_FOUND (Chromium reloads the single-use MSE URL" +
      " when the live video is re-parented into #mini-player during the" +
      " boosted swap; playback verified advancing" +
      "); " + errSummary(),
    true
  );

  /* ---- h2. back_restore (back-restore-1) ---------------------------------- */
  /* Back from the search page restores the watch page through htmx's
     history restore (no htmx:afterSettle): the restored page boots its
     player again, taking the video back from the mini-player into the
     page's #player-slot, and it plays on. Re-parenting the live video
     trips the same Chromium blob: artifact as mini_player. */
  errors.length = 0;
  miniWindow = true;
  await page.goBack({ waitUntil: "domcontentloaded", timeout: 30000 }).catch(() => null);
  const backArrived = await page
    .waitForURL("**/ui/watch*", { timeout: 30000 })
    .then(() => true, () => false);
  const backBooted = await poll(
    page,
    () => {
      const slot = document.getElementById("player-slot");
      const v = slot ? slot.querySelector("video") : null;
      return slot && slot.dataset.rpInit === "1" && v ? true : null;
    },
    20000
  );
  const backAdvanced = backBooted === true ? await advanceBy(0.5, 10000) : null;
  record(
    "back_restore",
    backArrived && backBooted === true && backAdvanced !== null && errors.length === 0,
    "arrived=" + backArrived +
      "; video in #player-slot=" + backBooted +
      "; advanced " + (backAdvanced == null ? "no" : backAdvanced + "s") +
      "; " + errSummary(),
    true
  );

  /* ---- i. mobile_layout ---------------------------------------------------- */
  errors.length = 0;
  await page.setViewportSize({ width: 390, height: 844 });
  async function measureMobile(url, shotName) {
    const result = { url: url, scrollWidth: null, clientWidth: null, shot: false };
    await page.goto(args.base + url, { waitUntil: "domcontentloaded", timeout: 60000 });
    await page.waitForTimeout(2000);
    const m = await page
      .evaluate(() => {
        const el = document.scrollingElement;
        return { scrollWidth: el.scrollWidth, clientWidth: el.clientWidth };
      })
      .catch(() => null);
    if (m) {
      result.scrollWidth = m.scrollWidth;
      result.clientWidth = m.clientWidth;
    }
    if (args.shots) {
      const file = path.join(args.shots, shotName);
      const okShot = await page
        .screenshot({ path: file })
        .then(() => true, () => false);
      result.shot = okShot;
    }
    return result;
  }
  const watchMobile = await measureMobile(WATCH_URL, "mobile-watch.png");
  const searchMobile = await measureMobile(SEARCH_URL, "mobile-search.png");
  const fits = (m) => m.scrollWidth != null && m.scrollWidth <= m.clientWidth + 1;
  record(
    "mobile_layout",
    fits(watchMobile) && fits(searchMobile) && errors.length === 0,
    "watch: scrollWidth=" + watchMobile.scrollWidth +
      " clientWidth=" + watchMobile.clientWidth +
      (watchMobile.shot ? " (screenshot)" : "") +
      "; search: scrollWidth=" + searchMobile.scrollWidth +
      " clientWidth=" + searchMobile.clientWidth +
      (searchMobile.shot ? " (screenshot)" : "") +
      "; " + errSummary(),
    true
  );

  /* ---- j. history_write (only with --login) -------------------------------- */
  if (args.loginUser) {
    errors.length = 0;
    await page.setViewportSize({ width: 1280, height: 800 });
    const loggedIn = args.signedIn || await logIn();
    if (loggedIn) {
      await page.goto(args.base + WATCH_URL, { waitUntil: "domcontentloaded", timeout: 60000 });
      const played = await playMuted(30000);
      let reached = null;
      if (played) {
        reached = await poll(
          page,
          () => {
            const v = document.querySelector("video");
            return v && v.currentTime >= 35 ? v.currentTime : null;
          },
          90000
        );
      }
      await pressPlayPause();
      await page.waitForTimeout(3000);
      await page.goto(args.base + SEARCH_URL, { waitUntil: "domcontentloaded", timeout: 60000 });
      const post = historyPosts.find((p) => p.status === 204);
      const detail =
        "logged in=" + loggedIn +
        "; played to " +
        (reached == null ? "not 35s" : Math.round(reached) + "s") +
        "; POST /ui/history: " +
        (post ? "204 seen" : "no 204 (saw: " + historyPosts.map((p) => p.status).join(",") + ")");
      record("history_write", post !== undefined, detail + "; " + errSummary(), true);

      /* ---- j2. server_resume (web-resume) -------------------------------- */
      /* The position history_write stored on the server is where the player
         starts, with this browser's own position removed: another device
         would have none. */
      errors.length = 0;
      await page.evaluate((key) => localStorage.removeItem(key), POSITION_KEY).catch(() => {});
      await page.goto(args.base + WATCH_URL, { waitUntil: "domcontentloaded", timeout: 60000 });
      const stored = await page
        .evaluate(() => {
          const slot = document.getElementById("player-slot");
          return slot ? slot.getAttribute("data-resume") : null;
        })
        .catch(() => null);
      const startedAt = await poll(
        page,
        () => {
          const v = document.querySelector("video");
          return v && v.readyState >= 1 ? v.currentTime : null;
        },
        30000
      );
      const storedAt = stored === null ? NaN : parseInt(stored, 10);
      record(
        "server_resume",
        post !== undefined && storedAt > 5 && startedAt != null && startedAt >= storedAt - 2,
        "data-resume=" + (stored === null ? "MISSING" : stored) +
          "; currentTime at load: " +
          (startedAt == null ? "not ready" : Math.round(startedAt * 10) / 10 + "s") +
          "; " + errSummary(),
        true
      );
    } else {
      record(
        "history_write",
        false,
        "login form did not lead away from /ui/login" + "; " + errSummary(),
        true
      );
    }
  }

  /* ---- k. twitch_chat ------------------------------------------------------ */
  /* The live-chat panel, fed by a canned SSE stream (page.route): the
     server itself is never asked for chat. The page is the offline page
     (the smoke server has no database), which must carry the chat too. */
  errors.length = 0;
  await page.setViewportSize({ width: 1280, height: 800 });
  const CHAT_LOGIN = "rp_smoke_chan";
  const chatEvent = (json) => "event: chat\ndata: " + json + "\n\n";
  const filler = (n) =>
    JSON.stringify({
      message: {
        id: "f" + n,
        tsMs: 1,
        userId: "fu",
        login: "filler",
        displayName: "Filler",
        color: null,
        badges: [],
        text: "filler message " + n,
        emotes: [],
        replyTo: null,
        isAction: false,
      },
    });
  const msg = (o) =>
    JSON.stringify({
      message: Object.assign(
        {
          id: "x",
          tsMs: 1,
          userId: "u",
          login: "alice",
          displayName: "Alice",
          color: "#ff0000",
          badges: [],
          text: "hello",
          emotes: [],
          replyTo: null,
          isAction: false,
        },
        o
      )
    });
  let sse = "retry: 3600000\n\n";
  sse += chatEvent('"connected"');
  sse += chatEvent(
    JSON.stringify({ roomState: { slowSeconds: 30, followersOnlyMinutes: null, emoteOnly: null, subsOnly: null } })
  );
  for (let n = 0; n < 205; n += 1) {
    sse += chatEvent(filler(n));
  }
  sse += chatEvent(msg({ id: "m1", text: "hello world" }));
  sse += chatEvent(
    msg({ id: "m2", text: "<img src=x onerror=alert(1)>" })
  );
  sse += chatEvent(
    msg({
      id: "m3",
      text: "hi \u{1F600} Kappa",
      emotes: [{ id: "25", start: 5, end: 9 }],
    })
  );
  sse += chatEvent(
    JSON.stringify({
      notice: { kind: "sub", text: "Alice subscribed", user: "alice" },
    })
  );
  sse += chatEvent(
    msg({ id: "m5", login: "bob", displayName: "Bob", color: "#00008b", text: "waves", isAction: true })
  );
  sse += chatEvent(msg({ id: "m6", login: "carol", displayName: "Carol", text: "delete me" }));
  sse += chatEvent(
    JSON.stringify({ clearMsg: { login: null, messageId: "m6", durationSecs: null } })
  );
  sse += chatEvent(
    JSON.stringify({ clearChat: { login: "bob", messageId: null, durationSecs: 600 } })
  );
  /* tch-chat-3: badges + third-party emotes. m7 carries a badge and two
     asset codes (one zero-width, overlaying the emote before it); m8 has
     an asset code covered by a native emote range (must stay native). */
  sse += chatEvent(
    msg({
      id: "m7",
      text: "hi PepeHero zzzOv",
      badges: [{ name: "subscriber", version: "1" }],
    })
  );
  sse += chatEvent(
    msg({
      id: "m8",
      text: "hi PepeHero there",
      emotes: [{ id: "25", start: 3, end: 10 }],
    })
  );
  await page.route("**/x/chat/twitch/" + CHAT_LOGIN, (route) =>
    route.fulfill({
      status: 200,
      headers: { "content-type": "text/event-stream", "cache-control": "no-cache" },
      body: sse,
    })
  );
  const ONE_PX_PNG = Buffer.from(
    "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg==",
    "base64"
  );
  await page.route("**/emoticons/v2/**", (route) =>
    route.fulfill({ status: 200, contentType: "image/png", body: ONE_PX_PNG })
  );
  /* Canned chat assets (badges + third-party emotes), already-proxied
     style paths so they are served through the asset-image route below. */
  await page.route("**/x/chat/twitch/" + CHAT_LOGIN + "/assets", (route) =>
    route.fulfill({
      status: 200,
      contentType: "application/json",
      body: JSON.stringify({
        badges: { "subscriber/1": "/rp_smoke_assets/badge.png" },
        emotes: {
          PepeHero: {
            url: "/rp_smoke_assets/emote-pepe.png",
            provider: "7tv",
            zeroWidth: false,
          },
          zzzOv: {
            url: "/rp_smoke_assets/emote-zw.png",
            provider: "ffz",
            zeroWidth: true,
          },
        },
      }),
    })
  );
  await page.route("**/rp_smoke_assets/**", (route) =>
    route.fulfill({ status: 200, contentType: "image/png", body: ONE_PX_PNG })
  );
  await page.goto(args.base + "/ui/tw/" + CHAT_LOGIN, {
    waitUntil: "domcontentloaded",
    timeout: 60000,
  });
  const settled = await poll(
    page,
    () => {
      const list = document.querySelector("[data-chat-list]");
      if (!list) {
        return null;
      }
      if (!(list.childElementCount >= 195 && list.childElementCount <= 200)) {
        return null;
      }
      if (list.querySelector('[data-msg-id="m6"]') !== null) {
        return null;
      }
      const removed = list.querySelector('[data-msg-id="m5"]');
      if (!removed || !removed.classList.contains("chat-removed")) {
        return null;
      }
      /* Chat assets must have arrived and been applied: m7's badge and
         third-party emotes, and m8's native range must beat the asset. */
      const m7 = list.querySelector('[data-msg-id="m7"]');
      const m8 = list.querySelector('[data-msg-id="m8"]');
      if (!m7 || !m8) {
        return null;
      }
      if (m7.querySelector(".chat-badges img.chat-badge") === null) {
        return null;
      }
      if (m7.querySelector(".chat-emote-overlay img.chat-emote-zw") === null) {
        return null;
      }
      if (m7.querySelector("img.chat-emote-3p") === null) {
        return null;
      }
      return m8.querySelector("img.chat-emote") !== null ? true : null;
    },
    30000
  );
  const chatState = settled
    ? await page
        .evaluate(() => {
          const list = document.querySelector("[data-chat-list]");
          const status = document.querySelector("[data-chat-status]");
          const tags = Array.from(
            document.querySelectorAll("[data-chat-tags] .chat-room-tag")
          )
            .map((t) => t.textContent)
            .join(",");
          const m1 = list.querySelector('[data-msg-id="m1"]');
          const m2 = list.querySelector('[data-msg-id="m2"]');
          const m3 = list.querySelector('[data-msg-id="m3"]');
          const m5 = list.querySelector('[data-msg-id="m5"]');
          const m7 = list.querySelector('[data-msg-id="m7"]');
          const m8 = list.querySelector('[data-msg-id="m8"]');
          const emote = m3 ? m3.querySelector("img.chat-emote") : null;
          const badge = m7 ? m7.querySelector(".chat-badges img.chat-badge") : null;
          const overlay = m7 ? m7.querySelector(".chat-emote-overlay") : null;
          const m8Emote = m8 ? m8.querySelector("img.chat-emote") : null;
          const notice = list.querySelector(".chat-notice-sub");
          const name = m1 ? m1.querySelector(".chat-name") : null;
          return {
            nodes: list.childElementCount,
            status: status ? status.textContent : "",
            tags: tags,
            m1: m1 !== null,
            m1Badges: m1 ? m1.hasAttribute("data-badges") : false,
            m1Color: name ? name.style.color : "",
            m2Literal:
              m2 !== null &&
              m2.textContent.indexOf("<img src=x") !== -1 &&
              m2.querySelector("img") === null,
            emoteSrc: emote ? emote.getAttribute("src") : "",
            emoteAlt: emote ? emote.alt : "",
            emoteEmojiBefore:
              emote &&
              emote.previousSibling &&
              emote.previousSibling.textContent.indexOf("\u{1F600}") !== -1,
            noticeText: notice ? notice.textContent : "",
            action: m5 !== null && m5.classList.contains("chat-action"),
            badgeSrc: badge ? badge.getAttribute("src") : "",
            badgeAlt: badge ? badge.alt : "",
            m7ThreeP: m7
              ? Array.from(m7.querySelectorAll("img.chat-emote-3p"))
                  .map((i) => i.alt)
                  .join(",")
              : "",
            m7OverlayBase:
              overlay && overlay.firstElementChild ? overlay.firstElementChild.alt : "",
            m7OverlayZw:
              overlay && overlay.lastElementChild ? overlay.lastElementChild.alt : "",
            m7Text: m7 ? m7.textContent : "",
            m8EmoteAlt: m8Emote ? m8Emote.alt : "",
            m8EmoteSrc: m8Emote ? m8Emote.getAttribute("src") : "",
            m8ThreeP: m8 ? m8.querySelectorAll("img.chat-emote-3p").length : -1,
            m6Gone: list.querySelector('[data-msg-id="m6"]') === null,
            injected: list.querySelectorAll('img[src="x"]').length,
          };
        })
        .catch(() => null)
    : null;
  const chatOk =
    chatState !== null &&
    chatState.nodes >= 195 &&
    chatState.nodes <= 200 &&
    ["connected", "reconnecting\u2026"].indexOf(chatState.status) !== -1 &&
    chatState.tags.indexOf("slow 30s") !== -1 &&
    chatState.m1 === true &&
    chatState.m1Badges === true &&
    chatState.m1Color === "rgb(255, 0, 0)" &&
    chatState.m2Literal === true &&
    chatState.emoteSrc.indexOf("/proxy/emoticons/v2/25/default/dark/1.0?host=static-cdn.jtvnw.net") !== -1 &&
    chatState.emoteAlt === "Kappa" &&
    chatState.emoteEmojiBefore === true &&
    chatState.noticeText === "Alice subscribed" &&
    chatState.action === true &&
    chatState.m6Gone === true &&
    chatState.injected === 0 &&
    chatState.badgeSrc === "/rp_smoke_assets/badge.png" &&
    chatState.badgeAlt === "subscriber" &&
    chatState.m7ThreeP === "PepeHero" &&
    chatState.m7OverlayBase === "PepeHero" &&
    chatState.m7OverlayZw === "zzzOv" &&
    chatState.m7Text.indexOf("PepeHero") === -1 &&
    chatState.m7Text.indexOf("zzzOv") === -1 &&
    chatState.m8EmoteAlt === "PepeHero" &&
    chatState.m8EmoteSrc.indexOf("/proxy/emoticons/v2/25/default/dark/1.0") !== -1 &&
    chatState.m8ThreeP === 0;
  const chatPageErrors = errors.filter((e) => e.indexOf("pageerror:") === 0);
  record(
    "twitch_chat",
    chatOk && chatPageErrors.length === 0,
    "state=" + JSON.stringify(chatState).slice(0, 400) + "; " + errSummary(),
    true
  );
  await page.unroute("**/x/chat/twitch/" + CHAT_LOGIN);
  await page.unroute("**/x/chat/twitch/" + CHAT_LOGIN + "/assets");
  await page.unroute("**/rp_smoke_assets/**");
  await page.unroute("**/emoticons/v2/**");

  /* ---- l. twitch_vod_chat -------------------------------------------------- */
  /* The VOD chat replay panel. The page HTML and the replay JSON are
     canned (page.route); only chat.js comes from the real server, and the
     <video> clock is scripted, so the whole sync is deterministic. */
  errors.length = 0;
  await page.setViewportSize({ width: 1280, height: 800 });
  const VOD_CHAT_ID = "2943128086";
  const replayMessage = (offset, login, text) => ({
    offsetSeconds: offset,
    id: "r" + offset,
    tsMs: 0,
    userId: "u",
    login: login,
    displayName: login,
    color: null,
    badges: [],
    text: text,
    emotes: [],
    replyTo: null,
    isAction: false,
  });
  const replayPageFor = (anchor) => {
    /* Anchored like the upstream: a window around the anchor; o100
       repeats offset 40 to prove the client de-duplicates pages. */
    if (anchor === 0) {
      return {
        messages: [
          replayMessage(0, "alice", "first"),
          replayMessage(5, "bob", "hello"),
          replayMessage(40, "carol", "mid"),
          replayMessage(90, "dave", "later"),
        ],
        nextCursor: "o100",
      };
    }
    if (anchor === 100) {
      return {
        messages: [
          replayMessage(40, "carol", "mid"),
          replayMessage(100, "erin", "hundred"),
          replayMessage(150, "frank", "one-fifty"),
          replayMessage(200, "gina", "two-hundred"),
        ],
        nextCursor: "o250",
      };
    }
    if (anchor === 250) {
      return {
        messages: [
          replayMessage(250, "hank", "two-fifty"),
          replayMessage(300, "ivy", "three-hundred"),
        ],
        nextCursor: null,
      };
    }
    if (anchor === 50) {
      return {
        messages: [
          replayMessage(40, "carol", "mid"),
          replayMessage(90, "dave", "later"),
          replayMessage(100, "erin", "hundred"),
        ],
        nextCursor: "o120",
      };
    }
    return {
      messages: [replayMessage(120, "jane", "one-twenty"), replayMessage(150, "frank", "one-fifty")],
      nextCursor: null,
    };
  };
  await page.route("**/ui/tw/v/**", (route) =>
    route.fulfill({
      status: 200,
      contentType: "text/html; charset=utf-8",
      body:
        '<!doctype html><html><head><meta charset="utf-8"><title>vod replay</title></head><body>' +
        '<div class="twitch-live-row"><div class="twitch-player-col">' +
        '<div id="player-slot" data-twitch-vod="' + VOD_CHAT_ID + '"><video controls></video></div>' +
        '</div><section class="twitch-chat twitch-chat-replay" data-chat-replay-url="/x/chat/twitch/vod/' + VOD_CHAT_ID + '" ' +
        'data-chat-assets-url="/x/chat/twitch/rp_smoke_chan/assets">' +
        '<header class="chat-head"><h2 class="chat-title">Chat replay</h2>' +
        '<span class="chat-status" data-chat-status>loading\u2026</span>' +
        '<button class="chat-toggle" type="button" data-chat-toggle>Hide</button></header>' +
        '<div class="chat-body"><div class="chat-list" data-chat-list role="log" aria-live="polite"></div>' +
        '<button class="chat-new" type="button" data-chat-new></button></div></section></div>' +
        '<script src="/ui/static/chat.js?v=smoke"></script></body></html>',
    })
  );
  await page.route("**/x/chat/twitch/vod/**", (route) => {
    const url = new URL(route.request().url());
    const cursor = url.searchParams.get("cursor");
    const anchor = cursor
      ? Number(cursor.replace(/^o/, ""))
      : Number(url.searchParams.get("offset") || "0");
    route.fulfill({
      status: 200,
      contentType: "application/json",
      body: JSON.stringify(replayPageFor(anchor)),
    });
  });
  await page.route("**/x/chat/twitch/rp_smoke_chan/assets", (route) =>
    route.fulfill({
      status: 200,
      contentType: "application/json",
      body: JSON.stringify({ badges: {}, emotes: {} }),
    })
  );
  await page.goto(args.base + "/ui/tw/v/" + VOD_CHAT_ID, {
    waitUntil: "domcontentloaded",
    timeout: 60000,
  });
  /* Script the video clock: chat.js polls #player-slot for the element
     and reads currentTime/paused/seeking from it. */
  await page.evaluate(() => {
    const video = document.querySelector("#player-slot video");
    window.__t = 0;
    window.__p = false;
    window.__want = { ids: "r0", status: "end of chat" };
    Object.defineProperty(video, "currentTime", {
      configurable: true,
      get: () => window.__t,
    });
    Object.defineProperty(video, "paused", {
      configurable: true,
      get: () => window.__p === true,
    });
    Object.defineProperty(video, "seeking", { configurable: true, get: () => false });
  });
  const replayIds = () =>
    Array.from(document.querySelectorAll("[data-chat-list] > *"))
      .map((n) => n.getAttribute("data-msg-id"))
      .join(",");
  const awaitList = (expected, statusText) => {
    const ids = Array.isArray(expected) ? expected.join(",") : expected;
    const status = statusText || null;
    const run = () =>
      poll(
        page,
        () => {
          const want = window.__want;
          const list = document.querySelector("[data-chat-list]");
          const statusEl = document.querySelector("[data-chat-status]");
          if (!list || !statusEl) {
            return null;
          }
          if (
            Array.from(list.children)
              .map((n) => n.getAttribute("data-msg-id"))
              .join(",") !== want.ids
          ) {
            return null;
          }
          if (want.status && statusEl.textContent !== want.status) {
            return null;
          }
          return true;
        },
        30000,
        250
      );
    return page
      .evaluate((want) => {
        window.__want = want;
        return true;
      }, { ids, status })
      .then(run);
  };
  /* t=0: every page is fetched (one ahead of the clock), but only the
     offset-0 message may show; the rest waits in the buffer. */
  const phase1 = await awaitList("r0", "end of chat");
  /* Forward to 200: the buffer flushes in order; offset 40 arrives a
     second time inside page o100 and must appear only once. */
  await page.evaluate(() => {
    window.__t = 200;
    document.querySelector("#player-slot video").dispatchEvent(new Event("seeked"));
  });
  const phase2 = await awaitList("r0,r5,r40,r90,r100,r150,r200", "end of chat");
  /* Back to 50 (a big jump): the list clears and re-fetches from there;
     only offset 40 is at or below the clock. */
  await page.evaluate(() => {
    window.__t = 50;
    document.querySelector("#player-slot video").dispatchEvent(new Event("seeked"));
  });
  const phase3 = await awaitList("r40", null);
  /* Playing on to 160 flushes and chains the remaining pages. */
  await page.evaluate(() => {
    window.__t = 160;
  });
  const phase4 = await awaitList("r40,r90,r100,r120,r150", "end of chat");
  const vodDiag = await page
    .evaluate(() => {
      const list = document.querySelector("[data-chat-list]");
      const statusEl = document.querySelector("[data-chat-status]");
      return {
        title: document.title,
        sections: document.querySelectorAll(".twitch-chat").length,
        replayAttrs: document.querySelectorAll("[data-chat-replay-url]").length,
        list: list ? list.childElementCount : -1,
        ids: list
          ? Array.from(list.children)
              .map((n) => n.getAttribute("data-msg-id"))
              .join(",")
          : "",
        status: statusEl ? statusEl.textContent : "",
        t: window.__t,
      };
    })
    .catch((err) => ({ evalError: String(err) }));
  const vodChatOk = phase1 === true && phase2 === true && phase3 === true && phase4 === true;
  const vodChatPageErrors = errors.filter((e) => e.indexOf("pageerror:") === 0);
  record(
    "twitch_vod_chat",
    vodChatOk && vodChatPageErrors.length === 0,
    "phases=[" +
      [phase1 === true, phase2 === true, phase3 === true, phase4 === true].join(",") +
      "]; diag=" +
      JSON.stringify(vodDiag).slice(0, 300) +
      "; " +
      errSummary(),
    true
  );
  await page.unroute("**/ui/tw/v/**");
  await page.unroute("**/x/chat/twitch/vod/**");
  await page.unroute("**/x/chat/twitch/rp_smoke_chan/assets");

  await browser.close();
  const failed = results.filter((r) => r.required && !r.ok);
  if (failed.length > 0) {
    console.error(
      "FAILED required checks: " +
        failed.map((r) => r.check).join(", ")
    );
    process.exit(1);
  }
  console.error("all required checks passed");
  process.exit(0);
}

main().catch((err) => {
  console.error("smoke run crashed: " + (err && err.stack ? err.stack : String(err)));
  process.exit(2);
});
