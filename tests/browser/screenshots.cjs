/* Screenshots of the web UI for a visual review (not a check).
 *
 *   node screenshots.cjs <base> <out-dir> [--set guest|account]
 *                        [--register <user> | --login <user> <password-file>]
 *                        [--scheme light|dark]
 *
 * --scheme sets the colour scheme the browser reports (the "follow the
 * system" theme follows it); dark shots get a "dark-" name prefix.
 *
 * "guest" (default) shoots the public pages (needs YouTube); "account"
 * registers a local test user on the given instance (registration must be
 * enabled; the password is random and never printed), signs in and shoots
 * the account pages in both themes. Every shot is a full-page PNG at
 * 1280x800, plus 390x844 phone shots of a few pages. Prints one line per
 * shot. */
"use strict";

const fs = require("fs");
const path = require("path");
const crypto = require("crypto");
const { chromium } = require("playwright");

const QUERY = "crelly mold";
const FALLBACK_VIDEO = "dQw4w9WgXcQ";
let prefix = "";
let scheme = "light";

function parseArgs(argv) {
  const args = { base: null, out: null, user: "reviewer", passFile: null, set: "guest", scheme: "light" };
  for (let i = 0; i < argv.length; i++) {
    if (argv[i] === "--register") {
      args.user = argv[++i];
    } else if (argv[i] === "--login") {
      args.user = argv[++i];
      args.passFile = argv[++i];
    } else if (argv[i] === "--scheme") {
      args.scheme = argv[++i] === "dark" ? "dark" : "light";
    } else if (argv[i] === "--set") {
      args.set = argv[++i];
    } else if (!args.base) {
      args.base = argv[i].replace(/\/+$/, "");
    } else if (!args.out) {
      args.out = argv[i];
    }
  }
  if (!args.base || !args.out) {
    throw new Error("usage: screenshots.cjs <base> <out-dir> [--set guest|account]");
  }
  return args;
}

async function settle(page, ms) {
  await page.waitForLoadState("networkidle", { timeout: 15000 }).catch(() => {});
  await page.waitForTimeout(ms || 1500);
}

async function shoot(page, out, name, url, options) {
  const opts = options || {};
  try {
    if (url) {
      await page.goto(url, { waitUntil: "domcontentloaded", timeout: 60000 });
    }
    if (opts.before) {
      await opts.before(page);
    }
    await settle(page, opts.wait);
    const file = path.join(out, prefix + name + ".png");
    await page.screenshot({ path: file, fullPage: opts.fullPage !== false });
    console.log("shot " + prefix + name + " " + page.url().replace(/^https?:\/\/[^/]+/, ""));
  } catch (err) {
    console.log("FAILED " + name + ": " + String(err && err.message).slice(0, 160));
  }
}

/* Waits until the watch page's video has played a little, then pauses
   it so the frame is stable. */
async function playThenPause(page) {
  await page
    .waitForFunction(
      () => {
        const v = document.querySelector("#player-slot video");
        return v && v.readyState >= 2 && v.currentTime > 2;
      },
      null,
      { timeout: 30000 }
    )
    .catch(() => {});
  await page
    .evaluate(() => {
      const v = document.querySelector("#player-slot video");
      if (v) {
        v.pause();
      }
    })
    .catch(() => {});
}

