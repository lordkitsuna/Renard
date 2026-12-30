/* The Twitch live-chat island (twitch-chat-2b).
   Mounts on `.twitch-chat[data-chat-url]`, opens one EventSource against
   the channel's `/x/chat/twitch/{login}` stream and renders ChatEvent JSON.

   Security rules (see docs/inventory/twitch-chat.md):
   - every server- or chat-supplied string reaches the DOM through
     textContent/createElement only; never innerHTML;
   - emote ranges are CODE POINT indices (end inclusive) into the text, so
     the text is split with Array.from and re-assembled as nodes;
   - a name color is used only when it is exactly `#rrggbb`; very dark
     colors are brightened so they stay readable on the dark theme;
   - an emote id is used in a proxy URL only when it is `[A-Za-z0-9_-]+`.

   ui.js loads the script from the chat section's `data-island-src`
   marker (htmx strips `<script>` from boosted swaps); should it ever be
   evaluated again, the window guard below makes that a no-op, exactly
   like the player island's single-load rule. The script mounts itself
   on every settled page. */
(function () {
  "use strict";
  if (window.rpChatLoaded) {
    return;
  }
  window.rpChatLoaded = true;

  /* At most this many message nodes stay in the list; older ones are
     dropped as new ones arrive. */
  const MAX_NODES = 200;
  /* At most this many message ids keep their display name for reply
     lines; the oldest are forgotten first. */
  const MAX_NAMES = 2000;
  /* How far from the bottom still counts as "at the bottom". */
  const BOTTOM_SLACK = 24;
  const HIDDEN_KEY = "rp:chatHidden";
  /* Twitch only, for now: the emote CDN behind the image proxy. */
  const EMOTE_HOST = "static-cdn.jtvnw.net";
  const EMOTE_ID = /^[A-Za-z0-9_-]+$/;
  const HEX_COLOR = /^#[0-9a-fA-F]{6}$/;
  const NOTICE_KINDS = {
    sub: 1,
    resub: 1,
    subgift: 1,
    raid: 1,
    announcement: 1,
    other: 1
  };

  let section = null;
  let list = null;
  let statusEl = null;
  let tagsEl = null;
  let toggleEl = null;
  let newBtn = null;
  let source = null;
  let proxyBase = null;
  /* Chat assets (twitch-chat-3): badge and third-party emote maps, fetched
     once per mounted panel after the stream opened; null until they arrive
     (and forever after a failed fetch: silently no badges/emotes). */
  let assetsUrl = null;
  let assets = null;
  let assetsLoading = false;
  /* Rendered message rows with their payloads, so the late-arriving assets
     can rebuild them; entries for detached nodes are dropped lazily. */
  const rendered = new Map();
  /* displayName cache so a reply line can name the user it answers. */
  let names = new Map();
  /* Active room tags: key -> label text. */
  let tags = new Map();
  let pending = 0;
  let atBottom = true;

  function setText(node, value) {
    if (node) {
      node.textContent = value;
    }
  }

  function setStatus(message) {
    setText(statusEl, message);
  }

  /* localStorage is a nicety: the page must work without it. */
  function readHidden() {
    try {
      return window.localStorage.getItem(HIDDEN_KEY) === "1";
    } catch (err) {
      return false;
    }
  }

  function writeHidden(hidden) {
    try {
      window.localStorage.setItem(HIDDEN_KEY, hidden ? "1" : "0");
    } catch (err) {
      /* storage disabled or full: the toggle just is not remembered. */
    }
  }

  /* The `#rrggbb` the user picked, brightened when it is too dark to
     read on the dark theme. Anything else falls back to the muted text
     color and is never pasted into a style. */
  function nameColor(color) {
    if (typeof color !== "string" || !HEX_COLOR.test(color)) {
      return null;
    }
    let red = parseInt(color.slice(1, 3), 16);
    let green = parseInt(color.slice(3, 5), 16);
    let blue = parseInt(color.slice(5, 7), 16);
    const lightest = Math.max(red, green, blue);
    if (lightest < 96) {
      red = red + Math.round((232 - red) * 0.65);
      green = green + Math.round((237 - green) * 0.65);
      blue = blue + Math.round((242 - blue) * 0.65);
    }
    return (
      "#" +
      [red, green, blue]
        .map((c) => Math.min(255, c).toString(16).padStart(2, "0"))
        .join("")
    );
  }

  /* An emote's own image URL (YouTube emoji): the server sends it already
     rewritten to a proxy URL, so only a same-site path or an http(s) URL
     is taken; anything else falls back to the text. */
  function emoteUrl(emote) {
    const url = emote.url;
    if (typeof url !== "string") {
      return null;
    }
    return /^(https?:\/\/|\/[^/])/.test(url) ? url : null;
  }

  /* The proxied emote image URL, or null when the id is not a plain
     id or the page was rendered without a proxy base (a signing secret
     is set, and only the server could sign the URL). */
  function emoteSrc(id) {
    if (!proxyBase || !EMOTE_ID.test(id)) {
      return null;
    }
    return (
      proxyBase +
      "/emoticons/v2/" +
      id +
      "/default/dark/1.0?host=" +
      EMOTE_HOST
    );
  }

  /* Append the message text as text nodes plus <img> nodes, splitting on
     code points (emote ranges are code point indices, end inclusive).
     Overlapping or out-of-range emotes are skipped and stay text.
     Third-party emotes (twitch-chat-3): inside each run that no native
     emote range covers, whitespace-delimited tokens that exactly (and
     case-sensitively) match an asset code become <img>; a zero-width
     asset overlays the emote image before it. */
  function appendText(parent, text, emotes, thirdParty) {
    const chars = Array.from(String(text || ""));
    const state = { lastEmote: null };
    if (!Array.isArray(emotes) || emotes.length === 0) {
      appendRun(parent, chars, thirdParty, state);
      return;
    }
    const sorted = emotes
      .filter(
        (emote) =>
          emote &&
          typeof emote.id === "string" &&
          Number.isInteger(emote.start) &&
          Number.isInteger(emote.end) &&
          emote.start >= 0 &&
          emote.end >= emote.start &&
          emote.end < chars.length
      )
      .sort((a, b) => a.start - b.start);
    let pos = 0;
    for (const emote of sorted) {
      if (emote.start < pos) {
        continue;
      }
      appendRun(parent, chars.slice(pos, emote.start), thirdParty, state);
      const emoteText = chars.slice(emote.start, emote.end + 1).join("");
      const src = emoteUrl(emote) || emoteSrc(emote.id);
      if (src) {
        const img = document.createElement("img");
        img.className = "chat-emote";
        img.alt = emoteText;
        img.loading = "lazy";
        img.src = src;
        parent.appendChild(img);
        state.lastEmote = img;
      } else {
        parent.appendChild(document.createTextNode(emoteText));
      }
      pos = emote.end + 1;
    }
    appendRun(parent, chars.slice(pos), thirdParty, state);
  }

  /* One text run between native emotes: plain tokens accumulate into a
     single text node, tokens matching an asset code become images. */
  function appendRun(parent, chars, thirdParty, state) {
    if (chars.length === 0) {
      return;
    }
    if (!thirdParty) {
      parent.appendChild(document.createTextNode(chars.join("")));
      return;
    }
    let plain = "";
    const flush = () => {
      if (plain !== "") {
        parent.appendChild(document.createTextNode(plain));
        plain = "";
      }
    };
    for (const token of chars.join("").split(/(\s+)/)) {
      if (token === "") {
        continue;
      }
      const asset =
        Object.prototype.hasOwnProperty.call(thirdParty, token) &&
        thirdParty[token] &&
        typeof thirdParty[token].url === "string" &&
        usableProxyUrl(thirdParty[token].url)
          ? thirdParty[token]
          : null;
      if (!asset) {
        plain += token;
        continue;
      }
      flush();
      const img = document.createElement("img");
      img.className = asset.zeroWidth
        ? "chat-emote chat-emote-zw"
        : "chat-emote chat-emote-3p";
      img.alt = token;
      img.loading = "lazy";
      img.src = asset.url;
      if (asset.zeroWidth && state.lastEmote && state.lastEmote.parentNode === parent) {
        const wrapper = document.createElement("span");
        wrapper.className = "chat-emote-overlay";
        parent.replaceChild(wrapper, state.lastEmote);
        wrapper.appendChild(state.lastEmote);
        wrapper.appendChild(img);
      } else {
        parent.appendChild(img);
      }
      state.lastEmote = img;
    }
    flush();
  }

  /* Asset URLs come from our own route already proxied; anything not
     same-origin is never loaded. */
  function usableProxyUrl(url) {
    if (url.charAt(0) === "/") {
      return true;
    }
    try {
      return new URL(url, window.location.origin).origin === window.location.origin;
    } catch (err) {
      return false;
    }
  }

  /* The node's `data-badges` (JSON `[{name, version}]`) drives the badge
     images; a badge whose `<name>/<version>` key the assets do not carry
     is skipped. */
  function appendBadges(parent, badgesJson) {
    if (!assets) {
      return;
    }
    let badges = null;
    try {
      badges = JSON.parse(badgesJson || "[]");
    } catch (err) {
      return;
    }
    if (!Array.isArray(badges)) {
      return;
    }
    for (const badge of badges) {
      if (!badge || typeof badge.name !== "string" || typeof badge.version !== "string") {
        continue;
      }
      const key = badge.name + "/" + badge.version;
      const url = Object.prototype.hasOwnProperty.call(assets.badges, key)
        ? assets.badges[key]
        : null;
      if (typeof url !== "string" || !usableProxyUrl(url)) {
        continue;
      }
      const img = document.createElement("img");
      img.className = "chat-badge";
      img.alt = badge.name;
      img.loading = "lazy";
      img.src = url;
      parent.appendChild(img);
    }
  }

  /* Once the assets arrive, the messages rendered without them are
     rebuilt in place (badge spans and text runs only). */
  function rerenderMessages() {
    for (const [node, message] of rendered) {
      if (!node.isConnected) {
        rendered.delete(node);
        continue;
      }
      const badges = node.querySelector(".chat-badges");
      if (badges) {
        badges.replaceChildren();
        appendBadges(badges, node.getAttribute("data-badges"));
      }
      const body = node.querySelector(".chat-text");
      if (body) {
        body.replaceChildren();
        appendText(body, message.text, message.emotes, assets ? assets.emotes : null);
      }
    }
  }

  /* One assets fetch per mounted panel, after the SSE stream opened; a
     failure just means no badges and no third-party emotes. */
  function fetchAssets() {
    const url = assetsUrl ? chatUrl(assetsUrl) : null;
    if (!url || assets || assetsLoading || typeof window.fetch !== "function") {
      return;
    }
    assetsLoading = true;
    /* The maps of a panel the user already left are not this one's. */
    const mine = section;
    window
      .fetch(url, { credentials: "same-origin" })
      .then((response) => (response.ok ? response.json() : null))
      .then((data) => {
        if (section !== mine) {
          return;
        }
        assetsLoading = false;
        if (!data || typeof data !== "object") {
          return;
        }
        assets = {
          badges: data.badges && typeof data.badges === "object" ? data.badges : {},
          emotes: data.emotes && typeof data.emotes === "object" ? data.emotes : {}
        };
        rerenderMessages();
      })
      .catch(() => {
        if (section === mine) {
          assetsLoading = false;
        }
      });
  }


  /* Drop the oldest nodes so one long-lived channel cannot grow the
     list forever. */
  function trimList() {
    while (list && list.childElementCount > MAX_NODES) {
      const oldest = list.firstElementChild;
      if (!oldest) {
        break;
      }
      oldest.remove();
    }
  }

  /* Rows rendered in one go (a replay page) stick the view to the bottom
     once at the end: reading scrollHeight after each append would lay the
     list out again for every row. */
  let scrollHeld = false;
  let scrollOwed = false;
  function withHeldScroll(render) {
    if (scrollHeld) {
      render();
      return;
    }
    scrollHeld = true;
    try {
      render();
    } finally {
      scrollHeld = false;
    }
    if (scrollOwed) {
      scrollOwed = false;
      if (atBottom && list) {
        list.scrollTop = list.scrollHeight;
      }
    }
  }

  /* A new node sticks the view to the bottom only while the user is at
     the bottom; scrolling up stops the follow and arms the button. */
  function appendNode(node) {
    if (!list) {
      return;
    }
    list.appendChild(node);
    trimList();
    if (atBottom) {
      if (scrollHeld) {
        scrollOwed = true;
      } else {
        list.scrollTop = list.scrollHeight;
      }
    } else {
      pending += 1;
      setText(newBtn, pending + " new messages");
      if (newBtn) {
        newBtn.hidden = false;
      }
    }
  }

  function jumpToBottom() {
    pending = 0;
    if (newBtn) {
      newBtn.hidden = true;
    }
    if (list) {
      atBottom = true;
      list.scrollTop = list.scrollHeight;
    }
  }

  function renderMessage(message) {
    if (!message || typeof message.text !== "string") {
      return;
    }
    const login = typeof message.login === "string" ? message.login : "";
    const display =
      typeof message.displayName === "string" && message.displayName
        ? message.displayName
        : login || "unknown";
    if (message.id) {
      names.set(String(message.id), display);
      if (names.size > MAX_NAMES) {
        names.delete(names.keys().next().value);
      }
    }
    const row = document.createElement("div");
    row.className = message.isAction ? "chat-msg chat-action" : "chat-msg";
    if (message.id) {
      row.setAttribute("data-msg-id", String(message.id));
    }
    if (login) {
      row.setAttribute("data-user", login.toLowerCase());
    }
    /* Badges land here in twitch-chat-3; keep them on the node. */
    row.setAttribute("data-badges", JSON.stringify(message.badges || []));
    if (message.replyTo && names.has(String(message.replyTo))) {
      const reply = document.createElement("div");
      reply.className = "chat-reply";
      reply.textContent = "\u21aa @" + names.get(String(message.replyTo));
      row.appendChild(reply);
    }
    const color = nameColor(message.color);
    const name = document.createElement("span");
    name.className = "chat-name";
    name.textContent = display;
    if (color) {
      name.style.color = color;
    }
    const body = document.createElement("span");
    body.className = "chat-text";
    appendText(body, message.text, message.emotes, assets ? assets.emotes : null);
    if (message.isAction) {
      if (color) {
        name.style.color = color;
        body.style.color = color;
      }
      body.className = "chat-text chat-action-text";
    }
    const badges = document.createElement("span");
    badges.className = "chat-badges";
    appendBadges(badges, row.getAttribute("data-badges"));
    row.appendChild(badges);
    row.appendChild(name);
    row.appendChild(document.createTextNode(": "));
    row.appendChild(body);
    appendNode(row);
    if (rendered.size > MAX_NODES) {
      for (const node of rendered.keys()) {
        if (!node.isConnected) {
          rendered.delete(node);
        }
      }
    }
    rendered.set(row, message);
  }

  function renderNotice(notice) {
    if (!notice || typeof notice.text !== "string") {
      return;
    }
    const kind = typeof notice.kind === "string" && NOTICE_KINDS[notice.kind]
      ? notice.kind
      : "other";
    const row = document.createElement("div");
    row.className = "chat-notice chat-notice-" + kind;
    row.setAttribute("data-notice", kind);
    row.textContent = notice.text;
    appendNode(row);
  }

  function renderTagLine(text) {
    const row = document.createElement("div");
    row.className = "chat-notice chat-notice-other";
    row.setAttribute("data-notice", "system");
    row.textContent = text;
    appendNode(row);
  }

  function renderTags() {
    if (!tagsEl) {
      return;
    }
    tagsEl.replaceChildren();
    for (const label of tags.values()) {
      const tag = document.createElement("span");
      tag.className = "chat-room-tag";
      tag.textContent = label;
      tagsEl.appendChild(tag);
    }
  }

  function handleRoomState(state) {
    if (!state) {
      return;
    }
    if (Number.isInteger(state.slowSeconds)) {
      if (state.slowSeconds > 0) {
        tags.set("slow", "slow " + state.slowSeconds + "s");
      } else {
        tags.delete("slow");
      }
    }
    if (Number.isInteger(state.followersOnlyMinutes)) {
      if (state.followersOnlyMinutes > 0) {
        tags.set("followers", "followers " + state.followersOnlyMinutes + "m");
      } else {
        tags.delete("followers");
      }
    }
    if (typeof state.emoteOnly === "boolean") {
      if (state.emoteOnly) {
        tags.set("emote", "emote-only");
      } else {
        tags.delete("emote");
      }
    }
    if (typeof state.subsOnly === "boolean") {
      if (state.subsOnly) {
        tags.set("subs", "subs-only");
      } else {
        tags.delete("subs");
      }
    }
    renderTags();
  }

  function clearUser(login) {
    const target = String(login).toLowerCase();
    if (!list) {
      return;
    }
    for (const node of list.querySelectorAll(".chat-msg[data-user]")) {
      if (node.getAttribute("data-user") === target) {
        node.classList.add("chat-removed");
      }
    }
  }

  function removeMessage(messageId) {
    if (!list || !messageId) {
      return;
    }
    const node = list.querySelector(
      '[data-msg-id="' + window.CSS.escape(String(messageId)) + '"]'
    );
    if (node) {
      node.remove();
    }
  }

  /* ChatEvent is externally tagged with camelCase variant names: unit
     variants serialize as the bare string ("connected"), the rest as a
     one-key object ({"message":{...}}). */
  function handleEvent(data) {
    let event = null;
    try {
      event = JSON.parse(data);
    } catch (err) {
      return;
    }
    if (typeof event === "string") {
      if (event === "connected") {
        setStatus("connected");
      }
      return;
    }
    if (!event || typeof event !== "object") {
      return;
    }
    const kind = Object.keys(event)[0];
    const payload = event[kind];
    if (kind === "message") {
      renderMessage(payload);
    } else if (kind === "notice") {
      renderNotice(payload);
    } else if (kind === "roomState") {
      handleRoomState(payload);
    } else if (kind === "clearChat") {
      if (payload && payload.login) {
        clearUser(payload.login);
      } else {
        renderTagLine("Chat was cleared");
      }
    } else if (kind === "clearMsg") {
      removeMessage(payload && payload.messageId);
    } else if (kind === "disconnected") {
      setStatus("disconnected");
    }
  }

  /* Same-origin only: the chat stream is always our own endpoint. */
  function chatUrl(raw) {
    try {
      const url = new URL(raw, window.location.origin);
      if (url.origin === window.location.origin && url.pathname.startsWith("/x/chat/")) {
        return url.href;
      }
    } catch (err) {
      /* not a URL: no stream. */
    }
    return null;
  }

  function openStream() {
    if (!section || source) {
      return;
    }
    const url = chatUrl(section.getAttribute("data-chat-url"));
    if (!url || typeof window.EventSource !== "function") {
      setStatus("unavailable");
      return;
    }
    setStatus("connecting\u2026");
    source = new window.EventSource(url);
    source.addEventListener("chat", (event) => {
      try {
        handleEvent(event.data);
      } catch (err) {
        /* one bad event must never kill the stream handler. */
      }
    });
    source.addEventListener("error", (event) => {
      /* EventSource reconnects by itself; say so. A refused answer (an
         error status, not an event stream) closes it for good instead. */
      const closed = event.target && event.target.readyState === window.EventSource.CLOSED;
      setStatus(closed ? "unavailable" : "reconnecting\u2026");
    });
    /* Assets ride in once the stream is actually open. */
    source.addEventListener("open", fetchAssets);
  }

  function closeStream() {
    if (source) {
      source.close();
      source = null;
    }
  }

  function applyHidden(hidden) {
    if (!section || !toggleEl) {
      return;
    }
    if (hidden) {
      section.setAttribute("data-chat-hidden", "1");
      setText(toggleEl, "Show");
    } else {
      section.removeAttribute("data-chat-hidden");
      setText(toggleEl, "Hide");
    }
  }

  function onScroll() {
    if (!list) {
      return;
    }
    atBottom =
      list.scrollHeight - list.scrollTop - list.clientHeight <= BOTTOM_SLACK;
    if (atBottom) {
      jumpToBottom();
    }
  }

  /* ---------------- VOD chat replay ----------------
     A VOD page carries `.twitch-chat[data-chat-replay-url]` instead of
     `data-chat-url`. Messages are paged by video seconds; the player is
     the `<video>` twitch.js inserts into `#player-slot` later, so it is
     polled for. Pages overlap at their edges, so every message is keyed
     by offset+author+text and only ever appended once. */
  const REPLAY_POLL_MS = 200;
  const REPLAY_POLL_LIMIT = 150;
  const REPLAY_TICK_MS = 250;
  const REPLAY_LOOKAHEAD = 600;
  const REPLAY_JUMP_SECONDS = 10;
  let replay = null;

  function stopReplay() {
    if (!replay) {
      return;
    }
    if (replay.timer) {
      window.clearInterval(replay.timer);
    }
    if (replay.poll) {
      window.clearInterval(replay.poll);
    }
    if (replay.video && replay.onSeek) {
      replay.video.removeEventListener("seeked", replay.onSeek);
    }
    replay = null;
  }

  function attachReplayVideo(video) {
    replay.video = video;
    window.clearInterval(replay.poll);
    replay.poll = 0;
    replay.onSeek = () => {
      if (!replay || !replay.video) {
        return;
      }
      const now = replay.video.currentTime;
      replay.now = now;
      if (replay.shown - now >= REPLAY_JUMP_SECONDS) {
        /* Back past what is on screen: start the list over. */
        replayReset(now);
      } else if (replay.floor >= 0 && now > replay.floor + REPLAY_JUMP_SECONDS) {
        /* Ahead of everything loaded: skip the gap and re-anchor. */
        replay.pending = [];
        replay.cursor = null;
        replay.anchor = Math.floor(now);
        replay.done = false;
        setStatus("loading\u2026");
      }
      replayFlush(now);
    };
    video.addEventListener("seeked", replay.onSeek);
    replay.anchor = Math.max(0, Math.floor(video.currentTime));
    replay.now = video.currentTime;
  }

  function replayReset(seconds) {
    if (list) {
      while (list.firstChild) {
        list.removeChild(list.firstChild);
      }
    }
    rendered.clear();
    replay.seen.clear();
    replay.pending = [];
    replay.floor = -1;
    replay.shown = -1;
    replay.cursor = null;
    replay.anchor = Math.max(0, Math.floor(seconds));
    replay.done = false;
    setStatus("loading\u2026");
  }

  function replayFlush(now) {
    withHeldScroll(() => {
      while (replay.pending.length && replay.pending[0].offsetSeconds <= now) {
        const message = replay.pending.shift();
        replay.shown = Math.max(replay.shown, message.offsetSeconds);
        renderMessage(message);
      }
    });
  }

  function replayFetch() {
    if (!replay || replay.busy || replay.done || !section) {
      return;
    }
    const base = section.getAttribute("data-chat-replay-url");
    const query = replay.cursor
      ? "?cursor=" + encodeURIComponent(replay.cursor)
      : "?offset=" + replay.anchor;
    const url = chatUrl(String(base || "") + query);
    if (!url || typeof window.fetch !== "function") {
      replay.done = true;
      setStatus("unavailable");
      return;
    }
    replay.busy = true;
    /* A page answered after the panel was left (or remounted on another
       VOD) belongs to no replay any more: drop it. */
    const mine = replay;
    window
      .fetch(url, { credentials: "same-origin", headers: { Accept: "application/json" } })
      .then((response) => (response.ok ? response.json() : null))
      .then((data) => {
        if (replay !== mine) {
          return;
        }
        replay.busy = false;
        if (!data || !Array.isArray(data.messages)) {
          replay.done = true;
          setStatus("unavailable");
          return;
        }
        withHeldScroll(() => replayPage(data));
      })
      .catch(() => {
        if (replay !== mine) {
          return;
        }
        replay.busy = false;
        replay.done = true;
        setStatus("unavailable");
      });
  }

  /* One fetched replay page: its new messages up to the player's time are
     shown, the later ones wait in `pending`. */
  function replayPage(data) {
    let pageMax = -1;
    for (const message of data.messages) {
      const offset = Number.isInteger(message.offsetSeconds) ? message.offsetSeconds : -1;
      if (offset < 0) {
        continue;
      }
      const key =
        offset + "|" + (message.login || "") + "|" + (typeof message.text === "string" ? message.text : "");
      if (replay.seen.has(key)) {
        continue;
      }
      replay.seen.add(key);
      if (offset > pageMax) {
        pageMax = offset;
      }
      if (offset <= replay.now) {
        replay.shown = Math.max(replay.shown, offset);
        renderMessage(message);
      } else {
        replay.pending.push(message);
      }
    }
    if (pageMax > replay.floor) {
      replay.floor = pageMax;
    }
    if (typeof data.nextCursor === "string" && data.nextCursor) {
      replay.cursor = data.nextCursor;
      const parsed = /^o?(\d+)$/.exec(data.nextCursor);
      replay.anchor = Math.max(pageMax + 1, parsed ? Number(parsed[1]) : 0);
    } else {
      replay.cursor = null;
      replay.done = true;
      setStatus("end of chat");
    }
    replayFlush(replay.now);
  }

  function replayTick() {
    if (!replay) {
      return;
    }
    const video = replay.video;
    if (!video || video.seeking) {
      return;
    }
    const now = video.currentTime;
    replay.now = now;
    replayFlush(now);
    if (replay.done || replay.busy) {
      return;
    }
    if (replay.floor >= 0 && now > replay.floor + REPLAY_JUMP_SECONDS) {
      /* The player ran past the loaded window (a seek while paused):
         re-anchor the chain on it. */
      replay.cursor = null;
      replay.anchor = Math.floor(now);
      replay.done = false;
    }
    if (video.paused && replay.floor >= 0 && replay.anchor > Math.floor(now)) {
      /* Paused: let one page in for a fresh anchor, then rest. */
      return;
    }
    if (replay.floor >= 0 && replay.anchor > now + REPLAY_LOOKAHEAD) {
      /* Prefetch stays one page ahead of the player, not ahead of the
         whole VOD. */
      return;
    }
    replayFetch();
  }

  function startReplay() {
    replay = {
      video: null,
      timer: 0,
      poll: 0,
      probes: 0,
      seen: new Set(),
      pending: [],
      anchor: 0,
      floor: -1,
      shown: -1,
      cursor: null,
      done: false,
      busy: false,
      now: 0,
      onSeek: null
    };
    setStatus("loading\u2026");
    fetchAssets();
    replay.poll = window.setInterval(() => {
      if (!replay || replay.video) {
        return;
      }
      if (++replay.probes > REPLAY_POLL_LIMIT) {
        window.clearInterval(replay.poll);
        replay.poll = 0;
        setStatus("unavailable");
        return;
      }
      const video = document.querySelector("#player-slot video");
      if (video) {
        attachReplayVideo(video);
      }
    }, REPLAY_POLL_MS);
    replay.timer = window.setInterval(replayTick, REPLAY_TICK_MS);
  }

  function mount() {
    if (section) {
      return;
    }
    let target = null;
    for (const candidate of document.querySelectorAll(".twitch-chat[data-chat-url]")) {
      target = candidate;
    }
    const replayMode = !target;
    if (replayMode) {
      for (const candidate of document.querySelectorAll(".twitch-chat[data-chat-replay-url]")) {
        target = candidate;
      }
    }
    if (!target) {
      return;
    }
    section = target;
    list = section.querySelector("[data-chat-list]");
    statusEl = section.querySelector("[data-chat-status]");
    tagsEl = section.querySelector("[data-chat-tags]");
    toggleEl = section.querySelector("[data-chat-toggle]");
    newBtn = section.querySelector("[data-chat-new]");
    proxyBase = section.getAttribute("data-chat-proxy-base");
    assetsUrl = section.getAttribute("data-chat-assets-url");
    assets = null;
    assetsLoading = false;
    rendered.clear();
    pending = 0;
    atBottom = true;
    names = new Map();
    tags = new Map();
    if (list) {
      /* Start at the (empty) bottom so the first events auto-scroll. */
      list.scrollTop = list.scrollHeight;
      list.addEventListener("scroll", onScroll);
    }
    if (newBtn) {
      newBtn.hidden = true;
      newBtn.addEventListener("click", jumpToBottom);
    }
    if (toggleEl) {
      toggleEl.addEventListener("click", () => {
        const hidden = !section.hasAttribute("data-chat-hidden");
        applyHidden(hidden);
        writeHidden(hidden);
      });
    }
    applyHidden(readHidden());
    if (replayMode) {
      startReplay();
    } else {
      openStream();
    }
  }

  function unmount() {
    if (!section) {
      return;
    }
    closeStream();
    stopReplay();
    /* Every listener lives on a node inside the section being thrown
       away by the swap; closing the stream is all unmount has to do. */
    section = null;
    list = null;
    statusEl = null;
    tagsEl = null;
    toggleEl = null;
    newBtn = null;
    proxyBase = null;
    assetsUrl = null;
    assets = null;
    assetsLoading = false;
    rendered.clear();
  }

  /* htmx boosts replace the body: close the stream before the swap takes
     the section away, and open it once for the settled page. */
  document.addEventListener("htmx:beforeSwap", (event) => {
    if (event.detail && event.detail.boosted) {
      unmount();
    }
  });
  document.addEventListener("htmx:afterSettle", mount);
  /* Back/forward restores the page without htmx:beforeSwap: a panel the
     restore took away still held its EventSource (or replay timers);
     close them. */
  document.addEventListener("htmx:historyRestore", () => {
    if (section && !section.isConnected) {
      unmount();
    }
    /* back-restore-1: the restored page gets no htmx:afterSettle; mount
       its panel here. */
    mount();
  });
  /* A page back from the back/forward cache may have lost its stream
     (the browser closes connections of a cached page); open it again. */
  window.addEventListener("pageshow", (event) => {
    if (!event || !event.persisted || !section) {
      return;
    }
    if (source && source.readyState === window.EventSource.CLOSED) {
      closeStream();
    }
    if (section.hasAttribute("data-chat-url")) {
      openStream();
    }
  });

  if (document.readyState === "loading") {
    document.addEventListener("DOMContentLoaded", mount);
  } else {
    mount();
  }
})();
