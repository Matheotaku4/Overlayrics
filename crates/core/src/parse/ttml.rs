//! TTML parser (Apple Music / Better Lyrics style).
//!
//! Supported constructs:
//! - `<p begin end ttm:agent>` lines
//! - nested timed `<span>` elements: syllables or words
//! - background vocals: `<span ttm:role="x-bg">`
//! - duets: `ttm:agent` on lines and `<ttm:agent xml:id><ttm:name>` metadata
//! - `xml:lang` for language and right-to-left detection

use std::collections::HashMap;

use roxmltree::{Node, ParsingOptions};

use crate::model::{LyricLine, LyricPart, LyricWord, LyricsDoc, LyricsFormat, SyncLevel};
use crate::parse::ParseError;

#[derive(Debug, Clone)]
struct Atom {
    text: String,
    timing: Option<(u64, u64)>,
    bg: bool,
}

/// Parse a TTML document into the unified model.
pub fn parse_ttml(xml: &str) -> Result<LyricsDoc, ParseError> {
    let options = ParsingOptions {
        allow_dtd: true,
        ..ParsingOptions::default()
    };
    let doc = roxmltree::Document::parse_with_options(xml, options)
        .map_err(|e| ParseError::Xml(e.to_string()))?;
    let root = doc.root_element();
    if local(root) != "tt" {
        return Err(ParseError::Xml("élément racine <tt> attendu".into()));
    }

    let language = attr(root, "lang")
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    let rtl = language.as_deref().map(is_rtl_lang).unwrap_or(false);

    // Agent metadata: <ttm:agent xml:id="v1"><ttm:name>Artist</ttm:name></ttm:agent>
    let mut agents: HashMap<String, String> = HashMap::new();
    for node in root.descendants() {
        if node.is_element() && local(node) == "agent" {
            let Some(id) = attr(node, "id") else { continue };
            let name = node
                .children()
                .find(|c| c.is_element() && local(*c) == "name")
                .map(text_content)
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty());
            if let Some(name) = name {
                agents.insert(id.to_string(), name);
            }
        }
    }

    struct RawLine {
        begin: Option<u64>,
        end: Option<u64>,
        agent: Option<String>,
        words: Vec<LyricWord>,
        background: Vec<LyricWord>,
    }

    let mut raw_lines: Vec<RawLine> = Vec::new();
    let mut saw_syllables = false;

    for p in root
        .descendants()
        .filter(|n| n.is_element() && local(*n) == "p")
    {
        // Ignore paragraphs nested in another paragraph (not valid TTML but be safe).
        if p.ancestors()
            .skip(1)
            .any(|a| a.is_element() && local(a) == "p")
        {
            continue;
        }
        let begin = attr(p, "begin").and_then(parse_time);
        let end = attr(p, "end").and_then(parse_time);
        let agent = attr(p, "agent")
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());

        let mut atoms = Vec::new();
        collect_atoms(p, false, &mut atoms);

        let line_start_hint = begin
            .or_else(|| atoms.iter().filter_map(|a| a.timing.map(|t| t.0)).min())
            .unwrap_or(0);
        let line_end_hint =
            end.or_else(|| atoms.iter().filter_map(|a| a.timing.map(|t| t.1)).max());
        let words = build_words(
            &atoms,
            false,
            line_start_hint,
            line_end_hint.unwrap_or(line_start_hint),
        );
        let background = build_words(
            &atoms,
            true,
            line_start_hint,
            line_end_hint.unwrap_or(line_start_hint),
        );

        for w in words.iter().chain(background.iter()) {
            let timed_parts = w.parts.iter().filter(|p| p.timed).count();
            if timed_parts > 1 {
                saw_syllables = true;
            }
        }

        // A paragraph with neither timing nor text is an empty line: skip.
        if begin.is_none() && words.is_empty() && background.is_empty() {
            continue;
        }
        raw_lines.push(RawLine {
            begin,
            end,
            agent,
            words,
            background,
        });
    }

    if raw_lines.is_empty() {
        return Err(ParseError::Empty);
    }

    // Resolve missing line boundaries.
    let count = raw_lines.len();
    let mut starts: Vec<u64> = Vec::with_capacity(count);
    let mut cursor = 0u64;
    for (i, rl) in raw_lines.iter().enumerate() {
        let first_word = rl
            .words
            .iter()
            .map(|w| w.start_ms)
            .min()
            .or_else(|| rl.background.iter().map(|w| w.start_ms).min());
        let start = rl
            .begin
            .or(first_word)
            .unwrap_or(if i == 0 { 0 } else { cursor });
        starts.push(start);
        if let Some(e) = rl.end {
            cursor = cursor.max(e);
        } else {
            let last_word = rl
                .words
                .iter()
                .map(|w| w.end_ms)
                .max()
                .or_else(|| rl.background.iter().map(|w| w.end_ms).max());
            cursor = cursor.max(start).max(last_word.unwrap_or(start) + 500);
        }
    }

    let mut lines: Vec<LyricLine> = Vec::with_capacity(count);
    for (i, rl) in raw_lines.into_iter().enumerate() {
        let start = starts[i];
        let last_word_end = rl.words.iter().map(|w| w.end_ms).max().unwrap_or(start);
        let bg_end = rl
            .background
            .iter()
            .map(|w| w.end_ms)
            .max()
            .unwrap_or(start);
        let next_start = starts.get(i + 1).copied();
        let end = rl
            .end
            .filter(|e| *e > start)
            .or(next_start.filter(|n| *n > start))
            .unwrap_or_else(|| start.max(last_word_end.max(bg_end)).max(start + 1200));
        let end = end.max(last_word_end).max(bg_end).max(start);

        let mut words = rl.words;
        let mut background = rl.background;
        for w in words.iter_mut().chain(background.iter_mut()) {
            if !w.has_parts() && w.start_ms == 0 && w.end_ms == 0 {
                w.start_ms = start;
                w.end_ms = end;
            }
            let timed: Vec<&LyricPart> = w.parts.iter().filter(|p| p.timed).collect();
            if let (Some(first), Some(last)) = (timed.first(), timed.last()) {
                w.start_ms = timed
                    .iter()
                    .map(|p| p.start_ms)
                    .min()
                    .unwrap_or(first.start_ms);
                w.end_ms = timed
                    .iter()
                    .map(|p| p.end_ms)
                    .max()
                    .unwrap_or(last.end_ms)
                    .max(w.start_ms);
            }
            w.start_ms = w.start_ms.max(start).min(end);
            w.end_ms = w.end_ms.max(w.start_ms).min(end);
        }

        let line = LyricLine {
            start_ms: start,
            end_ms: end,
            singer: rl.agent.as_ref().and_then(|a| agents.get(a).cloned()),
            agent: rl.agent,
            kind: crate::model::LineKind::Lyrics,
            words,
            background,
            text: String::new(),
            bg_text: String::new(),
        };
        lines.push(line);
    }

    lines.sort_by_key(|l| l.start_ms);

    // Decide the sync level.
    let any_timed_word = lines.iter().any(|l| {
        l.words.iter().any(|w| w.has_parts()) || l.background.iter().any(|w| w.has_parts())
    });
    let multi_word_line = lines.iter().any(|l| {
        let timed_count = l.words.iter().filter(|w| w.has_parts()).count();
        timed_count > 1
            || l.words.iter().any(|w| {
                w.has_parts()
                    && (w.start_ms > l.start_ms + 1
                        || w.end_ms + 1 < l.end_ms
                        || w.parts.iter().filter(|p| p.timed).count() > 1)
            })
            || l.background.iter().any(|w| w.has_parts())
    });
    let sync = if saw_syllables {
        SyncLevel::Syllable
    } else if any_timed_word && multi_word_line {
        SyncLevel::Word
    } else {
        SyncLevel::Line
    };

    let mut out = LyricsDoc {
        source: String::new(),
        source_label: String::new(),
        format: LyricsFormat::Ttml,
        sync,
        lines,
        language,
        rtl,
        ..LyricsDoc::default()
    };
    out.refresh_derived();
    Ok(out)
}

