#!/usr/bin/env node
// Default (non-SABR) playback path check — step yt-sabr-3c.
//
// Drives a real headless Chromium (Playwright) plus plain HTTP fetches against
// a running rustpiped and proves the path real clients use:
//   * /ui/watch?v=<id> actually plays (Shaka + /x/dash), seeks, and the muted
//     autoplay-retry ends in playback under the browser's default policy;
//   * /x/dash/<id>.mpd is structurally valid DASH and every Representation's
//     init range, sidx index and first two media segments come back as real
//     fMP4/WebM bytes through our /proxy;
//   * the init + segments of one video and one audio Representation play
//     through Media Source Extensions (no extra DASH library needed);
//   * /streams/<id> has the fields LibreTube/ExoPlayer relies on and its
//     proxied URLs are Range-capable (206 + Content-Range) with CORS headers.
//
// Usage: run.sh tests/browser/playback_check.cjs <base-url> [key=value ...]
//   adaptive=<videoId>   video with separate adaptive audio+video formats
//   short=<videoId>      short video
//   only=playback|mpd|streams|mse    run one area only (iteration helper)
//
// Output: one JSON line per check ({"check","ok","required","detail"}), then a
// {"check":"summary",...} line. Exit 0 when every required check passed.
//
// Secrets: no upstream/stream URL is ever printed — everything reported goes
// through short(), which drops the query string (it carries upstream params).

const { chromium } = require("playwright");

const argv = process.argv.slice(2);
const base = (argv[0] || "").replace(/\/+$/, "");
if (!base.startsWith("http://127.0.0.1") && !base.startsWith("http://localhost")) {
  console.log(JSON.stringify({ check: "usage", ok: false, required: true, detail: "pass a local http://127.0.0.1:PORT base URL" }));
  process.exit(2);
}
const opts = { adaptive: "dQw4w9WgXcQ", short: "jNQXAC9IVRw", only: null };
for (const arg of argv.slice(1)) {
  const eq = arg.indexOf("=");
  if (eq < 0) continue;
  const key = arg.slice(0, eq);
  if (key in opts) opts[key] = arg.slice(eq + 1);
}
const run = (area) => !opts.only || opts.only === area;

const results = [];
const counters = { nodeFetches: 0, browserRequests: 0, browserProxyRequests: 0, proxyErrors: 0 };

function record(check, ok, detail, required = true) {
  const line = { check, ok: !!ok, required, detail: detail === undefined ? "" : String(detail).slice(0, 700) };
  results.push(line);
  console.log(JSON.stringify(line));
}

/** Drops the query string (upstream parameters live there) — never log more. */
function short(value) {
  const text = String(value || "");
  return text.replace(/https?:\/\/\S+/g, (match) => {
    try {
      const u = new URL(match);
      const host = u.searchParams.get("host");
      return `${u.origin}${u.pathname}${host ? ` [host=${host}]` : ""}`;
    } catch {
      return match.split("?")[0];
    }
  });
}

async function get(url, options = {}) {
  counters.nodeFetches += 1;
  const response = await fetch(url, { redirect: "follow", ...options });
  const headers = Object.fromEntries(response.headers.entries());
  return { status: response.status, headers, response };
}

/** Fetches `bytes=start-end` and reports the range the server actually sent. */
async function rangeFetch(url, start, end) {
  const { status, headers, response } = await get(url, { headers: { Range: `bytes=${start}-${end}` } });
  const body = Buffer.from(await response.arrayBuffer());
  const contentRange = headers["content-range"] || "";
  const match = /bytes (\d+)-(\d+)\/(\d+)/.exec(contentRange);
  return {
    status,
    headers,
    body,
    contentRange,
    from: match ? Number(match[1]) : null,
    to: match ? Number(match[2]) : null,
    total: match ? Number(match[3]) : null,
  };
}

// --- ISO BMFF / Matroska byte helpers -------------------------------------

function boxTypeAt(buf, offset) {
  if (offset + 8 > buf.length) return null;
  const size = buf.readUInt32BE(offset);
  const type = buf.toString("latin1", offset + 4, offset + 8);
  if (size < 8 || offset + size > buf.length) return null;
  return { type, size };
}

/** Top-level box types of an ISO BMFF blob (ftyp/moof/mdat/...). */
function topLevelTypes(buf) {
  const types = [];
  let offset = 0;
  while (offset < buf.length) {
    const box = boxTypeAt(buf, offset);
    if (!box) break;
    types.push(box.type);
    offset += box.size;
  }
  return types;
}

function startsWith(buf, bytes) {
  return bytes.every((byte, index) => buf[index] === byte);
}

function isMatroska(buf) {
  return startsWith(buf, [0x1a, 0x45, 0xdf, 0xa3]); // EBML header
}

function isMp4(buf) {
  return topLevelTypes(buf).includes("ftyp");
}

/** Parses a top-level `sidx` box: returns the byte ranges of its references. */
function sidxRanges(buf, resourceStart) {
  const head = boxTypeAt(buf, 0);
  if (!head || head.type !== "sidx") return null;
  const version = buf[8];
  const wide = version === 0 ? 0 : 8; // version 1 widens time and offset to 64 bits
  const firstOffset = version === 0 ? buf.readUInt32BE(24) : Number(buf.readBigUInt64BE(28));
  // A reference is 12 bytes (size, subsegment_duration, SAP word). The spec
  // puts reference_count 2 bytes before the first reference; YouTube writes it
  // as a 4-byte field, so derive the count from the box size instead.
  let sizes = null;
  for (const start of [32 + wide, 30 + wide, 34 + wide]) {
    const count = (head.size - start) / 12;
    if (!Number.isInteger(count) || count <= 0) continue;
    const attempt = [];
    for (let i = 0; i < count; i += 1) {
      const size = buf.readUInt32BE(start + i * 12) & 0x7fffffff;
      if (size <= 0) break;
      attempt.push(size);
    }
    if (attempt.length === count) {
      sizes = attempt;
      break;
    }
  }
  if (!sizes) return null;
  // DASH: references are relative to the byte after the sidx box.
  let cursor = resourceStart + head.size + firstOffset;
  const ranges = [];
  for (const size of sizes.slice(0, 2)) {
    ranges.push({ start: cursor, end: cursor + size - 1 });
    cursor += size;
  }
  return { referenceCount: sizes.length, ranges };
}

