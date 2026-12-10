/* Page timing benchmark of the web UI (not a check).
 *
 *   node perf.cjs <base> [--runs N] [--query "crelly mold"] [--pages a,b]
 *
 * --pages limits the run to some of: home, login, search, watch, channel,
 * playlist, hover (default: all). "hover" opens the search page, rests the
 * pointer on the first video card for 1.5 s (the hover prefetch), then
 * opens that video: its "cold" run shows what the prefetch saves.
 *
 * For each page: one cold run (the server's metadata cache cold, a fresh
 * browser), then N warm runs (server cache warm, still a fresh browser
 * context each time, like a new visitor). Each run records, in ms from
 * the start of navigation:
 *   ttfb   first byte of the HTML (server + network)
 *   fcp    first contentful paint
 *   lcp    largest contentful paint (until load + 3 s)
 *   dcl    DOMContentLoaded end
 *   load   load event end
 *   tti    approximate time to interactive: the end of the last long task
 *          (>50 ms) after FCP, or DCL when there is none (later of the two)
 *   tbt    total blocking time (sum of long-task time beyond 50 ms)
 *   play   watch pages: the video's first advancing frame
 * plus the transferred KiB and request count. Prints one JSON line per
 * run and a summary table (cold, warm median). */
"use strict";

const { chromium } = require("playwright");

function parseArgs(argv) {
  const args = { base: null, runs: 3, query: "crelly mold", pages: null };
  for (let i = 0; i < argv.length; i++) {
    if (argv[i] === "--runs") {
      args.runs = parseInt(argv[++i], 10) || 3;
    } else if (argv[i] === "--pages") {
      args.pages = argv[++i].split(",");
    } else if (argv[i] === "--query") {
      args.query = argv[++i];
    } else if (!args.base) {
      args.base = argv[i].replace(/\/+$/, "");
    }
  }
  if (!args.base) {
    throw new Error("usage: perf.cjs <base> [--runs N] [--query q]");
  }
  return args;
}

/* Collects paint, LCP and long tasks from the first byte on. */
function observerScript() {
  window.__perf = { lcp: 0, longTasks: [], playAt: null };
  try {
    new PerformanceObserver((list) => {
      for (const entry of list.getEntries()) {
        window.__perf.lcp = Math.max(window.__perf.lcp, entry.startTime);
      }
    }).observe({ type: "largest-contentful-paint", buffered: true });
  } catch (err) { /* unsupported */ }
  try {
    new PerformanceObserver((list) => {
      for (const entry of list.getEntries()) {
        window.__perf.longTasks.push([entry.startTime, entry.duration]);
      }
    }).observe({ type: "longtask", buffered: true });
  } catch (err) { /* unsupported */ }
  /* The first frame that advances: "timeupdate" with currentTime > 0. */
  document.addEventListener(
    "timeupdate",
    (event) => {
      const video = event.target;
      if (window.__perf.playAt === null && video && video.currentTime > 0) {
        window.__perf.playAt = performance.now();
      }
    },
    true
  );
}

async function measure(browser, url, isWatch, hoverFrom) {
  const context = await browser.newContext({ viewport: { width: 1280, height: 800 } });
  await context.addInitScript(observerScript);
  const page = await context.newPage();
  if (hoverFrom) {
    await page.goto(hoverFrom, { waitUntil: "load", timeout: 60000 }).catch(() => {});
    await page.hover("a[href^='/ui/watch?v=']", { timeout: 5000 }).catch(() => {});
    await page.waitForTimeout(1500);
  }
  const started = Date.now();
  let error = null;
  try {
    await page.goto(url, { waitUntil: "load", timeout: 60000 });
    if (isWatch) {
      await page
        .waitForFunction(() => window.__perf && window.__perf.playAt !== null, null, {
          timeout: 30000,
        })
        .catch(() => {});
    }
    await page.waitForTimeout(3000); // let LCP and late long tasks land
  } catch (err) {
    error = String(err && err.message).slice(0, 120);
  }
  const result = await page
    .evaluate(() => {
      const nav = performance.getEntriesByType("navigation")[0] || {};
      const fcpEntry = performance.getEntriesByName("first-contentful-paint")[0];
      const fcp = fcpEntry ? fcpEntry.startTime : null;
      const perf = window.__perf || { lcp: 0, longTasks: [], playAt: null };
      let tbt = 0;
      let lastLongEnd = 0;
      for (const [start, duration] of perf.longTasks) {
        if (fcp !== null && start >= fcp) {
          tbt += Math.max(0, duration - 50);
          lastLongEnd = Math.max(lastLongEnd, start + duration);
        }
      }
      const dcl = nav.domContentLoadedEventEnd || null;
      const resources = performance.getEntriesByType("resource");
      let bytes = nav.transferSize || 0;
      for (const entry of resources) {
        bytes += entry.transferSize || 0;
      }
      return {
        ttfb: nav.responseStart || null,
        fcp: fcp,
        lcp: perf.lcp || null,
        dcl: dcl,
        load: nav.loadEventEnd || null,
        tti: dcl === null ? null : Math.max(dcl, lastLongEnd),
        tbt: tbt,
        play: perf.playAt,
        kib: Math.round(bytes / 1024),
        requests: resources.length + 1,
      };
    })
    .catch(() => null);
  await context.close();
  return { error: error, wall: Date.now() - started, metrics: result };
}

