// Reference page: pinned Better Lyrics DOM/WAAPI engine (@braccato/core 1.22.0).
// Driven by tools/ab/capture.mjs through window.__renderAt(tMs).
//
// Determinism: the engine is played on a scripted clock. `performance.now`,
// `Date.now` and the document timeline seen by the engine all return the
// scripted lyric time (ms), so every WAAPI animation the engine creates gets a
// start time expressed in lyric time. Before each capture the page pauses all
// animations and moves each one to the lyric-time offset it would have in real
// playback. Snapshots and video frames are reproducible frame for frame.
import { createLyricsRenderer, resetPlaybackClock } from "./node_modules/@braccato/core/dist/index.js";
import { LYRICS } from "./fixture.js";

const raf = () => new Promise((resolve) => requestAnimationFrame(resolve));
const STEP_MS = 20;

try {
  // Make sure the web font has loaded before the engine measures words:
  // setLyrics caches glyph geometry, so a fallback font would stick.
  await document.fonts.load('700 48px "Satoshi"');
  await document.fonts.ready;

  const frame = document.getElementById("frame");
  const mount = () => document.getElementById("lyrics");

  // -- Scripted clock -------------------------------------------------------
  let fakeNowMs = 0;
  const realPerfNow = performance.now.bind(performance);
  const realTimeline = document.timeline;
  const fakeTimeline = {
    get currentTime() {
      return fakeNowMs;
    },
  };
  Object.defineProperty(document, "timeline", { configurable: true, get: () => fakeTimeline });
  performance.now = () => fakeNowMs;
  Date.now = () => fakeNowMs;
  window.__realPerfNow = realPerfNow;

  // -- Animation tracking ---------------------------------------------------
  // Every animation created by the engine goes through element.animate().
  // Its logical clock is the scripted time at which it was created, unless
  // the engine anchors it explicitly (startTime = lyric-anchored start).
  const animInfo = new WeakMap();
  const origAnimate = Element.prototype.animate;
  Element.prototype.animate = function patchedAnimate(keyframes, options) {
    const animation = origAnimate.call(this, keyframes, options);
    animInfo.set(animation, { fakeStart: fakeNowMs });
    return animation;
  };
  // The engine reads and writes `animation.startTime` against the scripted
  // clock. The browser, however, advances animations on its real timeline; if
  // it received the scripted value (e.g. 16900 ms) after more than that much
  // real time had elapsed, the animation would already be finished and, with
  // `fill: "none"`, silently dropped before `freezeAt` could place it. Keep
  // the real start time far in the future so every animation stays in its
  // before phase until `freezeAt` positions it, and answer the engine with
  // the scripted value it wrote.
  const REAL_START_SENTINEL_MS = 1e9;
  const startDesc = Object.getOwnPropertyDescriptor(Animation.prototype, "startTime");
  Object.defineProperty(Animation.prototype, "startTime", {
    configurable: true,
    get() {
      const info = animInfo.get(this);
      if (info && typeof info.fakeStart === "number") return info.fakeStart;
      return startDesc.get.call(this);
    },
    set(value) {
      const info = animInfo.get(this);
      if (info && typeof value === "number") {
        info.fakeStart = value;
        startDesc.set.call(this, realTimeline.currentTime + REAL_START_SENTINEL_MS);
        return;
      }
      startDesc.set.call(this, value);
    },
  });

  // -- Host focus look (core 1.22.0 has no focus consumer) ------------------
  // Values from MaterialPulse focus lists (docs/ANIMATION_REFERENCE.md).
  // Opacity and blur transition over 360 ms ease-in-out, interruptibly, from
  // the current value (same model as crates/render FocusTrans).
  const FOCUS_BEFORE = [1, 0.78, 0.45, 0.21];
  const FOCUS_AFTER = [1, 0.9, 0.73, 0.48, 0.25];
  const FOCUS_BLUR = [0, 0, 0, 0.4, 1];
  const FOCUS_MS = 360;
  const FONT_SCALE = 48 / 40;
  const sample = (a, b, t) => a + (b - a) * t;
  function bezier(p1x, p1y, p2x, p2y) {
    // CSS cubic-bezier solver (Newton + bisection), same semantics as Blink.
    const cx = 3 * p1x;
    const bx = 3 * (p2x - p1x) - cx;
    const ax = 1 - cx - bx;
    const cy = 3 * p1y;
    const by = 3 * (p2y - p1y) - cy;
    const ay = 1 - cy - by;
    const curveX = (t) => ((ax * t + bx) * t + cx) * t;
    const curveY = (t) => ((ay * t + by) * t + cy) * t;
    const dX = (t) => (3 * ax * t + 2 * bx) * t + cx;
    return (x) => {
      if (x <= 0) return 0;
      if (x >= 1) return 1;
      let t = x;
      for (let i = 0; i < 8; i++) {
        const err = curveX(t) - x;
        if (Math.abs(err) < 1e-6) break;
        const d = dX(t);
        if (Math.abs(d) < 1e-6) break;
        t -= err / d;
      }
      let lo = 0;
      let hi = 1;
      if (curveX(t) < x) lo = t;
      else hi = t;
      for (let i = 0; i < 24 && Math.abs(curveX(t) - x) > 1e-6; i++) {
        t = (lo + hi) / 2;
        if (curveX(t) < x) lo = t;
        else hi = t;
      }
      return curveY(t);
    };
  }
  const easeInOut = bezier(0.42, 0, 0.58, 1);

  let focusStates = new Map();
  let firstFocus = true;

  function transitionValue(tr, now) {
    if (!tr) return 0;
    const p = Math.min(1, Math.max(0, (now - tr.start) / FOCUS_MS));
    return sample(tr.from, tr.to, easeInOut(p));
  }
  function retarget(tr, to, now, snap) {
    if (snap || !tr) return { from: to, to, start: now - FOCUS_MS };
    if (Math.abs(tr.to - to) < 1e-6) return tr;
    return { from: transitionValue(tr, now), to, start: now };
  }
  function applyHostFocus(now, snap) {
    const lines = view.lines.map((l) => l.lyricElement);
    const active = lines.findIndex((el) => el.classList.contains("blyrics--active"));
    if (active < 0) return;
    lines.forEach((el, i) => {
      const d = i - active;
      const table = d < 0 ? FOCUS_BEFORE : FOCUS_AFTER;
      const k = Math.min(Math.abs(d), table.length - 1);
      const kb = Math.min(Math.abs(d), FOCUS_BLUR.length - 1);
      const wantOpacity = table[k];
      const wantBlur = FOCUS_BLUR[kb] * FONT_SCALE;
      let st = focusStates.get(el);
      if (!st) {
        st = {
          opacity: { from: wantOpacity, to: wantOpacity, start: now - FOCUS_MS },
          blur: { from: wantBlur, to: wantBlur, start: now - FOCUS_MS },
        };
        focusStates.set(el, st);
      } else {
        st.opacity = retarget(st.opacity, wantOpacity, now, snap);
        st.blur = retarget(st.blur, wantBlur, now, snap);
      }
      const opacity = transitionValue(st.opacity, now);
      const blur = transitionValue(st.blur, now);
      el.style.opacity = String(opacity);
      el.style.filter = blur > 0.001 ? `blur(${blur}px)` : "";
    });
  }

  // -- Engine lifecycle -----------------------------------------------------
  let view = null;
  let tickedMs = 0;
  let pausedByUs = false;
  // The engine lights words ahead of the player by the theme's timing
  // offsets (0.150 s word-synced, 0.115 s line-synced). Overlayrics uses the
  // TTML times directly, so the reference trims those offsets off with the
  // host tick options (`richsyncOffsetTrim` / `lineOffsetTrim`): both sides
  // then animate at the same lyric time.
  let timingTrims = { richsync: 0.15, line: 0.115 };
  function readTimingTrims() {
    const el = view.lines[0]?.lyricElement;
    if (!el) return;
    const cs = getComputedStyle(el);
    const parse = (name, fallback) => {
      const v = cs.getPropertyValue(name).trim();
      const n = Number.parseFloat(v);
      return Number.isFinite(n) ? n : fallback;
    };
    timingTrims = {
      richsync: parse("--blyrics-richsync-timing-offset", 0.15),
      line: parse("--blyrics-timing-offset", 0.115),
    };
  }

  function resetEngine() {
    for (const a of document.getAnimations()) {
      try {
        a.cancel();
      } catch {}
    }
    pausedByUs = false;
    focusStates = new Map();
    firstFocus = true;
    fakeNowMs = 0;
    tickedMs = 0;
    frame.scrollTop = 0;
    resetPlaybackClock();
    const fresh = document.createElement("div");
    fresh.id = "lyrics";
    mount().replaceWith(fresh);
    view = createLyricsRenderer({
      document,
      window,
      mount: fresh,
      host: { getScrollElement: () => frame },
    });
    view.setLyrics(LYRICS);
    readTimingTrims();
    window.__view = view;
  }

  function tickAt(tMs) {
    fakeNowMs = tMs;
    view.tick(tMs / 1000, {
      isPlaying: true,
      eventCreationTime: Date.now(),
      richsyncOffsetTrim: timingTrims.richsync,
      lineOffsetTrim: timingTrims.line,
    });
    applyHostFocus(tMs, firstFocus);
    firstFocus = false;
    tickedMs = tMs;
  }

  function advanceTo(tMs) {
    let t = tickedMs;
    while (t + STEP_MS < tMs) {
      t += STEP_MS;
      tickAt(t);
    }
    if (t !== tMs || tickedMs !== tMs) tickAt(tMs);
  }

  // Pause every animation and put it at the lyric-time offset it would have
  // at `now` in real playback.
  function freezeAt(now) {
    for (const a of document.getAnimations()) {
      const info = animInfo.get(a);
      let logical = 0;
      if (info) {
        logical = (now - info.fakeStart) * (a.playbackRate || 1);
      } else if (typeof a.currentTime === "number") {
        logical = a.currentTime;
      }
      if (a.playState !== "paused") a.pause();
      try {
        a.currentTime = logical;
      } catch {
        try {
          a.currentTime = Math.max(0, logical);
        } catch {}
      }
    }
    pausedByUs = true;
  }

  function unfreeze() {
    if (!pausedByUs) return;
    for (const a of document.getAnimations()) {
      if (a.playState !== "paused") continue;
      const info = animInfo.get(a);
      try {
        a.play();
        if (info && typeof info.fakeStart === "number") a.startTime = info.fakeStart;
      } catch {}
    }
    pausedByUs = false;
  }

  window.__renderAt = async (tMs) => {
    if (!view || tMs < tickedMs) resetEngine();
    else unfreeze();
    advanceTo(tMs);
    applyHostFocus(tMs, false);
    freezeAt(tMs);
    await raf();
    // rAF may have created nothing, but keep the exact scripted frame.
    applyHostFocus(tMs, false);
    freezeAt(tMs);
    await raf();
    const active = view.lines.filter((l) => l.lyricElement.classList.contains("blyrics--active"));
    return {
      tMs,
      scrollTop: frame.scrollTop,
      lines: view.lines.length,
      active: active.length,
      activeIndex: view.lines.findIndex((l) => l.lyricElement.classList.contains("blyrics--active")),
      sync: view.syncType,
    };
  };

  // Compatibility helper (capture.mjs no longer needs it): advance the
  // scripted clock without capturing.
  window.__preroll = async (fromMs, toMs, step) => {
    if (!view || fromMs < tickedMs) resetEngine();
    else unfreeze();
    const stepMs = Math.max(1, step || STEP_MS);
    for (let t = tickedMs + stepMs; t <= toMs; t += stepMs) tickAt(t);
    await raf();
    return { tickedMs };
  };

  resetEngine();
  window.__ready = true;
} catch (err) {
  window.__error = String(err && err.stack ? err.stack : err);
  window.__ready = false;
  console.error(err);
}
