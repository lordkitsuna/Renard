/*
 * Signed-in browser check of the web UI form flows (2026-12-06).
 *
 * Usage: node signed_in_check.cjs <base> <user> <password-file> <video-id> <video-title>
 *
 * Prints one JSON line per check: {"check": "...", "ok": true|false,
 * "detail": "..."}; exits 1 if any check failed. Every check also fails on
 * console errors, page errors or CSP violations.
 */
"use strict";

const fs = require("fs");
const { chromium } = require("playwright");

async function main() {
  const [base, user, passwordFile, videoId, videoTitle] = process.argv.slice(2);
  const password = fs.readFileSync(passwordFile, "utf8").trim();
  const browser = await chromium.launch();
  const page = await browser.newPage({ viewport: { width: 1280, height: 800 } });
  const errors = [];
  /* The stub video has no media formats, so the player's manifest request
     answers 404: that one request (and the console line the browser logs
     for it) is expected here and not counted. */
  const expectedMissing = "/x/dash/" + videoId + ".mpd";
  let expectedConsoleLines = 0;
  page.on("console", (msg) => {
    if (msg.type() !== "error") {
      return;
    }
    const text = msg.text();
    if (expectedConsoleLines > 0 && text.startsWith("Failed to load resource")) {
      expectedConsoleLines -= 1;
      return;
    }
    errors.push("console: " + text.slice(0, 200));
  });
  page.on("pageerror", (err) => errors.push("page: " + String(err).slice(0, 200)));
  page.on("response", (response) => {
    if (response.status() >= 400) {
      const url = new URL(response.url());
      if (response.status() === 404 && url.pathname === expectedMissing) {
        expectedConsoleLines += 1;
        return;
      }
      errors.push("http " + response.status() + ": " + url.pathname);
    }
  });

  const results = [];
  function record(check, ok, detail) {
    const line = {
      check: check,
      ok: ok === true && errors.length === 0,
      detail: String(detail) + (errors.length ? "; errors: " + errors.join(" | ") : "; no console/page/CSP errors"),
    };
    console.log(JSON.stringify(line));
    results.push(line);
    errors.length = 0;
  }

  /* a. sign_in */
  await page.goto(base + "/ui/login", { waitUntil: "domcontentloaded" });
  await page.fill('input[name="username"]', user);
  await page.fill('input[name="password"]', password);
  const signedIn = await Promise.all([
    page
      .waitForURL((u) => new URL(u).pathname !== "/ui/login", { timeout: 15000 })
      .then(() => true, () => false),
    page.keyboard.press("Enter"),
  ]).then((pair) => pair[0]);
  record("sign_in", signedIn, "left /ui/login=" + signedIn);

  /* b. save_to_playlist: create-and-save through the htmx form; the form
     is swapped in place (same URL), then offers the new playlist. */
  const watchUrl = base + "/ui/watch?v=" + videoId;
  await page.goto(watchUrl, { waitUntil: "domcontentloaded" });
  const hasForm = (await page.locator("form.save-to-playlist").count()) === 1;
  if (hasForm) {
    await page.fill('form.save-to-playlist input[name="new_name"]', "Smoke list");
    await page.click("form.save-to-playlist button");
  }
  const saved = hasForm
    ? await page
        .waitForSelector("form.save-to-playlist .form-notice", { timeout: 10000 })
        .then((el) => el.textContent(), () => null)
    : null;
  const offersSelect = (await page.locator("form.save-to-playlist select").count()) === 1;
  const sameUrl = page.url() === watchUrl;
  record(
    "save_to_playlist",
    hasForm && saved !== null && saved.includes("Smoke list") && offersSelect && sameUrl,
    "form=" + hasForm + "; notice=" + JSON.stringify(saved) + "; select after=" + offersSelect +
      "; url unchanged=" + sameUrl
  );

  /* c. playlist_page: the list links the playlist, which shows the video
     with the owner's remove button. */
  await page.goto(base + "/ui/playlists", { waitUntil: "domcontentloaded" });
  const link = page.locator('a[href^="/ui/playlist/"]').first();
  const linked = (await link.count()) === 1;
  if (linked) {
    await Promise.all([page.waitForLoadState("domcontentloaded"), link.click()]);
  }
  await page.waitForTimeout(500);
  const body = await page.content();
  record(
    "playlist_page",
    linked && body.includes(videoTitle) && body.includes("user-playlist-remove"),
    "linked=" + linked + "; title shown=" + body.includes(videoTitle) +
      "; remove form=" + body.includes("user-playlist-remove")
  );

  /* d. subscription_group: create a group through the form and land on
     its page. */
  await page.goto(base + "/ui/subscriptions/groups", { waitUntil: "domcontentloaded" });
  await page.fill('form.sub-groups-create input[name="title"]', "Smoke group");
  await Promise.all([
    page.waitForURL((u) => /\/ui\/subscriptions\/groups\/[0-9a-f-]{36}$/.test(new URL(u).pathname), {
      timeout: 15000,
    }).catch(() => {}),
    page.click("form.sub-groups-create button"),
  ]);
  const groupPage = /\/ui\/subscriptions\/groups\/[0-9a-f-]{36}$/.test(new URL(page.url()).pathname);
  const heading = await page.locator("h1").first().textContent().catch(() => null);
  record(
    "subscription_group",
    groupPage && heading === "Smoke group",
    "group page=" + groupPage + "; heading=" + JSON.stringify(heading)
  );

  await browser.close();
  const failed = results.filter((r) => !r.ok);
  if (failed.length) {
    console.error("FAILED checks: " + failed.map((r) => r.check).join(", "));
    process.exit(1);
  }
  console.error("all checks passed");
}

main().catch((err) => {
  console.error(String(err && err.stack ? err.stack : err));
  process.exit(1);
});
