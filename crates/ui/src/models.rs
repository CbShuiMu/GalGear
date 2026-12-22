//! Serializable UI models, independent of rendering and transport.
use galgear_i18n::{Language, Message};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy, Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub(crate) enum AnalysisStageStatus {
    Running,
    Completed,
}

#[derive(Clone, Deserialize)]
pub(crate) struct AnalysisStage {
    pub(crate) stage: String,
    pub(crate) status: AnalysisStageStatus,
}

#[derive(Default, Deserialize)]
pub(crate) struct AnalysisProgress {
    pub(crate) sequence: u32,
    pub(crate) stages: Vec<AnalysisStage>,
    #[serde(default)]
    pub(crate) current_stage: Option<String>,
    #[serde(default)]
    pub(crate) batch: Option<MediaBatchProgress>,
}

#[derive(Deserialize)]
pub(crate) struct MediaBatchProgress {
    pub(crate) completed: u64,
    pub(crate) total: u64,
    pub(crate) files: u64,
}

#[derive(Deserialize)]
pub(crate) struct AnalysisProgressEvent {
    pub(crate) request_id: u32,
    pub(crate) game_id: String,
    pub(crate) progress: AnalysisProgress,
}

#[derive(Clone, Deserialize)]
pub(crate) struct LibraryFolderFailure {
    pub(crate) path: String,
    pub(crate) error: Message,
}

#[derive(Deserialize)]
pub(crate) struct LibraryFoldersResult {
    pub(crate) settings: Settings,
    pub(crate) added: usize,
    pub(crate) unchanged: usize,
    pub(crate) failed: Vec<LibraryFolderFailure>,
}

#[derive(Clone, Default, Deserialize)]
#[serde(default)]
pub(crate) struct Collection {
    pub(crate) id: String,
    pub(crate) name: String,
    pub(crate) parent: Option<String>,
    pub(crate) games: BTreeSet<String>,
}

#[derive(Clone, Deserialize)]
pub(crate) struct ManualGameId {
    pub(crate) id: String,
}

#[derive(Clone, Default, Deserialize)]
pub(crate) struct Settings {
    #[serde(default)]
    pub(crate) platform: String,
    pub(crate) library_folders: Vec<String>,
    #[serde(default = "true_value")]
    pub(crate) recursive_scan: bool,
    #[serde(default)]
    pub(crate) manual_games: Vec<ManualGameId>,
    #[serde(default)]
    pub(crate) collections: Vec<Collection>,
    #[serde(default)]
    pub(crate) excluded_games: Vec<String>,
    pub(crate) card_size: u32,
    #[serde(default)]
    pub(crate) library_card_size: String,
    #[serde(default)]
    pub(crate) library_display_mode: String,
    pub(crate) sort_by: String,
    #[serde(default)]
    pub(crate) custom_order: Vec<String>,
    #[serde(default)]
    pub(crate) sort_descending: Option<bool>,
    #[serde(default)]
    pub(crate) language: Language,
    #[serde(default)]
    pub(crate) initial_setup_pending: bool,
    #[serde(default)]
    pub(crate) game_edits: BTreeMap<String, GameEdit>,
    #[serde(default)]
    pub(crate) launch_behavior: String,
    #[serde(default)]
    pub(crate) close_behavior: String,
    #[serde(default)]
    pub(crate) release_page: String,
    #[serde(default)]
    pub(crate) download_folder: String,
    #[serde(default = "true_value")]
    pub(crate) screenshot_enabled: bool,
    #[serde(default = "default_screenshot_hotkey")]
    pub(crate) screenshot_hotkey: String,
    #[serde(default = "default_font_hotkey")]
    pub(crate) font_hotkey: String,
    #[serde(default)]
    pub(crate) fan_domain: String,
    #[serde(default = "true_value")]
    pub(crate) switch_sound_enabled: bool,
    #[serde(default = "default_switch_volume")]
    pub(crate) switch_sound_volume: u8,
    #[serde(default = "true_value")]
    pub(crate) show_patches: bool,
    #[serde(default = "true_value")]
    pub(crate) show_collections: bool,
    #[serde(default = "default_font")]
    pub(crate) font_size: u32,
    #[serde(default = "default_retention")]
    pub(crate) backup_retention: usize,
    #[serde(default)]
    pub(crate) backup_folder: String,
    #[serde(default)]
    pub(crate) locale_emulator: String,
    #[serde(default)]
    pub(crate) magpie: String,
    #[serde(default)]
    pub(crate) magpie_hotkey: String,
    #[serde(default = "default_theme")]
    pub(crate) theme: String,
    #[serde(default = "default_color_theme")]
    pub(crate) color_theme: String,
    #[serde(default)]
    pub(crate) background_image: Option<BackgroundImage>,
    #[serde(default = "default_source")]
    pub(crate) metadata_provider: String,
    #[serde(default)]
    pub(crate) source_preferences: BTreeMap<String, String>,
    #[serde(default = "default_ai_provider")]
    pub(crate) ai_provider: String,
}