const MEDIA_BOXES = new Set(["moof", "mdat"]);
const CUES_ID = 0x1c53bb6b; // Matroska Cues: the WebM equivalent of a sidx index
// Matroska standard IDs and the remapped ones YouTube writes in its DASH
// WebM streams (Segment 18 53 80 67 and a 4-byte Cluster ID, seen live;
// CueTrack/CueClusterPosition appear as 0xf7/0xf1 in those Cues too).
const SEGMENT_IDS = new Set([0x18532880, 0x18538067]);
const CLUSTER_IDS = new Set([0x1440a581, 0x1f43b675]);


function plausibleMedia(buf) {
  if (buf.length < 8) return "too short";
  if (isMatroska(buf)) return "ebml";
  const first4 = buf.readUInt32BE(0);
  if (SEGMENT_IDS.has(first4) || CLUSTER_IDS.has(first4) || first4 === CUES_ID) return "matroska-element";
  const types = topLevelTypes(buf);
  const ok = types.filter((type) => MEDIA_BOXES.has(type));
  return ok.length ? types.join(",") : `unexpected(${types.slice(0, 3).join(",")}) bytes ${hexHead(buf, 4)}`;
}

/** True when the slice starts with a Matroska element (Cues or Cluster). */
function isMatroskaIndex(buf) {
  return buf.length >= 4 && buf.readUInt32BE(0) === CUES_ID;
}

/** Reads an EBML variable-size integer at `offset`; `id` picks ID semantics
 * (IDs keep the marker bit in the value, sizes do not). */
function readVint(buf, offset, id) {
  const first = buf[offset];
  if (first === undefined) return null;
  let size = 1;
  let mask = 0x80;
  while (size <= 8 && !(first & mask)) {
    mask >>= 1;
    size += 1;
  }
  if (size > 8 || offset + size > buf.length) return null;
  // Element IDs keep the marker bit (the ID is the whole vint); sizes do not.
  let value = id ? first : first & (mask - 1);
  for (let i = 1; i < size; i += 1) value = value * 256 + buf[offset + i];
  return { value, size };
}

/** Byte offset where the top-level Segment's data begins in an init blob
 * (CueClusterPosition values are relative to that). */
function segmentDataStart(initBuf) {
  let offset = 0;
  while (offset < initBuf.length) {
    const id = readVint(initBuf, offset, true);
    if (!id) return null;
    const size = readVint(initBuf, offset + id.size, false);
    if (!size) return null;
    if (SEGMENT_IDS.has(id.value)) return offset + id.size + size.size;
    if (size.value >= 0x7ffffffffffffe) return null; // unknown size, cannot walk on
    offset += id.size + size.size + size.value;
  }
  return null;
}

/** Reads a big-endian unsigned integer of `length` bytes at `offset`. */
function readUInt(buf, offset, length) {
  if (length <= 0 || offset + length > buf.length) return null;
  let value = 0;
  for (let i = 0; i < length; i += 1) value = value * 256 + buf[offset + i];
  return value;
}

/** Parses a top-level Cues element: the byte ranges of its first `count`
 * clusters. CueClusterPosition values are relative to the Segment data
 * start; the clusters themselves sit wherever the file puts them, so the
 * ranges are derived from consecutive positions (or the file size). */
function cuesRanges(cuesBuf, cuesStart, segmentStart, totalSize, count) {
  if (!isMatroskaIndex(cuesBuf)) return null;
  const cuesSize = readVint(cuesBuf, 4, false);
  if (!cuesSize) return null;
  const positions = [];
  let offset = 4 + cuesSize.size;
  const end = Math.min(cuesBuf.length, 4 + cuesSize.size + cuesSize.value);
  while (offset + 1 <= end) {
    const id = readVint(cuesBuf, offset, true);
    if (!id || id.value !== 0xbb) break; // a CuePoint ends the walk
    const size = readVint(cuesBuf, offset + id.size, false);
    if (!size || bodyEnds(cuesBuf, offset + id.size + size.size, size.value, end)) break;
    const bodyStart = offset + id.size + size.size;
    // Inside the CuePoint, a cluster position is the uint leaf of the
    // track-positions element: standard CueTrackPositions/CueClusterPosition
    // (B7/B1), or the non-standard IDs (F7/F1) YouTube writes in its
    // Cues (same layout and value semantics, confirmed live 12-03).
    let cluster = null;
    let inner = bodyStart;
    const innerEnd = bodyStart + size.value;
    while (inner + 1 <= innerEnd) {
      const innerId = readVint(cuesBuf, inner, true);
      const innerSize = innerId ? readVint(cuesBuf, inner + innerId.size, false) : null;
      if (!innerId || !innerSize) break;
      const valueStart = inner + innerId.size + innerSize.size;
      const valueEnd = valueStart + innerSize.value;
      if (valueEnd > innerEnd) break;
      if (innerId.value === 0xb7 || innerId.value === 0xf7) {
        let deep = valueStart;
        while (deep + 1 <= valueEnd) {
          const deepId = readVint(cuesBuf, deep, true);
          const deepSize = deepId ? readVint(cuesBuf, deep + deepId.size, false) : null;
          if (!deepId || !deepSize) break;
          const deepValue = deep + deepId.size + deepSize.size;
          const deepEnd = deepValue + deepSize.value;
          if (deepEnd > valueEnd) break;
          if ((deepId.value === 0xb1 || deepId.value === 0xf1) && deepSize.value <= 8) {
            cluster = readUInt(cuesBuf, deepValue, deepSize.value);
          }
          deep = deepEnd;
        }
        break; // one track position per CuePoint is enough
      }
      inner = valueEnd;
    }
    if (cluster === null) break;
    positions.push(cluster);
    offset = bodyStart + size.value;
  }
  if (!positions.length || segmentStart === null) return null;
  positions.sort((a, b) => a - b);
  const lastEnd = totalSize !== null && totalSize !== undefined ? totalSize - 1 : null;
  const ranges = [];
  for (let i = 0; i < Math.min(positions.length, count); i += 1) {
    const start = segmentStart + positions[i];
    // A cluster ends where the next one begins; the last one ends at the
    // file size, or, unknown, where the Cues element begins when that is
    // after it.
    let stop = i + 1 < positions.length ? segmentStart + positions[i + 1] - 1 : lastEnd;
    if (stop === null && start < cuesStart) stop = cuesStart - 1;
    if (stop !== null && stop > start) ranges.push({ start, end: stop });
  }
  return ranges.length ? { referenceCount: positions.length, ranges } : null;
}