async function guest(browser, base, out) {
  const desktop = await browser.newPage({ viewport: { width: 1280, height: 800 }, colorScheme: scheme });
  await shoot(desktop, out, "01-home", base + "/ui/");
  const searchUrl = base + "/ui/search?q=" + encodeURIComponent(QUERY);
  await shoot(desktop, out, "02-search", searchUrl);
  /* The watch shots use the first video of that search. */
  const video =
    (await desktop
      .evaluate(() => {
        const link = document.querySelector("a[href^='/ui/watch?v=']");
        const match = link && /v=([A-Za-z0-9_-]{11})/.exec(link.getAttribute("href"));
        return match ? match[1] : null;
      })
      .catch(() => null)) || FALLBACK_VIDEO;
  await shoot(desktop, out, "03-search-channels", base + "/ui/search?q=linus+tech+tips&filter=channels");
  await shoot(desktop, out, "04-watch", base + "/ui/watch?v=" + video, {
    before: playThenPause,
    wait: 2500,
  });
  await shoot(desktop, out, "05-watch-viewport", null, { fullPage: false });
  const channel = await desktop
    .evaluate(() => {
      const link = document.querySelector(".watch-uploader a[href^='/ui/channel/'], a[href^='/ui/channel/']");
      return link ? link.getAttribute("href") : null;
    })
    .catch(() => null);
  if (channel) {
    await shoot(desktop, out, "06-channel", base + channel);
  }
  await desktop.goto(base + "/ui/search?q=lofi+playlist&filter=playlists", { waitUntil: "domcontentloaded" }).catch(() => {});
  await settle(desktop, 1000);
  const playlist = await desktop
    .evaluate(() => {
      const link = document.querySelector("a[href^='/ui/playlist/']");
      return link ? link.getAttribute("href") : null;
    })
    .catch(() => null);
  if (playlist) {
    await shoot(desktop, out, "07-playlist", base + playlist);
  }
  await shoot(desktop, out, "08-twitch-live", base + "/ui/tw/lofigirl", { wait: 5000 });
  await shoot(desktop, out, "09-login", base + "/ui/login");

  const phone = await browser.newPage({
    viewport: { width: 390, height: 844 },
    isMobile: true,
    colorScheme: scheme,
  });
  await shoot(phone, out, "20-phone-home", base + "/ui/");
  await shoot(phone, out, "21-phone-search", searchUrl, { fullPage: false });
  await shoot(phone, out, "22-phone-watch", base + "/ui/watch?v=" + video, {
    before: playThenPause,
    wait: 2500,
  });
}

async function account(browser, base, out, user, passFile) {
  const context = await browser.newContext({ viewport: { width: 1280, height: 800 }, colorScheme: scheme });
  const page = await context.newPage();
  let password;
  if (passFile) {
    password = fs.readFileSync(passFile, "utf8").trim();
  } else {
    password = crypto.randomBytes(18).toString("base64url");
    const reg = await page.request.post(base + "/register", {
      data: { username: user, password: password },
    });
    if (!reg.ok()) {
      console.log("FAILED register: HTTP " + reg.status());
      return;
    }
  }
  await page.goto(base + "/ui/login", { waitUntil: "domcontentloaded" });
  await page.fill('input[name="username"]', user);
  await page.fill('input[name="password"]', password);
  await Promise.all([
    page.waitForNavigation({ timeout: 15000 }).catch(() => {}),
    page.click('form[action="/ui/login"] button[type="submit"]'),
  ]);
  const pages = [
    ["30-settings", "/ui/settings"],
    ["31-feed", "/ui/feed"],
    ["32-subscriptions", "/ui/subscriptions"],
    ["33-subscription-import", "/ui/subscriptions/import"],
    ["34-playlists", "/ui/playlists"],
    ["35-history", "/ui/history"],
    ["36-admin", "/ui/admin"],
  ];
  for (const [name, route] of pages) {
    await shoot(page, out, name, base + route);
  }
  /* The light theme through the user's own preference. */
  await page.goto(base + "/ui/settings", { waitUntil: "domcontentloaded" });
  const hasForm = await page
    .evaluate(() => !!document.querySelector('form[action="/ui/settings/preferences"]'))
    .catch(() => false);
  if (hasForm) {
    await page.selectOption('select[name="theme"]', "light").catch(() => {});
    await Promise.all([
      page.waitForNavigation({ timeout: 15000 }).catch(() => {}),
      page.click('form[action="/ui/settings/preferences"] button[type="submit"]'),
    ]);
    await shoot(page, out, "37-settings-light", null);
    await shoot(page, out, "38-subscriptions-light", base + "/ui/subscriptions");
  }
}

async function main() {
  const args = parseArgs(process.argv.slice(2));
  fs.mkdirSync(args.out, { recursive: true });
  scheme = args.scheme;
  prefix = scheme === "dark" ? "dark-" : "";
  const browser = await chromium.launch();
  try {
    if (args.set === "account") {
      await account(browser, args.base, args.out, args.user, args.passFile);
    } else {
      await guest(browser, args.base, args.out);
    }
  } finally {
    await browser.close();
  }
}

main().catch((err) => {
  console.log("FAILED " + String(err && err.message));
  process.exit(1);
});
