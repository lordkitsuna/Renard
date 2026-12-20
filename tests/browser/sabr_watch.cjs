// Browser check of /ui/watch with `[proxy.sabr] prefer = true`: the player
// must load the SABR-backed manifest (/x/dash with /proxy/sabr segment
// URLs), play, and seek. Usage: node sabr_watch.cjs <base-url> [videoId]
// Prints one JSON line per check; exits non-zero when any check fails.
// Segment URLs are reported without their query (they are signed).
"use strict";

const { chromium } = require("playwright");

const base = (process.argv[2] || "").replace(/\/+$/, "");
const videoId = process.argv[3] || "dQw4w9WgXcQ";
if (!base) {
  throw new Error("missing base url");
}

let failed = false;
function record(check, ok, detail) {
  if (!ok) {
    failed = true;
  }
  console.log(JSON.stringify({ check, ok, detail }));
}

(async () => {
  const browser = await chromium.launch();
  const page = await browser.newPage();
  const errors = [];
  page.on("pageerror", (e) => errors.push("pageerror: " + String(e && e.message)));
  page.on("console", (m) => {
    if (m.type() === "error") {
      errors.push("console: " + m.text().slice(0, 200));
    }
  });
  const sabr = { ok: 0, bad: [] };
  let manifest = null;
  // Requested (not yet answered) manifests: tells a manifest the server
  // never answered from one the page never asked for.
  let manifestRequested = 0;
  page.on("request", (r) => {
    if (new URL(r.url()).pathname.startsWith("/x/dash/")) {
      manifestRequested += 1;
    }
  });
  page.on("response", (r) => {
    const url = new URL(r.url());
    if (url.pathname.startsWith("/proxy/sabr/")) {
      if (r.status() >= 200 && r.status() < 300) {
        sabr.ok += 1;
      } else {
        // The path tail (format/segment) and the status; the sid and the
        // signed query stay out of the report.
        const tail = url.pathname.split("/").slice(-2).join("/");
        r.text()
          .then((body) => sabr.bad.push(tail + " -> " + r.status() + " " + body.slice(0, 160)))
          .catch(() => sabr.bad.push(tail + " -> " + r.status()));
      }
    } else if (url.pathname.startsWith("/x/dash/")) {
      manifest = r;
    }
  });

  async function poll(fn, timeoutMs) {
    const deadline = Date.now() + timeoutMs;
    for (;;) {
      const value = await page.evaluate(fn).catch(() => null);
      if (value) {
        return value;
      }
      if (Date.now() >= deadline) {
        return null;
      }
      await page.waitForTimeout(250);
    }
  }
  const now = () =>
    page.evaluate(() => {
      const v = document.querySelector("video");
      return v ? v.currentTime : null;
    });

  await page.goto(base + "/ui/watch?v=" + videoId, {
    waitUntil: "domcontentloaded",
    timeout: 90000,
  });
  const playing = await poll(() => {
    const v = document.querySelector("video");
    if (!v) {
      return null;
    }
    v.muted = true;
    v.play().catch(() => {});
    return v.readyState >= 2 && !v.paused ? true : null;
  }, 90000);
  let mpdInfo = "no /x/dash answer seen (" + manifestRequested + " requested)";
  if (manifest) {
    const text = await manifest.text().catch(() => "");
    const segments = (text.match(/\/proxy\/sabr\//g) || []).length;
    mpdInfo =
      "/x/dash " + manifest.status() + ", " +
      (text.split("<Representation").length - 1) + " representations, " +
      segments + " /proxy/sabr/ URLs";
  }
  const start = await now().catch(() => null);
  const advanced = await poll(
    () => {
      const v = document.querySelector("video");
      return v && v.currentTime > 3 ? v.currentTime : null;
    },
    45000
  );
  // What the page shows when playback never started (slot contents).
  const pageState =
    playing === true
      ? ""
      : "; page=" +
        (await page
          .evaluate(() => {
            const v = document.querySelector("video");
            const shaka = window.rpPlayer && window.rpPlayer.currentShaka();
            const slot = document.querySelector(".player-slot, #player");
            return JSON.stringify({
              video: !!v,
              src: v ? String(v.currentSrc).slice(0, 40) : null,
              shaka: !!shaka,
              slot: slot ? slot.textContent.trim().slice(0, 120) : null,
            });
          })
          .catch((e) => "evaluate failed: " + String(e).slice(0, 80)));
  record(
    "sabr_watch_plays",
    playing === true && advanced !== null && sabr.ok > 0 && /\/proxy\/sabr\//.test(mpdInfo) &&
      !/ 0 \/proxy/.test(mpdInfo),
    "playing=" + playing + " start=" + start + " reached=" + advanced +
      "; " + mpdInfo + "; sabr segments ok=" + sabr.ok +
      " bad=" + JSON.stringify(sabr.bad.slice(0, 5)) +
      "; errors=" + JSON.stringify(errors.slice(0, 5)) +
      pageState
  );

  errors.length = 0;
  const before = sabr.ok;
  await page.evaluate(() => {
    const v = document.querySelector("video");
    if (v) {
      v.currentTime = 100;
    }
  }).catch(() => {});
  const resumed = await poll(
    () => {
      const v = document.querySelector("video");
      return v && v.currentTime > 101 && !v.seeking ? v.currentTime : null;
    },
    60000
  );
  // Keep watching: playback must carry on well past the seek point.
  const carried = await poll(
    () => {
      const v = document.querySelector("video");
      return v && v.currentTime > 115 ? v.currentTime : null;
    },
    60000
  );
  record(
    "sabr_watch_seek",
    resumed !== null && carried !== null && sabr.ok > before,
    "after seek to 100: currentTime=" + resumed + ", later " + carried +
      "; new sabr segments=" +
      (sabr.ok - before) + " bad=" + JSON.stringify(sabr.bad.slice(0, 5)) +
      "; errors=" + JSON.stringify(errors.slice(0, 5))
  );

  await browser.close();
  process.exit(failed ? 1 : 0);
})().catch((e) => {
  console.log(JSON.stringify({ check: "sabr_watch", ok: false, detail: String(e && e.stack) }));
  process.exit(2);
});