/** True when an element body of `size` bytes at `bodyStart` runs past `end`. */
function bodyEnds(buf, bodyStart, size, end) {
  return size > end - bodyStart || bodyStart + size > buf.length + 1024 * 1024;
}

/** First bytes of a buffer as a lowercase hex string (failure evidence). */
function hexHead(buf, count = 8) {
  return Array.from(buf.subarray(0, Math.min(buf.length, count)))
    .map((byte) => byte.toString(16).padStart(2, "0"))
    .join(" ");
}

/** The container the declared mimeType promises: "mp4", "webm" or "". */
function declaredContainer(mimeType) {
  const text = String(mimeType || "").toLowerCase();
  if (text.includes("mp4")) return "mp4";
  if (text.includes("webm") || text.includes("matroska")) return "webm";
  return "";
}

function initMatchesMime(buf, mimeType) {
  const declared = declaredContainer(mimeType);
  if (declared === "mp4") return isMp4(buf) && topLevelTypes(buf).includes("moov") ? "" : `mimeType ${mimeType} but init is not fMP4+moov (${topLevelTypes(buf).slice(0, 2).join(",") || "?"})`;
  if (declared === "webm") return isMatroska(buf) ? "" : `mimeType ${mimeType} but init has no EBML header`;
  return "";
}

// --- DASH manifest ----------------------------------------------------------

/** Parses the MPD in the page (DOMParser gives real well-formedness). */
async function parseMpd(page, xml) {
  return page.evaluate((text) => {
    const doc = new DOMParser().parseFromString(text, "application/xml");
    const parserError = doc.getElementsByTagName("parsererror");
    const mpd = doc.getElementsByTagName("MPD")[0];
    if (!mpd) return { error: parserError.length ? parserError[0].textContent.slice(0, 200) : "no MPD element" };
    const attr = (node, name) => (node ? node.getAttribute(name) : null);
    const representations = [];
    for (const set of Array.from(doc.getElementsByTagName("AdaptationSet"))) {
      for (const rep of Array.from(set.getElementsByTagName("Representation"))) {
        const segmentBase = rep.getElementsByTagName("SegmentBase")[0] || set.getElementsByTagName("SegmentBase")[0];
        const init = segmentBase ? segmentBase.getElementsByTagName("Initialization")[0] : null;
        const childBase = rep.getElementsByTagName("BaseURL")[0];
        representations.push({
          setId: attr(set, "id") || attr(set, "contentType") || "",
          setContentType: attr(set, "contentType") || attr(set, "mimeType") || "",
          id: attr(rep, "id"),
          codecs: attr(rep, "codecs"),
          mimeType: attr(rep, "mimeType") || attr(set, "mimeType"),
          bandwidth: Number(attr(rep, "bandwidth") || attr(set, "bandwidth") || 0),
          width: attr(rep, "width"),
          height: attr(rep, "height"),
          frameRate: attr(rep, "frameRate"),
          mimeTypeIsVideo: (attr(rep, "mimeType") || attr(set, "mimeType") || attr(set, "contentType") || "").indexOf("video") >= 0,
          baseUrl: childBase ? childBase.textContent.trim() : null,
          indexRange: segmentBase ? attr(segmentBase, "indexRange") : null,
          initSourceUrl: init ? attr(init, "sourceURL") : null,
          initRange: init ? attr(init, "range") : null,
        });
      }
    }
    return {
      error: null,
      attrs: {
        type: attr(mpd, "type"),
        profiles: attr(mpd, "profiles"),
        minBufferTime: attr(mpd, "minBufferTime"),
        mediaPresentationDuration: attr(mpd, "mediaPresentationDuration"),
      },
      periods: doc.getElementsByTagName("Period").length,
      adaptationSets: doc.getElementsByTagName("AdaptationSet").length,
      representations,
    };
  }, xml);
}

function isoDurationToSeconds(value) {
  const match = /^PT(?:(\d+)H)?(?:(\d+)M)?(?:([\d.]+)S)?$/.exec(String(value || ""));
  if (!match) return null;
  return Number(match[1] || 0) * 3600 + Number(match[2] || 0) * 60 + Number(match[3] || 0);
}

const UPSTREAM_HOSTS = ["googlevideo", "youtube", "ytimg", "googleapis"];
/**
 * Finds an upstream URL: a `//authority` whose host is a Google/YouTube host.
 * The `host=` query parameter of our own proxy URLs names the upstream by
 * design (that is how the proxy resolves it) and is deliberately not matched.
 */
function upstreamUrl(text) {
  for (const match of String(text).matchAll(/\/\/([a-z0-9._-]+)/gi)) {
    const authority = match[1].replace(/:\d+$/, "").toLowerCase();
    if (UPSTREAM_HOSTS.some((host) => authority === host || authority.endsWith(`.${host}`) || authority.includes(host))) return authority;
  }
  return "";
}

