/* The watch-page player island (phases 5d-1/5d-2b): fills the #player-slot.
   Adaptive HD (DASH) and live (HLS) go through the vendored Shaka Player
   when the browser supports it; everything else is a native <video> on the
   best muxed progressive stream through our own proxy. Both paths get a
   quality picker, subtitles, resume position, saved prefs and keyboard
   shortcuts. Plain ES2017, no modules.
   Security: the slot and all of its children are built with DOM APIs only
   (createElement / textContent / setAttribute); no HTML is ever parsed from
   strings, and every media URL passes the same-origin check below before it
   is set on any element. */
(function () {
  "use strict";

  var VIDEO_ID = /^[A-Za-z0-9_-]{11}$/;
  var MAX_AUTO_RETRIES = 3;
  /* The `reason` values of a refusal that a retry within seconds cannot
     change (api_error.rs reason_name). */
  var LASTING_REASONS = ["private", "removed", "geo_blocked", "members_only", "age_restricted"];
  var MAX_TRACKS = 20;

  /* The player no longer auto-initialises: ui.js calls
     window.rpPlayer.init(slot) once per mounted slot and
     window.rpPlayer.teardown() before a boosted swap. All state below
     belongs to the current player and is (re)set by init/teardown. */
  var slot = null;
  var videoId = null;
  var poster = null;
  var startAttribute = null;
  var noHistory = false;
  /* yt-watch-reports: the slot's data-watch-reports (the page was fetched
     signed in to YouTube); the player then tells /x/watch-report what it
     does, and the server sends YouTube the page's playback reports. */
  var watchReports = false;
  var positionKey = "rp:pos:";
  var prefsKey = "rp:prefs";
  var video = null;
  var shakaPlayer = null;
  /* Reloads the current Shaka source at the current position (set once
     Shaka plays, cleared with it), and whether that load dropped video. */
  var shakaReload = null;
  var shakaAudioOnly = false;
  var shakaTried = false;
  var polyfillInstalled = false;
  var qualities = [];
  var autoRetries = 0;
  /* Bumped by init and teardown: a /streams answer or retry timer from an
     earlier page compares its own number and drops out, so it can never
     build a player in the next page's slot. */
  var generation = 0;
  var retryTimer = 0;
  var lastSavedAt = -Infinity;
  /* fix-pause-resume: where a player that died mid-playback stood; the
     Retry rebuild starts there (once) even without a saved position. */
  var recoverAt = null;
  var uiPrefs = null;
  var prefsCsrf = null;

  /* Storage may throw (private mode, blocked storage); the player must work
     without it, so every access is wrapped. */
  function storageGet(key) {
    try {
      return window.localStorage.getItem(key);
    } catch (err) {
      return null;
    }
  }
  function storageSet(key, value) {
    try {
      window.localStorage.setItem(key, value);
    } catch (err) {
      /* storage unavailable; keep playing without persistence */
    }
  }
  function storageRemove(key) {
    try {
      window.localStorage.removeItem(key);
    } catch (err) {
      /* storage unavailable */
    }
  }

  /* The start position: the server's data-start (from ?t=) wins, then the
     saved position when it is past the first 5 s (the stored one of the
     signed-in user once adoptStoredPosition ran). */
  function initialPosition() {
    if (recoverAt !== null) {
      var at = recoverAt;
      recoverAt = null;
      return at;
    }
    if (startAttribute !== null) {
      var requested = parseInt(startAttribute, 10);
      if (!isNaN(requested) && requested >= 0) {
        return requested;
      }
    }
    if (noHistory) {
      return 0;
    }
    var saved = parseInt(storageGet(positionKey), 10);
    if (!isNaN(saved) && saved > 5) {
      return saved;
    }
    return 0;
  }

  /* web-resume: the position the server keeps for the signed-in user (from
     any device, its resume rules applied: 0 is the start) replaces this
     browser's own, so every load of the page, a rebuild or the native
     fallback included, starts there until playback saves a newer one. */
  function adoptStoredPosition(stored) {
    if (noHistory || stored === null) {
      return;
    }
    var at = parseInt(stored, 10);
    if (isNaN(at) || at < 0) {
      return;
    }
    if (at > 5) {
      storageSet(positionKey, String(at));
    } else {
      storageRemove(positionKey);
    }
  }

  /* Restore {volume, muted, rate}; parse errors are ignored, every value is
     validated before it is applied. */
  function savedPrefs() {
    var raw = storageGet(prefsKey);
    if (!raw) {
      return null;
    }
    try {
      var prefs = JSON.parse(raw);
      if (!prefs || typeof prefs !== "object") {
        return null;
      }
      var result = {};
      if (typeof prefs.volume === "number" && isFinite(prefs.volume) &&
          prefs.volume >= 0 && prefs.volume <= 1) {
        result.volume = prefs.volume;
      }
      if (typeof prefs.muted === "boolean") {
        result.muted = prefs.muted;
      }
      if (typeof prefs.rate === "number" && isFinite(prefs.rate) &&
          prefs.rate >= 0.25 && prefs.rate <= 3) {
        result.rate = prefs.rate;
      }
      return result;
    } catch (err) {
      return null;
    }
  }
  function savePrefs() {
    /* A mute the autoplay policy forced (beginPlayback) is not the
       user's choice: keep the stored one until they unmute. */
    let muted = video.muted;
    if (video.rpAutoMuted) {
      if (muted) {
        const stored = savedPrefs();
        muted = stored !== null && stored.muted === true;
      } else {
        video.rpAutoMuted = false;
      }
    }
    storageSet(prefsKey, JSON.stringify({
      volume: video.volume,
      muted: muted,
      rate: video.playbackRate,
    }));
  }

  /* The user's player preferences (prefs-3): the signed-in user's from the
     slot's data-prefs (saved to their account through POST /ui/prefs with
     data-prefs-csrf), a guest's from localStorage. Every value is
     validated; anything else keeps its default. */
  var UI_PREFS_KEY = "rp:uiPrefs";
  var QUALITY_CAPS = [144, 240, 360, 480, 720, 1080, 1440, 2160];
  var CODEC_STRINGS = { av1: "av01", vp9: "vp09", h264: "avc1" };
  var LANGUAGE_TAG = /^[A-Za-z][A-Za-z0-9-]{1,11}$/;
  function cleanUiPrefs(raw) {
    var prefs = {
      quality: null,
      codec: "auto",
      bufferSeconds: 10,
      subtitles: null,
      autoplayNext: false,
    };
    if (!raw || typeof raw !== "object") {
      return prefs;
    }
    if (QUALITY_CAPS.indexOf(raw.quality) >= 0) {
      prefs.quality = raw.quality;
    }
    if (raw.codec === "auto" || Object.prototype.hasOwnProperty.call(CODEC_STRINGS, raw.codec)) {
      prefs.codec = raw.codec;
    }
    if (typeof raw.bufferSeconds === "number" && raw.bufferSeconds >= 10 &&
        raw.bufferSeconds <= 120) {
      prefs.bufferSeconds = Math.floor(raw.bufferSeconds);
    }
    if (typeof raw.subtitles === "string" && LANGUAGE_TAG.test(raw.subtitles)) {
      prefs.subtitles = raw.subtitles;
    }
    if (typeof raw.autoplayNext === "boolean") {
      prefs.autoplayNext = raw.autoplayNext;
    }
    return prefs;
  }
  function loadUiPrefs(target) {
    var raw = target.getAttribute("data-prefs");
    prefsCsrf = raw ? target.getAttribute("data-prefs-csrf") : null;
    if (!raw) {
      raw = storageGet(UI_PREFS_KEY);
    }
    try {
      return cleanUiPrefs(raw ? JSON.parse(raw) : null);
    } catch (err) {
      return cleanUiPrefs(null);
    }
  }
  /* A change the user made in the player becomes the new default. */
  function saveUiPref(key, value) {
    if (!uiPrefs || uiPrefs[key] === value) {
      return;
    }
    uiPrefs[key] = value;
    if (prefsCsrf) {
      var wire = value === null ? (key === "quality" ? "auto" : "off") : String(value);
      fetch("/ui/prefs", {
        method: "POST",
        credentials: "same-origin",
        headers: { "Content-Type": "application/x-www-form-urlencoded" },
        body: "csrf=" + encodeURIComponent(prefsCsrf) + "&" + encodeURIComponent(key) +
          "=" + encodeURIComponent(wire),
      }).catch(function () { /* the default stays as it was */ });
      return;
    }
    storageSet(UI_PREFS_KEY, JSON.stringify(uiPrefs));
  }
  /* The offered quality cap for a stream height: the largest at or below
     it (the smallest cap for anything lower). */
  function capFor(height) {
    var cap = QUALITY_CAPS[0];
    for (var i = 0; i < QUALITY_CAPS.length; i++) {
      if (QUALITY_CAPS[i] <= height) {
        cap = QUALITY_CAPS[i];
      }
    }
    return cap;
  }
  /* Whether a subtitle language matches the preferred one ("en" matches
     "en-US" and the reverse). */
  function languageMatches(language, preferred) {
    if (typeof language !== "string" || !language || !preferred) {
      return false;
    }
    var a = language.toLowerCase();
    var b = preferred.toLowerCase();
    return a === b || a.split("-")[0] === b.split("-")[0];
  }

  /* Media URLs: same-origin paths through our proxy, or https, or this
     instance's own origin (an http instance gives absolute http URLs to
     its own proxy, e.g. subtitles); only those are ever handed to a media
     element or its poster. */
  function sameOrigin(url) {
    try {
      return url.indexOf(window.location.origin + "/") === 0;
    } catch (err) {
      return false;
    }
  }
  function safeMediaUrl(url) {
    return typeof url === "string" &&
      ((url.indexOf("/") === 0 && url.indexOf("//") !== 0) ||
        url.indexOf("https://") === 0 || sameOrigin(url));
  }

  function clearSlot() {
    while (slot.firstChild) {
      slot.removeChild(slot.firstChild);
    }
    clearControls();
  }

  /* The row under the video for the pickers (the watch page renders an
     empty #player-controls after the slot); without it, the pickers go in
     the player shell as before. */
  function controlsRow() {
    var row = document.getElementById("player-controls");
    return row && row.classList.contains("player-controls") ? row : null;
  }
  function clearControls() {
    var row = controlsRow();
    while (row && row.firstChild) {
      row.removeChild(row.firstChild);
    }
  }

  /* The bare <video> with the player attributes; the poster is only set
     when its URL passes the same-origin check. */
  function makeVideo() {
    var media = document.createElement("video");
    media.setAttribute("controls", "");
    media.setAttribute("playsinline", "");
    media.setAttribute("preload", "metadata");
    if (safeMediaUrl(poster)) {
      media.setAttribute("poster", poster);
    }
    return media;
  }

  /* The poster image (or null when the URL is not one of the allowed forms). */
  function posterImage() {
    if (!safeMediaUrl(poster)) {
      return null;
    }
    var img = document.createElement("img");
    img.setAttribute("class", "player-poster");
    img.setAttribute("alt", "");
    img.setAttribute("src", poster);
    return img;
  }

  /* The muxed progressive candidates: entries of videoStreams with audio
     (videoOnly === false) and a proxied or https URL. video/mp4 first
     (native support everywhere), then the rest, height descending. */
  function pickMuxed(data) {
    var entries = data.videoStreams;
    if (!entries || !entries.length) {
      return [];
    }
    var candidates = [];
    for (var i = 0; i < entries.length; i++) {
      var entry = entries[i];
      if (!entry || entry.videoOnly === true) {
        continue;
      }
      if (!safeMediaUrl(entry.url)) {
        continue;
      }
      var mime = typeof entry.mimeType === "string" ? entry.mimeType : "";
      var height = typeof entry.height === "number" ? entry.height : -1;
      candidates.push({
        url: entry.url,
        height: height,
        mp4: mime.indexOf("video/mp4") === 0,
        quality: entry.quality || (height > 0 ? height + "p" : ""),
      });
    }
    candidates.sort(function (a, b) {
      if (a.mp4 !== b.mp4) {
        return a.mp4 ? -1 : 1;
      }
      return b.height - a.height;
    });
    return candidates;
  }
  /* Default quality: the highest height at or below the preferred cap
     (720 when automatic). With a chosen cap below every stream, the
     smallest stream; automatic keeps the old rule (none above 720). */
  function defaultIndex(candidates) {
    var cap = (uiPrefs && uiPrefs.quality) || 720;
    for (var i = 0; i < candidates.length; i++) {
      if (candidates[i].height <= cap) {
        return i;
      }
    }
    if (!uiPrefs || !uiPrefs.quality || !candidates.length) {
      return -1;
    }
    var smallest = 0;
    for (var j = 1; j < candidates.length; j++) {
      if (candidates[j].height < candidates[smallest].height) {
        smallest = j;
      }
    }
    return smallest;
  }

  function noStreamsMessage() {
    var img = posterImage();
    if (img) {
      slot.appendChild(img);
    }
    var text = document.createElement("div");
    text.setAttribute("class", "player-message");
    text.textContent = "This video needs the HD/live player (coming soon).";
    slot.appendChild(text);
  }

  /* sabr-hold: while the manifest is pending, ask the server whether
     YouTube announced a wait before the first media (usually an ad break
     the viewer does not see) and show a countdown instead of a blank
     player. Asks only Renard, never YouTube. Returns the function that
     removes the note; it also goes when the video starts. */
  const HOLD_FIRST_ASK_MS = 1000;
  const HOLD_ASK_EVERY_MS = 2000;
  function watchHold(media) {
    let stopped = false;
    let note = null;
    let holdEnds = 0;
    let adBreak = false;
    let askTimer = null;
    let tickTimer = null;
    const id = videoId;
    function render() {
      const left = Math.ceil((holdEnds - Date.now()) / 1000);
      if (left <= 0) {
        removeNote();
        return;
      }
      if (!note) {
        note = document.createElement("div");
        note.setAttribute("class", "player-hold");
        note.setAttribute("role", "status");
        if (media.parentNode) {
          media.parentNode.appendChild(note);
        }
      }
      note.textContent = (adBreak
        ? "YouTube is holding this video for an ad break: "
        : "YouTube is holding this video: ") + left + " s";
    }
    function removeNote() {
      if (tickTimer !== null) {
        clearInterval(tickTimer);
        tickTimer = null;
      }
      if (note && note.parentNode) {
        note.parentNode.removeChild(note);
      }
      note = null;
    }
    function ask() {
      askTimer = null;
      if (stopped || !id) {
        return;
      }
      fetch("/x/sabr-hold/" + encodeURIComponent(id), { credentials: "same-origin" })
        .then(function (response) {
          return response.ok ? response.json() : null;
        })
        .then(function (answer) {
          if (stopped) {
            return;
          }
          if (answer && typeof answer.holdMs === "number" && answer.holdMs > 0) {
            holdEnds = Date.now() + answer.holdMs;
            adBreak = answer.adBreak === true;
            render();
            if (tickTimer === null) {
              tickTimer = setInterval(render, 250);
            }
          }
          askTimer = setTimeout(ask, HOLD_ASK_EVERY_MS);
        })
        .catch(function () {
          if (!stopped) {
            askTimer = setTimeout(ask, HOLD_ASK_EVERY_MS);
          }
        });
    }
    function stop() {
      if (stopped) {
        return;
      }
      stopped = true;
      if (askTimer !== null) {
        clearTimeout(askTimer);
        askTimer = null;
      }
      removeNote();
      media.removeEventListener("playing", stop);
    }
    media.addEventListener("playing", stop);
    askTimer = setTimeout(ask, HOLD_FIRST_ASK_MS);
    return stop;
  }

  function errorMessage(retryable) {
    var box = document.createElement("div");
    box.setAttribute("class", "player-message");
    var text = document.createElement("span");
    text.textContent = "Could not load the video.";
    box.appendChild(text);
    if (retryable) {
      var button = document.createElement("button");
      button.setAttribute("type", "button");
      button.setAttribute("class", "player-retry");
      button.textContent = "Retry";
      button.addEventListener("click", function () {
        startPlayback();
      });
      box.appendChild(button);
    }
    slot.appendChild(box);
  }

  function qualityPicker() {
    var select = document.createElement("select");
    select.setAttribute("class", "player-quality");
    select.setAttribute("aria-label", "Quality");
    for (var i = 0; i < qualities.length; i++) {
      var option = document.createElement("option");
      option.setAttribute("value", String(i));
      option.textContent = qualities[i].quality;
      select.appendChild(option);
    }
    select.addEventListener("change", function () {
      var index = parseInt(select.value, 10);
      if (isNaN(index) || index === currentQuality) {
        return;
      }
      selectQuality(index);
      if (qualities[index] && qualities[index].height > 0) {
        saveUiPref("quality", capFor(qualities[index].height));
      }
    });
    return select;
  }
  var currentQuality = -1;
  function selectQuality(index) {
    if (!video || !qualities[index]) {
      return;
    }
    var time = video.currentTime;
    var wasPlaying = !video.paused && !video.ended;
    video.addEventListener("loadedmetadata", function onLoaded() {
      video.removeEventListener("loadedmetadata", onLoaded);
      video.currentTime = Math.min(time, video.duration || time);
      if (wasPlaying) {
        video.play().catch(function () { /* autoplay may be blocked */ });
      }
    });
    video.setAttribute("src", qualities[index].url);
    currentQuality = index;
  }

  /* Resume position: written at most every 5 s while playing and on
     pause/pagehide; dropped within 10 s of the end or when ended. */
  function nearEnd(time) {
    var duration = video.duration;
    return isFinite(duration) && duration - time < 10;
  }
  function savePosition() {
    if (noHistory) {
      return;
    }
    /* fix-pause-resume: an element with no media loaded (a player torn
       down after an error, or one mid-reload) reads 0 s; saving that
       erased the real position, so a reload started over. */
    if (!video.readyState) {
      return;
    }
    var time = video.currentTime;
    if (isNaN(time) || time <= 0 || nearEnd(time)) {
      storageRemove(positionKey);
      return;
    }
    storageSet(positionKey, String(Math.floor(time)));
  }
  function onTimeUpdate() {
    if (video.paused || video.ended) {
      return;
    }
    if (video.currentTime - lastSavedAt < 5) {
      return;
    }
    lastSavedAt = video.currentTime;
    savePosition();
  }
  /* yt-watch-reports: one player event for /x/watch-report. Fire and
     forget; `leaving` keeps the request alive past the page. */
  const REPORT_TICK_MS = 5000;
  function sendWatchReport(event, from, leaving) {
    if (!watchReports || !video || !videoId) {
      return;
    }
    const body = {
      videoId: videoId,
      event: event,
      position: isFinite(video.currentTime) ? video.currentTime : 0,
      volume: Math.round((isFinite(video.volume) ? video.volume : 1) * 100),
      muted: !!video.muted
    };
    if (typeof from === "number" && isFinite(from)) {
      body.from = from;
    }
    try {
      fetch("/x/watch-report", {
        method: "POST",
        credentials: "same-origin",
        keepalive: !!leaving,
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify(body)
      }).catch(function () { /* a lost report changes nothing here */ });
    } catch (err) {
      /* never throw */
    }
  }
  /* The events a player element reports: play (also after a stall; the
     server ignores a play while playing), pause, seek with the position
     before it, the end, and a tick every REPORT_TICK_MS while playing. */
  function wireWatchReports(media) {
    if (!watchReports) {
      return;
    }
    let lastTime = 0;
    let lastTick = 0;
    media.addEventListener("playing", function () {
      if (media === video) {
        sendWatchReport("play");
      }
    });
    media.addEventListener("pause", function () {
      if (media === video && !media.ended) {
        sendWatchReport("pause");
      }
    });
    media.addEventListener("ended", function () {
      if (media === video) {
        sendWatchReport("end");
      }
    });
    media.addEventListener("seeking", function () {
      if (media === video) {
        sendWatchReport("seek", lastTime);
      }
    });
    media.addEventListener("timeupdate", function () {
      if (media !== video || media.seeking) {
        return;
      }
      lastTime = media.currentTime;
      const now = Date.now();
      if (!media.paused && now - lastTick >= REPORT_TICK_MS) {
        lastTick = now;
        sendWatchReport("tick");
      }
    });
  }

  function onEnded() {
    if (noHistory) {
      return;
    }
    storageRemove(positionKey);
  }

  /* The <video>, its subtitle tracks and its quality picker, inside the
     16:9 slot. Returns false when no stream could be built; the caller
     shows the no-streams message and skips the ready announcement. */
  function buildPlayer(candidates, subtitles) {
    qualities = candidates;
    var start = initialPosition();
    var prefs = savedPrefs();

    video = makeVideo();

    var index = defaultIndex(qualities);
    if (index < 0) {
      noStreamsMessage();
      return false;
    }
    video.setAttribute("src", qualities[index].url);
    currentQuality = index;

    if (prefs && typeof prefs.volume === "number") {
      video.volume = prefs.volume;
    }
    if (prefs && typeof prefs.muted === "boolean") {
      video.muted = prefs.muted;
    }
    if (prefs && typeof prefs.rate === "number") {
      video.playbackRate = prefs.rate;
    }

    video.addEventListener("loadedmetadata", function () {
      if (start > 0 && isFinite(video.duration) && start < video.duration) {
        video.currentTime = start;
      }
    }, { once: true });
    video.addEventListener("timeupdate", onTimeUpdate);
    video.addEventListener("pause", savePosition);
    video.addEventListener("ended", onEnded);
    wireWatchReports(video);
    video.addEventListener("volumechange", savePrefs);
    video.addEventListener("ratechange", savePrefs);
    video.addEventListener("error", function () {
      if (video.error && video.error.code === MediaError.MEDIA_ERR_ABORTED) {
        return; // a switch in flight is not a failure
      }
      showLoadError();
    });

    var picker = qualityPicker();
    picker.selectedIndex = index;

    var box = document.createElement("div");
    box.setAttribute("class", "player-shell");
    box.appendChild(video);
    if (qualities.length > 1) {
      (controlsRow() || box).appendChild(picker);
    }
    slot.appendChild(box);

    addSubtitleTracks(subtitles);
    applyNativeSubtitles(video);
    beginPlayback(video);
    return true;
  }

  /* The player.js contract for player-sb.js: one event per built player
     (the native path, or Shaka once its media element is in the slot),
     after the <video> is in the DOM. The detail is also kept on the slot
     so a listener that loaded later can still pick it up. */
  function announceReady(payload) {
    if (!video || !slot) {
      return;
    }
    var detail = { video: video, payload: payload, id: videoId };
    slot.rpReady = detail;
    slot.dispatchEvent(
      new CustomEvent("rp:player-ready", { bubbles: true, detail: detail })
    );
  }

  function showLoadError() {
    clearSlot();
    errorMessage(true);
  }

  /* Start playback as soon as the media element is ready. If the browser's
     autoplay policy rejects it (NotAllowedError) it retries muted and shows
     an unmute control so the user can unmute; any other rejection is logged
     to the console and playback can be started manually. */
  function beginPlayback(media) {
    if (!media || typeof media.play !== "function" || media.rpAutoStarted) {
      return;
    }
    media.rpAutoStarted = true;
    function showUnmute() {
      const shell = media.parentNode;
      if (!shell || shell.querySelector(".player-unmute")) {
        return;
      }
      const button = document.createElement("button");
      button.setAttribute("class", "player-unmute");
      button.setAttribute("type", "button");
      button.textContent = "Unmute";
      button.addEventListener("click", function () {
        media.muted = false;
        if (typeof button.remove === "function") {
          button.remove();
        }
      });
      shell.appendChild(button);
    }
    function attempt(muted) {
      let promise;
      try {
        promise = media.play();
      } catch (err) {
        console.warn("playback could not start", err);
        return;
      }
      if (promise && typeof promise.catch === "function") {
        promise.catch(function (err) {
          if (!muted && err && err.name === "NotAllowedError") {
            media.rpAutoMuted = true;
            media.muted = true;
            showUnmute();
            attempt(true);
            return;
          }
          console.warn("playback start failed", err);
        });
      }
    }
    if (media.readyState >= 1) {
      attempt(false);
    } else {
      const onLoaded = function () {
        media.removeEventListener("loadedmetadata", onLoaded);
        attempt(false);
      };
      media.addEventListener("loadedmetadata", onLoaded);
    }
  }

  /* The Shaka path (5d-2b): DASH manifest for VOD, HLS playlist for live.
     A source URL is only accepted in one of the safe forms. */
  function safeHlsUrl(url) {
    if (typeof url !== "string" || !url) {
      return false;
    }
    if (url.indexOf("/") === 0 && url.indexOf("//") !== 0) {
      return true; // a same-origin relative path
    }
    /* An absolute URL only on this page's own origin (https on a real
       install; plain http on a LAN or local test install). */
    try {
      return url.indexOf(window.location.origin + "/") === 0;
    } catch (err) {
      return false;
    }
  }
  function shakaSource(payload, id) {
    if (payload.livestream === true || hlsOnly(payload)) {
      var hls = payload.hls;
      return safeHlsUrl(hls) ? hls : null;
    }
    return "/x/dash/" + id + ".mpd";
  }
  /* web-4: the same manifest from the plain stream links only (no SABR);
     null for HLS sources, which never use SABR. */
  function plainSource(url) {
    return url.indexOf("/x/dash/") === 0 ? url + "?plain=1" : null;
  }

  /* fix-2: some videos come with segmented formats that have no byte
     index (ranges of -1), so no DASH manifest can be built for them; their
     HLS playlist plays instead. True when no adaptive stream has an index
     and the payload carries a safe HLS URL. */
  function hlsOnly(payload) {
    if (!safeHlsUrl(payload.hls)) {
      return false;
    }
    var lists = [payload.videoStreams, payload.audioStreams];
    for (var i = 0; i < lists.length; i++) {
      var list = Array.isArray(lists[i]) ? lists[i] : [];
      for (var j = 0; j < list.length; j++) {
        var entry = list[j];
        if (entry && typeof entry.indexEnd === "number" && entry.indexEnd > 0) {
          return false;
        }
      }
    }
    return true;
  }

  /* sabr-web-2: the server holds a SABR manifest while YouTube's wait
     ticket runs (up to 30 s, plus the 8 s answer budget), so the manifest
     request must outlast Shaka's 10 s default before giving up. */
  var MANIFEST_WAIT_MS = 45000;
  function configureManifestWait(player) {
    if (typeof player.configure !== "function") {
      return;
    }
    try {
      player.configure({
        manifest: {
          retryParameters: {
            timeout: MANIFEST_WAIT_MS,
            connectionTimeout: MANIFEST_WAIT_MS
          }
        }
      });
    } catch (err) { /* an older build keeps its defaults */
    }
  }

  /* True when the vendored Shaka is present and this browser can play it.
     The polyfill is installed once, before any capability check. */
  function shakaReady() {
    var shaka = window.shaka;
    if (!shaka || !shaka.Player) {
      return false;
    }
    if (!polyfillInstalled) {
      /* The vendored build exposes the polyfill either as an object or as
         a factory function; accept both, and only remember success after
         installAll() actually ran, so a failure is retried on re-init. */
      var polyfill = shaka.polyfill;
      if (polyfill === null ||
          !(typeof shaka.polyfill === "object" ||
            typeof shaka.polyfill === "function") ||
          typeof polyfill.installAll !== "function") {
        return false;
      }
      polyfill.installAll();
      polyfillInstalled = true;
    }
    if (typeof shaka.Player.isBrowserSupported !== "function") {
      return false;
    }
    try {
      return shaka.Player.isBrowserSupported() === true;
    } catch (err) {
      return false;
    }
  }

  /* The adaptive quality picker: "Auto" plus the distinct variant heights,
     descending; a concrete pick disables ABR and selects the first variant
     at that height. */
  function shakaQualityPicker(player) {
    var tracks = [];
    if (typeof player.getVariantTracks === "function") {
      try {
        tracks = player.getVariantTracks() || [];
      } catch (err) {
        tracks = [];
      }
    }
    var heights = [];
    for (var i = 0; i < tracks.length; i++) {
      var height = tracks[i] ? tracks[i].height : 0;
      if (height > 0 && heights.indexOf(height) === -1) {
        heights.push(height);
      }
    }
    heights.sort(function (a, b) {
      return b - a;
    });
    if (!heights.length) {
      return null;
    }
    var select = document.createElement("select");
    select.setAttribute("class", "player-quality");
    select.setAttribute("aria-label", "Quality");
    var auto = document.createElement("option");
    auto.setAttribute("value", "auto");
    auto.textContent = "Auto";
    select.appendChild(auto);
    for (var j = 0; j < heights.length; j++) {
      var option = document.createElement("option");
      option.setAttribute("value", String(heights[j]));
      option.textContent = heights[j] + "p";
      select.appendChild(option);
    }
    select.addEventListener("change", function () {
      shakaSelectQuality(player, select);
      var height = parseInt(select.value, 10);
      saveUiPref("quality", isNaN(height) ? null : capFor(height));
    });
    return select;
  }
  function shakaSelectQuality(player, select) {
    if (shakaPlayer !== player) {
      return; // a fallback already took over
    }
    if (typeof player.configure !== "function") {
      return;
    }
    if (select.value === "auto") {
      try {
        player.configure({ abr: { enabled: true } });
      } catch (err) { /* ABR stays as it was */
      }
      return;
    }
    var height = parseInt(select.value, 10);
    if (isNaN(height)) {
      return;
    }
    try {
      player.configure({ abr: { enabled: false } });
    } catch (err) { /* ABR stays as it was */
    }
    if (typeof player.selectVariantTrack !== "function") {
      return;
    }
    var tracks = [];
    try {
      tracks = player.getVariantTracks() || [];
    } catch (err) {
      tracks = [];
    }
    var track = null;
    for (var i = 0; i < tracks.length; i++) {
      if (tracks[i] && tracks[i].height === height) {
        track = tracks[i];
        break;
      }
    }
    if (track) {
      try {
        player.selectVariantTrack(track, true);
      } catch (err) { /* keep the previous variant */
      }
    }
  }

  /* Subtitles on the Shaka player: the safe entries (capped), offered in
     a picker (Off plus one entry per track; Shaka exposes no per-language
     tracks to the browser's own menu). A track is fetched only when it is
     shown: the preferred language on load (a manual track before an
     auto-generated one), or the user's pick, which becomes the default. A
     track that fails to load is marked unavailable. */
  function safeSubtitles(subtitles) {
    var safe = [];
    for (var i = 0; subtitles && i < subtitles.length && safe.length < MAX_TRACKS; i++) {
      var entry = subtitles[i];
      if (!entry || !safeMediaUrl(entry.url)) {
        continue;
      }
      safe.push({
        url: entry.url,
        code: typeof entry.code === "string" && entry.code ? entry.code : "und",
        mime: typeof entry.mimeType === "string" && entry.mimeType ? entry.mimeType : "text/vtt",
        label: (entry.name || entry.code || "Subtitles") + (entry.autoGenerated ? " (auto)" : ""),
        auto: entry.autoGenerated === true,
        track: null,
      });
    }
    return safe;
  }
  /* The language's own readable name ("German"), the code itself when
     the browser cannot name it. */
  function languageName(code) {
    try {
      var names = new Intl.DisplayNames([navigator.language || "en"], { type: "language" });
      return names.of(code) || code;
    } catch (err) {
      return code;
    }
  }

  /* A picker for the audio language when the stream has more than one
     (dubbed videos): the original (DASH role "main") first and marked,
     the rest by name. Uses Shaka 5's audio tracks (one per language and
     container); a choice keeps the container of the playing track. Null
     for a single language. */
  function shakaAudioPicker(player) {
    if (typeof player.getAudioTracks !== "function" ||
        typeof player.selectAudioTrack !== "function") {
      return null;
    }
    function tracks() {
      try {
        return player.getAudioTracks() || [];
      } catch (err) {
        return [];
      }
    }
    var all = tracks();
    var current = "";
    var seen = {};
    var options = [];
    for (var i = 0; i < all.length; i++) {
      var language = all[i] && all[i].language;
      if (!language) {
        continue;
      }
      if (all[i].active) {
        current = language;
      }
      if (seen[language]) {
        continue;
      }
      seen[language] = true;
      var main = (all[i].roles || []).indexOf("main") !== -1;
      options.push({
        value: language,
        main: main,
        label: languageName(language) + (main ? " (original)" : ""),
      });
    }
    if (options.length < 2) {
      return null;
    }
    options.sort(function (a, b) {
      if (a.main !== b.main) {
        return a.main ? -1 : 1;
      }
      return a.label.localeCompare(b.label);
    });
    var select = document.createElement("select");
    select.setAttribute("class", "player-audio");
    select.setAttribute("aria-label", "Audio language");
    for (var j = 0; j < options.length; j++) {
      var option = document.createElement("option");
      option.setAttribute("value", options[j].value);
      option.textContent = options[j].label;
      if (options[j].value === current) {
        option.selected = true;
      }
      select.appendChild(option);
    }
    select.addEventListener("change", function () {
      if (shakaPlayer !== player) {
        return; // a fallback already took over
      }
      var now = tracks();
      var playingMime = "";
      for (var k = 0; k < now.length; k++) {
        if (now[k].active) {
          playingMime = now[k].mimeType || "";
        }
      }
      var pick = null;
      for (var m = 0; m < now.length; m++) {
        if (now[m].language !== select.value) {
          continue;
        }
        if (!pick || (now[m].mimeType === playingMime && pick.mimeType !== playingMime)) {
          pick = now[m];
        }
      }
      if (pick) {
        try {
          player.selectAudioTrack(pick);
        } catch (err) { /* the language stays as it was */
        }
      }
    });
    return select;
  }

  function shakaSubtitlePicker(player, subtitles) {
    var entries = safeSubtitles(subtitles);
    if (!entries.length || typeof player.addTextTrackAsync !== "function" ||
        typeof player.selectTextTrack !== "function") {
      return null;
    }
    var select = document.createElement("select");
    select.setAttribute("class", "player-subtitles");
    select.setAttribute("aria-label", "Subtitles");
    var off = document.createElement("option");
    off.setAttribute("value", "");
    off.textContent = "Subtitles off";
    select.appendChild(off);
    for (var i = 0; i < entries.length; i++) {
      var option = document.createElement("option");
      option.setAttribute("value", String(i));
      option.textContent = entries[i].label;
      select.appendChild(option);
    }
    function hide() {
      try {
        player.selectTextTrack(null);
      } catch (err) { /* keep the previous text state */
      }
    }
    function show(index) {
      var entry = entries[index];
      var loading = entry.track
        ? Promise.resolve(entry.track)
        : Promise.resolve()
          .then(function () {
            return player.addTextTrackAsync(entry.url, entry.code, "subtitles", entry.mime);
          })
          .then(function (track) {
            entry.track = track;
            return track;
          });
      return loading.then(function (track) {
        if (shakaPlayer !== player || select.value !== String(index)) {
          return; // gone, or another pick came first
        }
        player.selectTextTrack(track);
      }).catch(function () {
        var failed = select.options[index + 1];
        failed.disabled = true;
        failed.textContent = entry.label + " (unavailable)";
        if (select.value === String(index)) {
          select.value = "";
        }
      });
    }
    var preferred = -1;
    for (var pass = 0; pass < 2 && preferred < 0 && uiPrefs && uiPrefs.subtitles; pass++) {
      for (var j = 0; j < entries.length; j++) {
        if ((pass === 1 || !entries[j].auto) &&
            languageMatches(entries[j].code, uiPrefs.subtitles)) {
          preferred = j;
          break;
        }
      }
    }
    if (preferred >= 0) {
      select.value = String(preferred);
      show(preferred);
    }
    select.addEventListener("change", function () {
      if (select.value === "") {
        hide();
        saveUiPref("subtitles", null);
        return;
      }
      var index = parseInt(select.value, 10);
      if (isNaN(index) || !entries[index]) {
        return;
      }
      show(index);
      saveUiPref("subtitles", LANGUAGE_TAG.test(entries[index].code) ? entries[index].code : null);
    });
    return select;
  }

  /* The preferred quality cap on the Shaka path: the largest offered
     height at or below it (the smallest when all are above), picked once
     after loading with ABR off, like a manual pick. */
  function applyShakaQuality(player, picker) {
    if (!uiPrefs || !uiPrefs.quality || !picker) {
      return;
    }
    var best = null;
    var smallest = null;
    for (var i = 0; i < picker.options.length; i++) {
      var height = parseInt(picker.options[i].value, 10);
      if (isNaN(height)) {
        continue;
      }
      if (height <= uiPrefs.quality && (best === null || height > best)) {
        best = height;
      }
      if (smallest === null || height < smallest) {
        smallest = height;
      }
    }
    var chosen = best !== null ? best : smallest;
    if (chosen === null) {
      return;
    }
    picker.value = String(chosen);
    shakaSelectQuality(player, picker);
  }

  /* The audio-only choice player-extras.js stores. */
  function audioOnlySaved() {
    try {
      return window.localStorage.getItem("rp:audioOnly") === "1";
    } catch (err) {
      return false;
    }
  }

  /* Switch the Shaka player to or from audio only: reload the source
     without (or with) its video at the same position. False when there
     is no Shaka player to switch (the native path keeps its picture). */
  function setAudioOnly(on) {
    var player = shakaPlayer;
    var wanted = Boolean(on);
    if (!player || !shakaReload || typeof player.configure !== "function") {
      return false;
    }
    if (wanted === shakaAudioOnly) {
      return true;
    }
    try {
      player.configure({ manifest: { disableVideo: wanted } });
    } catch (err) {
      return false;
    }
    shakaAudioOnly = wanted;
    shakaReload();
    return true;
  }

  /* Before loading: the buffer size and codec preference. */
  function configureShaka(player) {
    if (!uiPrefs || typeof player.configure !== "function") {
      return;
    }
    /* Audio only (player-extras.js): Shaka leaves the video track out
       of the manifest, so no video segment is fetched or decoded. */
    shakaAudioOnly = audioOnlySaved();
    var config = {
      streaming: { bufferingGoal: uiPrefs.bufferSeconds },
      manifest: { disableVideo: shakaAudioOnly },
    };
    var codec = CODEC_STRINGS[uiPrefs.codec];
    if (codec) {
      config.preferredVideo = [{
        label: "", role: "", language: "", codec: codec, hdrLevel: "AUTO", layout: "",
      }];
    }
    try {
      player.configure(config);
    } catch (err) { /* the player keeps its defaults */
    }
  }

  /* Attach Shaka to the slot's media element and load the source; the
     resume position is the load start (0 for live). Resolves true when
     Shaka owns playback, false when the caller must run the native path.
     On any error the player is destroyed before resolving. Never throws. */
  var RECOVERIES_PER_MINUTE = 3;
  function tryShaka(media, payload, id, start) {
    var url = shakaSource(payload, id);
    if (!url) {
      return Promise.resolve(false);
    }
    var shaka = window.shaka;
    if (!shaka || !shaka.Player || typeof shaka.Player !== "function") {
      return Promise.resolve(false);
    }
    var player = null;
    try {
      player = new shaka.Player();
    } catch (err) {
      return Promise.resolve(false);
    }
    shakaPlayer = player;
    if (typeof player.attach !== "function" || typeof player.load !== "function") {
      shakaPlayer = null;
      return Promise.resolve(false);
    }
    var failed = false;
    function fail() {
      if (failed) {
        return;
      }
      failed = true;
      shakaPlayer = null;
      shakaReload = null;
      if (typeof player.destroy === "function") {
        try {
          var done = player.destroy();
          if (done && typeof done.then === "function") {
            done.catch(function () { /* destroy already failed */ });
          }
        } catch (err) { /* the shell is cleared on fallback */
        }
      }
    }
    /* web-4, fix-pause-resume: a stream that dies after it played (a SABR
       session the server dropped while paused, 120 s idle, or one YouTube
       stopped trusting; plain links that expired) is reloaded at the same
       position and play state instead of tearing the player down: first
       the same source (the server opens a fresh session, with fresh
       links), then the plain links. Each death gets that ladder again,
       at most RECOVERIES_PER_MINUTE times a minute. When every step fails,
       the player shows "Could not load" with a Retry that rebuilds it
       at that position. */
    var loaded = false;
    var recovering = false;
    var recoveries = [];
    var pickerHome = null;
    /* The position and play state of the reload in progress: a second
       reload that interrupts it (a quick second press of "Audio only")
       starts from them, not from the half-loaded element's 0 s, paused. */
    var pending = null;
    /* Load `src` at `at` in the same player, put a fresh quality picker
       in place of the old one (none without video), and resume playing
       if it was playing. */
    function reloadAt(src, at, wasPaused) {
      var mine = pending
        ? { at: pending.at, paused: pending.paused }
        : { at: at, paused: wasPaused };
      pending = mine;
      return Promise.resolve()
        .then(function () {
          return player.load(src, mine.at);
        })
        .then(function () {
          if (pending !== mine) {
            return;
          }
          pending = null;
          url = src;
          var doc = media.ownerDocument || document;
          var old = doc.querySelector("select.player-quality");
          var picker = shakaQualityPicker(player);
          if (old && picker && old.parentNode) {
            old.parentNode.replaceChild(picker, old);
          } else if (old && old.parentNode) {
            old.parentNode.removeChild(old);
          } else if (picker && pickerHome) {
            pickerHome.appendChild(picker);
          }
          if (picker) {
            applyShakaQuality(player, picker);
          }
          if (!mine.paused && typeof media.play === "function") {
            var playing = media.play();
            if (playing && typeof playing.catch === "function") {
              playing.catch(function () { /* the user can press play */ });
            }
          }
        }, function (err) {
          if (pending === mine) {
            pending = null;
          }
          throw err;
        });
    }
    function onError() {
      if (!loaded || failed) {
        fail();
        return;
      }
      if (recovering) {
        return; /* the reload in progress handles its own failure */
      }
      var now = Date.now();
      recoveries = recoveries.filter(function (at) {
        return now - at < 60000;
      });
      /* A live stream reloads at its live edge (no start time). */
      var at = payload.livestream === true
        ? null
        : media.currentTime || (pending && pending.at) || start || 0;
      var wasPaused = pending ? pending.paused : media.paused;
      if (recoveries.length >= RECOVERIES_PER_MINUTE) {
        died(at);
        return;
      }
      recoveries.push(now);
      recovering = true;
      var steps = [url];
      var plain = plainSource(url);
      if (plain && plain !== url) {
        steps.push(plain);
      }
      var next = function (index) {
        if (index >= steps.length) {
          recovering = false;
          died(at);
          return;
        }
        reloadAt(steps[index], at, wasPaused).then(function () {
          recovering = false;
        }, function () {
          if (!failed) {
            next(index + 1);
          }
        });
      };
      next(0);
    }
    /* Every recovery failed: keep the position for the Retry and for a
       page reload, then show the retryable message. */
    function died(at) {
      fail();
      if (media !== video || !slot) {
        return; /* the page moved on: its key is another video's */
      }
      if (at > 0) {
        recoverAt = Math.floor(at);
        if (!noHistory && !nearEnd(at)) {
          storageSet(positionKey, String(recoverAt));
        }
      }
      shakaTried = false;
      clearSlot();
      errorMessage(true);
    }
    player.addEventListener("error", onError);
    /* Removes the hold note (sabr-hold); set once the manifest is asked. */
    let stopHold = function () { /* nothing shown yet */ };
    return Promise.resolve()
      .then(function () {
        /* Subtitles render in Shaka's own overlay inside the player shell:
           the browser's track display would need a data: track, which the
           CSP blocks. Set before attach, when the display is chosen. */
        if (media.parentNode && typeof player.setVideoContainer === "function") {
          try {
            player.setVideoContainer(media.parentNode);
          } catch (err) { /* subtitles fall back to Shaka's default display */
          }
        }
        return player.attach(media);
      })
      .then(function () {
        var prefs = savedPrefs();
        if (prefs) {
          if (typeof prefs.volume === "number") {
            media.volume = prefs.volume;
          }
          if (typeof prefs.muted === "boolean") {
            media.muted = prefs.muted;
          }
          if (typeof prefs.rate === "number") {
            media.playbackRate = prefs.rate;
          }
        }
        configureShaka(player);
        configureManifestWait(player);
        stopHold = watchHold(media);
        return player.load(url, start);
      })
      .then(function () {
        stopHold();
        loaded = true;
        /* The pickers share one row: the page's row under the video, or
           one at the bottom of the shell. */
        var controls = controlsRow();
        if (!controls) {
          controls = document.createElement("div");
          controls.setAttribute("class", "player-controls");
          if (media.parentNode) {
            media.parentNode.appendChild(controls);
          }
        }
        pickerHome = controls;
        var picker = shakaQualityPicker(player);
        if (picker) {
          controls.appendChild(picker);
        }
        applyShakaQuality(player, picker);
        shakaReload = function () {
          if (failed) {
            return;
          }
          /* A failed switch raises Shaka's error event, which recovers. */
          reloadAt(url, media.currentTime || 0, media.paused).catch(function () { /* see above */ });
        };
        var subtitlePicker = shakaSubtitlePicker(player, payload.subtitles || null);
        if (subtitlePicker) {
          controls.insertBefore(subtitlePicker, controls.firstChild);
        }
        var audioPicker = shakaAudioPicker(player);
        if (audioPicker) {
          controls.insertBefore(audioPicker, controls.firstChild);
        }
        beginPlayback(media);
        announceReady(payload);
      })
      .catch(function () {
        stopHold();
        fail();
      })
      .then(function () {
        return !failed;
      });
  }

  /* The native muxed path: unchanged from 5d-1. */
  function buildNative(payload) {
    var candidates = pickMuxed(payload);
    if (!candidates.length) {
      noStreamsMessage();
      return;
    }
    if (buildPlayer(candidates, payload.subtitles || null)) {
      announceReady(payload);
    }
  }

  function startPlayback() {
    var mine = generation;
    retryTimer = 0;
    try {
      clearSlot();
      var request = fetch("/streams/" + videoId, { credentials: "same-origin" });
      request
        .then(function (response) {
          if (mine !== generation) {
            return null;
          }
          if (!response.ok) {
            /* fix-kept-once: a lasting refusal (not found, private,
               removed, ...) is not retried automatically: each retry is
               another YouTube player request, and the answer stays. */
            var status = response.status;
            return response.json().catch(function () {
              return null;
            }).then(function (body) {
              var failure = new Error("http " + status);
              failure.lasting = status === 404 ||
                (body !== null && typeof body === "object" &&
                  LASTING_REASONS.indexOf(body.reason) >= 0);
              throw failure;
            });
          }
          return response.json();
        })
        .then(function (payload) {
          if (mine !== generation) {
            return; // the page moved on
          }
          if (!payload || typeof payload !== "object") {
            throw new Error("bad payload");
          }
          if (!shakaTried && shakaReady()) {
            shakaTried = true;
            clearSlot();
            var media = makeVideo();
            var shell = document.createElement("div");
            shell.setAttribute("class", "player-shell");
            shell.appendChild(media);
            slot.appendChild(shell);
            video = media;
            /* The native path wires these in buildPlayer; the Shaka path
               must save the resume position (rp:pos:<id>) the same way. */
            media.addEventListener("timeupdate", onTimeUpdate);
            media.addEventListener("pause", savePosition);
            media.addEventListener("ended", onEnded);
            wireWatchReports(media);
            /* fix-shaka-prefs: and volume, mute and speed, which only the
               native path saved, so Shaka (nearly every video) never
               remembered them. */
            media.addEventListener("volumechange", savePrefs);
            media.addEventListener("ratechange", savePrefs);
            var start = payload.livestream === true ? 0 : initialPosition();
            tryShaka(media, payload, videoId, start).then(function (ok) {
              if (ok || mine !== generation) {
                return;
              }
              clearSlot();
              buildNative(payload);
            });
            return;
          }
          buildNative(payload);
        })
        .catch(function (failure) {
          if (mine !== generation) {
            return;
          }
          if (failure && failure.lasting === true) {
            errorMessage(true);
            return;
          }
          if (autoRetries < MAX_AUTO_RETRIES) {
            autoRetries += 1;
            retryTimer = setTimeout(startPlayback, 1000 * autoRetries);
            return;
          }
          errorMessage(true);
        });
    } catch (err) {
      errorMessage(true);
    }
  }

  /* Subtitles: one <track> per entry with a safe URL (capped), off by
     default. */
  function addSubtitleTracks(subtitles) {
    if (!video || !subtitles) {
      return;
    }
    var added = 0;
    for (var i = 0; i < subtitles.length && added < MAX_TRACKS; i++) {
      var entry = subtitles[i];
      if (!entry || !safeMediaUrl(entry.url)) {
        continue;
      }
      var track = document.createElement("track");
      track.setAttribute("kind", "subtitles");
      track.setAttribute("src", entry.url);
      var code = typeof entry.code === "string" ? entry.code : "und";
      track.setAttribute("srclang", code);
      var label = entry.name || code;
      if (entry.autoGenerated) {
        label += " (auto)";
      }
      track.setAttribute("label", label);
      video.appendChild(track);
      added += 1;
    }
  }

  /* The preferred subtitle language on the native path: that track shows,
     the others stay off. Afterwards a track the user turns on or off in
     the browser's own menu becomes the new default. */
  function applyNativeSubtitles(media) {
    var tracks = media.textTracks;
    if (!tracks) {
      return;
    }
    var shown = false;
    for (var i = 0; i < tracks.length; i++) {
      var on = !shown && languageMatches(tracks[i].language, uiPrefs && uiPrefs.subtitles);
      tracks[i].mode = on ? "showing" : "disabled";
      shown = shown || on;
    }
    window.setTimeout(function () {
      if (!tracks.addEventListener) {
        return;
      }
      tracks.addEventListener("change", function () {
        if (video !== media) {
          return;
        }
        var language = null;
        for (var j = 0; j < tracks.length; j++) {
          if (tracks[j].mode === "showing" && LANGUAGE_TAG.test(tracks[j].language)) {
            language = tracks[j].language;
            break;
          }
        }
        saveUiPref("subtitles", language);
      });
    }, 0);
  }

  /* Keyboard shortcuts: only when focus is not in an editable field and no
     ctrl/alt/meta is held. preventDefault only for keys the player handles. */
  function editableTarget() {
    var element = document.activeElement;
    if (!element) {
      return false;
    }
    var tag = element.tagName;
    return tag === "INPUT" || tag === "TEXTAREA" || tag === "SELECT" ||
      element.isContentEditable === true;
  }
  function seekBy(delta) {
    if (!video || !isFinite(video.duration)) {
      return;
    }
    video.currentTime = Math.max(0, Math.min(video.duration, video.currentTime + delta));
  }
  function toggleFullscreen() {
    if (document.fullscreenElement) {
      document.exitFullscreen().catch(function () { /* already left */ });
    } else if (video && video.requestFullscreen) {
      video.requestFullscreen().catch(function () { /* denied */ });
    }
  }
  function onKeyDown(event) {
    if (!video || event.ctrlKey || event.altKey || event.metaKey) {
      return;
    }
    if (editableTarget()) {
      return;
    }
    var key = event.key;
    if (key === " " || key === "k") {
      if (video.paused) {
        video.play().catch(function () { /* autoplay may be blocked */ });
      } else {
        video.pause();
      }
    } else if (key === "j") {
      seekBy(-10);
    } else if (key === "l") {
      seekBy(10);
    } else if (key === "ArrowLeft") {
      seekBy(-5);
    } else if (key === "ArrowRight") {
      seekBy(5);
    } else if (key === "m") {
      video.muted = !video.muted;
    } else if (key === "f") {
      toggleFullscreen();
    } else if (key === "<") {
      video.playbackRate = Math.max(0.25, video.playbackRate - 0.25);
    } else if (key === ">") {
      video.playbackRate = Math.min(3, video.playbackRate + 0.25);
    } else if (key >= "0" && key <= "9") {
      if (isFinite(video.duration)) {
        video.currentTime = video.duration * (parseInt(key, 10) / 10);
      }
    } else {
      return; // not a handled key: leave default behaviour alone
    }
    event.preventDefault();
  }
  /* Timestamp links (transcript lines, chapters) carry data-seek seconds
     and data-seek-video: on the page of the video that is playing, a
     plain click seeks in place instead of loading the page again. The
     capture-phase listener runs before htmx's boosted-link handler, and
     stopping the event there keeps htmx from navigating. */
  function onSeekClick(event) {
    var target = event.target;
    var link = target && target.closest ? target.closest("a[data-seek]") : null;
    if (!link || !video || event.button !== 0 || event.ctrlKey ||
        event.metaKey || event.shiftKey || event.altKey) {
      return;
    }
    if (link.getAttribute("data-seek-video") !== videoId) {
      return;
    }
    var seconds = parseFloat(link.getAttribute("data-seek"));
    if (!isFinite(seconds) || seconds < 0) {
      return;
    }
    event.preventDefault();
    event.stopPropagation();
    video.currentTime = seconds;
    video.play().catch(function () { /* autoplay may be blocked */ });
  }

  /* Registered once at load: the keydown, click and pagehide handlers act
     on the current `video` and are no-ops while no player is mounted. */
  document.addEventListener("keydown", onKeyDown);
  document.addEventListener("click", onSeekClick, true);
  window.addEventListener("pagehide", function () {
    if (video && !video.ended) {
      savePosition();
      sendWatchReport("end", null, true);
    }
  });

  /* The player API for the ui.js loader. init(target) is idempotent per
     slot: the data-rp-init flag is set before anything runs. */
  function init(target) {
    try {
      if (!target || target.dataset.rpInit === "1") {
        return;
      }
      var id = target.getAttribute("data-video-id");
      if (!id || !VIDEO_ID.test(id)) {
        return;
      }
      target.dataset.rpInit = "1";
      generation += 1;
      clearTimeout(retryTimer);
      retryTimer = 0;
      slot = target;
      videoId = id;
      poster = target.getAttribute("data-poster");
      startAttribute = target.getAttribute("data-start");
      noHistory = target.getAttribute("data-no-history") === "1";
      watchReports = target.getAttribute("data-watch-reports") === "1";
      uiPrefs = loadUiPrefs(target);
      positionKey = "rp:pos:" + videoId;
      adoptStoredPosition(target.getAttribute("data-resume"));
      shakaTried = false;
      autoRetries = 0;
      lastSavedAt = -Infinity;
      recoverAt = null;
      startPlayback();
    } catch (err) {
      /* never throw */
    }
  }

  /* Pause and destroy the current player, clearing all current-player
     state. */
  function teardown() {
    generation += 1;
    clearTimeout(retryTimer);
    retryTimer = 0;
    try {
      /* A boosted swap leaves the video: the page's final report. */
      if (video && !video.ended) {
        sendWatchReport("end", null, true);
      }
      if (video) {
        video.pause();
      }
      if (shakaPlayer) {
        shakaPlayer.destroy().catch(function () { /* already gone */ });
      }
      video = null;
      shakaPlayer = null;
      shakaReload = null;
      if (window.rpMiniPlayer) {
        window.rpMiniPlayer.clear();
      }
      clearControls();
      slot = null;
      videoId = null;
      poster = null;
      startAttribute = null;
      noHistory = false;
      watchReports = false;
      positionKey = "rp:pos:";
      currentQuality = -1;
      qualities = [];
      lastSavedAt = -Infinity;
      recoverAt = null;
      uiPrefs = null;
      prefsCsrf = null;
    } catch (err) {
      /* never throw */
    }
  }

  window.rpPlayer = {
    init: init,
    teardown: teardown,
    currentVideo: function () {
      return video;
    },
    currentShaka: function () {
      return shakaPlayer;
    },
    videoId: function () {
      return videoId;
    },
    /* The current player preferences (a copy) and the way to change one
       (prefs-4: the autoplay switch). */
    uiPrefs: function () {
      return uiPrefs ? JSON.parse(JSON.stringify(uiPrefs)) : null;
    },
    saveUiPref: saveUiPref,
    setAudioOnly: setAudioOnly
  };
}());
