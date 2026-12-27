//! Overlayrics core: data model, lyrics parsers, sync clock, configuration,
//! palette extraction and lyrics providers.
//!
//! Everything in this crate is independent from Wayland and the GPU so it can
//! be unit-tested on any machine.

pub mod anim;
pub mod cache;
pub mod clean;
pub mod clock;
pub mod color;
pub mod config;
pub mod model;
pub mod palette;
pub mod parse;
pub mod paths;
pub mod presets;
pub mod protocol;
pub mod providers;

pub use model::{LyricLine, LyricPart, LyricWord, LyricsDoc, SyncLevel, TrackInfo};
