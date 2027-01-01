//! Everything the shell asks of Windows, one module per feature.
//!
//! Slow or blocking calls run on worker threads and report back through a `Post` closure.
//! Nothing here knows about the interface.
pub mod admin_helper;
pub mod apps;
pub mod audio;
pub mod bcu;
pub mod buttons;
pub mod camera;
pub mod captures;
pub mod child;
pub mod clipboard;
pub mod controllers;
pub mod convert;
pub mod downloads;
pub mod fans;
pub mod files;
pub mod icon;
pub mod image;
pub mod jump;
pub mod kbd;
pub mod keys;
pub mod lanshare;
pub mod live;
pub mod local;
pub mod match_win;
pub mod media;
pub mod net;
pub mod notify;
pub mod openers;
pub mod power;
pub mod preview;
pub mod preview_media;
pub mod privacy;
pub mod quiet;
pub mod scrcpy;
pub mod secret;
pub mod shell_menu;
pub mod shell_verbs;
pub mod snap_zones;
pub mod sounds;
pub mod sqlite;
pub mod stats;
pub mod system_tools;
pub mod taskbar;
pub mod trackpad;
pub mod tray;
pub mod util;
pub mod voice;
pub mod vpn;
pub mod wallpaper;
pub mod web;
pub mod winkey;
pub mod wins;
pub mod winx;
pub mod zones;

use std::sync::Arc;

/// How a worker thread reports back.
pub type Post<T> = Arc<dyn Fn(T) + Send + Sync>;

pub use windows::core::{Error, Result};
