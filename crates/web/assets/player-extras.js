/* Player extras (player-extras-1): a sleep timer and an audio-only mode
   for the watch page's player.

   Mounts on `[data-player-extras]` (server-rendered under the player) and
   acts on the current `<video>` through window.rpPlayer:
   - Sleep timer: pauses playback after the chosen number of minutes; the
     status line says when. Choosing "Off" (or leaving the page) cancels.
   - Audio only: hides the picture and, under Shaka, caps the video track
     at the lowest height so little more than the audio is fetched. The
     choice is remembered in localStorage (`rp:audioOnly`).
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

  window.rpPlayerExtras = { mount: mount };
  mount();
}());
