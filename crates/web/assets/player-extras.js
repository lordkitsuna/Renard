/* Player extras (player-extras-1): a sleep timer and an audio-only mode
   for the watch page's player.

   Mounts on `[data-player-extras]` (server-rendered under the player) and
   acts on the current `<video>` through window.rpPlayer:
   - Sleep timer: pauses playback after the chosen number of minutes; the
     status line says when. Choosing "Off" (or leaving the page) cancels.
   - Audio only: hides the picture and, under Shaka, caps the video track
     at the lowest height so little more than the audio is fetched. The
     choice is remembered in localStorage (`rp:audioOnly`).
   - Normalize volume: on loud videos (the row carries YouTube's
     `data-loudness-db`), turns the audio down by 10^(-dB/20) through a
     Web Audio gain node, like YouTube does. Only on the Shaka (MSE)
     player, whose media is same-origin; the Web Audio graph is only
     built after a user gesture, so a suspended context never silences
     autoplay. Remembered as `rp:normalize`.
   - Storyboard: while the video seeks (dragging the scrubber), a preview
     frame of the target time is shown over the picture, cut from the
     payload's `previewFrames` sprite sheets (proxied URLs only).
   The script may be evaluated again on a boosted swap; it guards itself
   and re-mounts on the new markup. Never throws. */