/** Every Representation: init bytes, index (sidx or Cues), first two media segments. */
async function checkSegments(videoId, parsed) {
  const failures = [];
  const notes = [];
  let reps = parsed.representations;
  if (reps.length > 12) reps = reps.slice(0, 12); // keep live traffic sane
  for (const rep of reps) {
    const problems = [];
    const fetched = await fetchInitAndSegments(rep, 2);
    if (!fetched.init) problems.push("no Initialization sourceURL/range");
    else if (fetched.init.status !== 206) problems.push(`init ${fetched.init.status}`);
    else if (!/bytes \d+-\d+\/\d+/.test(fetched.init.contentRange)) problems.push("init without Content-Range");
    else {
      const mismatch = initMatchesMime(fetched.init.body, rep.mimeType);
      if (mismatch) problems.push(mismatch);
    }
    if (!fetched.index) problems.push("no SegmentBase/@indexRange");
    else if (fetched.index.status !== 206) problems.push(`index ${fetched.index.status}`);
    else if (fetched.index.sidx) notes.push(`${rep.id}: sidx ${fetched.index.referenceCount} refs`);
    else if (isMatroskaIndex(fetched.index.body)) {
      if (fetched.index.cues) notes.push(`${rep.id}: Matroska Cues (${fetched.index.referenceCount} cue points)`);
      else problems.push(`${rep.id}: indexRange holds a Cues element with no parseable CuePoint (first bytes ${hexHead(fetched.index.body)})`);
    } else if (declaredContainer(rep.mimeType) === "webm") problems.push(`${rep.id}: WebM indexRange ${rep.indexRange} starts with ${hexHead(fetched.index.body)} — not Matroska Cues (expected 1c 53 bb 6b)`);
    else problems.push(`${rep.id}: indexRange ${rep.indexRange} starts with ${hexHead(fetched.index.body)} — neither a sidx box nor a Matroska Cues element`);
    for (const [position, segment] of fetched.segments.entries()) {
      if (segment.status !== 206) problems.push(`segment ${position + 1} ${segment.status}`);
      else if (segment.from === null || (segment.to !== null && segment.to > segment.requested.end)) {
        problems.push(`segment ${position + 1} served ${segment.contentRange}`);
      } else {
        const shape = plausibleMedia(segment.body);
        if (shape.startsWith("unexpected")) problems.push(`segment ${position + 1} ${shape}`);
      }
    }
    if (fetched.segments.length < 2 && declaredContainer(rep.mimeType) !== "webm") {
      problems.push(`only ${fetched.segments.length} media segment(s) fetched`);
    }
    if (problems.length) failures.push(`rep ${rep.id}: ${problems.join("; ")}`);
  }
  record(
    `dash_segments_${videoId}`,
    failures.length === 0,
    failures.length ? failures.join(" | ") : `${reps.length} representations: inits match their mimeType, every indexRange holds a parseable sidx or Matroska Cues index and the resolved media segments are valid containers (${notes.slice(0, 3).join(", ")})`,
  );
}

function parseRange(value) {
  const match = /^(\d+)-(\d+)$/.exec(String(value || ""));
  return match ? { start: Number(match[1]), end: Number(match[2]) } : null;
}

// --- Media Source Extensions feed ------------------------------------------

/**
 * Fetches one Representation's init range, its index (an sidx box for fMP4,
 * a Matroska Cues element for WebM) and the first `count` media segments,
 * resolved from the index exactly like a DASH player resolves them.
 */
async function fetchInitAndSegments(rep, count = 2) {
  const baseUrl = rep.baseUrl && rep.baseUrl.startsWith("http") ? rep.baseUrl : `${base}${rep.baseUrl || ""}`;
  const initRange = parseRange(rep.initRange);
  const indexRange = parseRange(rep.indexRange);
  const init = initRange ? withRange(await rangeFetch(baseUrl, initRange.start, initRange.end), initRange) : null;
  const index = indexRange ? withRange(await rangeFetch(baseUrl, indexRange.start, indexRange.end), indexRange) : null;
  const total = (index && index.total) || (init && init.total) || null;
  let ranges = null;
  if (index) {
    const parsedIndex = sidxRanges(index.body, indexRange.start);
    index.sidx = !!parsedIndex;
    index.referenceCount = parsedIndex ? parsedIndex.referenceCount : 0;
    if (parsedIndex) ranges = parsedIndex.ranges.slice(0, count);
    else if (isMatroskaIndex(index.body)) {
      // WebM: CueClusterPosition values are relative to the top-level
      // Segment's data start, which lives inside the init bytes.
      const segmentStart = init ? segmentDataStart(init.body) : null;
      const cues = cuesRanges(index.body, indexRange.start, segmentStart, total, count);
      index.cues = !!cues;
      index.referenceCount = cues ? cues.referenceCount : 0;
      if (cues) ranges = cues.ranges;
    }
  }
  const segments = [];
  for (const range of ranges || []) {
    const segment = withRange(await rangeFetch(baseUrl, range.start, range.end), range);
    if (segment.status === 206 && segment.body.length > 0) segments.push(segment);
  }
  return { init, index, segments, total };
}

function withRange(result, requested) {
  result.requested = requested;
  return result;
}

/** The Media Source Extensions codec string of a Representation. */
function mimeOf(rep) {
  return `${rep.mimeType}; codecs="${rep.codecs}"`;
}

/** The bytes Media Source Extensions need, as plain byte arrays + a codec mime. */
function trackForMse(rep, fetched) {
  return {
    mime: mimeOf(rep),
    // Plain number arrays: Playwright serialises Node Buffers as
    // {type:"Buffer",data:[…]} objects, which new Uint8Array() turns into
    // zero-length buffers (every appendBuffer a silent no-op).
    init: Array.from(fetched.init ? fetched.init.body : []),
    segments: fetched.segments.map((segment) => Array.from(segment.body)),
  };
}

