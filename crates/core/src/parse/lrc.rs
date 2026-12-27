//! LRC, enhanced LRC (inline word timestamps) and plain text parsers.

use crate::model::{LyricLine, LyricPart, LyricWord, LyricsDoc, LyricsFormat, SyncLevel};
use crate::parse::ParseError;

/// Quick heuristic: does the text contain at least one LRC timestamp tag?
pub fn looks_like_lrc(content: &str) -> bool {
    content.lines().any(|line| {
        let t = line.trim_start();
        let Some(rest) = t.strip_prefix('[') else {
            return false;
        };
        let Some(end) = rest.find(']') else {
            return false;
        };
        parse_timestamp(&rest[..end]).is_some()
    })
}

/// Parse an LRC timestamp body (`mm:ss.xx`, `mm:ss.xxx`, `mm:ss:xx`, `h:mm:ss.xx`).
pub fn parse_timestamp(body: &str) -> Option<u64> {
    let s = body.trim();
    if s.is_empty() {
        return None;
    }
    // LRC timestamps are `mm:ss`, `mm:ss.xx`, `mm:ss.xxx` or `mm:ss:xx`
    // (centiseconds). Three parts are never hours in LRC.
    let parts: Vec<&str> = s.split(':').collect();
    if parts.len() < 2 || parts.len() > 3 {
        return None;
    }
    let mins: u64 = parts[0].trim().parse().ok()?;
    let sec_str = parts[1].trim();
    let (sec_part, frac_part): (&str, Option<&str>) = if parts.len() == 3 {
        (sec_str, Some(parts[2].trim()))
    } else {
        match sec_str.split_once(['.', ',']) {
            Some((a, b)) => (a, Some(b)),
            None => (sec_str, None),
        }
    };
    let secs: u64 = sec_part.trim().parse().ok()?;
    if secs >= 60 {
        return None;
    }
    let millis = match frac_part {
        None => 0,
        Some(frac) => {
            let digits: String = frac.chars().filter(|c| c.is_ascii_digit()).collect();
            if digits.is_empty() {
                return None;
            }
            let digits = if digits.len() > 3 {
                &digits[..3]
            } else {
                digits.as_str()
            };
            let value: u64 = digits.parse().ok()?;
            match digits.len() {
                1 => value * 100,
                2 => value * 10,
                3 => value,
                _ => return None,
            }
        }
    };
    Some((mins * 60 + secs) * 1000 + millis)
}

#[derive(Debug, Default)]
struct Meta {
    title: Option<String>,
    artist: Option<String>,
    album: Option<String>,
    offset_ms: i64,
    language: Option<String>,
}

enum ParsedBody {
    Plain(String),
    Timed(Vec<TimedPart>),
}

struct TimedPart {
    text: String,
    start_ms: u64,
}

struct RawEntry {
    start_ms: u64,
    body: ParsedBody,
}

