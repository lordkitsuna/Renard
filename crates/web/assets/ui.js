(function () {
  "use strict";

  var loaded = {};
  var pending = {};

  function validSrc(url) {
    if (typeof url !== "string" || url === "") {
      return false;
    }
    if (url.indexOf("/ui/static/") !== 0) {
      return false;
    }
    if (url.indexOf("//") > 0) {
      return false;
    }
    return true;
  }

  function chainLoad(chain, url) {
    return chain.then(function () {
      return loadScript(url);
    });
  }

  function loadScript(url) {
    if (loaded[url]) {
      return Promise.resolve();
    }
    if (pending[url]) {
      return pending[url];
    }
    var promise = new Promise(function (resolve, reject) {
      var tag = document.createElement("script");
      tag.src = url;
      tag.async = false;
      tag.addEventListener("load", function () {
        loaded[url] = true;
        delete pending[url];
        resolve();
      });
      tag.addEventListener("error", function () {
        delete pending[url];
        reject(new Error("failed to load " + url));
      });
      document.head.appendChild(tag);
    });
    pending[url] = promise;
    return promise;
  }

  /* The video id in the v= parameter of a /ui/watch path, or null. */
  function watchVideoId(path) {
    if (typeof path !== "string" || path.indexOf("/ui/watch") !== 0) {
      return null;
    }
    var query = path.indexOf("?");
    if (query < 0) {
      return null;
    }
    var params = path.slice(query + 1).split("&");
    for (var i = 0; i < params.length; i++) {
      var pair = params[i].split("=");
      if (pair[0] === "v") {
        return pair.slice(1).join("=");
      }
    }
    return null;
  }

  /* True when the boosted request is for the watch page of the video
     the current player is playing. */
  function toSameWatchPage(event) {
    try {
      var player = window.rpPlayer;
      var current =
        player && typeof player.videoId === "function" ? player.videoId() : null;
      if (!current) {
        return false;
      }
      var requestConfig =
        event && event.detail && event.detail.requestConfig
          ? event.detail.requestConfig
          : null;
      return watchVideoId(requestConfig && requestConfig.path) === current;
    } catch (error) {
      return false;
    }
  }

  /* Page islands (chat.js, player-extras.js) are named by
     `data-island-src` markers: htmx strips <script> tags from boosted
     swaps, so a plain tag would only ever run on a full page load. A
     loaded island re-mounts on the new markup (chat.js listens for the
     swap itself; player-extras.js is asked to). Never throws. */
  function islands() {
    try {
      var marks = document.querySelectorAll("[data-island-src]");
      for (var i = 0; i < marks.length; i++) {
        var url = marks[i].getAttribute("data-island-src");
        if (!validSrc(url)) {
          continue;
        }
        if (loaded[url]) {
          if (window.rpPlayerExtras && marks[i].closest("[data-player-extras]")) {
            window.rpPlayerExtras.mount();
          }
          continue;
        }
        loadScript(url).catch(function () { /* the island stays off */ });
      }
    } catch (error) {
      // Never throw.
    }
  }

  function boot() {
    try {
      var slot = document.getElementById("player-slot");
      if (!slot) {
        return;
      }
      if (slot.dataset.rpInit === "1") {
        return;
      }
      var player = window.rpPlayer;
      var inMini =
        player &&
        typeof player.fromMini === "function" &&
        typeof player.videoId === "function";
      if (inMini) {
        var current = player.videoId();
        var target = slot.getAttribute("data-video-id");
        if (current && current === target) {
          player.fromMini(slot);
          return;
        }
        player.teardown();
      }
      var urls = [
        slot.getAttribute("data-shaka-src"),
        slot.getAttribute("data-player-src"),
        slot.getAttribute("data-player-sb-src"),
        slot.getAttribute("data-player-mini-src"),
        slot.getAttribute("data-player-history-src")
      ];
      var chain = Promise.resolve();
      for (var i = 0; i < urls.length; i++) {
        var url = urls[i];
        if (url && validSrc(url)) {
          chain = chainLoad(chain, url);
        }
      }
      chain
        .then(function () {
          var player = window.rpPlayer;
          if (player && typeof player.init === "function") {
            player.init(slot);
          }
        })
        .catch(function () {
          // A failed asset load must never throw.
        });
    } catch (error) {
      // Never throw.
    }
  }

  /* Only a boosted swap (a page navigation) replaces the page around the
     player; in-page fragment swaps (comments, the transcript, the save
     form) leave the player where it is. */
  function beforeSwap(event) {
    try {
      if (!event || !event.detail || !event.detail.boosted) {
        return;
      }
      /* fix-error-pages: htmx drops 4xx/5xx answers, so a click whose
         page failed (a 404 or 502 watch page) seemed to do nothing. A
         page navigation shows the server's HTML error page instead. */
      var xhr = event.detail.xhr;
      var type = xhr && typeof xhr.getResponseHeader === "function"
        ? xhr.getResponseHeader("Content-Type") || ""
        : "";
      if (event.detail.isError && type.indexOf("text/html") === 0) {
        event.detail.shouldSwap = true;
        event.detail.isError = false;
      }
      if (!event.detail.shouldSwap) {
        return;
      }
      var player = window.rpPlayer;
      if (!player || typeof player.teardown !== "function") {
        return;
      }
      var video =
        typeof player.currentVideo === "function" ? player.currentVideo() : null;
      var miniEl = document.getElementById("mini-player");
      if (
        video &&
        miniEl &&
        video.currentTime > 0 &&
        !video.ended &&
        !toSameWatchPage(event)
      ) {
        player.toMini(miniEl);
      } else {
        player.teardown();
      }
    } catch (error) {
      // Never throw.
    }
  }

  /* Hover prefetch (prefetch-1): when the pointer rests on a watch link
     (120 ms) or a watch link gets keyboard focus, ask the server to warm
     that video's metadata (GET /ui/prefetch, 204, no body), so the click
     usually finds it cached. Once per video, at most 8 per page, never in
     data-saver mode. */
  var PREFETCH_DELAY_MS = 120;
  var PREFETCH_LIMIT = 8;
  var WATCH_LINK = /^\/ui\/watch\?v=([A-Za-z0-9_-]{11})(?:&|$)/;
  var prefetched = {};
  var prefetchCount = 0;
  var hoverTimer = 0;
  var hoverId = null;
  function saveData() {
    try {
      return !!(navigator.connection && navigator.connection.saveData);
    } catch (error) {
      return false;
    }
  }
  function watchId(target) {
    var link = target && typeof target.closest === "function"
      ? target.closest("a[href^='/ui/watch?v=']")
      : null;
    var match = link ? WATCH_LINK.exec(link.getAttribute("href") || "") : null;
    return match ? match[1] : null;
  }
  function prefetch(id) {
    if (!id || prefetched[id] || prefetchCount >= PREFETCH_LIMIT || saveData()) {
      return;
    }
    prefetched[id] = true;
    prefetchCount += 1;
    try {
      fetch("/ui/prefetch?v=" + id, { credentials: "same-origin", priority: "low" })
        .catch(function () { /* a prefetch never matters */ });
    } catch (error) {
      // Never throw.
    }
  }
  document.addEventListener("mouseover", function (event) {
    var id = watchId(event.target);
    if (id === hoverId) {
      return;
    }
    window.clearTimeout(hoverTimer);
    hoverId = id;
    if (id) {
      hoverTimer = window.setTimeout(function () {
        prefetch(id);
      }, PREFETCH_DELAY_MS);
    }
  });
  document.addEventListener("focusin", function (event) {
    prefetch(watchId(event.target));
  });

  document.addEventListener("htmx:afterSettle", function () {
    prefetchCount = 0; // a new page gets its own allowance
  });
  document.addEventListener("htmx:afterSettle", boot);
  document.addEventListener("htmx:afterSettle", islands);
  document.addEventListener("htmx:beforeSwap", beforeSwap);

  /* Back/forward restores the page without htmx:beforeSwap, so a player
     whose page the restore took away was never torn down: its detached
     <video> (paused by the browser) kept its Shaka player and streaming
     session. A player in the preserved mini-player stays.
     back-restore-1: the restore swaps the page in without
     htmx:afterSettle either, so the restored watch page then boots its
     player and islands here. A restored slot that still carries
     data-rp-init (a snapshot taken while a player ran in it) holds no
     live player, so the flag is dropped first. */
  function restored() {
    try {
      const player = window.rpPlayer;
      const video =
        player && typeof player.currentVideo === "function" ? player.currentVideo() : null;
      if (video && !video.isConnected && typeof player.teardown === "function") {
        player.teardown();
      }
      const slot = document.getElementById("player-slot");
      const live = player && typeof player.currentVideo === "function"
        ? player.currentVideo()
        : null;
      if (slot && slot.dataset.rpInit === "1" && !(live && slot.contains(live))) {
        delete slot.dataset.rpInit;
      }
    } catch (error) {
      // Never throw.
    }
    prefetchCount = 0;
    boot();
    islands();
    showQueueCurrent();
  }
  document.addEventListener("htmx:historyRestore", restored);
  /* A page the browser brings back from its back/forward cache kept its
     scripts' state; boot() and islands() are no-ops for what still runs. */
  window.addEventListener("pageshow", function (event) {
    if (event && event.persisted) {
      boot();
      islands();
    }
  });

  /* ux-3: the playlist queue beside the player opens at the current
     entry (the list is positioned, so offsetTop is relative to it). */
  function showQueueCurrent() {
    try {
      var current = document.querySelector(".queue-list .queue-current");
      var list = current ? current.parentElement : null;
      if (list) {
        list.scrollTop = Math.max(0, current.offsetTop - list.clientHeight / 3);
      }
    } catch (error) {
      // Never throw.
    }
  }
  document.addEventListener("htmx:afterSettle", showQueueCurrent);

  if (document.readyState === "loading") {
    document.addEventListener("DOMContentLoaded", boot);
    document.addEventListener("DOMContentLoaded", islands);
    document.addEventListener("DOMContentLoaded", showQueueCurrent);
  } else {
    boot();
    islands();
    showQueueCurrent();
  }
}());