fn local<'a>(node: Node<'a, 'a>) -> &'a str {
    node.tag_name().name()
}

/// Find an attribute by local name, with or without namespace prefix.
fn attr<'a>(node: Node<'a, 'a>, local_name: &str) -> Option<&'a str> {
    node.attributes().find_map(|a| {
        let name = a.name();
        if name == local_name || name.rsplit(':').next() == Some(local_name) {
            Some(a.value())
        } else {
            None
        }
    })
}

fn text_content(node: Node<'_, '_>) -> String {
    let mut out = String::new();
    for d in node.descendants() {
        if d.is_text() {
            if let Some(t) = d.text() {
                out.push_str(t);
            }
        }
    }
    out
}

fn has_timed_span(node: Node<'_, '_>) -> bool {
    if !node.is_element() || local(node) != "span" {
        return false;
    }
    if attr(node, "begin").and_then(parse_time).is_some() {
        return true;
    }
    node.children().any(|c| has_timed_span(c))
}

fn collect_atoms(node: Node<'_, '_>, bg: bool, atoms: &mut Vec<Atom>) {
    for child in node.children() {
        if child.is_text() {
            if let Some(t) = child.text() {
                if !t.is_empty() {
                    atoms.push(Atom {
                        text: t.to_string(),
                        timing: None,
                        bg,
                    });
                }
            }
            continue;
        }
        if !child.is_element() {
            continue;
        }
        match local(child) {
            "br" => atoms.push(Atom {
                text: " ".into(),
                timing: None,
                bg,
            }),
            "span" => {
                let role_bg = attr(child, "role")
                    .map(|r| r == "x-bg" || r == "x-bg-v" || r == "background")
                    .unwrap_or(false);
                let child_bg = bg || role_bg;
                let begin = attr(child, "begin").and_then(parse_time);
                let end = attr(child, "end").and_then(parse_time);
                let nested_timed = child.children().any(|c| has_timed_span(c));
                if let Some(b) = begin {
                    if !nested_timed {
                        let text = text_content(child);
                        let e = end.unwrap_or(b);
                        if !text.is_empty() {
                            atoms.push(Atom {
                                text,
                                timing: Some((b, e.max(b))),
                                bg: child_bg,
                            });
                        }
                    } else {
                        // Timed wrapper: its children carry the real timing.
                        collect_atoms(child, child_bg, atoms);
                    }
                } else {
                    collect_atoms(child, child_bg, atoms);
                }
            }
            _ => {
                // Unknown wrapper elements (e.g. <div> inside p): keep their text.
                collect_atoms(child, bg, atoms);
            }
        }
    }
}