/// Parse LRC or enhanced LRC. Never invents word timings: a plain LRC yields
/// `SyncLevel::Line`, inline `<mm:ss.xx>` tags yield `SyncLevel::Word`.
pub fn parse_lrc(content: &str) -> Result<LyricsDoc, ParseError> {
    let mut meta = Meta::default();
    let mut entries: Vec<RawEntry> = Vec::new();
    let mut untimed: Vec<String> = Vec::new();
    let mut enhanced = false;

    for raw_line in content.trim_start_matches('\u{feff}').lines() {
        let line = raw_line.trim();
        if line.is_empty() {
            continue;
        }
        // Collect leading [...] tags.
        let mut rest = line;
        let mut times: Vec<u64> = Vec::new();
        let mut meta_tag = false;
        while let Some(after_open) = rest.strip_prefix('[') {
            let Some(close) = after_open.find(']') else {
                break;
            };
            let tag = &after_open[..close];
            if let Some(ts) = parse_timestamp(tag) {
                times.push(ts);
                rest = after_open[close + 1..].trim_start();
                continue;
            }
            if let Some((key, value)) = tag.split_once(':') {
                let k = key.trim().to_ascii_lowercase();
                let v = value.trim().to_string();
                match k.as_str() {
                    "ar" | "artist" => meta.artist = Some(v),
                    "ti" | "title" => meta.title = Some(v),
                    "al" | "album" => meta.album = Some(v),
                    "offset" | "o" => {
                        if let Ok(n) = v.parse::<i64>() {
                            meta.offset_ms = n;
                        }
                    }
                    "lang" | "language" => meta.language = Some(v),
                    "length" | "by" | "au" | "re" | "ve" | "tool" | "encoding" => {}
                    _ => {}
                }
                meta_tag = true;
                rest = after_open[close + 1..].trim_start();
                continue;
            }
            break;
        }

        if times.is_empty() {
            if !meta_tag && !rest.trim().is_empty() {
                untimed.push(line.to_string());
            }
            continue;
        }
        let text = rest.trim().to_string();
        if text.is_empty() {
            // Timed empty line (end marker): keep it as an empty line only if it
            // is not the last thing in the file; harmless to skip.
            continue;
        }
        let body = parse_body(&text);
        if matches!(body, ParsedBody::Timed(_)) {
            enhanced = true;
        }
        for t in times {
            entries.push(RawEntry {
                start_ms: t,
                body: parse_body(&text),
            });
        }
    }

    if entries.is_empty() {
        // Not actually timed: fall back to plain text.
        if untimed.is_empty() {
            let plain = parse_plain(content);
            if plain.lines.is_empty() {
                return Err(ParseError::Empty);
            }
            return Ok(plain);
        }
        let mut doc = parse_plain(&untimed.join("\n"));
        doc.title = meta.title;
        doc.artist = meta.artist;
        doc.album = meta.album;
        return Ok(doc);
    }

    // Apply the global LRC offset: a positive offset shifts the lyrics later
    // (timestamps are moved forward by that amount).
    let off = meta.offset_ms;
    if off != 0 {
        for e in &mut entries {
            e.start_ms = apply_offset(e.start_ms, off);
        }
    }
    entries.sort_by_key(|e| e.start_ms);

    let count = entries.len();
    let mut lines: Vec<LyricLine> = Vec::with_capacity(count);

    // Pre-compute start times (multiple entries can share a timestamp; merge
    // identical timestamps into one line when they come from separate tags).
    let starts: Vec<u64> = entries.iter().map(|e| e.start_ms).collect();

    for (i, entry) in entries.into_iter().enumerate() {
        let start = entry.start_ms;
        let next_start = starts.get(i + 1).copied().filter(|n| *n > start);
        // Line end: next line if it is close enough, otherwise a bounded
        // display time so that long gaps show instrumental dots instead of a
        // very slow word sweep.
        let end = match next_start {
            Some(n) if n - start <= 6000 => n,
            _ => start + 4000,
        };

        let words = match entry.body {
            ParsedBody::Plain(text) => {
                let tokens: Vec<&str> = text.split_whitespace().collect();
                if tokens.is_empty() {
                    continue;
                }
                let w = LyricWord {
                    text: text.clone(),
                    start_ms: start,
                    end_ms: end,
                    parts: Vec::new(),
                };
                vec![w]
            }
            ParsedBody::Timed(parts) => {
                let mut words: Vec<LyricWord> = Vec::with_capacity(parts.len());
                for p in parts {
                    let p_start = p.start_ms.max(start).min(end);
                    words.push(LyricWord {
                        text: p.text.clone(),
                        start_ms: p_start,
                        end_ms: end,
                        parts: vec![LyricPart::new(p.text, p_start, end)],
                    });
                }
                // A part lasts until the next part starts; the last one lasts
                // until the end of the line.
                for j in 0..words.len() {
                    let next = words.get(j + 1).map(|w| w.start_ms).unwrap_or(end);
                    let e = next.max(words[j].start_ms).min(end);
                    words[j].end_ms = e;
                    if let Some(part) = words[j].parts.first_mut() {
                        part.end_ms = e;
                    }
                }
                words
            }
        };
        if words.is_empty() {
            continue;
        }
        let text = words
            .iter()
            .map(|w| w.text.as_str())
            .collect::<Vec<_>>()
            .join(" ");
        lines.push(LyricLine {
            start_ms: start,
            end_ms: end,
            agent: None,
            singer: None,
            kind: crate::model::LineKind::Lyrics,
            words,
            background: Vec::new(),
            text,
            bg_text: String::new(),
        });
    }

    if lines.is_empty() {
        return Err(ParseError::Empty);
    }

    let sync = if enhanced && lines.iter().any(|l| l.words.iter().any(|w| w.has_parts())) {
        SyncLevel::Word
    } else {
        SyncLevel::Line
    };
    let format = if sync == SyncLevel::Word {
        LyricsFormat::EnhancedLrc
    } else {
        LyricsFormat::Lrc
    };

    // Last line: clamp end to next entry when there is one.
    let mut doc = LyricsDoc {
        source: String::new(),
        source_label: String::new(),
        format,
        sync,
        lines,
        language: meta.language,
        title: meta.title,
        artist: meta.artist,
        album: meta.album,
        ..LyricsDoc::default()
    };
    doc.refresh_derived();
    Ok(doc)
}

