/* Watch-history recorder for the web player (5f-4). A companion island to
   player-mini.js: it listens for the "rp:player-ready" event that player.js
   dispatches (bubbling) on #player-slot, or reads slot.rpReady when the
   player became ready before this script ran. It records the playback
   position to /ui/history only when the slot carries both
   data-history-csrf and data-history-url (the logged-in, database-enabled
   watch page). While playing it POSTs form-urlencoded every 30 s, and also
   on pause and ended; on pagehide it uses sendBeacon. It never records a
   zero position, never throws, and never touches the player's localStorage
   resume state. Plain ES2017, no modules. Security: all DOM access is read-
   only and every network call is a fixed same-origin form post; nothing
   here parses HTML or throws. */
(function () {
  "use strict";

  var slot = null;
  var video = null;
  var videoId = null;
  var title = null;
  var csrf = null;
  var url = null;
  var timer = null;
  var VIDEO_ID = /^[A-Za-z0-9_-]{11}$/;
  var INTERVAL_MS = 30 * 1000;

  function number(value) {
    var seconds = Math.floor(isFinite(value) ? value : 0);
    if (seconds < 0) {
      seconds = 0;
    }
    return seconds;
  }

  function positionSeconds() {
    try {
      return number(video ? video.currentTime : 0);
    } catch (err) {
      return 0;
    }
  }

  function durationSeconds() {
    try {
      return number(video ? video.duration : 0);
    } catch (err) {
      return 0;
    }
  }

  /* Build the form-urlencoded body the /ui/history handler expects. The
     title is optional; the server truncates it regardless. */
  function body() {
    var text =
      "video_id=" + encodeURIComponent(videoId) +
      "&position=" + positionSeconds() +
      "&csrf=" + encodeURIComponent(csrf);
    var duration = durationSeconds();
    if (duration > 0) {
      text += "&duration=" + duration;
    }
    if (title && title !== "") {
      text += "&title=" + encodeURIComponent(title);
    }
    return text;
  }

  function armed() {
    return (
      slot &&
      video &&
      videoId &&
      csrf &&
      url &&
      VIDEO_ID.test(videoId)
    );
  }

  /* A silent fetch POST; a failed or rejected post must never surface. */
  function send() {
    try {
      if (!armed()) {
        return;
      }
      if (positionSeconds() <= 0) {
        return;
      }
      if (typeof fetch !== "function") {
        return;
      }
      fetch(url, {
        method: "POST",
        headers: { "Content-Type": "application/x-www-form-urlencoded" },
        body: body(),
        credentials: "same-origin"
      }).catch(function () {
        /* silent */
      });
    } catch (err) {
      /* never throw */
    }
  }

  /* The pagehide fallback: a same-origin sendBeacon so a leaving tab still
     records its last position. */
  function beacon() {
    try {
      if (!armed()) {
        return;
      }
      if (positionSeconds() <= 0) {
        return;
      }
      if (typeof navigator.sendBeacon !== "function") {
        return;
      }
      var blob = new Blob([body()], {
        type: "application/x-www-form-urlencoded"
      });
      navigator.sendBeacon(url, blob);
    } catch (err) {
      /* never throw */
    }
  }

  /* (Re)attach to a player's <video>: restart the periodic timer and the
     pause / ended listeners. The <video> node persists when the shell is
     moved to the mini-player, so the listeners stay attached. */
  function attach(videoEl) {
    try {
      /* The playlist toggle off: the server also drops the history
         attributes, this is a second guard so no timer or listener is
         even attached. */
      if (slot && slot.getAttribute("data-no-history") === "1") {
        return;
      }
      if (timer) {
        clearInterval(timer);
        timer = null;
      }
      video = videoEl;
      timer = setInterval(function () {
        try {
          if (video && !video.paused && !video.ended) {
            send();
          }
        } catch (err) {
          /* never throw */
        }
      }, INTERVAL_MS);
      videoEl.addEventListener("pause", send);
      videoEl.addEventListener("ended", send);
    } catch (err) {
      /* never throw */
    }
  }

  /* Sync from the player.js ready event. */
  function ready(detail) {
    try {
      if (!detail || !detail.video) {
        return;
      }
      videoId = detail.id || slot.getAttribute("data-video-id");
      var payload = detail.payload;
      if (payload && typeof payload.title === "string" && payload.title !== "") {
        title = payload.title;
      } else {
        title = videoId;
      }
      attach(detail.video);
    } catch (err) {
      /* never throw */
    }
  }

  document.addEventListener("rp:player-ready", function (event) {
    var target = event.target;
    if (!target || target.id !== "player-slot") {
      return;
    }
    slot = target;
    csrf = target.getAttribute("data-history-csrf");
    url = target.getAttribute("data-history-url");
    ready(event.detail);
  });

  /* When the event already fired before the listener above was attached,
     the detail is kept on the slot, so the island still works. */
  var mounted = document.getElementById("player-slot");
  if (mounted && mounted.rpReady) {
    slot = mounted;
    csrf = mounted.getAttribute("data-history-csrf");
    url = mounted.getAttribute("data-history-url");
    ready(mounted.rpReady);
  }

  window.addEventListener("pagehide", beacon);
}());
