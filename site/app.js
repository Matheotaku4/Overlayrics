/* Overlayrics site demo: a small browser simulation of the Better Lyrics
   motion and the 0.8.0 sync model. No dependencies. */
(() => {
  "use strict";

  const DURATION = 35;
  const SONG = [
    { start: 0.8, end: 4.4, text: "Streetlights hum in a minor key" },
    { start: 4.8, end: 8.2, text: "Your shadow leans into me" },
    { start: 8.8, end: 12.2, text: "We are paper satellites" },
    { start: 12.6, end: 16.2, text: "Turning slow above the noise" },
    { start: 16.8, end: 20.2, text: "Hold the chorus in your hands" },
    { start: 20.6, end: 24.0, text: "Let the skyline understand" },
    { start: 24.6, end: 28.0, text: "Every signal finds its way" },
    { start: 28.4, end: 31.8, text: "White words above the gray" },
  ];

  const UP_OPACITY = [0.9, 0.73, 0.48, 0.25];
  const UP_BLUR = [0, 0, 0.4, 1];
  const PAST_OPACITY = [0.78, 0.45, 0.21];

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

  const stage = document.getElementById("stage");
  const lyricsEl = document.getElementById("lyrics");
  const instrumentalEl = document.getElementById("instrumental");
  const playBtn = document.getElementById("play");
  const playLabel = document.getElementById("play-label");
  const clockEl = document.getElementById("clock");
  const seekEl = document.getElementById("seek");
  const learnedEl = document.getElementById("learned");

  if (!stage || !lyricsEl || !playBtn || !seekEl) return;

  const reduceMotion = window.matchMedia("(prefers-reduced-motion: reduce)").matches;

  const state = {
    t: reduceMotion ? 10.2 : 0,
    playing: !reduceMotion,
    style: "scroll",
    out: "headset",
    learned: true,
    anchor: 0,
  };

  // ---------------------------------------------------------------- lyrics

  function buildLine(spec) {
    const words = spec.text.split(" ");
    const weights = words.map((w) => w.length + 1.5);
    const total = weights.reduce((a, b) => a + b, 0);
    const span = spec.end - spec.start;
    let cursor = spec.start;
    return {
      start: spec.start,
      end: spec.end,
      words: words.map((text, i) => {
        const dur = (span * weights[i]) / total;
        const w = { text, start: cursor, end: cursor + dur };
        cursor += dur;
        return w;
      }),
    };
  }

  const lines = SONG.map(buildLine);
  const wordRefs = [];
  const lineEls = [];

  lines.forEach((line, li) => {
    const p = document.createElement("p");
    p.className = "line";
    p.dataset.index = String(li);
    const refs = [];
    line.words.forEach((w) => {
      const word = document.createElement("span");
      word.className = "word";
      if (w.end - w.start > 1.5) word.classList.add("long");

      const base = document.createElement("span");
      base.className = "w-base";
      base.textContent = w.text;

      const sung = document.createElement("span");
      sung.className = "w-sung";
      sung.setAttribute("aria-hidden", "true");

      const move = document.createElement("span");
      move.className = "w-move";
      Array.from(w.text).forEach((ch, ci) => {
        const letter = document.createElement("span");
        letter.className = "letter";
        letter.textContent = ch;
        letter.style.setProperty("--i", String(ci));
        move.appendChild(letter);
      });
      sung.appendChild(move);
      word.append(base, sung);
      p.appendChild(word);
      refs.push({ el: word, sung, clip: "" });
    });
    lyricsEl.appendChild(p);
    lineEls.push(p);
    wordRefs.push(refs);
  });

  function locate(t) {
    let current = -1;
    let lastStarted = -1;
    for (let i = 0; i < lines.length; i++) {
      if (t >= lines[i].start) {
        lastStarted = i;
        if (t < lines[i].end) current = i;
      }
    }
    return { current, lastStarted };
  }

  function focusFor(i, current, lastStarted) {
    let opacity;
    let blur = 0;
    let scale = 0.95;
    let active = false;

    if (current >= 0) {
      if (i === current) {
        opacity = 1;
        scale = 1;
        active = true;
      } else if (i < current) {
        const d = current - i - 1;
        opacity = PAST_OPACITY[Math.min(d, PAST_OPACITY.length - 1)];
      } else {
        const d = i - current - 1;
        opacity = d < UP_OPACITY.length ? UP_OPACITY[d] : 0.18;
        blur = d < UP_BLUR.length ? UP_BLUR[d] : 1;
      }
    } else if (lastStarted >= 0 && i <= lastStarted) {
      const d = lastStarted - i;
      opacity = PAST_OPACITY[Math.min(d, PAST_OPACITY.length - 1)];
    } else {
      const d = lastStarted < 0 ? i : i - lastStarted - 1;
      opacity = d < UP_OPACITY.length ? UP_OPACITY[d] : 0.18;
      blur = d < UP_BLUR.length ? UP_BLUR[d] : 1;
    }
    return { opacity, blur, scale, active };
  }

  function setText(id, text) {
    const el = document.getElementById(id);
    if (el) el.textContent = text;
  }

  function updateTelemetry() {
    const o = OUTPUTS[state.out] || OUTPUTS.headset;
    const learned = state.learned ? 50 : 0;
    setText("t-player", o.player);
    setText("t-default", o.defaultSink);
    setText("t-routed", o.routed);
    setText("t-auto", `+${o.auto} ms`);
    setText(
      "t-learned",
      state.learned ? "+50 ms · 3 tracks" : "0 ms · 3 tracks (manual global 0)"
    );
    setText("t-total", `+${o.auto + learned} ms ahead`);

    setText("chain-route", o.route);
    setText("chain-route-note", o.routeNote);
    setText("chain-learned", state.learned ? "+50 ms" : "0 ms");
    setText(
      "chain-learned-note",
      state.learned
        ? "median of 3 tracks, written into global"
        : "no learned value · global stays 0 ms"
    );
    setText("chain-total", `+${o.auto + learned} ms ahead`);
  }

  function layout(anchorIndex) {
    if (state.style === "karaoke") {
      lyricsEl.style.transform = "translateY(0)";
      return;
    }
    const line = lineEls[anchorIndex] || lineEls[0];
    if (!line) return;
    // Reading offset of the line inside the lyrics box. Hidden lines are
    // irrelevant here: layout is only used by Scroll and Side panel.
    const stageH = stage.clientHeight;
    const anchor = stageH * (state.style === "panel" ? 0.4 : 0.37);
    const lineH = line.offsetHeight;
    const y = anchor - (line.offsetTop + lineH * 0.45);
    lyricsEl.style.transform = `translateY(${y.toFixed(2)}px)`;
  }

  function formatTime(seconds) {
    const safe = Math.max(0, Math.min(DURATION, seconds));
    const m = Math.floor(safe / 60);
    const s = safe - m * 60;
    return `${m}:${s.toFixed(1).padStart(4, "0")}`;
  }

  function render() {
    const t = state.t;
    const { current, lastStarted } = locate(t);

    let anchorIndex;
    if (current >= 0) anchorIndex = current;
    else if (lastStarted >= 0) anchorIndex = lastStarted;
    else anchorIndex = 0;
    state.anchor = anchorIndex;

    const nextIndex = current >= 0 ? current + 1 : lastStarted + 1;

    lines.forEach((line, li) => {
      const p = lineEls[li];
      const f = focusFor(li, current, lastStarted);
      p.style.opacity = f.opacity.toFixed(3);
      p.style.filter = f.blur > 0 ? `blur(${(f.blur * 0.025).toFixed(4)}em)` : "none";
      p.style.transform = `scale(${f.scale})`;
      p.classList.toggle("is-active", f.active);
      p.classList.toggle("next-up", li === nextIndex);

      line.words.forEach((w, wi) => {
        const ref = wordRefs[li][wi];
        const raw = (t - w.start) / (w.end - w.start);
        const progress = raw <= 0 ? 0 : raw >= 1 ? 1 : raw;
        const cut = Math.round((1 - progress) * 200) / 2;
        const clip = cut <= 0 ? "inset(0 0% 0 0)" : `inset(0 ${cut}% 0 0)`;
        if (clip !== ref.clip) {
          ref.sung.style.clipPath = clip;
          ref.clip = clip;
        }
        const isActive = t >= w.start && t < w.end;
        ref.el.classList.toggle("active", isActive);
        ref.el.classList.toggle("glow", t >= w.start && t <= w.end + 0.45);
      });
    });

    const lastLine = lines[lines.length - 1];
    instrumentalEl.classList.toggle("on", lastLine ? t > lastLine.end : false);

    layout(anchorIndex);

    clockEl.textContent = `${formatTime(t)} / ${formatTime(DURATION)}`;
    if (document.activeElement !== seekEl) {
      seekEl.value = String(t.toFixed(2));
    }
  }

  // ---------------------------------------------------------------- transport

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
    if (state.t >= DURATION) state.t = 0;
    render();
    rafId = requestAnimationFrame(frame);
  }

  function setPlaying(playing) {
    state.playing = playing;
    playBtn.dataset.state = playing ? "playing" : "paused";
    playBtn.setAttribute("aria-label", playing ? "Pause demonstration" : "Play demonstration");
    playLabel.textContent = playing ? "Pause" : "Play";
    if (playing && !rafId) {
      lastNow = performance.now();
      rafId = requestAnimationFrame(frame);
    }
  }

  playBtn.addEventListener("click", () => setPlaying(!state.playing));

  seekEl.addEventListener("input", () => {
    state.t = Math.max(0, Math.min(DURATION, parseFloat(seekEl.value) || 0));
    render();
  });

  document.querySelectorAll("[data-style]").forEach((btn) => {
    if (btn === stage) return;
    btn.addEventListener("click", () => {
      const style = btn.dataset.style;
      if (!style || style === state.style) return;
      state.style = style;
      stage.dataset.style = style;
      document.querySelectorAll(".seg [data-style]").forEach((b) => {
        b.setAttribute("aria-pressed", b.dataset.style === style ? "true" : "false");
      });
      render();
      requestAnimationFrame(() => layout(state.anchor));
    });
  });

  document.querySelectorAll(".seg [data-out]").forEach((btn) => {
    btn.addEventListener("click", () => {
      const out = btn.dataset.out;
      if (!out || !OUTPUTS[out]) return;
      state.out = out;
      stage.dataset.out = out;
      document.querySelectorAll(".seg [data-out]").forEach((b) => {
        b.setAttribute("aria-pressed", b.dataset.out === out ? "true" : "false");
      });
      updateTelemetry();
    });
  });

  if (learnedEl) {
    learnedEl.checked = state.learned;
    learnedEl.addEventListener("change", () => {
      state.learned = learnedEl.checked;
      updateTelemetry();
    });
  }

  // Keep the scroll anchor exact when the stage is resized or fonts arrive.
  if ("ResizeObserver" in window) {
    new ResizeObserver(() => layout(state.anchor)).observe(stage);
  } else {
    window.addEventListener("resize", () => layout(state.anchor));
  }
  if (document.fonts && document.fonts.ready) {
    document.fonts.ready.then(() => layout(state.anchor));
  }

  // ------------------------------------------------------------------ start

  stage.dataset.style = state.style;
  stage.dataset.out = state.out;
  updateTelemetry();
  setPlaying(state.playing);
  render();
  requestAnimationFrame(() => layout(state.anchor));
})();
