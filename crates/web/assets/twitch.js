/* The Twitch watch-page player island: fills the .player-slot of
   /ui/tw/{login} and of /ui/tw/v/{id}. The live page marks the slot with
   data-twitch-login, the VOD page with data-twitch-vod. The island
   fetches the stream or video info from our own same-origin endpoints
   (/x/streams/twitch/{login}, /x/streams/twitch/vod/{id}), creates a
   <video> in the slot and plays the proxied HLS master playlist through
   the vendored Shaka Player. The variant list from the JSON (live) or
   from Shaka's parsed manifest (VOD) feeds the quality selector,
   audio-only included. A VOD is seekable (the playlist ends with
   ENDLIST); its position is kept under the rp:pos:tw:{id} localStorage
   key and resumed on the next visit, and k/space toggles playback while
   the arrows seek by five seconds. Nothing here knows Twitch's own
   hosts: every media URL comes from our server and is used unchanged.
   Plain ES2017, no modules.
   Security: the slot and all of its children are built with DOM APIs only
   (createElement / textContent / setAttribute); no HTML is ever parsed
   from strings, and every URL is checked same-origin before it is set. */
(function () {
  "use strict";

  let LOGIN = /^[A-Za-z0-9_]{1,30}$/;
  let VOD_ID = /^[0-9]{1,20}$/;
  let MAX_VARIANTS = 20;

  let slot = null;
  let video = null;
  let player = null;
  let selector = null;
  let variants = [];
  let vodId = null;
  let lastSaveAt = 0;

  function sameOriginUrl(value) {
    if (typeof value !== "string" || value.length === 0 || value.length > 2048) {
      return null;
    }
    try {
      let url = new URL(value, document.baseURI);
      if (url.origin !== window.location.origin) {
        return null;
      }
      return url.href;
    } catch (err) {
      return null;
    }
  }

  function number(value) {
    return typeof value === "number" && isFinite(value) ? value : 0;
  }

  function setText(node, value) {
    node.textContent = value === null || value === undefined ? "" : String(value);
  }

  function setStatus(message) {
    if (!slot) {
      return;
    }
    let status = slot.querySelector(".tw-status");
    if (!status) {
      status = document.createElement("p");
      status.className = "tw-status";
      slot.appendChild(status);
    }
    setText(status, message);
  }

  function variantLabel(variant, index) {
    if (variant.audioOnly) {
      return "Audio only";
    }
    if (variant.height) {
      let rate = number(variant.frameRate);
      return rate > 0 ? variant.height + "p" + Math.round(rate) : variant.height + "p";
    }
    return variant.label || "stream " + index;
  }

  function buildQualitySelector(list) {
    variants = list;
    let select = document.createElement("select");
    select.className = "tw-quality";
    let auto = document.createElement("option");
    auto.value = "";
    setText(auto, "Auto");
    select.appendChild(auto);
    for (let i = 0; i < variants.length && i < MAX_VARIANTS; i += 1) {
      let variant = variants[i];
      let option = document.createElement("option");
      setText(option, variantLabel(variant, i));
      option.value = String(i);
      select.appendChild(option);
    }
    select.addEventListener("change", function () {
      applyQuality(select.value);
    });
    return select;
  }

  /* Shaka may drop variants it cannot play, so the JSON index is only a
     fallback: the track whose bandwidth is closest to the chosen variant
     is the one the user meant. */
  function pickTrack(index) {
    let tracks = player.getVariantTracks();
    let wanted = variants[index];
    if (wanted && number(wanted.bandwidth) > 0) {
      let best = null;
      let bestGap = -1;
      for (let i = 0; i < tracks.length; i += 1) {
        let gap = Math.abs(number(tracks[i].bandwidth) - number(wanted.bandwidth));
        if (bestGap < 0 || gap < bestGap) {
          bestGap = gap;
          best = tracks[i];
        }
      }
      if (best) {
        return best;
      }
    }
    return tracks.length > index ? tracks[index] : null;
  }

  function applyQuality(value) {
    if (!player) {
      return;
    }
    try {
      if (value === "") {
        player.configure({
          abr: { enabled: true },
          manifest: { initialVariantId: undefined },
        });
        return;
      }
      let index = parseInt(value, 10);
      let wanted = isNaN(index) ? null : pickTrack(index);
      if (wanted) {
        player.configure({ abr: { enabled: false } });
        player.selectVariantTrack(wanted, true);
      }
    } catch (err) {
      /* the selector is best effort; playback continues on Auto */
    }
  }

  function loadShaka(onReady, onFail) {
    if (window.shaka) {
      onReady();
      return;
    }
    /* The slot names the versioned URL, which the browser keeps cached;
       the bare one is revalidated (re-downloaded) on every load. */
    let versioned = slot ? sameOriginUrl(slot.getAttribute("data-twitch-shaka-src")) : null;
    let script = document.createElement("script");
    script.src = versioned || "/ui/static/shaka.js";
    script.onload = function () {
      if (window.shaka) {
        onReady();
      } else {
        onFail();
      }
    };
    script.onerror = onFail;
    document.head.appendChild(script);
  }

  function startPlayback(info) {
    let playlist = sameOriginUrl(info.playlistUrl);
    if (!playlist) {
      setStatus("The server did not give a playable URL.");
      return;
    }
    video = document.createElement("video");
    video.controls = true;
    video.autoplay = true;
    video.muted = true;
    slot.insertBefore(video, slot.firstChild);
    const media = video;
    loadShaka(
      function () {
        if (video !== media || !slot) {
          return; // the page was left while Shaka loaded
        }
        if (!window.shaka.Player.isBrowserSupported()) {
          setStatus("This browser does not support HLS playback.");
          return;
        }
        window.shaka.polyfill.installAll();
        player = new window.shaka.Player(video);
        let controls = document.createElement("div");
        controls.className = "tw-controls";
        selector = buildQualitySelector(info.variants || []);
        controls.appendChild(selector);
        slot.appendChild(controls);
        player.addEventListener("error", function (event) {
          setStatus("Playback failed (error " + (event && event.detail ? event.detail.code : "?") + ").");
        });
        player.load(playlist).catch(function () {
          setStatus("Playback failed.");
        });
      },
      function () {
        if (video === media) {
          video.src = playlist;
        }
      }
    );
  }

  function fetchInfo(login) {
    let url = sameOriginUrl("/x/streams/twitch/" + encodeURIComponent(login));
    if (!url) {
      return;
    }
    /* A slow answer for a page the user already left must not start
       playback (or write its status) in the next page's slot. */
    const mine = slot;
    fetch(url, { credentials: "same-origin" })
      .then(function (response) {
        if (slot !== mine) {
          return null;
        }
        if (response.status === 503) {
          setStatus("This channel is offline.");
          return null;
        }
        if (!response.ok) {
          setStatus("This channel could not be loaded.");
          return null;
        }
        return response.json();
      })
      .then(function (info) {
        if (info && info.playlistUrl && slot && slot === mine) {
          startPlayback(info);
        }
      })
      .catch(function () {
        if (slot === mine) {
          setStatus("The stream info request failed.");
        }
      });
  }

  /* --- VOD mode (the slot carries data-twitch-vod) ---------------------- */

  function vodStorageKey(id) {
    return "rp:pos:tw:" + id;
  }

  function storageGet(key) {
    try {
      return window.localStorage.getItem(key);
    } catch (err) {
      /* private mode: nothing is kept and nothing is resumed */
      return null;
    }
  }

  function storageSet(key, value) {
    try {
      window.localStorage.setItem(key, value);
    } catch (err) {
      /* private mode: the resume position is simply not kept */
    }
  }

  function storageRemove(key) {
    try {
      window.localStorage.removeItem(key);
    } catch (err) {
      /* there was nothing to clean up anyway */
    }
  }

  /* Shaka's parsed variant tracks in the shape of the live JSON variants,
     so the same selector and pickTrack logic serve both modes. */
  function trackVariants() {
    let tracks = player.getVariantTracks();
    let list = [];
    for (let i = 0; i < tracks.length; i += 1) {
      let track = tracks[i];
      list.push({
        height: track.height || 0,
        frameRate: typeof track.frameRate === "number" ? track.frameRate : 0,
        bandwidth: track.bandwidth || 0,
        audioOnly: track.type === "audio" && !track.videoId,
      });
    }
    return list;
  }

  /* Position keeping: save every few seconds, drop it when the video is
     watched through, and resume from it when it is loaded again. */
  function savePosition() {
    if (!vodId || !video || video.ended || video.currentTime <= 1) {
      return;
    }
    let now = Date.now();
    if (now - lastSaveAt < 5000) {
      return;
    }
    lastSaveAt = now;
    storageSet(vodStorageKey(vodId), JSON.stringify({ time: video.currentTime }));
  }

  function restorePosition() {
    if (!video || !video.duration) {
      return;
    }
    let raw = storageGet(vodStorageKey(vodId));
    if (!raw) {
      return;
    }
    try {
      let stored = JSON.parse(raw);
      let time = typeof stored.time === "number" ? stored.time : 0;
      if (time > 1 && time < video.duration - 5) {
        video.currentTime = time;
      }
    } catch (err) {
      /* an unreadable resume position is ignored */
    }
  }

  /* k/space toggles play/pause and the arrows seek by five seconds,
     the same keys as on the watch page. */
  function onKeyDown(event) {
    if (!video) {
      return;
    }
    let tag = event.target && event.target.tagName;
    if (tag === "INPUT" || tag === "TEXTAREA" || tag === "SELECT") {
      return;
    }
    if (event.ctrlKey || event.metaKey || event.altKey) {
      return;
    }
    if (event.key === "k" || event.key === " ") {
      event.preventDefault();
      if (video.paused) {
        video.play().catch(function () {
          /* the autoplay policy says no; the user can still click */
        });
      } else {
        video.pause();
      }
    } else if (event.key === "ArrowLeft") {
      event.preventDefault();
      video.currentTime = Math.max(0, video.currentTime - 5);
    } else if (event.key === "ArrowRight") {
      event.preventDefault();
      let limit = video.duration || video.currentTime + 5;
      video.currentTime = Math.min(limit, video.currentTime + 5);
    }
  }

  function startVodPlayback(info) {
    let playlist = sameOriginUrl(info.hls);
    if (!playlist) {
      setStatus("The server did not give a playable URL.");
      return;
    }
    video = document.createElement("video");
    video.controls = true;
    video.autoplay = true;
    video.muted = true;
    slot.insertBefore(video, slot.firstChild);
    const media = video;
    loadShaka(
      function () {
        if (video !== media || !slot) {
          return; // the page was left while Shaka loaded
        }
        if (!window.shaka.Player.isBrowserSupported()) {
          setStatus("This browser does not support HLS playback.");
          return;
        }
        window.shaka.polyfill.installAll();
        player = new window.shaka.Player(video);
        let controls = document.createElement("div");
        controls.className = "tw-controls";
        slot.appendChild(controls);
        player.addEventListener("trackschanged", function () {
          if (player && !selector) {
            selector = buildQualitySelector(trackVariants());
            controls.appendChild(selector);
          }
        });
        player.addEventListener("error", function (event) {
          setStatus("Playback failed (error " + (event && event.detail ? event.detail.code : "?") + ").");
        });
        player
          .load(playlist)
          .then(function () {
            restorePosition();
          })
          .catch(function () {
            setStatus("Playback failed.");
          });
        video.addEventListener("timeupdate", savePosition);
        video.addEventListener("ended", function () {
          storageRemove(vodStorageKey(vodId));
        });
        document.addEventListener("keydown", onKeyDown);
      },
      function () {
        if (video === media) {
          video.src = playlist;
        }
      }
    );
  }

  function fetchVodInfo(id) {
    let url = sameOriginUrl("/x/streams/twitch/vod/" + encodeURIComponent(id));
    if (!url) {
      return;
    }
    const mine = slot;
    fetch(url, { credentials: "same-origin" })
      .then(function (response) {
        if (slot !== mine) {
          return null;
        }
        if (response.status === 404) {
          setStatus("This video is not available. It may have been deleted.");
          return null;
        }
        if (response.status === 503) {
          setStatus("Twitch is busy right now. Please reload in a minute.");
          return null;
        }
        if (!response.ok) {
          setStatus("This video could not be loaded.");
          return null;
        }
        return response.json();
      })
      .then(function (info) {
        if (info && info.hls && slot && slot === mine) {
          startVodPlayback(info);
        }
      })
      .catch(function () {
        if (slot === mine) {
          setStatus("The video info request failed.");
        }
      });
  }

  function renderSince() {
    let spans = document.querySelectorAll(".live-since[data-start-ms]");
    for (let i = 0; i < spans.length; i += 1) {
      let span = spans[i];
      let started = parseInt(span.getAttribute("data-start-ms"), 10);
      if (!isFinite(started)) {
        continue;
      }
      let elapsed = Math.max(0, Math.floor((Date.now() - started) / 1000));
      if (elapsed < 60) {
        setText(span, "just now");
      } else if (elapsed < 3600) {
        setText(span, Math.floor(elapsed / 60) + " min");
      } else if (elapsed < 86400) {
        setText(span, Math.floor(elapsed / 3600) + " h");
      } else {
        setText(span, Math.floor(elapsed / 86400) + " d");
      }
    }
  }

  function mount() {
    if (slot) {
      return;
    }
    let vodTarget = document.querySelector(".player-slot[data-twitch-vod]");
    if (vodTarget) {
      let id = vodTarget.getAttribute("data-twitch-vod") || "";
      if (!VOD_ID.test(id)) {
        return;
      }
      slot = vodTarget;
      vodId = id;
      fetchVodInfo(id);
      return;
    }
    let target = document.querySelector(".player-slot[data-twitch-login]");
    if (!target) {
      return;
    }
    let login = target.getAttribute("data-twitch-login") || "";
    if (!LOGIN.test(login)) {
      return;
    }
    slot = target;
    renderSince();
    fetchInfo(login);
  }

  function unmount() {
    if (!slot) {
      return;
    }
    document.removeEventListener("keydown", onKeyDown);
    if (player) {
      try {
        player.destroy();
      } catch (err) {
        /* the page is going away anyway */
      }
      player = null;
    }
    video = null;
    selector = null;
    slot = null;
    variants = [];
    vodId = null;
    lastSaveAt = 0;
  }

  /* htmx swaps replace the body: tear the player down before a boosted
     swap takes the slot away, and mount again after settling. */
  document.addEventListener("htmx:beforeSwap", function (event) {
    if (event.detail && event.detail.boosted) {
      unmount();
    }
  });
  document.addEventListener("htmx:afterSettle", mount);
  /* Back/forward restores the page without htmx:beforeSwap: a slot the
     restore took away still had its Shaka player (a live one keeps
     refreshing its playlist); release it. */
  document.addEventListener("htmx:historyRestore", function () {
    if (slot && !slot.isConnected) {
      unmount();
    }
    /* back-restore-1: the restored page gets no htmx:afterSettle; mount
       its player here. */
    mount();
  });

  if (document.readyState === "loading") {
    document.addEventListener("DOMContentLoaded", mount);
  } else {
    mount();
  }
})();
