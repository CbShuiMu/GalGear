//! Rust/WASM UI composition root.

mod accounts;
mod actions;
mod ai;
mod ai_summary;
mod bridge;
mod choices;
mod cloud;
mod context_menu;
mod cover_picker;
mod detail;
mod detail_form;
mod detail_tags;
mod detail_tools;
mod downloads;
mod events;
mod features;
mod game_setup;
mod launcher_picker;
mod icons;
mod home;
mod home_logo;
mod game_actions;
mod library;
mod library_import;
mod local_patches;
mod media_extract;
mod models;
mod patches;
mod playtime;
mod preferences;
mod tool_preferences;
mod shortcut_picker;
mod requests;
mod screenshots;
mod responses;
mod state;
mod view;
mod widgets;
mod updates;
mod startup;
mod skill_update;

pub use ai_summary::progress::ai_summary_progress;
pub use events::{
    system_theme_changed,
    cover_enhanced,
    backup_completed, choice_key, dispatch, download_progress, enrichment_progress,
    expire_download_notice, expire_toast, fan_status_updated, game_context, game_enriched,
    input_changed, library_drag_ids, library_drop, library_marquee, playtime_updated,
    runtime_updated, magpie_hotkey_updated, library_devices_changed, scan_progress, start, tool_failed,
};
pub use responses::resolve;
pub use detail_form::title_refresh_started;
pub use screenshots::{screenshot_completed, screenshot_updated};