fn apply_offset(t: u64, offset_ms: i64) -> u64 {
    if offset_ms >= 0 {
        t.saturating_add(offset_ms as u64)
    } else {
        t.saturating_sub(offset_ms.unsigned_abs())
    }
}

fn parse_body(text: &str) -> ParsedBody {
    if !text.contains('<') {
        return ParsedBody::Plain(text.to_string());
    }
    parse_body_timed(text)
}

fn parse_body_timed(text: &str) -> ParsedBody {
    // Split on timestamp tags, keeping (start, text) segments.
    let mut segments: Vec<(u64, String)> = Vec::new();
    let mut cursor = text;
    let mut current_start: Option<u64> = None;
    let mut buffer = String::new();
    while let Some(lt) = cursor.find('<') {
        let Some(gt_rel) = cursor[lt..].find('>') else {
            break;
        };
        let tag = &cursor[lt + 1..lt + gt_rel];
        if let Some(ts) = parse_timestamp(tag) {
            buffer.push_str(&cursor[..lt]);
            let trimmed = buffer.trim();
            if !trimmed.is_empty() {
                if let Some(s) = current_start {
                    segments.push((s, trimmed.to_string()));
                }
            }
            buffer.clear();
            current_start = Some(ts);
            cursor = &cursor[lt + gt_rel + 1..];
        } else {
            buffer.push_str(&cursor[..lt + gt_rel + 1]);
            cursor = &cursor[lt + gt_rel + 1..];
        }
    }
    buffer.push_str(cursor);
    let trimmed = buffer.trim();
    if !trimmed.is_empty() {
        if let Some(s) = current_start {
            segments.push((s, trimmed.to_string()));
        }
    }
    if segments.is_empty() {
        return ParsedBody::Plain(text.to_string());
    }
    ParsedBody::Timed(
        segments
            .into_iter()
            .map(|(start_ms, text)| TimedPart { text, start_ms })
            .collect(),
    )
}

/// Parse unsynchronized text: one line per non-empty line, no timings.
pub fn parse_plain(content: &str) -> LyricsDoc {
    let mut lines: Vec<LyricLine> = Vec::new();
    let cleaned = content.replace("\r\n", "\n").replace('\r', "\n");
    let text_lines: Vec<String> = cleaned
        .trim_start_matches('\u{feff}')
        .lines()
        .map(|l| l.trim().to_string())
        .filter(|l| !l.is_empty())
        .collect();
    let total = text_lines.len() as u64;
    for (i, text) in text_lines.into_iter().enumerate() {
        // Synthetic timestamps only drive the passive scroll of unsynced
        // lyrics; they are never used to highlight words or lines.
        let start = i as u64 * 4000;
        let end = if i as u64 + 1 < total {
            start + 4000
        } else {
            start + 8000
        };
        lines.push(LyricLine {
            start_ms: start,
            end_ms: end,
            agent: None,
            singer: None,
            kind: crate::model::LineKind::Lyrics,
            words: vec![LyricWord {
                text: text.clone(),
                start_ms: start,
                end_ms: end,
                parts: Vec::new(),
            }],
            background: Vec::new(),
            text,
            bg_text: String::new(),
        });
    }
    let mut doc = LyricsDoc {
        format: LyricsFormat::Plain,
        sync: SyncLevel::Plain,
        lines,
        ..LyricsDoc::default()
    };
    doc.refresh_derived();
    doc
}

#[cfg(test)]
mod tests {
    use super::*;

