/* Persistent mini-player for the watch page (5f-1). A companion island
   to player.js: it listens for the "rp:player-ready" event that player.js
   dispatches (bubbling) on #player-slot — the listener lives on document
   so it is registered once for the whole page and reacts to every player
   built on any slot — or reads slot.rpReady when the player became ready
   before this script ran. It moves the player's shell into the persistent
   mini container that htmx keeps across boosted swaps, and back out of
   it. Plain ES2017, no modules. Security: all DOM is built with
   createElement / textContent / setAttribute; no HTML is ever parsed from
   strings, and nothing here throws. */
(function () {
  "use strict";

  var slot = null;
  var video = null;
  var videoId = null;
  var title = null;
  var mini = false;
  var VIDEO_ID = /^[A-Za-z0-9_-]{11}$/;

  /* The moved mini functions call teardown() (the Close button). Delegate
     to the full player teardown that player.js exposes; it in turn clears
     the mini container via window.rpMiniPlayer.clear(). */
  function teardown() {
    try {
      if (window.rpPlayer && window.rpPlayer.teardown) {
        window.rpPlayer.teardown();
      }
    } catch (err) {
      /* never throw */
    }
  }
  /* Empty and hide the persistent mini-player container (the htmx
     hx-preserve island rendered by the layout). */
  function clearMini(miniEl) {
    while (miniEl.firstChild) {
      miniEl.removeChild(miniEl.firstChild);
    }
    miniEl.hidden = true;
  }

  /* Move the current player's shell (the container holding the <video>)
     into the persistent mini container, which htmx keeps across boosted
     swaps. The synchronous remove + insert in one task keeps the video
     playing; Shaka stays attached because its objects persist. */
  function toMini(miniEl) {
    try {
      if (!miniEl || !video || !videoId || !VIDEO_ID.test(videoId)) {
        return;
      }
      var shell = video.parentNode;
      if (!shell || !shell.parentNode) {
        return;
      }
      shell.parentNode.removeChild(shell);
      clearMini(miniEl);
      miniEl.appendChild(shell);
      var bar = document.createElement("div");
      bar.setAttribute("class", "mini-bar");
      var label = document.createElement("span");
      label.setAttribute("class", "mini-title");
      label.textContent = title && title !== "" ? title : videoId;
      bar.appendChild(label);
      var seconds = Math.floor(isFinite(video.currentTime) ? video.currentTime : 0);
      if (seconds < 0) {
        seconds = 0;
      }
      var expand = document.createElement("a");
      expand.setAttribute("class", "mini-expand");
      expand.setAttribute("href", "/ui/watch?v=" + videoId + "&t=" + seconds);
      expand.textContent = "Expand";
      bar.appendChild(expand);
      var close = document.createElement("button");
      close.setAttribute("class", "mini-close");
      close.setAttribute("type", "button");
      close.textContent = "Close";
      close.addEventListener("click", function () {
        teardown();
      });
      bar.appendChild(close);
      miniEl.appendChild(bar);
      miniEl.hidden = false;
      mini = true;
    } catch (err) {
      /* never throw */
    }
  }

  /* Move the shell from the mini container back into the freshly mounted
     slot of the same video, restoring the full page player. The t
     parameter is ignored: the video already holds its position. */
  function fromMini(slotEl) {
    try {
      if (!slotEl || !video || !videoId || !VIDEO_ID.test(videoId)) {
        return;
      }
      var shell = video.parentNode;
      if (!shell) {
        return;
      }
      if (shell.parentNode) {
        shell.parentNode.removeChild(shell);
      }
      slotEl.appendChild(shell);
      slot = slotEl;
      slotEl.dataset.rpInit = "1";
      var miniEl = document.getElementById("mini-player");
      if (miniEl) {
        clearMini(miniEl);
      }
      mini = false;
    } catch (err) {
      /* never throw */
    }
  }

  /* player.js teardown calls this to empty the container and reset the
     mini flag; it mirrors the mini cleanup that used to live in player.js. */
  function clear() {
    var miniEl = document.getElementById("mini-player");
    if (miniEl) {
      clearMini(miniEl);
    }
    mini = false;
  }
  window.rpMiniPlayer = { clear: clear };

  /* Sync the island's local state from the player.js ready event so the
     moved function bodies can read video / videoId / title unchanged. */
  function ready(detail) {
    if (!detail || !detail.video) {
      return;
    }
    video = detail.video;
    videoId = detail.id || slot.getAttribute("data-video-id");
    var payload = detail.payload;
    if (payload && typeof payload.title === "string" && payload.title !== "") {
      title = payload.title;
    } else {
      title = videoId;
    }
  }

  /* Registered once on document: react to every player built on any slot;
     the target check makes sure the event comes from the player slot. */
  document.addEventListener("rp:player-ready", function (event) {
    var target = event.target;
    if (!target || target.id !== "player-slot") {
      return;
    }
    slot = target;
    ready(event.detail);
  });

  /* When the event already fired before the listener above was attached,
     the detail is kept on the slot, so the island still works. */
  var mounted = document.getElementById("player-slot");
  if (mounted && mounted.rpReady) {
    slot = mounted;
    ready(mounted.rpReady);
  }

  /* Expose the moved functions on the shared player object. player.js runs
     first in the load chain, so window.rpPlayer already exists. */
  if (window.rpPlayer) {
    window.rpPlayer.toMini = toMini;
    window.rpPlayer.fromMini = fromMini;
  }
}());