fn build_words(atoms: &[Atom], want_bg: bool, line_start: u64, line_end: u64) -> Vec<LyricWord> {
    let mut words: Vec<LyricWord> = Vec::new();
    let mut current: Vec<LyricPart> = Vec::new();

    fn flush(
        parts: &mut Vec<LyricPart>,
        words: &mut Vec<LyricWord>,
        line_start: u64,
        line_end: u64,
    ) {
        if parts.is_empty() {
            return;
        }
        let mut taken = std::mem::take(parts);
        let has_timed = taken.iter().any(|p| p.timed);
        let text: String = taken.iter().map(|p| p.text.as_str()).collect();
        if text.trim().is_empty() {
            return;
        }
        if has_timed {
            let start = taken
                .iter()
                .filter(|p| p.timed)
                .map(|p| p.start_ms)
                .min()
                .unwrap_or(line_start);
            let end = taken
                .iter()
                .filter(|p| p.timed)
                .map(|p| p.end_ms)
                .max()
                .unwrap_or(line_end)
                .max(start);
            // Untimed literal parts inherit the word range.
            for p in taken.iter_mut().filter(|p| !p.timed) {
                p.start_ms = start;
                p.end_ms = end;
            }
            words.push(LyricWord {
                text,
                start_ms: start,
                end_ms: end,
                parts: taken,
            });
        } else {
            // Literal-only word: line-level timing, no parts.
            words.push(LyricWord {
                text,
                start_ms: line_start,
                end_ms: line_end,
                parts: Vec::new(),
            });
        }
    }

    for atom in atoms.iter().filter(|a| a.bg == want_bg) {
        let text = atom.text.as_str();
        if text.trim().is_empty() {
            flush(&mut current, &mut words, line_start, line_end);
            continue;
        }
        if text.starts_with(char::is_whitespace) {
            flush(&mut current, &mut words, line_start, line_end);
        }
        match atom.timing {
            // A timed span is one timed unit even when it contains spaces: its
            // timing is never invented or redistributed across words.
            Some((b, e)) => current.push(LyricPart::new(text.trim(), b, e.max(b))),
            None => {
                for (i, tok) in text.split_whitespace().enumerate() {
                    if i > 0 {
                        flush(&mut current, &mut words, line_start, line_end);
                    }
                    current.push(LyricPart::literal(tok));
                }
            }
        }
        if text.ends_with(char::is_whitespace) {
            flush(&mut current, &mut words, line_start, line_end);
        }
    }
    flush(&mut current, &mut words, line_start, line_end);
    words
}

