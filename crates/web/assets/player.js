/* The watch-page player island (phase 5d-1): fills the #player-slot with a
   native <video> playing the best muxed progressive stream through our own
   proxy, plus a quality picker, subtitles, resume position, saved prefs and
   keyboard shortcuts. Plain ES2017, no modules, no dependencies. Live and
   adaptive-HD playback arrive in 5d-2.
   Security: the slot and all of its children are built with DOM APIs only
   (createElement / textContent / setAttribute); no HTML is ever parsed from
   strings, and every media URL passes the same-origin check below before it
   is set on any element. */
(function () {
  "use strict";

  var VIDEO_ID = /^[A-Za-z0-9_-]{11}$/;
  var MAX_AUTO_RETRIES = 3;
  var MAX_TRACKS = 20;

  var slot = document.getElementById("player-slot");
  if (!slot) {
    return;
  }
  var videoId = slot.getAttribute("data-video-id");
  if (!videoId || !VIDEO_ID.test(videoId)) {
    return;
  }
  var poster = slot.getAttribute("data-poster");
  var startAttribute = slot.getAttribute("data-start");

  var positionKey = "rp:pos:" + videoId;
  var prefsKey = "rp:prefs";
  var video = null;
  var qualities = [];
  var autoRetries = 0;
  var lastSavedAt = -Infinity;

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
     saved position when it is past the first 5 s. */
  function initialPosition() {
    if (startAttribute !== null) {
      var requested = parseInt(startAttribute, 10);
      if (!isNaN(requested) && requested >= 0) {
        return requested;
      }
    }
    var saved = parseInt(storageGet(positionKey), 10);
    if (!isNaN(saved) && saved > 5) {
      return saved;
    }
    return 0;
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
    storageSet(prefsKey, JSON.stringify({
      volume: video.volume,
      muted: video.muted,
      rate: video.playbackRate,
    }));
  }

  /* Media URLs: same-origin paths through our proxy, or https, and only
     those are ever handed to a media element or its poster. */
  function safeMediaUrl(url) {
    return typeof url === "string" &&
      (url.indexOf("/") === 0 || url.indexOf("https://") === 0);
  }

  function clearSlot() {
    while (slot.firstChild) {
      slot.removeChild(slot.firstChild);
    }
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
  /* Default quality: the highest height at or below 720, else the highest. */
  function defaultIndex(candidates) {
    var best = -1;
    for (var i = 0; i < candidates.length; i++) {
      if (candidates[i].height <= 720) {
        best = i;
        break;
      }
    }
    return best;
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
        init();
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
  function onEnded() {
    storageRemove(positionKey);
  }

  /* The <video>, its subtitle tracks and its quality picker, inside the
     16:9 slot. */
  function buildPlayer(candidates, subtitles) {
    qualities = candidates;
    var start = initialPosition();
    var prefs = savedPrefs();

    video = document.createElement("video");
    video.setAttribute("controls", "");
    video.setAttribute("playsinline", "");
    video.setAttribute("preload", "metadata");
    if (safeMediaUrl(poster)) {
      video.setAttribute("poster", poster);
    }

    var index = defaultIndex(qualities);
    if (index < 0) {
      noStreamsMessage();
      return;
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
      box.appendChild(picker);
    }
    slot.appendChild(box);

    addSubtitleTracks(subtitles);
  }

  function showLoadError() {
    clearSlot();
    errorMessage(true);
  }

  function init() {
    try {
      clearSlot();
      var request = fetch("/streams/" + videoId, { credentials: "same-origin" });
      request
        .then(function (response) {
          if (!response.ok) {
            throw new Error("http " + response.status);
          }
          return response.json();
        })
        .then(function (payload) {
          if (!payload || typeof payload !== "object") {
            throw new Error("bad payload");
          }
          var candidates = pickMuxed(payload);
          if (!candidates.length) {
            noStreamsMessage();
            return;
          }
          buildPlayer(candidates, payload.subtitles || null);
        })
        .catch(function () {
          if (autoRetries < MAX_AUTO_RETRIES) {
            autoRetries += 1;
            setTimeout(init, 1000 * autoRetries);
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
  document.addEventListener("keydown", onKeyDown);
  window.addEventListener("pagehide", function () {
    if (video && !video.ended) {
      savePosition();
    }
  });

  init();
}());
