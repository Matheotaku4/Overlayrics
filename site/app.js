/* Overlayrics site demo: a browser replay of the Better Lyrics DOM/WAAPI
   motion model — the one Overlayrics 0.8.0 ported in Rust (module
   overlayrics-core::anim, removed in 0.9.0) — and of the 0.8.0 sync model. No
   dependencies. Since 0.9.0 the app embeds Better Lyrics' own native Rust
   engine (braccato-core-rs); this page keeps the browser illustration.

   The motion constants and formulas mirror that Better Lyrics model: sweep
   mask, halo, wobble, letter wave, focus lists with interruptible transitions,
   and per-line scroll curves. Lyrics and word timings for "Killer Queen" by
   Queen load live from LRCLIB. */
(() => {
  "use strict";

  const TRACK = { title: "Killer Queen", artist: "Queen", duration: 180, lrclibId: 7316411 };
  const CACHE_KEY = "overlayrics.killerqueen.v1";
  const CHORUS_AT = 26.4;

  // ---------------------------------------------------------------- constants
  // Values of the Better Lyrics motion model (ported in 0.8.0); the app itself
  // now uses the Braccato engine and theme.
  const K = {
    LINE_SCALE_MS: 166,
    FOCUS_TRANSITION_MS: 360,
    FOCUS_OPACITY: [1.0, 0.9, 0.73, 0.48, 0.25],
    FOCUS_BLUR: [0.0, 0.0, 0.0, 0.4, 1.0],
    FOCUS_OPACITY_BEFORE: [1.0, 0.78, 0.45, 0.21],
    FOCUS_BLUR_REF_FONT_PX: 40.0,
    FOCUS_BLUR_MAX_PX: 6.25,
    SWIPE_LEAD_RATIO: 0.1,
    SWIPE_DURATION_RATIO: 1.6,
    SWIPE_START_FROM: -0.2,
    SWIPE_END_FROM: -0.1,
    SWIPE_START_TO: 1.4,
    SWIPE_END_TO: 1.5,
    GLOW_ALPHA: 0.5,
    GLOW_RADIUS_FROM_EM: 0.8 / 3.0,
    GLOW_MIN_MS: 1200.0,
    GLOW_DURATION_RATIO: 1.2,
    WOBBLE_MS: 1000.0,
    WOBBLE_PEAK_OFFSET: 0.125,
    WOBBLE_SETTLE_OFFSET: 0.75,
    WOBBLE_TRANSLATE_EM: 0.05,
    WOBBLE_SCALE_X: 1.025,
    LETTER_WAVE_DURATION_MS: 900.0,
    LETTER_WAVE_CREST_OFFSET: 0.4,
    LETTER_LIFT_EM: 0.06,
    LETTER_LIFT_SETTLE_EM: 0.05,
    LETTER_WAVE_EMPHASIS: 1.08,
    LONG_NOTE_MS: 1500.0,
    HIGHLIGHT_FADE_IN_MS: 330.0,
    HIGHLIGHT_FADE_OUT_MS: 500.0,
    SCROLL_BASE_MS: 750.0,
    SCROLL_ABOVE_PER_LINE_MS: 20.0,
    SCROLL_ABOVE_MAX_LINES: 6.0,
    SCROLL_BELOW_LOG_MS: 80.0,
    SCROLL_BELOW_PER_LINE_MS: 20.0,
    EARLY_SCROLL_CONSIDER_MS: 540.0,
    LYRIC_ENDING_THRESHOLD_MS: 500.0,
    SCROLL_DEADBAND_PX: 2.0,
    SCROLL_TARGET_RATIO: 0.37,
    PANEL_TARGET_RATIO: 0.40,
    SCROLL_TIMING_OFFSET_MS: 500.0,
    INSTRUMENTAL_PERIOD_MS: 1100.0,
    INSTRUMENTAL_GAP_MS: 6000,
  };
  const REST_SCALE = 0.95;

  // ------------------------------------------------------------------ easing

  function cubicBezier(x1, y1, x2, y2) {
    const cx = 3 * x1;
    const bx = 3 * (x2 - x1) - cx;
    const ax = 1 - cx - bx;
    const cy = 3 * y1;
    const by = 3 * (y2 - y1) - cy;
    const ay = 1 - cy - by;
    const sampleX = (t) => ((ax * t + bx) * t + cx) * t;
    const sampleY = (t) => ((ay * t + by) * t + cy) * t;
    const sampleDX = (t) => (3 * ax * t + 2 * bx) * t + cx;
    return (x) => {
      if (x <= 0) return 0;
      if (x >= 1) return 1;
      let t = x;
      for (let i = 0; i < 8; i++) {
        const err = sampleX(t) - x;
        if (Math.abs(err) < 1e-7) return sampleY(t);
        const d = sampleDX(t);
        if (Math.abs(d) < 1e-6) break;
        t -= err / d;
        if (t < 0 || t > 1) break;
      }
      let lo = 0;
      let hi = 1;
      t = x;
      for (let i = 0; i < 30; i++) {
        const v = sampleX(t);
        if (Math.abs(v - x) < 1e-7) break;
        if (v < x) lo = t;
        else hi = t;
        t = (lo + hi) * 0.5;
      }
      return sampleY(t);
    };
  }

  const EASE = cubicBezier(0.25, 0.1, 0.25, 1.0);
  const EASE_IN_OUT = cubicBezier(0.42, 0, 0.58, 1.0);
  const SCROLL_EASE = cubicBezier(0.86, 0, 0.2, 1.0);

  const clamp = (v, lo, hi) => (v < lo ? lo : v > hi ? hi : v);

  // ------------------------------------------------------ focus lists (focus.rs)

  function focusListAt(list, distance) {
    const last = list.length - 1;
    if (distance <= 0) return list[0];
    const whole = Math.floor(distance);
    if (whole >= last) return list[last];
    const frac = distance - whole;
    return list[whole] + (list[whole + 1] - list[whole]) * frac;
  }

  function focusLook(distance, fontPx) {
    const d = Math.abs(distance);
    const whole = Math.floor(d);
    const frac = EASE_IN_OUT(d - whole);
    const eased = whole + frac;
    const opacityList = distance < 0 ? K.FOCUS_OPACITY_BEFORE : K.FOCUS_OPACITY;
    const opacity = clamp(focusListAt(opacityList, eased), 0, 1);
    const blurUnits = Math.max(focusListAt(K.FOCUS_BLUR, eased), 0);
    const blur = Math.min(
      blurUnits * Math.max(fontPx / K.FOCUS_BLUR_REF_FONT_PX, 0.5),
      K.FOCUS_BLUR_MAX_PX
    );
    return { opacity, blur, scale: d < 1e-6 ? 1.0 : REST_SCALE };
  }

  // ------------------------------------------------- word effects (word.rs)

  function sweepEdges(t, start, end) {
    const dur = Math.max(end - start, 0);
    if (dur <= 0) return t >= start ? [K.SWIPE_START_TO, K.SWIPE_END_TO] : [K.SWIPE_START_FROM, K.SWIPE_END_FROM];
    const swipe = dur * K.SWIPE_DURATION_RATIO;
    const p = clamp((t - start + dur * K.SWIPE_LEAD_RATIO) / swipe, 0, 1);
    const e0 = K.SWIPE_START_FROM + (K.SWIPE_START_TO - K.SWIPE_START_FROM) * p;
    const e1 = K.SWIPE_END_FROM + (K.SWIPE_END_TO - K.SWIPE_END_FROM) * p;
    return [e0, e1];
  }

  function fadeIn(t, start) {
    const elapsed = t - start;
    if (elapsed <= 0) return 0;
    return clamp(EASE(elapsed / K.HIGHLIGHT_FADE_IN_MS), 0, 1);
  }

  function fadeOut(elapsed) {
    if (elapsed <= 0) return 1;
    if (elapsed >= K.HIGHLIGHT_FADE_OUT_MS) return 0;
    return clamp(1 - EASE(elapsed / K.HIGHLIGHT_FADE_OUT_MS), 0, 1);
  }

  function glowRadiusEm(t, start, end) {
    const dur = Math.max(end - start, 0);
    const glowDur = Math.max(K.GLOW_MIN_MS, K.GLOW_DURATION_RATIO * dur);
    const elapsed = t - start;
    if (elapsed <= 0) return K.GLOW_RADIUS_FROM_EM;
    if (elapsed >= glowDur) return 0;
    return K.GLOW_RADIUS_FROM_EM * (1 - EASE(elapsed / glowDur));
  }

  function wobble(t, start) {
    const elapsed = t - start;
    if (elapsed <= 0 || elapsed >= K.WOBBLE_MS) return [0, 1];
    const p = EASE(elapsed / K.WOBBLE_MS);
    const amp = K.WOBBLE_SCALE_X - 1;
    if (p < K.WOBBLE_PEAK_OFFSET) {
      const k = p / K.WOBBLE_PEAK_OFFSET;
      return [K.WOBBLE_TRANSLATE_EM * k, 1 + amp * k];
    }
    if (p < K.WOBBLE_SETTLE_OFFSET) {
      const k = EASE_IN_OUT((p - K.WOBBLE_PEAK_OFFSET) / (K.WOBBLE_SETTLE_OFFSET - K.WOBBLE_PEAK_OFFSET));
      const inv = 1 - k;
      return [K.WOBBLE_TRANSLATE_EM * inv, 1 + amp * inv];
    }
    return [0, 1];
  }

  function letterWave(t, start, duration, longWord) {
    const elapsed = t - start;
    if (elapsed <= 0) return [0, 1];
    const p = clamp(elapsed / Math.max(duration, 1), 0, 1);
    const emph = K.LETTER_WAVE_EMPHASIS - 1;
    if (p < K.LETTER_WAVE_CREST_OFFSET) {
      const k = EASE_IN_OUT(p / K.LETTER_WAVE_CREST_OFFSET);
      return [K.LETTER_LIFT_EM * k, longWord ? 1 + emph * k : 1];
    }
    const k = EASE_IN_OUT((p - K.LETTER_WAVE_CREST_OFFSET) / (1 - K.LETTER_WAVE_CREST_OFFSET));
    return [
      K.LETTER_LIFT_EM + (K.LETTER_LIFT_SETTLE_EM - K.LETTER_LIFT_EM) * k,
      longWord ? 1 + emph * (1 - k) : 1,
    ];
  }

  function planLetterWave(letterCount, wordDuration, swipeDuration, swipeLead, floatDuration) {
    if (letterCount === 0) return [];
    const valid = swipeDuration > 0 && floatDuration > 0;
    if (!valid) {
      return Array.from({ length: letterCount }, (_, i) => ({
        delayMs: (Math.max(wordDuration, 0) * i) / letterCount,
        durationMs: floatDuration,
      }));
    }
    const timeWhenEndReaches = (v) =>
      (swipeDuration * (v - K.SWIPE_END_FROM)) / (K.SWIPE_END_TO - K.SWIPE_END_FROM);
    const timeWhenStartReaches = (v) =>
      (swipeDuration * (v - K.SWIPE_START_FROM)) / (K.SWIPE_START_TO - K.SWIPE_START_FROM);
    const rise = floatDuration * K.LETTER_WAVE_CREST_OFFSET;
    const out = [];
    for (let i = 0; i < letterCount; i++) {
      const begin = clamp(timeWhenEndReaches(i / letterCount), 0, swipeDuration);
      const finish = clamp(timeWhenStartReaches((i + 1) / letterCount), 0, swipeDuration);
      const windowDuration = Math.max(finish - begin, 1);
      const touched = begin - swipeLead;
      if (windowDuration > rise) {
        out.push({ delayMs: touched, durationMs: windowDuration / K.LETTER_WAVE_CREST_OFFSET });
      } else {
        out.push({ delayMs: touched + windowDuration - rise, durationMs: floatDuration });
      }
    }
    return out;
  }

  function instrumentalDot(t, index) {
    const period = K.INSTRUMENTAL_PERIOD_MS;
    const phase = (t / period) * Math.PI * 2 - index * 0.55;
    const wave = 0.5 + 0.5 * Math.sin(phase);
    return 0.72 + 0.38 * wave * wave;
  }

  // ------------------------------------------------ scroll model (scroll.rs)

  function scrollDurationMs(role, absRelative, differential) {
    const trailing = (i) =>
      K.SCROLL_BASE_MS +
      Math.log(i + 2) * K.SCROLL_BELOW_LOG_MS +
      (i + 1) * K.SCROLL_BELOW_PER_LINE_MS;
    if (!differential) return trailing(absRelative);
    if (role === "active") return trailing(0);
    if (role === "above") return K.SCROLL_BASE_MS + Math.min(absRelative, K.SCROLL_ABOVE_MAX_LINES) * K.SCROLL_ABOVE_PER_LINE_MS;
    return trailing(absRelative);
  }

  function scrollSide(relativeIndex, deltaPx) {
    const scrollsUp = deltaPx < 0;
    if (relativeIndex < 0) return scrollsUp ? "below" : "above";
    if (relativeIndex > 0) return scrollsUp ? "above" : "below";
    return "active";
  }

  function staggerScale(stepPx, deltaPx, continuesEngineScroll) {
    if (continuesEngineScroll) return 1;
    const distance = Math.abs(deltaPx);
    if (distance <= 1e-4) return 1;
    return clamp(stepPx / distance, 0, 1);
  }

  function planLineScroll(lines, activeIndex, fromTop, toTop, viewportH, options) {
    if (activeIndex >= lines.length) return [];
    const delta = toTop - fromTop;
    const active = lines[activeIndex];
    let step = null;
    for (const j of [activeIndex - 1, activeIndex + 1]) {
      if (lines[j]) {
        const d = Math.abs(active.top - lines[j].top);
        step = step === null ? d : Math.min(step, d);
      }
    }
    if (step === null) step = active.height;
    const scale = options.forceFullStagger ? 1 : staggerScale(step, delta, options.continuesEngineScroll);
    const activeDuration = scrollDurationMs("active", 0, options.differentialEffects);
    const visibleTop = Math.min(fromTop, toTop);
    const visibleBottom = Math.max(fromTop, toTop) + viewportH;
    const out = [];
    for (let i = 0; i < lines.length; i++) {
      const line = lines[i];
      if (!(line.top + line.height >= visibleTop && line.top <= visibleBottom)) continue;
      const relative = i - activeIndex;
      const role = scrollSide(relative, delta);
      const raw = scrollDurationMs(role, Math.abs(relative), options.differentialEffects);
      out.push({
        lineIndex: i,
        role,
        durationMs: activeDuration + (raw - activeDuration) * scale,
      });
    }
    return out;
  }

  function focusedLines(timings, scrollTime, earlyMs) {
    const out = [];
    for (let i = 0; i < timings.length; i++) {
      const line = timings[i];
      const nextStart = i + 1 < timings.length ? timings[i + 1].startMs : Infinity;
      if (scrollTime >= line.startMs - earlyMs && (scrollTime < nextStart || scrollTime < line.startMs + line.durationMs)) {
        out.push(i);
      }
    }
    return out;
  }

  function computeScrollDecision(timings, viewportH, targetRatio, scrollTime, earlyMs, endingMs) {
    if (!timings.length) return null;
    const focused = focusedLines(timings, scrollTime, earlyMs);
    const followed = focused.length ? focused : [0];
    const lead = followed[followed.length - 1];
    const sung = followed.filter(
      (idx, k) => k === followed.length - 1 || scrollTime < timings[idx].startMs + timings[idx].durationMs - endingMs
    );
    if (!sung.length) return null;
    let anchorLine = null;
    for (let k = sung.length - 1; k >= 0; k--) {
      const idx = sung[k];
      const line = timings[idx];
      if (line.startMs <= scrollTime && scrollTime < line.startMs + line.durationMs) {
        anchorLine = idx;
        break;
      }
    }
    if (anchorLine === null) {
      for (let k = sung.length - 1; k >= 0; k--) {
        if (timings[sung[k]].startMs <= scrollTime) {
          anchorLine = sung[k];
          break;
        }
      }
    }
    if (anchorLine === null) anchorLine = sung[0];
    const first = timings[sung[0]];
    const last = timings[sung[sung.length - 1]];
    const anchor = timings[anchorLine];
    const clampToLineBounds = (scrollTop, line) =>
      Math.min(Math.max(scrollTop, line.top + line.height - viewportH), line.top);
    let sum = 0;
    for (const idx of sung) sum += timings[idx].top + timings[idx].height * 0.5;
    const averageCentre = sum / sung.length;
    const targetOffset = viewportH * targetRatio;
    const showingLast = clampToLineBounds(averageCentre - targetOffset, last);
    const showingFirstTop = Math.min(showingLast, first.top);
    const toScrollTop = clampToLineBounds(showingFirstTop, anchor);
    return { lead, followed, sung, anchor: anchorLine, toScrollTop };
  }

  class ScrollCurves {
    constructor() {
      this.list = [];
    }
    add(now, delta, duration, easing) {
      this.list = this.list.filter((c) => c.start + c.dur > now);
      this.list.push({ start: now, dur: Math.max(duration, 0), from: delta, easing });
    }
    prune(now) {
      this.list = this.list.filter((c) => c.start + c.dur > now);
    }
    clear() {
      this.list = [];
    }
    offset(now) {
      let sum = 0;
      for (const c of this.list) {
        if (now >= c.start && now < c.start + c.dur) {
          const p = Math.min((now - c.start) / c.dur, 1);
          sum += c.from * (1 - c.easing(p));
        }
      }
      return sum;
    }
  }

  class Transition {
    constructor(value) {
      this.from = value;
      this.to = value;
      this.start = 0;
      this.dur = 0;
      this.easing = EASE;
    }
    value(now) {
      if (this.dur <= 0) return this.to;
      const p = (now - this.start) / this.dur;
      if (p <= 0) return this.from;
      if (p >= 1) return this.to;
      return this.from + (this.to - this.from) * this.easing(p);
    }
    retarget(target, now, duration, easing) {
      if (Math.abs(target - this.to) < 1e-6) return;
      this.from = this.value(now);
      this.to = target;
      this.start = now;
      this.dur = Math.max(duration, 0);
      this.easing = easing;
    }
    snap(target) {
      this.from = target;
      this.to = target;
      this.dur = 0;
    }
  }

  class FocusTrans {
    constructor() {
      this.opacity = new Transition(1);
      this.blur = new Transition(0);
      this.scale = new Transition(REST_SCALE);
    }
    snap(look) {
      this.opacity.snap(look.opacity);
      this.blur.snap(look.blur);
      this.scale.snap(look.scale);
    }
    retarget(look, now) {
      this.opacity.retarget(look.opacity, now, K.FOCUS_TRANSITION_MS, EASE_IN_OUT);
      this.blur.retarget(look.blur, now, K.FOCUS_TRANSITION_MS, EASE_IN_OUT);
      this.scale.retarget(look.scale, now, K.LINE_SCALE_MS, EASE);
    }
    look(now) {
      return {
        opacity: clamp(this.opacity.value(now), 0, 1),
        blur: Math.max(this.blur.value(now), 0),
        scale: clamp(this.scale.value(now), 0.5, 1.2),
      };
    }
  }

  // -------------------------------------------------------------- LRCLIB data

  function yamlScalar(value) {
    const v = value.trim();
    if (v.length >= 2 && v[0] === "'" && v[v.length - 1] === "'") {
      return v.slice(1, -1).replace(/''/g, "'");
    }
    if (v.length >= 2 && v[0] === '"' && v[v.length - 1] === '"') {
      try {
        return JSON.parse(v);
      } catch (_) {
        return v.slice(1, -1);
      }
    }
    return v;
  }

  /* Parses the `lyricsfile` YAML subset returned by LRCLIB: metadata, `lines`
     with `start_ms` / `end_ms`, and `words` with `start_ms`. */
  function parseLyricsFile(source) {
    const out = [];
    let current = null;
    let word = null;
    let inLines = false;
    for (const raw of String(source || "").split(/\r?\n/)) {
      if (!raw.trim()) continue;
      if (!inLines) {
        if (raw.trim() === "lines:") inLines = true;
        continue;
      }
      if (raw.startsWith("- text:")) {
        current = { text: yamlScalar(raw.slice(7)), start: null, end: null, words: [] };
        out.push(current);
        word = null;
      } else if (raw.startsWith("  - text:")) {
        if (!current) continue;
        word = { text: yamlScalar(raw.slice(9)), start: null };
        current.words.push(word);
      } else if (raw.startsWith("  start_ms:") && current && !word) {
        current.start = parseInt(raw.split(":")[1], 10);
      } else if (raw.startsWith("  end_ms:") && current && !word) {
        current.end = parseInt(raw.split(":")[1], 10);
      } else if (raw.startsWith("    start_ms:") && word) {
        word.start = parseInt(raw.split(":")[1], 10);
      }
    }
    return out;
  }

  function normalizeLines(rawLines) {
    const out = [];
    for (const raw of rawLines) {
      const words = (raw.words || [])
        .filter((w) => Number.isFinite(w.start) && w.text)
        .map((w) => ({ text: w.text.trim(), startMs: w.start }))
        .filter((w) => w.text.length > 0);
      if (!words.length) continue;
      words.sort((a, b) => a.startMs - b.startMs);
      let startMs = Number.isFinite(raw.start) ? raw.start : words[0].startMs;
      let endMs = Number.isFinite(raw.end) ? raw.end : startMs + 4000;
      if (!(endMs > startMs)) endMs = Math.max(words[words.length - 1].startMs + 300, startMs + 4000);
      for (let i = 0; i < words.length; i++) {
        const next = i + 1 < words.length ? words[i + 1].startMs : endMs;
        words[i].endMs = Math.max(next, words[i].startMs);
      }
      out.push({ startMs, endMs, words });
    }
    out.sort((a, b) => a.startMs - b.startMs);
    return out;
  }

  function instrumentalGaps(lines, gapMs, durationMs) {
    const gaps = [];
    let cursor = 0;
    for (const line of lines) {
      if (line.startMs > cursor && line.startMs - cursor >= gapMs) {
        gaps.push({ startMs: cursor, endMs: line.startMs });
      }
      cursor = Math.max(cursor, line.endMs);
    }
    if (durationMs && durationMs > cursor && durationMs - cursor >= gapMs) {
      gaps.push({ startMs: cursor, endMs: durationMs });
    }
    return gaps;
  }

  async function fetchRecord() {
    const timeout = (ms) => {
      const ctrl = new AbortController();
      const timer = setTimeout(() => ctrl.abort(), ms);
      return { signal: ctrl.signal, done: () => clearTimeout(timer) };
    };
    const t = timeout(8000);
    try {
      const res = await fetch(`https://lrclib.net/api/get/${TRACK.lrclibId}`, {
        headers: { Accept: "application/json" },
        signal: t.signal,
      });
      if (res.ok) {
        const rec = await res.json();
        if (rec && typeof rec.lyricsfile === "string" && rec.lyricsfile.length > 0) return rec;
      }
    } catch (_) {
      /* fall through to search and cache */
    } finally {
      t.done();
    }
    const t2 = timeout(8000);
    try {
      const res = await fetch(
        "https://lrclib.net/api/search?track_name=Killer%20Queen&artist_name=Queen",
        { headers: { Accept: "application/json" }, signal: t2.signal }
      );
      if (res.ok) {
        const list = await res.json();
        if (Array.isArray(list)) {
          const hit =
            list.find((r) => r && r.hasWordSync && typeof r.lyricsfile === "string") ||
            list.find((r) => r && typeof r.lyricsfile === "string" && r.lyricsfile.length > 0);
          if (hit) return hit;
        }
      }
    } catch (_) {
      /* fall through to the cached copy or the retry button */
    } finally {
      t2.done();
    }
    throw new Error("LRCLIB did not return word-synced lyrics");
  }

  function readCache() {
    try {
      const raw = localStorage.getItem(CACHE_KEY);
      if (!raw) return null;
      const data = JSON.parse(raw);
      if (!data || typeof data.lyricsfile !== "string") return null;
      return data;
    } catch (_) {
      return null;
    }
  }

  function writeCache(record) {
    try {
      localStorage.setItem(
        CACHE_KEY,
        JSON.stringify({
          trackName: record.trackName,
          artistName: record.artistName,
          duration: record.duration,
          lyricsfile: record.lyricsfile,
          savedAt: Date.now(),
        })
      );
    } catch (_) {
      /* storage may be unavailable */
    }
  }

  async function loadTrack() {
    try {
      const rec = await fetchRecord();
      writeCache(rec);
      return rec;
    } catch (err) {
      const cached = readCache();
      if (cached) return cached;
      throw err;
    }
  }

  // ------------------------------------------------------------ DOM elements

  const stage = document.getElementById("stage");
  const lyricsEl = document.getElementById("lyrics");
  const lyricsHost = document.getElementById("lyrics-host");
  const panelLyrics = document.getElementById("panel-lyrics");
  const trackHeader = document.getElementById("track-header");
  const statusEl = document.getElementById("overlay-status");
  const statusText = document.getElementById("overlay-status-text");
  const retryBtn = document.getElementById("lyrics-retry");
  const playBtn = document.getElementById("play");
  const playLabel = document.getElementById("play-label");
  const clockEl = document.getElementById("clock");
  const seekEl = document.getElementById("seek");
  const learnedEl = document.getElementById("learned");
  const jumpBtn = document.getElementById("jump-chorus");

  if (!stage || !lyricsEl || !playBtn || !seekEl) return;

  const reduceMotion = window.matchMedia("(prefers-reduced-motion: reduce)").matches;

  const state = {
    t: reduceMotion ? 27.35 : 0,
    playing: !reduceMotion,
    style: "scroll",
    out: "headset",
    learned: true,
  };

  const view = {
    ready: false,
    style: "scroll",
    lines: [],
    gaps: [],
    rows: [],
    lineRowIdx: [],
    timings: [],
    areaH: 0,
    fontPx: 20,
    targetRatio: K.SCROLL_TARGET_RATIO,
    maxScroll: 0,
    reset: true,
    hasFrame: false,
    lastTMs: 0,
    committedTop: 0,
    committedLead: null,
    curves: [],
    effects: [],
    scaleActive: null,
    focus: null,
    hlValid: false,
    hlActive: undefined,
    hlPrev: null,
    hlLeftAt: 0,
    karaokeDots: null,
    kKey: "",
    kPos: new Map(),
    kMode: "",
    kActiveRowIdx: null,
    kNextRowIdx: null,
    kActiveLit: null,
  };

  // ---------------------------------------------------------------- outputs

  const OUTPUTS = {
    speakers: {
      player: "Firefox · MPRIS",
      defaultSink: "Speakers · 3 ms",
      routed: "— fallback to default",
      auto: 3,
      route: "Speakers · 3 ms (default)",
      routeNote: "no linked stream found · fallback to default sink",
    },
    headset: {
      player: "Firefox · MPRIS",
      defaultSink: "Speakers · 3 ms",
      routed: "USB Headset · 24 ms",
      auto: 24,
      route: "USB Headset · 24 ms",
      routeNote: "linked stream · default sink: Speakers",
    },
    bluetooth: {
      player: "Pixel 9 · BlueZ",
      defaultSink: "WH-1000XM5 · 185 ms",
      routed: "— BlueZ player",
      auto: 185,
      route: "WH-1000XM5 · 185 ms",
      routeNote: "BlueZ transport vs default sink: the larger wins",
    },
  };

  function offsets() {
    const o = OUTPUTS[state.out] || OUTPUTS.headset;
    const learned = state.learned ? 50 : 0;
    return { auto: o.auto, learned, total: o.auto + learned, o };
  }

  function setText(id, text) {
    const el = document.getElementById(id);
    if (el) el.textContent = text;
  }

  function updateTelemetry() {
    const { auto, total, o } = offsets();
    setText("t-player", o.player);
    setText("t-default", o.defaultSink);
    setText("t-routed", o.routed);
    setText("t-auto", `+${auto} ms`);
    setText("t-learned", state.learned ? "+50 ms · 3 tracks" : "0 ms · 3 tracks (manual global 0)");
    setText("t-total", `+${total} ms ahead`);
    setText("chain-route", o.route);
    setText("chain-route-note", o.routeNote);
    setText("chain-learned", state.learned ? "+50 ms" : "0 ms");
    setText(
      "chain-learned-note",
      state.learned ? "median of 3 tracks, written into global" : "no learned value · global stays 0 ms"
    );
    setText("chain-total", `+${total} ms ahead`);
  }

  // ----------------------------------------------------------------- status

  function showStatus(text, canRetry) {
    if (!statusEl) return;
    statusEl.hidden = false;
    if (statusText) statusText.textContent = text;
    if (retryBtn) retryBtn.hidden = !canRetry;
  }

  function hideStatus() {
    if (statusEl) statusEl.hidden = true;
    if (retryBtn) retryBtn.hidden = true;
  }

  // ------------------------------------------------------------ DOM building

  function setCached(el, cache, key, prop, value) {
    if (cache[key] === value) return;
    cache[key] = value;
    el.style[prop] = value;
  }

  function buildDom() {
    lyricsEl.textContent = "";
    view.rows = [];
    view.lineRowIdx = [];

    const rawRows = [];
    const gaps = instrumentalGaps(view.lines, K.INSTRUMENTAL_GAP_MS, TRACK.duration * 1000);
    view.gaps = gaps;
    let gi = 0;
    view.lines.forEach((line, lineIdx) => {
      while (gi < gaps.length && gaps[gi].endMs <= line.startMs) {
        rawRows.push({ kind: "gap", startMs: gaps[gi].startMs });
        gi++;
      }
      rawRows.push({ kind: "lyric", startMs: line.startMs, lineIdx });
    });
    while (gi < gaps.length) {
      rawRows.push({ kind: "gap", startMs: gaps[gi].startMs });
      gi++;
    }
    rawRows.sort((a, b) => a.startMs - b.startMs);

    rawRows.forEach((spec) => {
      const el = document.createElement("div");
      el.className = "row " + spec.kind;
      if (spec.kind === "gap") {
        const dots = document.createElement("span");
        dots.className = "dots";
        const dotsRefs = [];
        for (let i = 0; i < 3; i++) {
          const dot = document.createElement("i");
          dot.cache = {};
          dots.appendChild(dot);
          dotsRefs.push(dot);
        }
        el.appendChild(dots);
        view.rows.push({
          kind: "gap",
          startMs: spec.startMs,
          el,
          cache: {},
          layoutTop: 0,
          rowHeight: 0,
          dots: dotsRefs,
          litState: "off",
          shown: true,
        });
      } else {
        const line = view.lines[spec.lineIdx];
        const words = line.words.map((word) => {
          const wordEl = document.createElement("span");
          wordEl.className = "word";
          const base = document.createElement("span");
          base.className = "w-base";
          const lit = document.createElement("span");
          lit.className = "w-lit";
          lit.cache = {};
          const sung = document.createElement("span");
          sung.className = "w-sung";
          sung.cache = {};
          const chars = Array.from(word.text);
          const duration = Math.max(word.endMs - word.startMs, 0);
          const zero = duration <= 0;
          const waves = zero
            ? chars.map(() => ({ delayMs: 0, durationMs: K.LETTER_WAVE_DURATION_MS }))
            : planLetterWave(
                chars.length,
                duration,
                duration * K.SWIPE_DURATION_RATIO,
                duration * K.SWIPE_LEAD_RATIO,
                K.LETTER_WAVE_DURATION_MS
              );
          const letters = chars.map((ch, li) => {
            const baseSpan = document.createElement("span");
            baseSpan.className = "letter";
            baseSpan.textContent = ch;
            base.appendChild(baseSpan);
            const sungSpan = document.createElement("span");
            sungSpan.className = "letter";
            sungSpan.textContent = ch;
            sung.appendChild(sungSpan);
            return {
              baseEl: baseSpan,
              sungEl: sungSpan,
              baseCache: {},
              sungCache: {},
              waveStartMs: word.startMs + (waves[li] ? waves[li].delayMs : 0),
              waveDurMs: waves[li] ? waves[li].durationMs : K.LETTER_WAVE_DURATION_MS,
            };
          });
          lit.appendChild(sung);
          wordEl.append(base, lit);
          el.appendChild(wordEl);
          return {
            startMs: word.startMs,
            endMs: word.endMs,
            dur: duration,
            zero,
            longWord: !zero && duration > K.LONG_NOTE_MS,
            el: wordEl,
            lit,
            sung,
            cache: {},
            letters,
          };
        });
        const row = {
          kind: "lyric",
          lineIdx: spec.lineIdx,
          startMs: spec.startMs,
          el,
          cache: {},
          layoutTop: 0,
          rowHeight: 0,
          words,
          litState: "off",
          shown: true,
        };
        view.lineRowIdx[spec.lineIdx] = view.rows.length;
        view.rows.push(row);
      }
      lyricsEl.appendChild(el);
    });

    // Instrumental dots used by the Karaoke style (no gap row is shown there).
    const kd = document.createElement("div");
    kd.className = "dots karaoke-dots";
    kd.hidden = true;
    for (let i = 0; i < 3; i++) {
      const dot = document.createElement("i");
      dot.cache = {};
      kd.appendChild(dot);
    }
    lyricsEl.appendChild(kd);
    view.karaokeDots = kd;
    if (trackHeader) {
      const rec = view.record;
      if (rec && rec.trackName) trackHeader.textContent = `${rec.trackName} — ${rec.artistName || TRACK.artist}`;
    }
  }

  function setRowVisible(row, show) {
    if (row.shown === show) return;
    row.shown = show;
    row.el.style.visibility = show ? "visible" : "hidden";
  }

  function setRowBase(row, y, scale, opacity, blur) {
    setCached(row.el, row.cache, "transform", "transform", `translateY(${y.toFixed(2)}px) scale(${scale.toFixed(4)})`);
    setCached(row.el, row.cache, "opacity", "opacity", opacity >= 0.999 ? "1" : opacity.toFixed(3));
    setCached(row.el, row.cache, "filter", "filter", blur > 0.05 ? `blur(${blur.toFixed(2)}px)` : "none");
  }

  function resetWordCaches(word) {
    word.cache = {};
    word.sung.cache = {};
    word.lit.cache = {};
    for (const letter of word.letters) {
      letter.baseCache = {};
      letter.sungCache = {};
      letter.baseEl.style.transform = "none";
      letter.sungEl.style.transform = "none";
    }
  }

  function clearWordState(word) {
    setCached(word.sung, word.cache, "vis", "visibility", "hidden");
    setCached(word.lit, word.cache, "opacity", "opacity", "1");
    setCached(word.lit, word.cache, "filter", "filter", "none");
    if (word.cache.mask !== "none") {
      word.cache.mask = "none";
      word.sung.style.webkitMaskImage = "none";
      word.sung.style.maskImage = "none";
    }
    for (const letter of word.letters) {
      setCached(letter.baseEl, letter.baseCache, "transform", "transform", "none");
      setCached(letter.sungEl, letter.sungCache, "transform", "transform", "none");
    }
  }

  function deactivateRow(row) {
    if (row.kind !== "lyric") return;
    if (row.litState === "off") return;
    row.litState = "off";
    row.el.classList.remove("lit-on");
    for (const word of row.words) clearWordState(word);
  }

  function activateRow(row) {
    row.litState = "active";
    row.el.classList.add("lit-on");
    for (const word of row.words) {
      resetWordCaches(word);
      word.sung.style.webkitMaskImage = "none";
      word.sung.style.maskImage = "none";
      word.sung.style.visibility = "hidden";
      word.lit.style.opacity = "1";
      word.lit.style.filter = "none";
    }
  }

  function setExitRow(row) {
    row.litState = "exit";
    row.el.classList.add("lit-on");
    for (const word of row.words) {
      resetWordCaches(word);
      word.sung.style.visibility = "visible";
      word.sung.style.webkitMaskImage = "none";
      word.sung.style.maskImage = "none";
      word.lit.style.filter = "none";
      word.lit.style.opacity = "1";
    }
  }

  function updateActiveRow(row, tMs) {
    const fontPx = view.fontPx;
    for (const word of row.words) {
      const start = word.startMs;
      const end = word.endMs;
      const edges = sweepEdges(tMs, start, end);
      let visible;
      let mask = "none";
      let fade = 0;
      if (word.zero) {
        fade = fadeIn(tMs, start);
        visible = fade > 0.001;
        if (visible) setCached(word.lit, word.lit.cache, "opacity", "opacity", fade.toFixed(3));
      } else if (edges[1] <= 0) {
        visible = false;
      } else if (edges[0] >= 1) {
        visible = true;
      } else {
        visible = true;
        mask = `linear-gradient(90deg, #000 ${(edges[0] * 100).toFixed(3)}%, rgba(0,0,0,0) ${(edges[1] * 100).toFixed(3)}%)`;
      }
      setCached(word.sung, word.sung.cache, "vis", "visibility", visible ? "visible" : "hidden");
      if (visible && word.cache.mask !== mask) {
        word.cache.mask = mask;
        word.sung.style.webkitMaskImage = mask;
        word.sung.style.maskImage = mask;
      }
      let filter = "none";
      if (visible) {
        const radiusPx = glowRadiusEm(tMs, start, end) * fontPx;
        const glowOn =
          tMs >= start &&
          radiusPx > 0.08 &&
          (word.zero ? fade > 0.001 : edges[1] > 0);
        if (glowOn) {
          filter = `drop-shadow(0 0 ${radiusPx.toFixed(2)}px rgba(255,255,255,${K.GLOW_ALPHA}))`;
        }
      }
      setCached(word.lit, word.lit.cache, "filter", "filter", filter);
      const [dx, sx] = reduceMotion ? [0, 1] : wobble(tMs, start);
      const tx = dx.toFixed(4);
      for (const letter of word.letters) {
        const [lift, swell] = reduceMotion
          ? [0, 1]
          : letterWave(tMs, letter.waveStartMs, letter.waveDurMs, word.longWord);
        const tr = `translate(${tx}em, ${(-lift).toFixed(4)}em) scale(${(sx * swell).toFixed(4)}, ${swell.toFixed(4)})`;
        setCached(letter.baseEl, letter.baseCache, "transform", "transform", tr);
        setCached(letter.sungEl, letter.sungCache, "transform", "transform", tr);
      }
    }
  }

  // --------------------------------------------------------------- measuring

  function measureLayout() {
    if (!view.rows.length) return;
    for (const row of view.rows) row.el.classList.remove("k-active", "k-next", "k-gapline", "k-upcoming");
    if (view.karaokeDots) view.karaokeDots.hidden = true;
    view.kKey = "";

    const cs = getComputedStyle(lyricsEl);
    view.fontPx = parseFloat(cs.fontSize) || 20;
    view.areaH = lyricsEl.clientHeight;
    const gapPx = view.fontPx * 0.42;
    const boxExtra = view.fontPx * (0.42 + 0.25);
    const n = view.rows.length;
    let top = 0;
    let contentH = 0;
    let lastLyric = -1;
    for (let i = 0; i < n; i++) {
      const row = view.rows[i];
      let h;
      if (row.kind === "gap") h = view.fontPx * 1.1;
      else h = row.el.offsetHeight || view.fontPx * 1.25;
      row.layoutTop = top;
      row.rowHeight = h;
      top += h + gapPx;
      contentH += h + gapPx;
      if (row.kind === "lyric") lastLyric = i;
    }
    let lastCentre = view.areaH;
    if (lastLyric >= 0) {
      let before = 0;
      for (let i = 0; i < lastLyric; i++) before += view.rows[i].rowHeight + gapPx;
      lastCentre = before + (view.rows[lastLyric].rowHeight + boxExtra) * 0.5;
    }
    const targetRatio = view.style === "panel" ? K.PANEL_TARGET_RATIO : K.SCROLL_TARGET_RATIO;
    const belowTarget = view.areaH * (1 - targetRatio);
    const paddingBottom = Math.ceil(
      Math.max(lastCentre + belowTarget - contentH, view.areaH - contentH, 0)
    );
    view.maxScroll = Math.max(contentH + paddingBottom - view.areaH, 0);
    view.targetRatio = targetRatio;
    view.timings = view.rows.map((row, i) => {
      let endMs;
      if (i + 1 < n) endMs = Math.max(view.rows[i + 1].startMs, row.startMs + 1);
      else if (row.kind === "lyric") endMs = Math.max(view.lines[row.lineIdx].endMs, row.startMs + 1);
      else endMs = row.startMs + 60000;
      return {
        startMs: row.startMs,
        durationMs: Math.max(endMs - row.startMs, 1),
        top: row.layoutTop,
        height: row.rowHeight + boxExtra,
      };
    });
  }

  function clearAllRowState() {
    for (const row of view.rows) {
      deactivateRow(row);
      row.el.classList.remove("k-active", "k-next", "k-gapline", "k-upcoming");
      row.cache = {};
      row.el.style.transform = "translateY(0px)";
      row.el.style.opacity = "1";
      row.el.style.filter = "none";
      row.el.style.visibility = "visible";
      row.shown = true;
      if (row.dots) for (const d of row.dots) d.cache = {};
    }
    view.kActiveLit = null;
    view.kPos = new Map();
    if (view.karaokeDots) view.karaokeDots.hidden = true;
  }

  function resetEngine() {
    clearAllRowState();
    view.reset = true;
    view.hasFrame = false;
    view.lastTMs = 0;
    view.committedTop = 0;
    view.committedLead = null;
    view.curves = view.rows.map(() => new ScrollCurves());
    view.effects = view.rows.map(() => new FocusTrans());
    view.scaleActive = null;
    view.focus = null;
    view.hlValid = false;
    view.hlActive = undefined;
    view.hlPrev = null;
    view.hlLeftAt = 0;
    view.kKey = "";
    view.kMode = "";
    view.kActiveLit = null;
  }

  // ------------------------------------------------------- scroll & panel

  function activeRowAt(rows, tMs) {
    let idx = 0;
    let found = -1;
    while (idx < rows.length && rows[idx].startMs <= tMs) {
      found = idx;
      idx++;
    }
    return found;
  }

  function targetLook(i, focusIdx, activeRow, fontPx) {
    let look;
    if (focusIdx === null) look = { opacity: 1, blur: 0, scale: REST_SCALE };
    else look = focusLook(i - focusIdx, fontPx);
    look.scale = reduceMotion ? 1.0 : activeRow === i ? 1.0 : REST_SCALE;
    return look;
  }

  function frameScrollPanel(tMs) {
    const n = view.rows.length;
    if (!n) return;
    const jumped = view.hasFrame && (tMs + 1 < view.lastTMs || tMs > view.lastTMs + 500);
    const reset = view.reset;
    const snap = reset || jumped;
    view.lastTMs = tMs;
    view.hasFrame = true;

    const scrollTime = tMs + K.SCROLL_TIMING_OFFSET_MS;
    const focused = focusedLines(view.timings, scrollTime, K.EARLY_SCROLL_CONSIDER_MS);
    const focusIdx = focused.length ? focused[0] : null;
    const activeRow = activeRowAt(view.rows, tMs);
    const activeChanged = view.scaleActive !== activeRow;
    const focusChanged = view.focus !== focusIdx;
    if (reset || snap || activeChanged || focusChanged) {
      for (let i = 0; i < n; i++) {
        const look = targetLook(i, focusIdx, activeRow, view.fontPx);
        if (reset || snap) view.effects[i].snap(look);
        else view.effects[i].retarget(look, tMs);
      }
    }

    // Better Lyrics `note_active_line`: the previous line fades its highlight
    // out over 500 ms once it stops being the sung line.
    const activeLyric =
      activeRow >= 0 && view.rows[activeRow].kind === "lyric" ? view.rows[activeRow].lineIdx : null;
    if (!view.hlValid || snap) {
      view.hlValid = true;
      view.hlActive = activeLyric;
      view.hlPrev = null;
      view.hlLeftAt = tMs;
    } else if (view.hlActive !== activeLyric) {
      view.hlPrev = view.hlActive;
      view.hlLeftAt = tMs;
      view.hlActive = activeLyric;
    }

    // Autoscroll: commit when the scroll clock reaches the lead row's start.
    const followed = focused.length ? focused : [0];
    const lead = followed[followed.length - 1];
    const commit =
      reset ||
      snap ||
      (lead != null &&
        lead < n &&
        scrollTime >= view.timings[lead].startMs &&
        view.committedLead !== lead);
    if (commit) {
      const dec = computeScrollDecision(
        view.timings,
        view.areaH,
        view.targetRatio,
        scrollTime,
        K.EARLY_SCROLL_CONSIDER_MS,
        K.LYRIC_ENDING_THRESHOLD_MS
      );
      if (dec) {
        const target = clamp(dec.toScrollTop, 0, view.maxScroll);
        const delta = target - view.committedTop;
        if (reset || snap) {
          for (const c of view.curves) c.clear();
          view.committedTop = target;
        } else {
          if (Math.abs(delta) > K.SCROLL_DEADBAND_PX) {
            const plan = planLineScroll(
              view.timings,
              dec.lead,
              view.committedTop,
              target,
              view.areaH,
              {
                differentialEffects: !reduceMotion,
                continuesEngineScroll: true,
                forceFullStagger: false,
              }
            );
            for (const p of plan) {
              const curves = view.curves[p.lineIndex];
              if (curves) curves.add(tMs, delta, p.durationMs, SCROLL_EASE);
            }
          }
          view.committedTop = target;
        }
        view.committedLead = dec.lead;
      }
    }
    view.scaleActive = activeRow;
    view.focus = focusIdx;
    view.reset = false;
    for (const c of view.curves) c.prune(tMs);

    for (let i = 0; i < n; i++) {
      const row = view.rows[i];
      const look = view.effects[i].look(tMs);
      const curve = view.curves[i] ? view.curves[i].offset(tMs) : 0;
      const y = row.layoutTop - view.committedTop + curve;
      const isActive = activeRow === i;
      const off = y + row.rowHeight < -40 || y > view.areaH + 40;

      if (row.kind === "gap") {
        const alpha = clamp(isActive ? 0.95 : look.opacity * 0.8, 0, 1);
        const show = !off && alpha > 0.004;
        setRowVisible(row, show);
        if (show) {
          setRowBase(row, y, 1, alpha, 0);
          row.dots.forEach((dot, di) => {
            const scale = reduceMotion ? 1 : instrumentalDot(tMs, di);
            setCached(dot, dot.cache, "transform", "transform", `scale(${scale.toFixed(4)})`);
          });
        }
        continue;
      }

      const exiting = view.hlPrev !== null && row.lineIdx === view.hlPrev && !isActive;
      const exitFade = exiting && tMs >= view.hlLeftAt ? fadeOut(tMs - view.hlLeftAt) : 0;
      if (off && !isActive && exitFade <= 0.001) {
        setRowVisible(row, false);
        deactivateRow(row);
        continue;
      }
      setRowVisible(row, true);
      const blur = !isActive && look.blur > 0.05 ? look.blur : 0;
      if (isActive) {
        setRowBase(row, y, look.scale, look.opacity, 0);
        if (row.litState !== "active") activateRow(row);
        updateActiveRow(row, tMs);
      } else if (exitFade > 0.001) {
        setRowBase(row, y, look.scale, look.opacity, blur);
        if (row.litState !== "exit") {
          setExitRow(row);
        }
        for (const word of row.words) {
          setCached(word.lit, word.lit.cache, "opacity", "opacity", exitFade.toFixed(3));
        }
      } else {
        setRowBase(row, y, look.scale, look.opacity, blur);
        if (row.litState !== "off") deactivateRow(row);
      }
    }
  }

  // ---------------------------------------------------------------- karaoke

  function applyKaraokeLayout(mode, activeRowIdx, nextRowIdx) {
    for (const row of view.rows) {
      row.el.classList.remove("k-active", "k-next", "k-gapline", "k-upcoming");
      // Karaoke draws its own dots instead of the scrolling gap rows.
      if (row.kind === "gap") setRowVisible(row, false);
    }
    const pos = new Map();
    view.karaokeDots.hidden = mode !== "gap";
    let activeRowEl = null;
    let nextRowEl = null;
    if (activeRowIdx !== null) {
      const row = view.rows[activeRowIdx];
      row.el.classList.add("k-active");
      activeRowEl = row.el;
    }
    if (nextRowIdx !== null) {
      const row = view.rows[nextRowIdx];
      row.el.classList.add(mode === "active" ? "k-next" : mode === "gap" ? "k-gapline" : "k-upcoming");
      nextRowEl = row.el;
    }
    // Measure after the font-size classes are applied.
    const gapPx = view.fontPx * 0.28;
    const hA = activeRowEl ? activeRowEl.offsetHeight : 0;
    const hN = nextRowEl ? nextRowEl.offsetHeight : 0;
    if (mode === "active") {
      const total = hA + (nextRowIdx !== null ? gapPx + hN : 0);
      const y = (view.areaH - total) * 0.46;
      pos.set(activeRowIdx, y);
      if (nextRowIdx !== null) pos.set(nextRowIdx, y + hA + gapPx);
    } else if (mode === "gap") {
      if (nextRowIdx !== null) pos.set(nextRowIdx, view.areaH * 0.61);
    } else if (nextRowIdx !== null) {
      pos.set(nextRowIdx, (view.areaH - hN) * 0.5);
    }
    view.kPos = pos;
    view.kMode = mode;
    view.kActiveRowIdx = activeRowIdx;
    view.kNextRowIdx = nextRowIdx;
  }

  function frameKaraoke(tMs) {
    if (!view.rows.length) return;
    const lines = view.lines;
    let gap = null;
    for (const g of view.gaps) {
      if (tMs >= g.startMs && tMs < g.endMs) {
        gap = g;
        break;
      }
    }
    let activeIdx = null;
    if (!gap) {
      for (let i = 0; i < lines.length; i++) {
        if (lines[i].startMs <= tMs) activeIdx = i;
        else break;
      }
    }
    let mode;
    let activeRowIdx = null;
    let nextRowIdx = null;
    if (gap) {
      mode = "gap";
      const li = lines.findIndex((l) => l.startMs >= gap.endMs);
      if (li >= 0) nextRowIdx = view.lineRowIdx[li];
    } else if (activeIdx === null) {
      mode = "before";
      nextRowIdx = view.lineRowIdx[0];
    } else {
      mode = "active";
      activeRowIdx = view.lineRowIdx[activeIdx];
      if (activeIdx + 1 < lines.length) nextRowIdx = view.lineRowIdx[activeIdx + 1];
    }
    const key = `${mode}:${activeRowIdx}:${nextRowIdx}:${view.areaH.toFixed(1)}:${view.fontPx.toFixed(2)}`;
    if (key !== view.kKey) {
      view.kKey = key;
      applyKaraokeLayout(mode, activeRowIdx, nextRowIdx);
    }
    if (view.kActiveLit !== activeRowIdx) {
      if (view.kActiveLit !== null && view.rows[view.kActiveLit]) deactivateRow(view.rows[view.kActiveLit]);
      view.kActiveLit = activeRowIdx;
      if (activeRowIdx !== null) activateRow(view.rows[activeRowIdx]);
    }
    for (let i = 0; i < view.rows.length; i++) {
      const row = view.rows[i];
      if (row.kind === "gap") continue;
      const y = view.kPos.get(i);
      if (y === undefined) {
        setRowVisible(row, false);
        if (row.litState !== "off" && i !== activeRowIdx) deactivateRow(row);
        continue;
      }
      setRowVisible(row, true);
      setCached(row.el, row.cache, "transform", "transform", `translateY(${y.toFixed(2)}px)`);
      let opacity = 1;
      if (i === nextRowIdx) {
        opacity = mode === "active" ? 0.58 : mode === "gap" ? 0.62 : 0.6;
      }
      setCached(row.el, row.cache, "opacity", "opacity", opacity >= 0.999 ? "1" : opacity.toFixed(3));
      setCached(row.el, row.cache, "filter", "filter", "none");
      if (i === activeRowIdx) {
        if (row.litState !== "active") activateRow(row);
        updateActiveRow(row, tMs);
      } else if (row.litState !== "off") {
        deactivateRow(row);
      }
    }
    if (mode === "gap" && view.karaokeDots) {
      const dots = view.karaokeDots.children;
      for (let di = 0; di < dots.length; di++) {
        const dot = dots[di];
        const scale = reduceMotion ? 1 : instrumentalDot(tMs, di);
        setCached(dot, dot.cache || (dot.cache = {}), "transform", "transform", `scale(${scale.toFixed(4)})`);
      }
    }
  }

  // --------------------------------------------------------------- rendering

  function formatTime(seconds) {
    const safe = Math.max(0, Math.min(TRACK.duration, seconds));
    const m = Math.floor(safe / 60);
    const s = safe - m * 60;
    return `${m}:${s.toFixed(1).padStart(4, "0")}`;
  }

  function render() {
    const { total } = offsets();
    const tMs = state.t * 1000 + total;
    if (view.ready) {
      if (state.style === "karaoke") frameKaraoke(tMs);
      else frameScrollPanel(tMs);
    }
    clockEl.textContent = `${formatTime(state.t)} / ${formatTime(TRACK.duration)}`;
    if (document.activeElement !== seekEl) seekEl.value = String(state.t.toFixed(2));
  }

  // --------------------------------------------------------------- transport

  let rafId = 0;
  let lastNow = 0;

  function frame(now) {
    if (!state.playing) {
      rafId = 0;
      return;
    }
    const dt = Math.min(0.1, Math.max(0, (now - lastNow) / 1000));
    lastNow = now;
    state.t += dt;
    if (state.t >= TRACK.duration) state.t = 0;
    render();
    rafId = requestAnimationFrame(frame);
  }

  function setPlaying(playing) {
    state.playing = playing;
    playBtn.dataset.state = playing ? "playing" : "paused";
    playBtn.setAttribute("aria-label", playing ? "Pause demonstration" : "Play demonstration");
    if (playLabel) playLabel.textContent = playing ? "Pause" : "Play";
    if (playing && !rafId) {
      lastNow = performance.now();
      rafId = requestAnimationFrame(frame);
    }
  }

  playBtn.addEventListener("click", () => setPlaying(!state.playing));

  seekEl.addEventListener("input", () => {
    state.t = clamp(parseFloat(seekEl.value) || 0, 0, TRACK.duration);
    view.reset = true;
    render();
  });

  if (jumpBtn) {
    jumpBtn.addEventListener("click", () => {
      state.t = CHORUS_AT;
      view.reset = true;
      render();
    });
  }

  document.querySelectorAll(".seg [data-style]").forEach((btn) => {
    btn.addEventListener("click", () => {
      const style = btn.dataset.style;
      if (!style || style === state.style) return;
      setStyle(style);
    });
  });

  function setStyle(style) {
    state.style = style;
    view.style = style;
    stage.dataset.style = style;
    document.querySelectorAll(".seg [data-style]").forEach((b) => {
      b.setAttribute("aria-pressed", b.dataset.style === style ? "true" : "false");
    });
    if (style === "panel") {
      if (panelLyrics) panelLyrics.appendChild(lyricsEl);
    } else {
      lyricsHost.appendChild(lyricsEl);
    }
    if (view.ready) {
      measureLayout();
      resetEngine();
      render();
    }
  }

  document.querySelectorAll(".seg [data-out]").forEach((btn) => {
    btn.addEventListener("click", () => {
      const out = btn.dataset.out;
      if (!out || !OUTPUTS[out]) return;
      state.out = out;
      stage.dataset.out = out;
      document.querySelectorAll(".seg [data-out]").forEach((b) => {
        b.setAttribute("aria-pressed", b.dataset.out === out ? "true" : "false");
      });
      // The lyric time moves with the offset; snap the engine while paused.
      if (!state.playing) view.reset = true;
      updateTelemetry();
      render();
    });
  });

  if (learnedEl) {
    learnedEl.checked = state.learned;
    learnedEl.addEventListener("change", () => {
      state.learned = learnedEl.checked;
      if (!state.playing) view.reset = true;
      updateTelemetry();
      render();
    });
  }

  // Keep the layout exact when the stage is resized or the fonts arrive.
  function relayout() {
    if (!view.ready) return;
    measureLayout();
    resetEngine();
    render();
  }

  if ("ResizeObserver" in window) {
    let pending = 0;
    new ResizeObserver(() => {
      cancelAnimationFrame(pending);
      pending = requestAnimationFrame(relayout);
    }).observe(stage);
  } else {
    window.addEventListener("resize", relayout);
  }
  if (document.fonts && document.fonts.ready) {
    document.fonts.ready.then(() => relayout());
  }

  // ------------------------------------------------------------------- start

  async function loadLyrics() {
    showStatus("Loading lyrics from LRCLIB…", false);
    try {
      const record = await loadTrack();
      const rawLines = parseLyricsFile(record.lyricsfile);
      const lines = normalizeLines(rawLines);
      if (!lines.length) throw new Error("No timed lines in the LRCLIB record");
      view.record = record;
      view.lines = lines;
      buildDom();
      measureLayout();
      resetEngine();
      view.ready = true;
      hideStatus();
      render();
    } catch (_) {
      showStatus("Lyrics are unavailable right now. Check your connection and try again.", true);
    }
  }

  if (retryBtn) {
    retryBtn.addEventListener("click", () => {
      loadLyrics();
    });
  }

  stage.dataset.style = state.style;
  stage.dataset.out = state.out;
  lyricsEl.classList.add("engine");
  updateTelemetry();
  setPlaying(state.playing);
  render();
  loadLyrics();
})();