/// Parse a TTML time expression: `HH:MM:SS.mmm`, `MM:SS.mmm`, `SS.mmm`.
/// A fraction without a dot separator (`HH:MM:SS:frames` with 2 digits) is read
/// as centiseconds, which some exporters emit.
pub fn parse_time(input: &str) -> Option<u64> {
    let s = input.trim();
    if s.is_empty() {
        return None;
    }
    // Offset time "12.5s" or "500ms"
    if let Some(ms) = s
        .strip_suffix("ms")
        .and_then(|v| v.trim().parse::<f64>().ok())
    {
        return Some(ms.max(0.0).round() as u64);
    }
    if let Some(sec) = s
        .strip_suffix('s')
        .and_then(|v| v.trim().parse::<f64>().ok())
    {
        return Some((sec.max(0.0) * 1000.0).round() as u64);
    }
    let parts: Vec<&str> = s.split(':').collect();
    let (hours, minutes, seconds) = match parts.len() {
        1 => (0.0, 0.0, parse_seconds(parts[0])?),
        2 => (0.0, parts[0].parse::<f64>().ok()?, parse_seconds(parts[1])?),
        3 => (
            parts[0].parse::<f64>().ok()?,
            parts[1].parse::<f64>().ok()?,
            parse_seconds(parts[2])?,
        ),
        4 => {
            // HH:MM:SS:frames (frames treated as centiseconds)
            let h = parts[0].parse::<f64>().ok()?;
            let m = parts[1].parse::<f64>().ok()?;
            let sec = parts[2].parse::<f64>().ok()?;
            let frac = parts[3].parse::<f64>().ok()? / 100.0;
            (h, m, sec + frac)
        }
        _ => return None,
    };
    if hours < 0.0 || minutes < 0.0 || seconds < 0.0 {
        return None;
    }
    let total_ms = ((hours * 3600.0 + minutes * 60.0 + seconds) * 1000.0).round();
    if total_ms.is_finite() && total_ms >= 0.0 {
        Some(total_ms as u64)
    } else {
        None
    }
}

fn parse_seconds(s: &str) -> Option<f64> {
    // Accept comma as decimal separator ("12,500").
    let normalized = s.replace(',', ".");
    normalized.parse::<f64>().ok()
}