async function mseAttempt(page, videoRep, audioRep) {
  const videoTrack = await fetchInitAndSegments(videoRep);
  const audioTrack = await fetchInitAndSegments(audioRep);
  const video = trackForMse(videoRep, videoTrack);
  const audio = trackForMse(audioRep, audioTrack);
  if (!video.segments.length || !audio.segments.length) {
    return { stage: "segments", detail: "no media segments could be fetched", mime: `${video.mime}+${audio.mime}` };
  }
  const outcome = await page.evaluate(
    async (args) => {
      const media = document.createElement("video");
      media.muted = true;
      media.playsInline = true;
      document.body.appendChild(media);
      const source = new MediaSource();
      media.src = URL.createObjectURL(source);
      await new Promise((resolve, reject) => {
        source.addEventListener("sourceopen", resolve, { once: true });
        source.addEventListener("error", () => reject(new Error("MediaSource error")), { once: true });
        setTimeout(() => reject(new Error("MediaSource never opened")), 15000);
      });
      const buffers = [];
      const diag = [];
      try {
        for (const track of [args.video, args.audio]) {
          const buffer = source.addSourceBuffer(track.mime);
          buffer.mode = "segments";
          buffers.push(buffer);
        }
        const flush = (buffer) =>
          new Promise((resolve, reject) => {
            const done = () => { buffer.removeEventListener("updateend", done); buffer.removeEventListener("error", () => reject(new Error("SourceBuffer error"))); resolve(); };
            buffer.addEventListener("updateend", done, { once: true });
            buffer.addEventListener("error", () => reject(new Error("SourceBuffer error")), { once: true });
          });
        for (let i = 0; i < buffers.length; i += 1) {
          const track = i === 0 ? args.video : args.audio;
          buffers[i].appendBuffer(new Uint8Array(track.init).buffer);
          await flush(buffers[i]);
          for (const segment of track.segments) {
            buffers[i].appendBuffer(new Uint8Array(segment).buffer);
            await flush(buffers[i]);
          }
          if (typeof buffers[i].endStreaming === "function") buffers[i].endStreaming();
          const ranges = [];
          for (let r = 0; r < buffers[i].buffered.length; r += 1) {
            ranges.push(`${buffers[i].buffered.start(r).toFixed(1)}-${buffers[i].buffered.end(r).toFixed(1)}`);
          }
          diag.push(`${track.mime} -> [${ranges.join(",")}]`);
        }
      } catch (err) {
        return { stage: "append", detail: String(err && err.message ? err.message : err) };
      }
      try {
        source.endOfStream();
      } catch (err) {
        return { stage: "endOfStream", detail: String(err && err.message ? err.message : err) };
      }
      try {
        await new Promise((resolve, reject) => {
          if (media.readyState >= 1) return resolve();
          media.addEventListener("loadedmetadata", () => resolve(), { once: true });
          media.addEventListener("error", () => reject(new Error("video element error")), { once: true });
          setTimeout(() => reject(new Error("no loadedmetadata")), 15000);
        });
      } catch (err) {
        return { stage: "metadata", detail: `code=${media.error ? media.error.code : "?"} ${err && err.message ? err.message : err} duration=${source.duration} readyState=${source.readyState} diag=${diag.join(" | ")}`, buffered: media.buffered.length };
      }
      const buffered = media.buffered.length ? media.buffered.end(media.buffered.length - 1) : 0;
      try {
        media.currentTime = 0;
        await media.play();
      } catch (err) {
        return { stage: "play", detail: String(err && err.message ? err.message : err), buffered };
      }
      const start = Date.now();
      while (Date.now() - start < 25000) {
        if (media.currentTime >= 1) return { stage: "ok", detail: "", buffered, currentTime: media.currentTime };
        await new Promise((resolve) => setTimeout(resolve, 250));
      }
      return { stage: "stalled", detail: `paused=${media.paused} readyState=${media.readyState}`, buffered, currentTime: media.currentTime };
    },
    { video, audio },
  );
  return {
    ...outcome,
    mime: `${video.mime}+${audio.mime}`,
    bufferedText: `${Number(outcome.buffered || 0).toFixed(2)}s`,
    currentTimeText: `${Number(outcome.currentTime || 0).toFixed(2)}s`,
  };
}

// --- /streams (LibreTube / ExoPlayer view) ---------------------------------

