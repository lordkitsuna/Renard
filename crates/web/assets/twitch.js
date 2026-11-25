/* The Twitch watch-page player island: fills the .player-slot of
   /ui/tw/{login}. The page marks the slot with data-twitch-login; this
   script fetches the stream info from /x/streams/twitch/{login} (our own
   endpoint, served on the same origin), creates a <video> in the slot and
   plays the proxied HLS master playlist through the vendored Shaka Player.
   The variant list from the JSON feeds the quality selector, audio-only
   included. Nothing here knows Twitch's own hosts: every media URL comes
   from our server and is used unchanged. Plain ES2017, no modules.
   Security: the slot and all of its children are built with DOM APIs only
   (createElement / textContent / setAttribute); no HTML is ever parsed
   from strings, and every URL is checked same-origin before it is set. */
(function () {
  "use strict";

  let LOGIN = /^[A-Za-z0-9_]{1,30}$/;
  let MAX_VARIANTS = 20;

  let slot = null;
  let video = null;
  let player = null;
  let selector = null;
  let variants = [];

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
    let script = document.createElement("script");
    script.src = "/ui/static/shaka.js";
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
    loadShaka(
      function () {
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
        video.src = playlist;
      }
    );
  }

  function fetchInfo(login) {
    let url = sameOriginUrl("/x/streams/twitch/" + encodeURIComponent(login));
    if (!url) {
      return;
    }
    fetch(url, { credentials: "same-origin" })
      .then(function (response) {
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
        if (info && info.playlistUrl && slot) {
          startPlayback(info);
        }
      })
      .catch(function () {
        setStatus("The stream info request failed.");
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
  }

  /* htmx swaps replace the body: tear the player down before a boosted
     swap takes the slot away, and mount again after settling. */
  document.addEventListener("htmx:beforeSwap", function (event) {
    if (event.detail && event.detail.boosted) {
      unmount();
    }
  });
  document.addEventListener("htmx:afterSettle", mount);

  if (document.readyState === "loading") {
    document.addEventListener("DOMContentLoaded", mount);
  } else {
    mount();
  }
})();