pub fn is_rtl_lang(lang: &str) -> bool {
    let base = lang
        .split(['-', '_'])
        .next()
        .unwrap_or(lang)
        .to_ascii_lowercase();
    matches!(
        base.as_str(),
        "ar" | "he" | "fa" | "ur" | "yi" | "ps" | "sd" | "ug" | "dv"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<tt xmlns="http://www.w3.org/ns/ttml" xmlns:ttm="http://www.w3.org/ns/ttml#metadata" xmlns:itunes="http://music.apple.com/lyric-ttml-internal" itunes:timing="Word" xml:lang="en">
  <head><metadata>
    <ttm:agent type="person" xml:id="v1"><ttm:name type="full">Singer One</ttm:name></ttm:agent>
    <ttm:agent type="person" xml:id="v2"><ttm:name type="full">Singer Two</ttm:name></ttm:agent>
  </metadata></head>
  <body><div>
    <p begin="00:00:01.000" end="00:00:04.500" ttm:agent="v1" itunes:key="L1"><span begin="00:00:01.000" end="00:00:01.600">Ne</span><span begin="00:00:01.600" end="00:00:02.000">ver </span><span begin="00:00:02.000" end="00:00:02.700">gon</span><span begin="00:00:02.700" end="00:00:03.200">na </span><span begin="00:00:03.200" end="00:00:04.500">give</span><span ttm:role="x-bg"> <span begin="00:00:03.600" end="00:00:04.400">(ooh)</span></span></p>
    <p begin="0:05.000" end="0:07.000" ttm:agent="v2"><span begin="0:05.000" end="0:06.000">Hello </span><span begin="0:06.000" end="0:07.000">world</span></p>
    <p begin="00:00:08.000" end="00:00:10.000" ttm:agent="v1"><span begin="00:00:08.000" end="00:00:10.000">Whole line span</span></p>
  </div></body>
</tt>"#;

    #[test]
    fn parses_syllables_background_and_agents() {
        let doc = parse_ttml(SAMPLE).unwrap();
        assert_eq!(doc.format, LyricsFormat::Ttml);
        assert_eq!(doc.sync, SyncLevel::Syllable);
        assert_eq!(doc.lines.len(), 3);
        assert!(!doc.rtl);
        assert_eq!(doc.language.as_deref(), Some("en"));
        assert!(doc.duet);
        assert_eq!(doc.primary_agent.as_deref(), Some("v1"));

        let l0 = &doc.lines[0];
        assert_eq!(l0.start_ms, 1000);
        assert_eq!(l0.end_ms, 4500);
        assert_eq!(l0.agent.as_deref(), Some("v1"));
        assert_eq!(l0.singer.as_deref(), Some("Singer One"));
        assert_eq!(l0.text, "Never gonna give");
        assert_eq!(l0.words.len(), 3);
        assert_eq!(l0.words[0].text, "Never");
        assert_eq!(l0.words[0].parts.len(), 2);
        assert_eq!(l0.words[0].start_ms, 1000);
        assert_eq!(l0.words[0].end_ms, 2000);
        assert_eq!(l0.words[1].text, "gonna");
        assert_eq!(l0.words[2].text, "give");
        assert_eq!(l0.bg_text, "(ooh)");
        assert_eq!(l0.background.len(), 1);
        assert_eq!(l0.background[0].start_ms, 3600);
        assert_eq!(l0.bg_text, "(ooh)");

        let l1 = &doc.lines[1];
        assert_eq!(l1.start_ms, 5000);
        assert_eq!(l1.text, "Hello world");
        assert_eq!(l1.singer.as_deref(), Some("Singer Two"));
        assert!(doc.is_secondary_singer(l1));

        let l2 = &doc.lines[2];
        assert_eq!(l2.text, "Whole line span");
        assert_eq!(l2.words.len(), 1);
        assert_eq!(l2.words[0].parts.len(), 1);
    }

    #[test]
    fn word_level_ttml_is_word_sync() {
        let xml = r#"<tt xmlns="http://www.w3.org/ns/ttml"><body><div>
            <p begin="00:01.000" end="00:03.000"><span begin="00:01.000" end="00:01.500">Hello </span><span begin="00:01.500" end="00:03.000">world</span></p>
        </div></body></tt>"#;
        let doc = parse_ttml(xml).unwrap();
        assert_eq!(doc.sync, SyncLevel::Word);
        assert_eq!(doc.lines[0].words.len(), 2);
        assert_eq!(doc.lines[0].words[1].start_ms, 1500);
        assert_eq!(doc.lines[0].end_ms, 3000);
    }

    #[test]
    fn line_level_ttml_without_spans() {
        let xml = r#"<tt xmlns="http://www.w3.org/ns/ttml"><body><div>
            <p begin="00:01.000" end="00:03.000">Just a line</p>
            <p begin="00:04.000" end="00:06.000">Another line</p>
        </div></body></tt>"#;
        let doc = parse_ttml(xml).unwrap();
        assert_eq!(doc.sync, SyncLevel::Line);
        assert_eq!(doc.lines.len(), 2);
        assert_eq!(doc.lines[0].text, "Just a line");
        assert_eq!(doc.lines[1].text, "Another line");
        assert!(doc.lines[0].words[0].parts.is_empty());
    }

    #[test]
    fn parses_times() {
        assert_eq!(parse_time("00:01:30.500"), Some(90_500));
        assert_eq!(parse_time("1:16.656"), Some(76_656));
        assert_eq!(parse_time("12.5"), Some(12_500));
        assert_eq!(parse_time("12,500"), Some(12_500));
        assert_eq!(parse_time("00:00:05:50"), Some(5_500));
        assert_eq!(parse_time("abc"), None);
    }

    #[test]
    fn detects_rtl() {
        assert!(is_rtl_lang("ar"));
        assert!(is_rtl_lang("he-IL"));
        assert!(!is_rtl_lang("ja"));
    }

    #[test]
    fn nested_syllables_inside_word_wrapper() {
        let xml = r#"<tt xmlns="http://www.w3.org/ns/ttml" xmlns:ttm="http://www.w3.org/ns/ttml#metadata"><body><div>
            <p begin="00:01.000" end="00:02.000"><span begin="00:01.000" end="00:02.000"><span begin="00:01.000" end="00:01.400">To</span><span begin="00:01.400" end="00:02.000">kyo </span></span><span begin="00:02.000" end="00:02.500">night</span></p>
        </div></body></tt>"#;
        let doc = parse_ttml(xml).unwrap();
        assert_eq!(doc.sync, SyncLevel::Syllable);
        assert_eq!(doc.lines[0].text, "Tokyo night");
        assert_eq!(doc.lines[0].words.len(), 2);
        assert_eq!(doc.lines[0].words[0].parts.len(), 2);
        assert_eq!(doc.lines[0].words[0].text, "Tokyo");
    }
}