async function checkStreams(videoId) {
  const { status, headers, response } = await get(`${base}/streams/${videoId}`, { headers: { Accept: "application/json" } });
  const text = await response.text();
  record(`streams_status_${videoId}`, status === 200, `status=${status} content-type=${headers["content-type"] || ""}`);
  if (status !== 200) return null;
  let payload;
  try {
    payload = JSON.parse(text);
  } catch (err) {
    record(`streams_json_${videoId}`, false, `body is not JSON: ${err.message}`);
    return null;
  }
  // Only the fields a player resolves must be free of upstream URLs; free text
  // (title, description) may legitimately mention youtube.com links.
  const mediaJson = JSON.stringify({
    videoStreams: payload.videoStreams,
    audioStreams: payload.audioStreams,
    subtitles: payload.subtitles,
    previewFrames: payload.previewFrames,
    hls: payload.hls,
    dash: payload.dash,
    thumbnailUrl: payload.thumbnailUrl,
    uploaderAvatar: payload.uploaderAvatar,
  });
  record(`streams_no_upstream_host_${videoId}`, !upstreamUrl(mediaJson), upstreamUrl(mediaJson) ? `media fields contain an upstream URL (${upstreamUrl(mediaJson)})` : "no upstream URL in any media field");
  record(`streams_duration_${videoId}`, Number(payload.duration) > 0, `duration=${payload.duration} livestream=${payload.livestream}`);

  const pick = (list) => (list || []).find((entry) => entry.videoOnly === true) || (list || [])[0] || null;
  const video = pick(payload.videoStreams);
  const audio = pick(payload.audioStreams);
  record(`streams_streams_present_${videoId}`, !!video && !!audio, `videoStreams=${(payload.videoStreams || []).length} audioStreams=${(payload.audioStreams || []).length}`);
  for (const [name, entry] of [["video", video], ["audio", audio]]) {
    if (!entry) continue;
    const missing = [];
    if (!entry.url) missing.push("url");
    if (!entry.codec) missing.push("codec");
    if (!entry.mimeType) missing.push("mimeType");
    if (!(Number(entry.bitrate) > 0)) missing.push("bitrate");
    for (const field of ["initStart", "initEnd", "indexStart", "indexEnd"]) {
      if (!(Number(entry[field]) >= 0)) missing.push(field);
    }
    if (!(Number(entry.contentLength) > 0)) missing.push("contentLength");
    record(`streams_fields_${videoId}_${name}`, missing.length === 0, missing.length ? `missing/invalid: ${missing.join(",")}` : `url=${short(entry.url)}`);
  }

  const dash = payload.dash;
  const dashUs = dash == null || (/\/x\/dash\//.test(dash) && !upstreamUrl(dash));
  record(
    `streams_dash_${videoId}`,
    dashUs,
    dash == null
      ? "dash is null: our /x/dash MPD is not advertised here (LibreTube builds its own manifest from videoStreams/audioStreams; the Piped frontend's DASH path has no equivalent)"
      : `dash=${short(dash)} upstreamUrl=${upstreamUrl(dash) || "no"}`,
  );
  if (typeof dash === "string") {
    const dashFetch = await get(dash.startsWith("http") ? dash : `${base}${dash}`);
    const body = await dashFetch.response.text();
    record(`streams_dash_fetch_${videoId}`, dashFetch.status === 200 && body.includes("<MPD"), `status=${dashFetch.status} isMPD=${body.includes("<MPD")}`);
  }
  const hls = payload.hls;
  record(`streams_hls_${videoId}`, hls == null || !upstreamUrl(hls), hls == null ? "hls=null for non-live" : `hls=${short(hls)} upstreamUrl=${upstreamUrl(hls) || "no"}`);
  record(`streams_extra_fields_${videoId}`, ["proxyUrl", "category", "tags", "chapters", "relatedStreams", "subtitles", "previewFrames", "uploadDate", "lbryId", "metaInfo"].every((field) => field in payload), ["proxyUrl", "category", "tags", "chapters", "relatedStreams", "subtitles", "previewFrames", "uploadDate", "lbryId", "metaInfo"].filter((field) => !(field in payload)).join(","));

  // Range capability of the proxied media URLs, exactly as a player uses it.
  for (const [name, entry] of [["video", video], ["audio", audio]]) {
    if (!entry || !entry.url) continue;
    const res = await rangeFetch(entry.url, 0, 1023);
    const cors = res.headers["access-control-allow-origin"] || "(none)";
    const okRange = res.status === 206 && res.from === 0 && res.to === 1023 && res.body.length === 1024 && Number(res.total) > 1024;
    record(`streams_range_${videoId}_${name}`, okRange, `status=${res.status} content-range=${res.contentRange || "(none)"} bytes=${res.body.length} content-type=${res.headers["content-type"] || "(none)"} accept-ranges=${res.headers["accept-ranges"] || "(none)"} cors=${cors}`);
  }
  return payload;
}

// --- /ui/watch playback -----------------------------------------------------

const WATCH_INIT = (blockAutoplay) => {
  window.__rpv = { errors: [] };
  if (blockAutoplay) {
    // This headless Chromium accepts --autoplay-policy=user-gesture-required
    // but does not enforce it (verified by probe), so the policy is emulated:
    // play() on an un-muted element rejects with NotAllowedError, exactly as
    // Chrome does after a page load with no user gesture.
    const native = HTMLMediaElement.prototype.play;
    HTMLMediaElement.prototype.play = function () {
      if (!this.muted) {
        return Promise.reject(new DOMException("play() blocked by autoplay policy (emulated)", "NotAllowedError"));
      }
      return native.call(this);
    };
  }
  const attach = (element) => {
    if (element.__rpAttached) return;
    element.__rpAttached = true;
    element.addEventListener("error", () => {
      const error = element.error;
      window.__rpv.errors.push(`code=${error ? error.code : "?"} src=${String(element.currentSrc || "").split("?")[0]}`);
    }, true);
  };
  const scan = () => document.querySelectorAll("video").forEach(attach);
  new MutationObserver(scan).observe(document, { childList: true, subtree: true });
  window.setInterval(scan, 250);
};

async function playbackRun(videoId, policy) {
  const allowed = policy === "allowed";
  const browser = await chromium.launch({
    // The "default" run asks Chromium for its blocking policy explicitly:
    // Playwright's own defaults already allow autoplay.
    args: allowed ? ["--autoplay-policy=no-user-gesture-required"] : ["--autoplay-policy=user-gesture-required"],
  });
  try {
    const context = await browser.newContext({ viewport: { width: 1280, height: 800 } });
    await context.addInitScript(WATCH_INIT, policy !== "allowed");
    const page = await context.newPage();
    const consoleMessages = [];
    const proxyErrors = [];
    const failedRequests = [];
    page.on("console", (message) => {
      if (consoleMessages.length < 60) consoleMessages.push(`${message.type()}: ${short(message.text()).slice(0, 200)}`);
    });
    page.on("pageerror", (error) => {
      if (consoleMessages.length < 60) consoleMessages.push(`pageerror: ${short(error.message).slice(0, 200)}`);
    });
    page.on("request", (request) => {
      counters.browserRequests += 1;
      if (new URL(request.url()).pathname.startsWith("/proxy/")) counters.browserProxyRequests += 1;
    });
    page.on("response", (response) => {
      const path = new URL(response.url()).pathname;
      if (path.startsWith("/proxy/") && response.status() >= 400 && proxyErrors.length < 10) {
        proxyErrors.push(`${response.status()} ${path}`);
      }
    });
    const abortedRequests = [];
    page.on("requestfailed", (request) => {
      const path = new URL(request.url()).pathname;
      if (!path.startsWith("/proxy/")) return;
      const errorText = request.failure() ? request.failure().errorText : "?";
      // ERR_ABORTED is the browser cancelling a media request the player no
      // longer wants (a quality switch or a new source): not a server error.
      if (errorText === "net::ERR_ABORTED" && abortedRequests.length < 10) abortedRequests.push(path);
      else if (failedRequests.length < 10) failedRequests.push(`${path} (${errorText})`);
    });

    await page.goto(`${base}/ui/watch?v=${videoId}`, { waitUntil: "domcontentloaded" });
    await page.waitForSelector("video", { timeout: 45000 });
    const metadata = await page
      .waitForFunction(() => {
        const media = document.querySelector("video");
        return media && media.readyState >= 1 && Number.isFinite(media.duration) && media.duration > 0;
      }, { timeout: 60000 })
      .then(() => true)
      .catch(() => false);
    if (!metadata) {
      record(`playback_${videoId}_${policy}`, false, `no playable media element: console=${consoleMessages.slice(0, 3).join(" / ")}`);
      return;
    }
    const duration = await page.evaluate(() => document.querySelector("video").duration);
    const target = Math.min(20, Math.max(3, duration - 2));

    // Real playback: sample the clock for up to 60 s of wall time.
    const samples = [];
    const started = Date.now();
    while (Date.now() - started <= 60000) {
      const state = await page.evaluate(() => {
        const media = document.querySelector("video");
        return {
          currentTime: media.currentTime,
          paused: media.paused,
          ended: media.ended,
          muted: media.muted,
          readyState: media.readyState,
          waiting: media.waiting,
          errors: window.__rpv.errors.length,
        };
      });
      samples.push({ wall: (Date.now() - started) / 1000, ...state });
      if (state.currentTime >= target) break;
      await page.waitForTimeout(1000);
    }
    const last = samples[samples.length - 1];
    const early = samples[0];
    const advanced = last.currentTime - early.currentTime;
    const reached = last.currentTime >= target;
    const videoErrors = await page.evaluate(() => window.__rpv.errors);
    record(
      `playback_${videoId}_${policy}`,
      reached && advanced >= 1.5 && videoErrors.length === 0,
      `duration=${duration.toFixed(1)}s target=${target}s currentTime=${last.currentTime.toFixed(2)}s advanced=${advanced.toFixed(2)}s in ${last.wall.toFixed(0)}s paused=${last.paused} ended=${last.ended} muted=${last.muted} readyState=${last.readyState} videoErrors=${videoErrors.join(",")}`,
    );
    if (policy === "default") {
      const unmuteButton = await page.evaluate(() => !!document.querySelector(".player-unmute"));
      let afterUnmute = null;
      if (unmuteButton && last.muted) {
        await page.click(".player-unmute");
        afterUnmute = await page.evaluate(() => {
          const media = document.querySelector("video");
          return { muted: media.muted, paused: media.paused, currentTime: media.currentTime };
        });
      }
      record(
        `playback_${videoId}_muted_retry`,
        last.muted === true && reached && unmuteButton && afterUnmute !== null && afterUnmute.muted === false && afterUnmute.currentTime >= target - 2,
        `muted=${last.muted} currentTime=${last.currentTime.toFixed(2)}s unmuteButton=${unmuteButton}` +
          (afterUnmute ? ` afterClick: muted=${afterUnmute.muted} paused=${afterUnmute.paused} currentTime=${afterUnmute.currentTime.toFixed(2)}s` : "") +
          " (unmuted play() emulated as NotAllowedError: this headless Chromium does not enforce --autoplay-policy)",
      );
    }

    // Seek to the middle and assert playback resumes.
    const middle = duration / 2;
    await page.evaluate((time) => {
      const media = document.querySelector("video");
      media.currentTime = time;
    }, middle);
    const seeked = await page
      .waitForFunction(
        (time) => {
          const media = document.querySelector("video");
          return media && !media.paused && media.currentTime >= time - 2 && media.currentTime < time + 15;
        },
        middle,
        { timeout: 25000 },
      )
      .then(() => true)
      .catch(() => false);
    const beforeResume = await page.evaluate(() => document.querySelector("video").currentTime);
    await page.waitForTimeout(4000);
    const afterResume = await page.evaluate(() => document.querySelector("video").currentTime);
    record(
      `seek_${videoId}_${policy}`,
      seeked && afterResume - beforeResume >= 1.5,
      `seekTo=${middle.toFixed(1)}s reached=${seeked} ${beforeResume.toFixed(2)}s -> ${afterResume.toFixed(2)}s`,
    );

    counters.proxyErrors += proxyErrors.length;
    record(
      `proxy_${videoId}_${policy}`,
      proxyErrors.length === 0 && failedRequests.length === 0,
      `4xx/5xx: ${proxyErrors.join(",") || "none"} failed: ${failedRequests.join(",") || "none"} aborted (player cancels, informational): ${abortedRequests.length}`,
    );

    const abort = consoleMessages.filter((line) => line.includes("AbortError")).length;
    const errors = consoleMessages.filter((line) => line.startsWith("error:") || line.startsWith("pageerror:"));
    record(
      `console_${videoId}_${policy}`,
      errors.length === 0,
      `${consoleMessages.length} console line(s), ${errors.length} error(s), AbortError mentions: ${abort}; first: ${errors.slice(0, 3).join(" | ") || "(none)"}`,
      false,
    );
    if (consoleMessages.length) {
      console.log(JSON.stringify({ check: `console_log_${videoId}_${policy}`, required: false, detail: consoleMessages.slice(0, 12).join(" || ").slice(0, 1200) }));
    }
  } finally {
    await browser.close();
  }
}

// --- main ------------------------------------------------------------------

(async () => {
  const browser = await chromium.launch({ args: ["--autoplay-policy=no-user-gesture-required"] });
  const page = await (await browser.newContext()).newPage();
  try {
    const videos = [
      { role: "adaptive", id: opts.adaptive },
      { role: "short", id: opts.short },
    ];
    const manifests = {};
    for (const { role, id } of videos) {
      if (run("streams")) await checkStreams(id);
      if (run("mpd")) {
        const { status, headers, response } = await get(`${base}/x/dash/${id}.mpd`);
        const xml = status === 200 ? await response.text() : "";
        record(`dash_status_${id}`, status === 200, `status=${status} content-type=${headers["content-type"] || ""}`, role === "adaptive");
        if (status !== 200) continue;
        const parsed = await parseMpd(page, xml);
        if (parsed.error) {
          record(`dash_wellformed_${id}`, false, parsed.error);
          continue;
        }
        record(`dash_wellformed_${id}`, true, `${parsed.representations.length} representations, ${parsed.adaptationSets} adaptation sets, ${parsed.periods} period(s)`);
        const duration = isoDurationToSeconds(parsed.attrs.mediaPresentationDuration);
        record(
          `dash_attrs_${id}`,
          parsed.attrs.type === "static" && String(parsed.attrs.profiles).includes("isoff-on-demand") && !!parsed.attrs.minBufferTime && duration !== null,
          `type=${parsed.attrs.type} profiles=${parsed.attrs.profiles} minBufferTime=${parsed.attrs.minBufferTime} mediaPresentationDuration=${parsed.attrs.mediaPresentationDuration}`,
        );
        const bad = [];
        for (const rep of parsed.representations) {
          const problems = [];
          if (!rep.id) problems.push("id");
          if (!rep.codecs) problems.push("codecs");
          if (!rep.mimeType) problems.push("mimeType");
          if (!(rep.bandwidth > 0)) problems.push("bandwidth");
          if (rep.mimeTypeIsVideo && !(Number(rep.width) > 0 && Number(rep.height) > 0)) problems.push("width/height");
          if (!rep.indexRange) problems.push("SegmentBase/@indexRange");
          if (!rep.initRange) problems.push("Initialization/@range");
          const url = rep.baseUrl || "";
          if (!url) problems.push("BaseURL");
          else if (!(url.startsWith(`${base}/proxy/`) || url.startsWith("/proxy/"))) problems.push(`BaseURL not our /proxy: ${short(url)}`);
          else if (upstreamUrl(url)) problems.push(`BaseURL carries an upstream host: ${short(url)}`);
          if (problems.length) bad.push(`rep ${rep.id}: ${problems.join(",")}`);
        }
        record(`dash_representations_${id}`, bad.length === 0, bad.length ? bad.slice(0, 4).join(" | ") : `all ${parsed.representations.length} representations complete`);
        record(`dash_no_upstream_host_${id}`, !upstreamUrl(xml), upstreamUrl(xml) ? `manifest text contains an upstream URL (${upstreamUrl(xml)})` : "manifest text has no upstream URL (only our own /proxy URLs; their host= parameter names the upstream by design)");
        const hasVideo = parsed.representations.some((rep) => rep.mimeTypeIsVideo);
        const hasAudio = parsed.representations.some((rep) => !rep.mimeTypeIsVideo);
        record(`dash_tracks_${id}`, hasVideo && hasAudio, `videoReps=${parsed.representations.filter((rep) => rep.mimeTypeIsVideo).length} audioReps=${parsed.representations.filter((rep) => !rep.mimeTypeIsVideo).length}`, role === "adaptive");
        manifests[id] = parsed;
        await checkSegments(id, parsed);
      }
    }

    if (run("mse")) {
      let parsed = manifests[opts.adaptive];
      if (!parsed) {
        const mpd = await get(`${base}/x/dash/${opts.adaptive}.mpd`);
        parsed = mpd.status === 200 ? await parseMpd(page, await mpd.response.text()) : null;
      }
      if (parsed && !parsed.error) {
        const pairable = (rep) => rep.initRange && rep.indexRange;
        // Ascending bandwidth: the lowest-bitrate Representation (for these
        // videos an AV1 one) is attempted first, then better ones the browser
        // can actually decode.
        // MP4 only: WebM formats have no DASH index, so their segment bytes
        // cannot be resolved (see the dash_segments finding).
        const mp4Pair = (rep) => pairable(rep) && String(rep.mimeType).includes("mp4");
        const videoTried = parsed.representations.filter((rep) => rep.mimeTypeIsVideo && mp4Pair(rep)).sort((a, b) => a.bandwidth - b.bandwidth).slice(0, 4);
        const audioTried = parsed.representations.filter((rep) => !rep.mimeTypeIsVideo && mp4Pair(rep)).sort((a, b) => a.bandwidth - b.bandwidth).slice(0, 4);
        const support = await page.evaluate((types) => types.map((type) => typeof MediaSource !== "undefined" && MediaSource.isTypeSupported(type)), [...videoTried, ...audioTried].map(mimeOf));
        const audioRep = audioTried.find((rep, i) => support[videoTried.length + i]);
        if (!audioRep) {
          record(`mse_${opts.adaptive}`, false, "no MediaSource-supported audio Representation in the manifest");
        } else {
          const attempts = [];
          let ok = null;
          for (const videoRep of videoTried.filter((rep, i) => support[i])) {
            const outcome = await mseAttempt(page, videoRep, audioRep);
            attempts.push(`rep ${videoRep.id} ${mimeOf(videoRep)}: stage=${outcome.stage}${outcome.detail ? ` ${outcome.detail}` : ""}`);
            if (outcome.stage === "ok") {
              ok = outcome;
              break;
            }
            if (attempts.length >= 3) break;
          }
          record(
            `mse_${opts.adaptive}`,
            !!ok,
            `${attempts.join(" | ")}${ok ? ` buffered=${ok.bufferedText} currentTime=${ok.currentTimeText}` : ""} (audio rep ${audioRep.id} ${mimeOf(audioRep)})`,
          );
        }
      } else {
        record(`mse_${opts.adaptive}`, false, `no usable MPD to build tracks from: ${(parsed && parsed.error) || "manifest fetch failed"}`);
      }
    }

    if (run("playback")) {
      for (const { id } of videos) await playbackRun(id, "allowed");
      await playbackRun(opts.adaptive, "default");
    }
  } finally {
    await browser.close();
  }

  const failed = results.filter((line) => line.required && !line.ok);
  console.log(JSON.stringify({
    check: "summary",
    ok: failed.length === 0,
    required: true,
    detail: `${results.length} checks, ${failed.length} failed${failed.length ? `: ${failed.map((line) => line.check).join(",")}` : ""}; live fetches: node=${counters.nodeFetches} browser=${counters.browserRequests} browser/proxy=${counters.browserProxyRequests} proxyErrors=${counters.proxyErrors}`,
  }));
  process.exit(failed.length === 0 ? 0 : 1);
})().catch((error) => {
  console.log(JSON.stringify({ check: "crash", ok: false, required: true, detail: short(error && error.stack ? error.stack : error).slice(0, 500) }));
  process.exit(2);
});
