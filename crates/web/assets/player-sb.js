/* SponsorBlock segments, skip controls and chapter seeking for the
   watch-page player (5d-4). A companion island to player.js: it listens
   for the "rp:player-ready" event that player.js dispatches (bubbling) on
   #player-slot — the listener lives on document so it is registered once
   for the whole page and reacts to every player built on any slot — or
   reads slot.rpReady when the player became ready before this script ran.
   It adds the segment bar, the skip controls and the in-place chapter
   seeking. Plain ES2017, no modules. Security: all DOM is built with
   createElement / textContent / setAttribute; no HTML is ever parsed from
   strings, and nothing here throws. */
(function () {
  "use strict";

  var slot = null;
  var video = null;
  var videoId = null;

  /* Storage may throw (private mode, blocked storage); the controls must
     work without it, so every access is wrapped. */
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

  /* --- SponsorBlock + chapters --- */
  var SB_CATEGORIES = ["sponsor", "selfpromo", "interaction", "intro", "outro", "preview",
    "music_offtopic", "filler"];
  var SB_DEFAULTS = { sponsor: "auto", selfpromo: "manual", interaction: "manual", intro: "manual",
    outro: "manual", preview: "manual", music_offtopic: "manual", filler: "off" };
  var SB_MODES = ["auto", "manual", "off"];
  /* What people see (ux-6): the API's category keys stay internal. */
  var SB_INFO = {
    sponsor: ["Sponsor", "Paid promotion or ad reads"],
    selfpromo: ["Self-promotion", "Merch, Patreon, the creator's other work"],
    interaction: ["Like and subscribe", "Reminders to like, subscribe or follow"],
    intro: ["Intro", "Intro animation or opening sequence"],
    outro: ["Endcards and credits", "End screens and closing credits"],
    preview: ["Preview or recap", "Clips of what's coming or what happened"],
    music_offtopic: ["Non-music part", "Talking in music videos"],
    filler: ["Filler", "Tangents and jokes not needed for the main content"]
  };
  var SB_MODE_NAMES = { auto: "Skip", manual: "Ask", off: "Off" };
  var sbLegend = null;

  function sbName(category) {
    var info = SB_INFO[category];
    return info ? info[0] : category;
  }
  var sbPrefs = {};
  var sbSegments = [];
  var sbChapters = [];
  var sbBar = null;
  var sbToastBox = null;
  var sbToastMsg = null;
  var sbToastBtn = null;
  var sbToastTimer = 0;
  var sbManual = null;
  var sbButtonAction = null;

  /* Prefs live in localStorage under "rp:sb"; unknown keys and values are
     ignored so a corrupt or foreign entry never changes the defaults. */
  function sbLoadPrefs() {
    var prefs = {};
    for (var i = 0; i < SB_CATEGORIES.length; i++) {
      prefs[SB_CATEGORIES[i]] = SB_DEFAULTS[SB_CATEGORIES[i]];
    }
    var raw = storageGet("rp:sb");
    if (!raw) {
      return prefs;
    }
    try {
      var stored = JSON.parse(raw);
      if (stored && typeof stored === "object" && !Array.isArray(stored)) {
        for (var j = 0; j < SB_CATEGORIES.length; j++) {
          var mode = stored[SB_CATEGORIES[j]];
          if (SB_MODES.indexOf(mode) >= 0) {
            prefs[SB_CATEGORIES[j]] = mode;
          }
        }
      }
    } catch (err) { /* unreadable prefs: keep the defaults */ }
    return prefs;
  }

  /* Fetch the relayed segments for every non-off category. A failure means
     no segments, silently: the player keeps playing. */
  function sbFetch() {
    var enabled = [];
    for (var i = 0; i < SB_CATEGORIES.length; i++) {
      if (sbPrefs[SB_CATEGORIES[i]] !== "off") {
        enabled.push(SB_CATEGORIES[i]);
      }
    }
    if (!enabled.length) {
      sbSegments = [];
      sbManual = null;
      sbHideControls();
      rebuildSegbar();
      return;
    }
    var url = "/sponsors/" + videoId + "?category=" +
      encodeURIComponent(JSON.stringify(enabled));
    /* The segments of a video the player already left must not land on
       the next one (a quick boosted navigation). */
    const mine = video;
    fetch(url, { credentials: "same-origin" })
      .then(function (response) {
        if (!response.ok) {
          throw new Error("http " + response.status);
        }
        return response.json();
      })
      .then(function (data) {
        if (video !== mine) {
          return;
        }
        var segments = [];
        var list = data && data.segments;
        if (Array.isArray(list)) {
          for (var i = 0; i < list.length; i++) {
            var entry = list[i];
            var range = entry && entry.segment;
            var start = range && range[0];
            var end = range && range[1];
            if (entry.actionType !== "skip") {
              continue; // only skip segments are supported
            }
            if (SB_CATEGORIES.indexOf(entry.category) < 0) {
              continue;
            }
            if (typeof start !== "number" || typeof end !== "number" ||
                !isFinite(start) || !isFinite(end) || end <= start) {
              continue;
            }
            segments.push({ start: start, end: end, category: entry.category, skipped: false });
          }
        }
        sbSegments = segments;
        sbManual = null;
        sbHideControls();
        rebuildSegbar();
      })
      .catch(function () {
        if (video !== mine) {
          return;
        }
        sbSegments = [];
        sbManual = null;
        sbHideControls();
        rebuildSegbar();
      });
  }

  /* The segment bar sits directly under the video inside the shell: one
     positioned piece per segment, one tick per chapter start. */
  function rebuildSegbar() {
    if (!sbBar) {
      return;
    }
    while (sbBar.firstChild) {
      sbBar.removeChild(sbBar.firstChild);
    }
    rebuildLegend();
    if (!video || !isFinite(video.duration) || video.duration <= 0) {
      return;
    }
    var duration = video.duration;
    for (var i = 0; i < sbSegments.length; i++) {
      var seg = sbSegments[i];
      if (sbPrefs[seg.category] === "off") {
        continue;
      }
      var piece = document.createElement("div");
      piece.setAttribute("class", "seg seg-" + seg.category);
      piece.setAttribute("title", sbName(seg.category));
      piece.style.left = (seg.start / duration) * 100 + "%";
      piece.style.width = ((seg.end - seg.start) / duration) * 100 + "%";
      sbBar.appendChild(piece);
    }
    for (var j = 0; j < sbChapters.length; j++) {
      var chapter = sbChapters[j];
      var tick = document.createElement("span");
      tick.setAttribute("class", "chap");
      tick.setAttribute("title", chapter.title);
      tick.style.left = (chapter.start / duration) * 100 + "%";
      sbBar.appendChild(tick);
    }
  }

  /* The legend under the controls row: one swatch per category this
     video has segments for, plus the chapter tick when it has chapters. */
  function rebuildLegend() {
    if (!sbLegend) {
      return;
    }
    while (sbLegend.firstChild) {
      sbLegend.removeChild(sbLegend.firstChild);
    }
    var seen = [];
    for (var i = 0; i < sbSegments.length; i++) {
      var category = sbSegments[i].category;
      if (sbPrefs[category] !== "off" && seen.indexOf(category) < 0) {
        seen.push(category);
      }
    }
    if (!seen.length && !sbChapters.length) {
      return;
    }
    var intro = document.createElement("span");
    intro.textContent = "Marked in the bar under the video:";
    sbLegend.appendChild(intro);
    for (var c = 0; c < SB_CATEGORIES.length; c++) {
      if (seen.indexOf(SB_CATEGORIES[c]) >= 0) {
        sbLegend.appendChild(legendItem("seg-" + SB_CATEGORIES[c], sbName(SB_CATEGORIES[c])));
      }
    }
    if (sbChapters.length) {
      sbLegend.appendChild(legendItem("seg-chapter", "Chapter start"));
    }
  }
  function legendItem(swatchClass, text) {
    var item = document.createElement("span");
    var swatch = document.createElement("span");
    swatch.setAttribute("class", "seg-swatch " + swatchClass);
    item.appendChild(swatch);
    item.appendChild(document.createTextNode(text));
    return item;
  }

  function sbHideControls() {
    if (sbToastTimer) {
      clearTimeout(sbToastTimer);
      sbToastTimer = 0;
    }
    sbButtonAction = null;
    if (sbToastMsg) {
      sbToastMsg.textContent = "";
      sbToastBtn.textContent = "";
      sbToastBtn.disabled = true;
    }
    if (sbToastBox) {
      sbToastBox.classList.remove("player-sb-active");
    }
  }

  /* One toast box with a message and a single action button (Undo after an
     auto-skip, "Skip <category>" while inside a manual segment). */
  function sbShowControls(message, label, action) {
    sbButtonAction = action;
    sbToastMsg.textContent = message;
    sbToastBtn.textContent = label;
    sbToastBtn.disabled = false;
    sbToastBox.classList.add("player-sb-active");
    if (message) {
      if (sbToastTimer) {
        clearTimeout(sbToastTimer);
      }
      sbToastTimer = setTimeout(sbHideControls, 6000);
    }
  }

  function sbOnTime() {
    if (!video || !sbSegments.length) {
      if (sbManual) {
        sbManual = null;
        sbHideControls();
      }
      return;
    }
    var time = video.currentTime;
    for (var i = 0; i < sbSegments.length; i++) {
      var seg = sbSegments[i];
      if (time >= seg.start && time < seg.end) {
        if (sbPrefs[seg.category] === "auto" && !seg.skipped) {
          seg.skipped = true;
          sbShowControls("Skipped " + sbName(seg.category), "Undo", function () {
            if (video) {
              video.currentTime = seg.start;
            }
          });
          video.currentTime = seg.end;
        } else if (sbPrefs[seg.category] === "manual") {
          if (sbManual !== seg) {
            sbManual = seg;
            sbShowControls("", "Skip " + sbName(seg.category), function () {
              if (video) {
                video.currentTime = seg.end;
              }
            });
          }
          if (sbToastTimer) {
            clearTimeout(sbToastTimer);
            sbToastTimer = 0;
          }
        }
        return;
      }
    }
    if (sbManual) {
      sbManual = null;
      sbHideControls();
    }
  }

  /* One <select> per category; a change applies at once and refetches only
     when a category moves from off to on. */
  function sbOnSettingChange(event) {
    var select = event.currentTarget;
    var category = select.getAttribute("data-category");
    var mode = select.value;
    if (SB_CATEGORIES.indexOf(category) < 0 || SB_MODES.indexOf(mode) < 0) {
      return;
    }
    var wasOff = sbPrefs[category] === "off";
    sbPrefs[category] = mode;
    storageSet("rp:sb", JSON.stringify(sbPrefs));
    if (wasOff && mode !== "off") {
      sbFetch();
      return;
    }
    if (sbManual && sbManual.category === category) {
      sbManual = null;
    }
    sbHideControls();
    rebuildSegbar();
  }

  function sbBuildControls(shell) {
    var toast = document.createElement("div");
    toast.setAttribute("class", "player-sb-toast");
    sbToastBox = toast;
    sbToastMsg = document.createElement("span");
    sbToastMsg.setAttribute("class", "player-sb-toast-text");
    sbToastBtn = document.createElement("button");
    sbToastBtn.setAttribute("class", "player-sb-toast-btn");
    sbToastBtn.setAttribute("type", "button");
    sbToastBtn.disabled = true;
    sbToastBtn.addEventListener("click", function () {
      if (sbButtonAction) {
        sbButtonAction();
      }
      sbHideControls();
    });
    toast.appendChild(sbToastMsg);
    toast.appendChild(sbToastBtn);
    shell.appendChild(toast);

    var details = document.createElement("details");
    details.setAttribute("class", "player-settings");
    var summary = document.createElement("summary");
    summary.textContent = "Skip settings";
    details.appendChild(summary);
    var help = document.createElement("p");
    help.setAttribute("class", "player-settings-help");
    help.textContent = "Parts of videos marked by SponsorBlock viewers. " +
      "Skip jumps over them, Ask shows a Skip button, Off ignores them.";
    details.appendChild(help);
    for (var i = 0; i < SB_CATEGORIES.length; i++) {
      var category = SB_CATEGORIES[i];
      var row = document.createElement("label");
      row.setAttribute("class", "player-settings-row");
      var label = document.createElement("span");
      label.setAttribute("class", "player-settings-label");
      var name = document.createElement("span");
      name.setAttribute("class", "player-settings-name");
      var swatch = document.createElement("span");
      swatch.setAttribute("class", "seg-swatch seg-" + category);
      name.appendChild(swatch);
      name.appendChild(document.createTextNode(sbName(category)));
      label.appendChild(name);
      var note = document.createElement("small");
      note.textContent = SB_INFO[category] ? SB_INFO[category][1] : "";
      label.appendChild(note);
      row.appendChild(label);
      var select = document.createElement("select");
      select.setAttribute("class", "player-sb-select");
      select.setAttribute("data-category", category);
      for (var m = 0; m < SB_MODES.length; m++) {
        var option = document.createElement("option");
        option.value = SB_MODES[m];
        option.textContent = SB_MODE_NAMES[SB_MODES[m]];
        select.appendChild(option);
      }
      select.value = sbPrefs[category];
      select.addEventListener("change", sbOnSettingChange);
      row.appendChild(select);
      details.appendChild(row);
    }
    /* In the page's row under the video when there is one (first, before
       the pickers), else at the bottom of the shell. */
    var controls = document.getElementById("player-controls");
    if (controls) {
      var old = controls.querySelector(".player-settings");
      if (old) {
        controls.removeChild(old);
      }
      controls.insertBefore(details, controls.firstChild);
      /* The legend is the row's next sibling; a rebuilt player reuses it. */
      var next = controls.nextElementSibling;
      if (next && next.classList.contains("player-sb-legend")) {
        sbLegend = next;
      } else {
        sbLegend = document.createElement("div");
        sbLegend.setAttribute("class", "player-sb-legend");
        controls.parentNode.insertBefore(sbLegend, controls.nextSibling);
      }
    } else {
      sbLegend = null;
      shell.appendChild(details);
    }
  }

  function sbAttachChapters(chapters) {
    sbChapters = [];
    if (Array.isArray(chapters)) {
      for (var i = 0; i < chapters.length; i++) {
        var chapter = chapters[i];
        var start = chapter && chapter.start;
        if (chapter && typeof start === "number" && isFinite(start) && start >= 0) {
          var title = typeof chapter.title === "string" ? chapter.title : "";
          sbChapters.push({ start: start, title: title });
        }
      }
    }
    /* The server-rendered chapter links become in-place seeks when the
       player exists; without a player the links keep their URL behaviour. */
    var links = document.querySelectorAll("a.chapter-time");
    for (var j = 0; j < links.length; j++) {
      if (links[j].getAttribute("data-rp-bound") === "1") {
        continue;
      }
      links[j].setAttribute("data-rp-bound", "1");
      (function (link) {
        link.addEventListener("click", function (event) {
          if (!video || !isFinite(video.duration)) {
            return;
          }
          var href = link.getAttribute("href") || "";
          var time = NaN;
          try {
            time = parseFloat(new URL(href, window.location.href).searchParams.get("t"));
          } catch (err) { /* an unparseable href keeps the link behaviour */ }
          if (!isFinite(time) || time < 0) {
            return;
          }
          event.preventDefault();
          video.currentTime = Math.max(0, Math.min(video.duration, time));
          try {
            window.history.replaceState(null, "", href);
          } catch (err) { /* replaceState can throw on exotic origins */ }
        });
      })(links[j]);
    }
    rebuildSegbar();
  }

  /* Called once per built player (Shaka or native path). */
  function startSb(chapters) {
    if (!video) {
      return;
    }
    sbPrefs = sbLoadPrefs();
    var shell = video.parentNode;
    if (!shell) {
      return;
    }
    var bar = document.createElement("div");
    bar.setAttribute("class", "player-segbar");
    bar.setAttribute("aria-hidden", "true");
    bar.addEventListener("click", function (event) {
      if (!video || !isFinite(video.duration) || video.duration <= 0) {
        return;
      }
      var rect = bar.getBoundingClientRect();
      if (rect.width <= 0) {
        return;
      }
      var fraction = (event.clientX - rect.left) / rect.width;
      video.currentTime = Math.max(0, Math.min(video.duration, fraction * video.duration));
    });
    sbBar = bar;
    shell.insertBefore(bar, video.nextSibling);
    sbBuildControls(shell);
    sbAttachChapters(chapters);
    video.addEventListener("timeupdate", sbOnTime);
    video.addEventListener("durationchange", function () {
      if (isFinite(video.duration) && video.duration > 0) {
        rebuildSegbar();
      }
    });
    sbFetch();
  }

  /* One call per built player (Shaka or native path, including the
     fallback and retry re-dispatches): adopt the new video and rebuild the
     controls fresh; the old controls live in the slot and shells that
     player.js already cleared. */
  function ready(detail) {
    if (!detail || !detail.video) {
      return;
    }
    video = detail.video;
    videoId = detail.id || slot.getAttribute("data-video-id");
    var payload = detail.payload;
    startSb(payload && payload.chapters ? payload.chapters : null);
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
}());