    const LRC: &str = "\
[ti:Test Song]
[ar:Test Artist]
[al:Test Album]
[00:01.00]First line
[00:05.50][01:10.25]Chorus line
[00:09.75]Third line
";

    #[test]
    fn parses_line_synced_lrc() {
        let doc = parse_lrc(LRC).unwrap();
        assert_eq!(doc.format, LyricsFormat::Lrc);
        assert_eq!(doc.sync, SyncLevel::Line);
        assert_eq!(doc.title.as_deref(), Some("Test Song"));
        assert_eq!(doc.artist.as_deref(), Some("Test Artist"));
        assert_eq!(doc.lines.len(), 4);
        assert_eq!(doc.lines[0].start_ms, 1000);
        assert_eq!(doc.lines[0].end_ms, 5500);
        assert_eq!(doc.lines[0].text, "First line");
        assert_eq!(doc.lines[1].start_ms, 5500);
        assert_eq!(doc.lines[1].text, "Chorus line");
        assert_eq!(doc.lines[2].start_ms, 9750);
        assert_eq!(doc.lines[3].start_ms, 70_250);
        // Line-synced lyrics have no per-word parts.
        assert!(doc
            .lines
            .iter()
            .all(|l| l.words.iter().all(|w| w.parts.is_empty())));
        // Last line end is bounded, not infinite.
        assert_eq!(doc.lines[3].end_ms, 74_250);
    }

    #[test]
    fn parses_enhanced_lrc_word_timings() {
        let lrc =
            "[00:10.00]<00:10.00>Hello <00:10.50>world <00:11.20>again\n[00:13.00]Next line\n";
        let doc = parse_lrc(lrc).unwrap();
        assert_eq!(doc.format, LyricsFormat::EnhancedLrc);
        assert_eq!(doc.sync, SyncLevel::Word);
        let l0 = &doc.lines[0];
        assert_eq!(l0.text, "Hello world again");
        assert_eq!(l0.words.len(), 3);
        assert_eq!(l0.words[1].start_ms, 10_500);
        assert_eq!(l0.words[1].end_ms, 11_200);
        assert_eq!(l0.words[2].end_ms, 13_000);
        // Second line has no word tags: falls back to line timing but the
        // document stays word-synced for the lines that have them.
        assert!(doc.lines[1].words[0].parts.is_empty());
    }

    #[test]
    fn lrc_offset_shifts_lines() {
        let lrc = "[offset:500]\n[00:01.00]Shifted\n";
        let doc = parse_lrc(lrc).unwrap();
        assert_eq!(doc.lines[0].start_ms, 1500);
        let lrc_neg = "[offset:-500]\n[00:01.00]Shifted\n";
        let doc = parse_lrc(lrc_neg).unwrap();
        assert_eq!(doc.lines[0].start_ms, 500);
    }

    #[test]
    fn plain_text_has_no_sync() {
        let doc = parse_plain("Line one\n\nLine two\r\nLine three");
        assert_eq!(doc.sync, SyncLevel::Plain);
        assert_eq!(doc.lines.len(), 3);
        assert_eq!(doc.lines[1].text, "Line two");
        assert!(doc.active_line(10_000).is_none());
    }

    #[test]
    fn timestamps() {
        assert_eq!(parse_timestamp("00:01.00"), Some(1000));
        assert_eq!(parse_timestamp("01:02.345"), Some(62_345));
        assert_eq!(parse_timestamp("1:02.5"), Some(62_500));
        assert_eq!(parse_timestamp("01:02:50"), Some(62_500));
        assert_eq!(parse_timestamp("ar:Artist"), None);
        assert_eq!(parse_timestamp("00:75.00"), None);
    }

    #[test]
    fn auto_detect_ttml_lrc_plain() {
        let doc = crate::parse::parse_auto(LRC, None).unwrap();
        assert_eq!(doc.format, LyricsFormat::Lrc);
        let doc = crate::parse::parse_auto("<tt xmlns=\"http://www.w3.org/ns/ttml\"><body><div><p begin=\"1\" end=\"2\">x</p></div></body></tt>", None).unwrap();
        assert_eq!(doc.format, LyricsFormat::Ttml);
        let doc = crate::parse::parse_auto("just\nplain\ntext", Some("song.txt")).unwrap();
        assert_eq!(doc.format, LyricsFormat::Plain);
    }
}
