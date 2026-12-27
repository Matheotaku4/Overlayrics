//! Lyrics format parsers: TTML, LRC, enhanced LRC and plain text.

pub mod lrc;
pub mod ttml;

use crate::model::{LyricsDoc, LyricsFormat};

#[derive(Debug, thiserror::Error)]
pub enum ParseError {
    #[error("XML invalide : {0}")]
    Xml(String),
    #[error("aucune parole trouvée")]
    Empty,
}

/// Parse lyrics without knowing the format in advance. Used for imported
/// files (`.lrc`, `.ttml`, `.xml`, `.txt`) and provider payloads.
pub fn parse_auto(content: &str, file_name: Option<&str>) -> Result<LyricsDoc, ParseError> {
    let stripped = content.trim_start_matches('\u{feff}');
    let trimmed = stripped.trim_start();
    let ext = file_name
        .and_then(|n| n.rsplit('.').next())
        .map(|e| e.to_ascii_lowercase())
        .unwrap_or_default();
    let looks_ttml = trimmed.starts_with("<tt")
        || (trimmed.starts_with("<?xml") && stripped.contains("<tt"))
        || (trimmed.starts_with('<') && stripped.contains("</tt>"));
    if ext == "ttml" || ext == "xml" || looks_ttml {
        let doc = ttml::parse_ttml(stripped)?;
        if !doc.lines.is_empty() {
            return Ok(doc);
        }
    }
    if lrc::looks_like_lrc(stripped) {
        let doc = lrc::parse_lrc(stripped)?;
        if !doc.lines.is_empty() {
            return Ok(doc);
        }
    }
    let doc = lrc::parse_plain(stripped);
    if doc.lines.is_empty() {
        return Err(ParseError::Empty);
    }
    Ok(doc)
}

/// Parse according to an explicit format name (`ttml`, `lrc`, `plain`).
pub fn parse_format(content: &str, format: &str) -> Result<LyricsDoc, ParseError> {
    match format.to_ascii_lowercase().as_str() {
        "ttml" | "xml" => ttml::parse_ttml(content),
        "lrc" | "enhanced" | "richsync" => lrc::parse_lrc(content),
        "plain" | "text" | "txt" => {
            let doc = lrc::parse_plain(content);
            if doc.lines.is_empty() {
                Err(ParseError::Empty)
            } else {
                Ok(doc)
            }
        }
        _ => parse_auto(content, None),
    }
}

/// Fill the source fields and derived data of a freshly parsed document.
pub fn stamp_source(doc: &mut LyricsDoc, source: &str, label: &str) {
    doc.source = source.to_string();
    doc.source_label = label.to_string();
    doc.refresh_derived();
}

/// Parse an imported local file (`.lrc`, `.ttml`, `.txt`).
pub fn parse_imported(content: &str, file_name: Option<&str>) -> Result<LyricsDoc, ParseError> {
    let mut doc = parse_auto(content, file_name)?;
    let format = doc.format;
    stamp_source(&mut doc, "file", "Fichier local");
    doc.format = format;
    Ok(doc)
}

/// True when the document has usable timings for highlighting.
pub fn is_synced(doc: &LyricsDoc) -> bool {
    doc.sync.is_synced()
}

/// Human description of a format for the UI.
pub fn format_summary(format: LyricsFormat, sync: crate::model::SyncLevel) -> String {
    format!("{} · {}", format.label(), sync.label())
}
