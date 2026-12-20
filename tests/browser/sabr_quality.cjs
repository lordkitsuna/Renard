// Browser check of SABR quality switching on /ui/watch with
// `[proxy.sabr] prefer = true`: after playback starts, the test turns
// Shaka's ABR off and selects, with a buffer clear, first the highest and
// then the lowest video track (any codec, the playing audio), then seeks while on
// the high track. Each step must show the new picture height and keep
// playing. Usage: node sabr_quality.cjs <base-url> [videoId]
// Prints one JSON line per check; exits non-zero when any check fails.
// Segment URLs are reported without their sid or query (they are signed).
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
  const page = await browser.newPage({ viewport: { width: 1920, height: 1080 } });
  const errors = [];
  page.on("pageerror", (e) => errors.push("pageerror: " + String(e && e.message)));
  page.on("console", (m) => {
    if (m.type() === "error") {
      errors.push("console: " + m.text().slice(0, 200));
    }
  });
  const sabr = { ok: 0, bad: [] };
  page.on("response", (r) => {
    const url = new URL(r.url());
    if (!url.pathname.startsWith("/proxy/sabr/")) {
      return;
    }
    if (r.status() >= 200 && r.status() < 300) {
      sabr.ok += 1;
    } else {
      const tail = url.pathname.split("/").slice(-2).join("/");
      sabr.bad.push(tail + " -> " + r.status());
    }
  });

  async function poll(fn, arg, timeoutMs) {
    const deadline = Date.now() + timeoutMs;
    for (;;) {
      const value = await page.evaluate(fn, arg).catch(() => null);
      if (value) {
        return value;
      }
      if (Date.now() >= deadline) {
        return null;
      }
      await page.waitForTimeout(250);
    }
  }
  const state = () =>
    page.evaluate(() => {
      const v = document.querySelector("video");
      return v
        ? { t: v.currentTime, h: v.videoHeight, paused: v.paused, seeking: v.seeking }
        : null;
    });

  await page.goto(base + "/ui/watch?v=" + videoId, {
    waitUntil: "domcontentloaded",
    timeout: 90000,
  });
  const playing = await poll(
    () => {
      const v = document.querySelector("video");
      if (!v) {
        return null;
      }
      v.muted = true;
      v.play().catch(() => {});
      return v.readyState >= 2 && !v.paused && v.currentTime > 3 ? true : null;
    },
    null,
    90000
  );
  // The playing codec's video tracks, lowest to highest.
  const tracks = await page
    .evaluate(() => {
      const shaka = window.rpPlayer && window.rpPlayer.currentShaka();
      if (!shaka) {
        return null;
      }
      // Shaka errors reach the console (and so the report): the web
      // player drops the Shaka player on any of them.
      shaka.addEventListener("error", (event) => {
        const detail = event.detail || {};
        console.error(
          "shaka error " +
            JSON.stringify({
              code: detail.code,
              severity: detail.severity,
              data: String(detail.data || "").slice(0, 120),
            })
        );
      });
      shaka.configure({ abr: { enabled: false } });
      const all = shaka.getVariantTracks();
      const active = all.find((t) => t.active);
      if (!active) {
        return null;
      }
      // One track per height with the playing audio; the web player may
      // mix codecs across heights, so a switch can cross containers.
      const seen = new Set();
      const same = all
        .filter((t) => t.height && t.audioCodec === active.audioCodec)
        .sort((a, b) => a.height - b.height)
        .filter((t) => (seen.has(t.height) ? false : (seen.add(t.height), true)));
      return {
        active: { id: active.id, height: active.height, codec: active.videoCodec },
        ids: same.map((t) => ({ id: t.id, height: t.height, codec: t.videoCodec })),
      };
    })
    .catch(() => null);
  record(
    "sabr_quality_ladder",
    playing === true && tracks !== null && tracks.ids.length >= 3,
    "playing=" + playing + "; tracks=" + JSON.stringify(tracks) +
      "; errors=" + JSON.stringify(errors.slice(0, 5))
  );
  if (!tracks || tracks.ids.length < 2) {
    await browser.close();
    process.exit(1);
  }

  // Select one track (buffer cleared) and require its picture and
  // continued playback for `advanceSecs` past the switch.
  async function switchTo(check, target, advanceSecs) {
    errors.length = 0;
    const okBefore = sabr.ok;
    const badBefore = sabr.bad.length;
    const before = await state();
    await page
      .evaluate((id) => {
        const shaka = window.rpPlayer.currentShaka();
        const track = shaka.getVariantTracks().find((t) => t.id === id);
        shaka.selectVariantTrack(track, true);
      }, target.id)
      .catch((e) => errors.push("select: " + String(e)));
    const startT = before ? before.t : 0;
    const shown = await poll(
      (arg) => {
        const v = document.querySelector("video");
        return v && v.videoHeight === arg.height && v.currentTime > arg.after && !v.paused
          ? { t: v.currentTime, h: v.videoHeight }
          : null;
      },
      { height: target.height, after: startT + advanceSecs },
      60000
    );
    const after = await state();
    record(
      check,
      shown !== null,
      "from " + JSON.stringify(before) + " to height " + target.height +
        ": shown=" + JSON.stringify(shown) + " now=" + JSON.stringify(after) +
        "; sabr ok +" + (sabr.ok - okBefore) +
        " bad=" + JSON.stringify(sabr.bad.slice(badBefore, badBefore + 5)) +
        "; errors=" + JSON.stringify(errors.slice(0, 5))
    );
  }

  const highest = tracks.ids[tracks.ids.length - 1];
  const lowest = tracks.ids[0];
  await switchTo("sabr_quality_up", highest, 5);
  await switchTo("sabr_quality_down", lowest, 5);
  await switchTo("sabr_quality_up_again", highest, 5);

  // A seek while on the high track must land and keep the picture.
  errors.length = 0;
  const badBefore = sabr.bad.length;
  await page
    .evaluate(() => {
      document.querySelector("video").currentTime = 150;
    })
    .catch(() => {});
  const landed = await poll(
    (arg) => {
      const v = document.querySelector("video");
      return v && v.currentTime > 155 && !v.seeking && v.videoHeight === arg
        ? { t: v.currentTime, h: v.videoHeight }
        : null;
    },
    highest.height,
    60000
  );
  record(
    "sabr_quality_seek_high",
    landed !== null,
    "after seek to 150 on height " + highest.height + ": " + JSON.stringify(landed) +
      " now=" + JSON.stringify(await state()) +
      " bad=" + JSON.stringify(sabr.bad.slice(badBefore, badBefore + 5)) +
      "; errors=" + JSON.stringify(errors.slice(0, 5))
  );

  await browser.close();
  process.exit(failed ? 1 : 0);
})().catch((e) => {
  console.log(JSON.stringify({ check: "sabr_quality", ok: false, detail: String(e && e.stack) }));
  process.exit(2);
});
