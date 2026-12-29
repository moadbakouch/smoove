//! Everything the shell decides without asking Windows. All of it is unit-tested.
pub mod anticheat;
pub mod ask;
pub mod assets;
pub mod calc;
pub mod codes;
pub mod config;
pub mod date;
pub mod edit;
pub mod emoji;
pub mod feeds;
pub mod folder_search;
pub mod folders;
pub mod habits;
pub mod i18n;
pub mod ics;
pub mod jump;
pub mod kbd;
pub mod kept;
pub mod layout;
pub mod match_win;
pub mod notes;
pub mod pairs;
pub mod peek;
pub mod preview;
pub mod privacy;
pub mod quickadd;
pub mod quiet;
pub mod release;
pub mod removal;
pub mod reports;
pub mod run;
pub mod search;
pub mod shutdown;
pub mod snap_zones;
pub mod spaces;
pub mod stash;
pub mod stats;
pub mod store;
pub mod tasks;
pub mod toast;
pub mod tray_menu;
pub mod usage;
pub mod zones;

pub use smooth_shapes::{color, geom, rect, Rect};

/// The one place the product name lives.
pub const APP: &str = "Smoove";
