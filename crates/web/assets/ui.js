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

  function boot() {
    try {
      var slot = document.getElementById("player-slot");
      if (!slot) {
        return;
      }
      if (slot.dataset.rpInit === "1") {
        return;
      }
      var urls = [
        slot.getAttribute("data-shaka-src"),
        slot.getAttribute("data-player-src"),
        slot.getAttribute("data-player-sb-src")
      ];
      var chain = Promise.resolve();
      for (var i = 0; i < urls.length; i++) {
        var url = urls[i];
        if (url && validSrc(url)) {
          chain = chain.then(function () {
            return loadScript(url);
          });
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

  function teardownPlayer() {
    try {
      var player = window.rpPlayer;
      if (player && typeof player.teardown === "function") {
        player.teardown();
      }
    } catch (error) {
      // Never throw.
    }
  }

  document.addEventListener("htmx:afterSettle", boot);
  document.addEventListener("htmx:beforeSwap", teardownPlayer);

  if (document.readyState === "loading") {
    document.addEventListener("DOMContentLoaded", boot);
  } else {
    boot();
  }
}());