function median(values) {
  const sorted = values.filter((value) => typeof value === "number").sort((a, b) => a - b);
  if (!sorted.length) {
    return null;
  }
  const middle = Math.floor(sorted.length / 2);
  return sorted.length % 2 ? sorted[middle] : (sorted[middle - 1] + sorted[middle]) / 2;
}

function fmt(value) {
  return typeof value === "number" ? String(Math.round(value)) : "-";
}

async function firstHref(browser, url, prefix) {
  const page = await browser.newPage();
  try {
    await page.goto(url, { waitUntil: "domcontentloaded", timeout: 60000 });
    return await page.evaluate((wanted) => {
      const link = document.querySelector("a[href^='" + wanted + "']");
      return link ? link.getAttribute("href") : null;
    }, prefix);
  } catch (err) {
    return null;
  } finally {
    await page.close();
  }
}

async function main() {
  const args = parseArgs(process.argv.slice(2));
  const browser = await chromium.launch();
  const search = "/ui/search?q=" + encodeURIComponent(args.query);
  /* Discovery requests warm nothing that is measured: they use other
     queries' pages, except the search itself, which the search page's
     cold run then no longer sees cold. So discover after measuring search
     cold. */
  const pages = [
    { name: "home", path: "/ui/" },
    { name: "login", path: "/ui/login" },
    { name: "search", path: search },
  ];
  const results = {};
  const wanted = (name) => !args.pages || args.pages.indexOf(name) !== -1;
  async function bench(entry, isWatch) {
    if (!wanted(entry.name)) {
      return;
    }
    const runs = [];
    for (let i = 0; i <= args.runs; i++) {
      const run = await measure(browser, args.base + entry.path, isWatch, entry.hoverFrom);
      run.kind = i === 0 ? "cold" : "warm";
      console.log(JSON.stringify({ page: entry.name, kind: run.kind, error: run.error, ...run.metrics }));
      runs.push(run);
    }
    results[entry.name] = runs;
  }
  for (const entry of pages) {
    await bench(entry, false);
  }
  if (wanted("hover")) {
    /* A fresh server: discover the first card's video without warming
       it (the search page only lists it). */
    const first = await firstHref(browser, args.base + search, "/ui/watch?v=");
    if (first) {
      await bench({ name: "hover", path: first, hoverFrom: args.base + search }, true);
    }
  }
  const needWatch = wanted("watch") || wanted("channel");
  const watch = needWatch ? await firstHref(browser, args.base + search, "/ui/watch?v=") : null;
  if (watch) {
    await bench({ name: "watch", path: watch }, true);
    const channel = wanted("channel")
      ? await firstHref(browser, args.base + watch, "/ui/channel/")
      : null;
    if (channel) {
      await bench({ name: "channel", path: channel }, false);
    }
  }
  const playlist = !wanted("playlist") ? null : await firstHref(
    browser,
    args.base + "/ui/search?q=" + encodeURIComponent(args.query + " playlist") + "&filter=playlists",
    "/ui/playlist/"
  );
  if (playlist) {
    await bench({ name: "playlist", path: playlist }, false);
  }
  await browser.close();

  const columns = ["ttfb", "fcp", "lcp", "dcl", "tti", "tbt", "load", "play", "kib", "requests"];
  console.log("");
  console.log(["page".padEnd(9), "run".padEnd(5)].concat(columns.map((c) => c.padStart(8))).join(" "));
  for (const [name, runs] of Object.entries(results)) {
    const cold = runs[0].metrics || {};
    const warm = runs.slice(1).map((run) => run.metrics || {});
    const warmMedian = {};
    for (const column of columns) {
      warmMedian[column] = median(warm.map((metrics) => metrics[column]));
    }
    for (const [label, metrics] of [["cold", cold], ["warm", warmMedian]]) {
      console.log(
        [name.padEnd(9), label.padEnd(5)].concat(columns.map((c) => fmt(metrics[c]).padStart(8))).join(" ")
      );
    }
  }
}

main().catch((err) => {
  console.log("FAILED " + String(err && err.message));
  process.exit(1);
});
