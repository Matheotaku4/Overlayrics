// Same lines and timings as fixture.ttml, in the @braccato/core Lyric shape.
// Keep both files in sync (tools/ab/check_fixture.py verifies the timings).
const line = (start, end, words, agent) => ({
  startTimeMs: start,
  durationMs: end - start,
  ...(agent ? { agent } : {}),
  words: words.map((w) => w[0]).join(" "),
  // Parts carry their own whitespace: the engine splits each part into word tokens
  // and lays them out in flow, so the space after a word belongs to that part.
  parts: words.map(([text, s, e], i) => ({
    startTimeMs: s,
    durationMs: e - s,
    words: i + 1 < words.length ? text + " " : text,
  })),
});

export const LYRICS = [
  line(1000, 2600, [["Hold", 1000, 1400], ["on", 1400, 1900], ["to", 1900, 2600]]),
  line(3000, 4600, [["the", 3000, 3700], ["light", 3700, 4600]]),
  line(5000, 7600, [["that", 5000, 5500], ["leads", 5500, 6200], ["you", 6200, 6700], ["home", 6700, 7600]]),
  line(8200, 10400, [["through", 8200, 8800], ["the", 8800, 9200], ["night", 9200, 10400]]),
  line(11000, 13200, [["and", 11000, 11600], ["back", 11600, 12300], ["again", 12300, 13200]]),
  line(13800, 17100, [["to", 13800, 14400], ["where", 14400, 15100], ["we", 15100, 15500], ["started", 15500, 17100]]),
  line(17400, 20100, [["Hold", 17400, 17800], ["on", 17800, 18300], ["to", 18300, 19000], ["the", 19000, 19400], ["light", 19400, 20100]], "v2"),
  line(20800, 23000, [["Hold", 20800, 21200], ["on", 21200, 21700], ["to", 21700, 22300], ["me", 22300, 23000]], "v2"),
  line(23600, 27400, [["this", 23600, 24000], ["line", 24000, 24500], ["is", 24500, 24800], ["deliberately", 24800, 25800], ["long", 25800, 26300], ["enough", 26300, 26800], ["to", 26800, 27000], ["wrap", 27000, 27400]]),
  line(28000, 29600, [["שלום", 28000, 28800], ["עולם", 28800, 29600]]),
  line(30400, 33000, [["Hold", 30400, 30800], ["on", 30800, 31300], ["to", 31300, 32000], ["the", 32000, 33000]]),
];

export const SONG_DURATION_MS = 36000;
