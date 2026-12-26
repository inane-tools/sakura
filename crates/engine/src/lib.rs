//! YouTube Music, audio and storage for Cherry, without any interface.
pub mod audio;
pub mod client;
#[cfg(target_os = "linux")]
mod decode_linux;
pub mod discord;
pub mod download;
pub mod electron;
pub mod json;
pub mod lastfm;
pub mod lyrics;
pub mod model;
pub mod mp4;
pub mod parse;
pub mod player_js;
pub mod resample;
pub mod romaji;
#[cfg(windows)]
mod sound_windows;
pub mod store;
pub mod streams;
pub mod updates;
// Elsewhere nothing decodes the pictures yet.
#[cfg_attr(not(any(windows, target_os = "linux")), allow(dead_code, unused_imports))]
pub mod video;
#[cfg(windows)]
mod video_windows;