impl Settings {
    pub(crate) fn sort_descending(&self) -> bool {
        // Older settings sorted names ascending and update times descending.
        self.sort_descending
            .unwrap_or(matches!(self.sort_by.as_str(), "recent" | "last_played"))
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub(crate) struct BackgroundImage {
    pub(crate) id: String,
    pub(crate) name: String,
}
pub(crate) fn default_ai_provider() -> String {
    "deepseek".into()
}
pub(crate) fn default_source() -> String {
    "nextmoe".into()
}
pub(crate) fn default_theme() -> String {
    "light".into()
}
pub(crate) fn default_color_theme() -> String {
    "pink".into()
}
pub(crate) fn default_switch_volume() -> u8 {
    100
}
pub(crate) fn default_font() -> u32 {
    16
}
pub(crate) fn default_retention() -> usize {
    10
}

#[derive(Clone, Default, Deserialize, Serialize)]
pub(crate) struct FanCredentials {
    pub(crate) token: String,
    pub(crate) cookie: String,
    pub(crate) mode: String,
}
#[derive(Clone, Default, Deserialize)]
pub(crate) struct Account {
    pub(crate) status: String,
    pub(crate) username: Option<String>,
    pub(crate) balance: Option<u64>,
    pub(crate) reason: Option<Message>,
}
#[derive(Clone, Default, Deserialize)]
#[serde(default)]
pub(crate) struct FanStatus {
    pub(crate) account: Account,
    pub(crate) error: Option<Message>,
    pub(crate) refreshing: bool,
    pub(crate) revision: u64,
}
#[derive(Clone, Default, Deserialize)]
pub(crate) struct DownloadPreview {
    pub(crate) ticket: String,
    pub(crate) source_url: String,
    pub(crate) title: String,
    pub(crate) price: Option<u64>,
    pub(crate) balance: Option<u64>,
    pub(crate) requires_purchase: bool,
    pub(crate) can_download: bool,
    pub(crate) can_purchase: bool,
    #[serde(default)]
    pub(crate) free: bool,
    pub(crate) reason: Option<Message>,
}
#[derive(Clone, Default, Deserialize)]
pub(crate) struct Transfer {
    pub(crate) phase: String,
    pub(crate) title: String,
    pub(crate) received: u64,
    pub(crate) total: Option<u64>,
    pub(crate) path: Option<String>,
    pub(crate) error: Option<Message>,
    pub(crate) archive_password: Option<String>,
}

#[derive(Clone, Deserialize)]
pub(crate) struct Game {
    pub(crate) id: String,
    pub(crate) title: String,
    /// 来自 NextMoe 的多语言名称与别名；旧缓存默认为空。
    #[serde(default)]
    pub(crate) aliases: Vec<String>,
    pub(crate) folder: String,
    pub(crate) executable: Option<String>,
    pub(crate) engine: String,
    #[serde(default)]
    pub(crate) play_status: String,
    pub(crate) cover: Option<String>,
    #[serde(default)]
    pub(crate) cover_artwork: Option<CoverArtwork>,
    pub(crate) modified: u64,
    #[serde(default)]
    pub(crate) playtime_seconds: u64,
    #[serde(default)]
    pub(crate) last_played: Option<u64>,
    #[serde(default)]
    pub(crate) tags: Vec<String>,
    #[serde(default = "true_value")]
    pub(crate) available: bool,
    #[serde(default)]
    pub(crate) metadata: Option<Metadata>,
    #[serde(default)]
    pub(crate) metadata_warning: Option<Message>,
}
pub(crate) fn true_value() -> bool {
    true
}

#[derive(Clone, Deserialize)]
pub(crate) struct CoverArtwork {
    pub(crate) background: String,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(default)]
pub(crate) struct GameEdit {
    pub(crate) metadata_provider: String,
    pub(crate) setup_pending: bool,
    pub(crate) setup_confirmed: bool,
    pub(crate) launcher_pending: bool,
    pub(crate) title: Option<String>,
    pub(crate) tags: Vec<String>,
    pub(crate) source_tags: Option<Vec<String>>,
    pub(crate) tag_source_url: Option<String>,
    pub(crate) summary_brand: Option<String>,
    pub(crate) summary_release_date: Option<String>,
    pub(crate) executable: Option<String>,
    pub(crate) arguments: Vec<String>,
    pub(crate) working_directory: Option<String>,
    pub(crate) launcher: Option<String>,
    pub(crate) proton_path: Option<String>,
    pub(crate) save_files: Vec<String>,
    pub(crate) save_path: Option<String>,
    pub(crate) save_path_auto: bool,
    pub(crate) metadata: Option<Metadata>,
    pub(crate) description: Option<String>,
    pub(crate) metadata_overrides: BTreeMap<String, String>,
    pub(crate) tag_rules: BTreeMap<String, Option<String>>,
    pub(crate) save_paths: Vec<String>,
    pub(crate) auto_backup: bool,
    pub(crate) launch_mode: String,
    pub(crate) locale_profile: String,
    pub(crate) upscale: bool,
    pub(crate) ai_summary: bool,
}

impl Default for GameEdit {
    fn default() -> Self {
        Self {
            metadata_provider: String::new(),
            setup_pending: false,
            setup_confirmed: false,
            launcher_pending: false,
            title: None,
            tags: Vec::new(),
            source_tags: None,
            tag_source_url: None,
            summary_brand: None,
            summary_release_date: None,
            executable: None,
            arguments: Vec::new(),
            working_directory: None,
            launcher: None,
            proton_path: None,
            save_files: Vec::new(),
            save_path: None,
            save_path_auto: false,
            metadata: None,
            description: None,
            metadata_overrides: BTreeMap::new(),
            tag_rules: BTreeMap::new(),
            save_paths: Vec::new(),
            auto_backup: false,
            launch_mode: "normal".into(),
            locale_profile: String::new(),
            upscale: false,
            ai_summary: false,
        }
    }
}

#[derive(Clone, Default, Deserialize, Serialize)]
#[serde(default)]
pub(crate) struct Metadata {
    pub(crate) url: String,
    pub(crate) title: String,
    pub(crate) description: String,
    pub(crate) developer: String,
    pub(crate) release_date: String,
    pub(crate) publisher: String,
    pub(crate) brand: String,
    pub(crate) artists: String,
    pub(crate) voices: String,
    pub(crate) writers: String,
    pub(crate) music: String,
    pub(crate) singers: String,
    pub(crate) tags: Vec<String>,
    pub(crate) links: Vec<MetadataLink>,
    #[serde(flatten)]
    pub(crate) extra: BTreeMap<String, serde_json::Value>,
}
#[derive(Clone, Default, Deserialize, Serialize)]
pub(crate) struct MetadataLink {
    pub(crate) field: String,
    pub(crate) name: String,
    pub(crate) url: String,
}

#[derive(Clone, Deserialize)]
pub(crate) struct SaveSnapshot {
    pub(crate) id: String,
    #[serde(default)]
    pub(crate) name: String,
    #[serde(default)]
    pub(crate) sequence: u64,
    pub(crate) created: u64,
    pub(crate) size: u64,
    pub(crate) note: String,
    pub(crate) locked: bool,
    pub(crate) files: Vec<SaveFile>,
}
#[derive(Deserialize)]
pub(crate) struct SaveHistory {
    pub(crate) snapshots: Vec<SaveSnapshot>,
    pub(crate) current_snapshot: Option<String>,
    pub(crate) notice: Option<Message>,
}

#[derive(Clone, Deserialize)]
pub(crate) struct SaveFile {
    pub(crate) root: usize,
    pub(crate) path: String,
    pub(crate) size: u64,
}
#[derive(Clone, Deserialize)]
pub(crate) struct RestorePreview {
    pub(crate) snapshot: SaveSnapshot,
    pub(crate) targets: Vec<String>,
    pub(crate) changes: Vec<SaveChange>,
}
#[derive(Clone, Deserialize)]
pub(crate) struct SaveChange {
    pub(crate) root: usize,
    pub(crate) path: String,
    pub(crate) action: String,
}
#[derive(Clone, Default, Deserialize)]
#[serde(default)]
pub(crate) struct Resource {
    pub(crate) cover_url: Option<String>,
    pub(crate) brand: String,
    pub(crate) release_date: String,
    pub(crate) download_id: Option<String>,
    pub(crate) title: String,
    pub(crate) url: String,
    pub(crate) source: String,
    pub(crate) description: String,
    pub(crate) game_title: String,
    pub(crate) tags: Vec<String>,
    pub(crate) author: String,
    pub(crate) uploaded_at: String,
    pub(crate) size: String,
}

#[derive(Clone, Default, Deserialize)]
pub(crate) struct SaveReport {
    pub(crate) locations: Vec<SaveLocation>,
    pub(crate) limited: bool,
}
#[derive(Clone, Default, Deserialize)]
pub(crate) struct SaveLocation {
    #[serde(default)]
    pub(crate) files: Vec<String>,
    pub(crate) path: String,
    pub(crate) source: String,
    pub(crate) confidence: String,
    pub(crate) exists: bool,
}

#[derive(Clone, Deserialize)]
#[expect(dead_code, reason = "Retained transport models for legacy patch commands after removing the sidebar")]
pub(crate) struct PatchPreview {
    pub(crate) title: String,
    pub(crate) game_id: String,
    pub(crate) target: String,
    pub(crate) files: Vec<PatchChange>,
    pub(crate) executable: Option<String>,
}
#[derive(Clone, Deserialize)]
#[expect(dead_code, reason = "Retained transport models for legacy patch commands after removing the sidebar")]
pub(crate) struct PatchChange {
    pub(crate) path: String,
    pub(crate) before: Option<String>,
    pub(crate) size: u64,
}
#[derive(Clone, Deserialize)]
#[expect(dead_code, reason = "Retained transport models for legacy patch commands after removing the sidebar")]
pub(crate) struct InstalledPatch {
    pub(crate) id: String,
    pub(crate) preview: PatchPreview,
    pub(crate) status: String,
}

#[derive(Clone, Default, Deserialize)]
#[serde(transparent)]
pub(crate) struct Catalog {
    data: CatalogData,
    #[serde(skip)]
    revision: std::rc::Rc<()>,
}

impl Catalog {
    pub(crate) fn revision(&self) -> std::rc::Rc<()> {
        self.revision.clone()
    }
}

impl std::ops::Deref for Catalog {
    type Target = CatalogData;

    fn deref(&self) -> &Self::Target {
        &self.data
    }
}

impl std::ops::DerefMut for Catalog {
    fn deref_mut(&mut self) -> &mut Self::Target {
        // 所有写入口（包括 Vec 的原地修改）先换代，避免漏掉局部响应的缓存失效。
        self.revision = std::rc::Rc::new(());
        &mut self.data
    }
}

#[derive(Clone, Default, Deserialize)]
pub(crate) struct CatalogData {
    pub(crate) games: Vec<Game>,
    pub(crate) warnings: Vec<Message>,
}

#[derive(Deserialize)]
pub(crate) struct Bootstrap {
    #[serde(default)]
    pub(crate) update_complete: bool,
    #[serde(default)]
    pub(crate) ai_available: bool,
    pub(crate) settings: Settings,
    pub(crate) catalog: Catalog,
    pub(crate) config_path: String,
    pub(crate) version: String,
}

#[derive(Deserialize)]
pub(crate) struct RemovedLibrary {
    pub(crate) settings: Settings,
    pub(crate) catalog: Catalog,
    pub(crate) warning: Option<Message>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn configuration_edits_preserve_cached_website_tags_schema_and_cover_fields() {
        let edit: GameEdit=serde_json::from_value(json!({"metadata":{"url":"https://example.invalid/game","tags":["ADV"],"schema_version":2,"cover_url":"https://example.invalid/cover.jpg"}})).unwrap();
        let roundtrip = serde_json::to_value(edit).unwrap();
        assert_eq!(
            (
                roundtrip["metadata"]["tags"].clone(),
                roundtrip["metadata"]["schema_version"].clone(),
                roundtrip["metadata"]["cover_url"].clone()
            ),
            (
                json!(["ADV"]),
                json!(2),
                json!("https://example.invalid/cover.jpg")
            )
        );
    }
}

pub(crate) fn default_font_hotkey() -> String {
    "Shift+T".into()
}

pub(crate) fn default_screenshot_hotkey() -> String {
    "Shift+S".into()
}

#[derive(Deserialize)]
pub(crate) struct ScreenshotPreview {
    pub(crate) name: String,
    pub(crate) image: String,
}

/// Skill 本地查询与手动更新的桥接响应。旧后端可能不携带 skill 字段。
#[derive(Default, Deserialize)]
pub(crate) struct InstalledSkill {
    pub installed: bool,
    pub commit: Option<String>,
}
#[derive(Deserialize)]
pub(crate) struct SkillRuntimeStatus {
    pub available: bool,
    #[serde(default)]
    pub skill: InstalledSkill,
    pub error: Option<galgear_i18n::Message>,
}
#[derive(Deserialize)]
pub(crate) struct SkillUpdateResult {
    pub commit: String,
    pub changed: bool,
    pub available: bool,
}
/// 后台导入的实际执行阶段；初始等待由 UI 单独表示。
#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum SetupSaveStage {
    Metadata,
    Cover,
    Saving,
}

/// 请求编号及单调序号用于拒绝已结束任务或乱序的阶段事件。
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct SetupSaveProgress {
    pub(crate) request_id: u32,
    pub(crate) sequence: u64,
    pub(crate) stage: Option<SetupSaveStage>,
    pub(crate) current: usize,
    pub(crate) total: usize,
    pub(crate) error: Option<Message>,
}