(function () {
  "use strict";
  if (window.rpPlayerExtras) {
    window.rpPlayerExtras.mount();
    return;
  }

  var AUDIO_KEY = "rp:audioOnly";
  var MINUTE_MS = 60000;
  var sleepTimer = 0;
  var sleepCheck = 0;

  function readAudioOnly() {
    try {
      return window.localStorage.getItem(AUDIO_KEY) === "1";
    } catch (err) {
      return false;
    }
  }
  function writeAudioOnly(on) {
    try {
      if (on) {
        window.localStorage.setItem(AUDIO_KEY, "1");
      } else {
        window.localStorage.removeItem(AUDIO_KEY);
      }
    } catch (err) { /* storage unavailable: the choice lasts this page */
    }
  }

  function currentVideo() {
    var api = window.rpPlayer;
    if (api && typeof api.currentVideo === "function") {
      try {
        return api.currentVideo();
      } catch (err) {
        return null;
      }
    }
    return null;
  }
  function currentShaka() {
    var api = window.rpPlayer;
    if (api && typeof api.currentShaka === "function") {
      try {
        return api.currentShaka();
      } catch (err) {
        return null;
      }
    }
    return null;
  }

  function two(n) {
    return n < 10 ? "0" + n : String(n);
  }

  function cancelSleep(status) {
    if (sleepTimer) {
      window.clearTimeout(sleepTimer);
      sleepTimer = 0;
    }
    if (status) {
      status.textContent = "";
    }
  }

  function startSleep(minutes, status) {
    cancelSleep(status);
    if (!(minutes > 0)) {
      return;
    }
    var until = new Date(Date.now() + minutes * MINUTE_MS);
    sleepTimer = window.setTimeout(function () {
      sleepTimer = 0;
      var video = currentVideo();
      if (video && !video.paused) {
        video.pause();
      }
      if (status) {
        status.textContent = "Paused by the sleep timer.";
      }
      var select = document.querySelector("[data-player-extras] [data-sleep]");
      if (select) {
        select.value = "0";
      }
    }, minutes * MINUTE_MS);
    if (status) {
      status.textContent = "Pausing at " + two(until.getHours()) + ":" + two(until.getMinutes()) + ".";
    }
  }

  /* Audio only: the slot class hides the picture (CSS); Shaka is capped
     at its lowest video height. Applied again whenever a player appears. */
  function applyAudioOnly(on) {
    var slot = document.getElementById("player-slot");
    if (slot) {
      if (on) {
        slot.classList.add("audio-only");
      } else {
        slot.classList.remove("audio-only");
      }
    }
    var player = currentShaka();
    if (player && typeof player.configure === "function") {
      try {
        player.configure({ restrictions: { maxHeight: on ? 144 : Infinity } });
      } catch (err) { /* the cap stays as it was */
      }
    }
  }

  function mount() {
    try {
      var slotNow = document.getElementById("player-slot");
      if (slotNow && slotNow.rpReady) {
        attachBoard(slotNow.rpReady);
      }
      var box = document.querySelector("[data-player-extras]");
      if (!box || box.getAttribute("data-mounted") === "1") {
        return;
      }
      box.setAttribute("data-mounted", "1");
      box.hidden = false;
      var select = box.querySelector("[data-sleep]");
      var status = box.querySelector("[data-sleep-status]");
      var audio = box.querySelector("[data-audio-only]");
      cancelSleep(status);
      if (select) {
        select.value = "0";
        select.addEventListener("change", function () {
          startSleep(parseInt(select.value, 10), status);
        });
      }
      var normalize = box.querySelector("[data-normalize]");
      if (normalize) {
        var wanted = readNormalize();
        normalize.setAttribute("aria-pressed", wanted ? "true" : "false");
        normalize.addEventListener("click", function () {
          gestureSeen = true;
          var next = normalize.getAttribute("aria-pressed") !== "true";
          normalize.setAttribute("aria-pressed", next ? "true" : "false");
          try {
            if (next) {
              window.localStorage.setItem(NORMALIZE_KEY, "1");
            } else {
              window.localStorage.removeItem(NORMALIZE_KEY);
            }
          } catch (err) { /* the choice lasts this page */
          }
          applyNormalize(next);
        });
        if (wanted) {
          applyNormalize(true);
        }
      } else if (gainNode) {
        /* A quiet video in the same element: full volume. */
        gainNode.gain.value = 1;
      }
      if (audio) {
        var on = readAudioOnly();
        audio.setAttribute("aria-pressed", on ? "true" : "false");
        applyAudioOnly(on);
        audio.addEventListener("click", function () {
          var next = audio.getAttribute("aria-pressed") !== "true";
          audio.setAttribute("aria-pressed", next ? "true" : "false");
          writeAudioOnly(next);
          applyAudioOnly(next);
        });
        /* The player mounts after this script: apply the cap once it
           exists (bounded polling, then stop). */
        var tries = 0;
        if (sleepCheck) {
          window.clearInterval(sleepCheck);
        }
        sleepCheck = window.setInterval(function () {
          tries += 1;
          if (currentShaka() || tries > 60) {
            window.clearInterval(sleepCheck);
            sleepCheck = 0;
            applyAudioOnly(audio.getAttribute("aria-pressed") === "true");
          }
        }, 500);
      }
    } catch (err) { /* never throw */
    }
  }

  /* ---- volume normalisation ---- */
  var NORMALIZE_KEY = "rp:normalize";
  var audioCtx = null;
  var gainNode = null;
  var graphVideo = null;
  var gestureSeen = false;

  function loudnessFactor() {
    var box = document.querySelector("[data-player-extras]");
    var db = box ? parseFloat(box.getAttribute("data-loudness-db")) : NaN;
    return isFinite(db) && db > 0 ? Math.pow(10, -db / 20) : 1;
  }

  /* Routes the current Shaka video through a gain node (once per video
     element). Needs a user gesture first: a context made before one
     starts suspended and would silence the video. */
  function ensureGraph() {
    var video = currentVideo();
    if (!video || !currentShaka() || !gestureSeen) {
      return false;
    }
    if (graphVideo === video && gainNode) {
      return true;
    }
    var Context = window.AudioContext || window.webkitAudioContext;
    if (!Context) {
      return false;
    }
    try {
      if (!audioCtx) {
        audioCtx = new Context();
      }
      if (audioCtx.state === "suspended" && typeof audioCtx.resume === "function") {
        audioCtx.resume().catch(function () { /* stays suspended */ });
      }
      var source = audioCtx.createMediaElementSource(video);
      gainNode = audioCtx.createGain();
      source.connect(gainNode);
      gainNode.connect(audioCtx.destination);
      graphVideo = video;
      return true;
    } catch (err) {
      return false;
    }
  }

  function applyNormalize(on) {
    if (!on && !gainNode) {
      return;
    }
    if (ensureGraph()) {
      gainNode.gain.value = on ? loudnessFactor() : 1;
    }
  }

  function readNormalize() {
    try {
      return window.localStorage.getItem(NORMALIZE_KEY) === "1";
    } catch (err) {
      return false;
    }
  }

  function onGesture() {
    gestureSeen = true;
    var button = document.querySelector("[data-player-extras] [data-normalize]");
    if (button && button.getAttribute("aria-pressed") === "true") {
      applyNormalize(true);
    }
  }
  document.addEventListener("pointerdown", onGesture, true);
  document.addEventListener("keydown", onGesture, true);

  /* ---- storyboard preview while seeking ---- */
  var PREVIEW_MAX_WIDTH = 200;
  var board = null;

  function safeSheet(url) {
    return typeof url === "string" &&
      (/^\/[^/]/.test(url) || /^https?:\/\//.test(url)) &&
      url.indexOf("\"") === -1 && url.indexOf(")") === -1 && url.indexOf("\\") === -1;
  }

  /* The frame set to preview with: the widest one up to
     PREVIEW_MAX_WIDTH, with sane numbers and safe sheet URLs. */
  function pickFrames(sets) {
    if (!Array.isArray(sets)) {
      return null;
    }
    var best = null;
    for (var i = 0; i < sets.length; i++) {
      var set = sets[i];
      if (!set || !Array.isArray(set.urls) || !set.urls.length) {
        continue;
      }
      var ok = set.frameWidth > 0 && set.frameHeight > 0 && set.durationPerFrame > 0 &&
        set.framesPerPageX > 0 && set.framesPerPageY > 0 && set.totalCount > 0 &&
        set.urls.every(safeSheet);
      if (!ok || set.frameWidth > PREVIEW_MAX_WIDTH) {
        continue;
      }
      if (!best || set.frameWidth > best.frameWidth) {
        best = set;
      }
    }
    return best;
  }

  function timeLabel(seconds) {
    var s = Math.max(0, Math.floor(seconds));
    var h = Math.floor(s / 3600);
    var m = Math.floor((s % 3600) / 60);
    var rest = two(s % 60);
    return h > 0 ? h + ":" + two(m) + ":" + rest : m + ":" + rest;
  }

  function showFrame(seconds) {
    if (!board) {
      return;
    }
    var set = board.set;
    var perPage = set.framesPerPageX * set.framesPerPageY;
    var index = Math.min(set.totalCount - 1, Math.floor((seconds * 1000) / set.durationPerFrame));
    var page = Math.min(set.urls.length - 1, Math.floor(index / perPage));
    var within = index % perPage;
    var col = within % set.framesPerPageX;
    var row = Math.floor(within / set.framesPerPageX);
    var el = board.el;
    el.style.width = set.frameWidth + "px";
    el.style.height = set.frameHeight + "px";
    el.style.backgroundImage = "url(\"" + set.urls[page] + "\")";
    el.style.backgroundSize = set.framesPerPageX * set.frameWidth + "px " +
      set.framesPerPageY * set.frameHeight + "px";
    el.style.backgroundPosition = -col * set.frameWidth + "px " + -row * set.frameHeight + "px";
    board.label.textContent = timeLabel(seconds);
    board.box.hidden = false;
    if (board.hide) {
      window.clearTimeout(board.hide);
      board.hide = 0;
    }
  }

  function attachBoard(detail) {
    try {
      if (!detail || !detail.video || !detail.payload) {
        return;
      }
      if (board && board.video === detail.video) {
        return;
      }
      var set = pickFrames(detail.payload.previewFrames);
      var shell = detail.video.parentNode;
      if (!set || !shell) {
        return;
      }
      var box = document.createElement("div");
      box.className = "player-storyboard";
      box.hidden = true;
      var el = document.createElement("div");
      el.className = "player-storyboard-frame";
      var label = document.createElement("span");
      label.className = "player-storyboard-time";
      box.appendChild(el);
      box.appendChild(label);
      shell.appendChild(box);
      board = { video: detail.video, set: set, box: box, el: el, label: label, hide: 0 };
      var video = detail.video;
      video.addEventListener("seeking", function () {
        if (board && board.video === video) {
          showFrame(video.currentTime);
        }
      });
      video.addEventListener("seeked", function () {
        if (board && board.video === video && !board.hide) {
          board.hide = window.setTimeout(function () {
            if (board) {
              board.box.hidden = true;
              board.hide = 0;
            }
          }, 700);
        }
      });
    } catch (err) { /* no storyboard */
    }
  }

  document.addEventListener("rp:player-ready", function (event) {
    attachBoard(event.detail);
  });
  var readySlot = document.getElementById("player-slot");
  if (readySlot && readySlot.rpReady) {
    attachBoard(readySlot.rpReady);
  }

  window.rpPlayerExtras = {
    mount: mount,
    /* For checks: the gain in force (1 without normalisation). */
    gain: function () {
      return gainNode ? gainNode.gain.value : 1;
    }
  };
  mount();
}());
