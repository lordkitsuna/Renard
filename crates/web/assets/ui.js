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

  document.addEventListener("htmx:afterSettle", boot);
  document.addEventListener("htmx:beforeSwap", beforeSwap);

  if (document.readyState === "loading") {
    document.addEventListener("DOMContentLoaded", boot);
  } else {
    boot();
  }
}());
