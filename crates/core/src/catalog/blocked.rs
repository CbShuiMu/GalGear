//! 游戏库的扫描屏蔽按路径组件匹配，独立于删除条目和封面清理。
use crate::{Game, Settings, config::path_key};
use galgear_i18n::Message;
use std::path::Path;

fn under(path: &str, root: &str) -> bool {
    Path::new(&path_key(path)).starts_with(path_key(root))
}

// 旧版允许误屏蔽整个库。忽略这类记录，保留原始配置以便在设置里解除。
fn covers_library(settings: &Settings, folder: &str) -> bool {
    settings
        .library_folders
        .iter()
        .any(|root| under(root, folder))
}

pub(crate) fn contains(settings: &Settings, path: &Path) -> bool {
    !settings.blocked_scan_folders.is_empty()
        && settings
            .blocked_scan_folders
            .iter()
            .any(|root| under(&path.to_string_lossy(), root) && !covers_library(settings, root))
}

pub(crate) fn hides(settings: &Settings, game: &Game) -> bool {
    contains(settings, Path::new(&game.folder))
        && !settings
            .game_edits
            .get(&game.id)
            .is_some_and(|e| e.setup_confirmed)
        && !settings.manual_games.iter().any(|g| g.id == game.id)
}

/// 只允许从仍在当前库中的待确认扫描记录读取目标路径。
pub fn block(settings: &mut Settings, game: &Game) -> Result<(), Message> {
    if covers_library(settings, &game.folder) {
        return Err(Message::new("setup.block_root"));
    }
    if !settings
        .library_folders
        .iter()
        .any(|root| under(&game.folder, root))
        || settings.manual_games.iter().any(|g| g.id == game.id)
        || !settings
            .game_edits
            .get(&game.id)
            .is_some_and(|e| e.setup_pending && !e.setup_confirmed)
    {
        return Err(Message::new("error.game_missing"));
    }
    if !contains(settings, Path::new(&game.folder)) {
        settings.blocked_scan_folders.push(game.folder.clone());
    }
    Ok(())
}

/// 列出该库下的屏蔽记录。重叠库可管理共同覆盖的路径。
pub fn list(settings: &Settings, root: &str) -> Result<Vec<String>, Message> {
    if !settings.library_folders.iter().any(|r| r == root) {
        return Err(Message::new("error.game_folder"));
    }
    Ok(settings
        .blocked_scan_folders
        .iter()
        .filter(|p| under(p, root))
        .cloned()
        .collect())
}

/// 解除指定库的一条或全部屏蔽记录，不要求磁盘在线。
pub fn restore(settings: &mut Settings, root: &str, path: Option<&str>) -> Result<(), Message> {
    let paths = list(settings, root)?;
    if let Some(path) = path
        && !paths.iter().any(|p| p == path)
    {
        return Err(Message::new("error.game_folder"));
    }
    settings.blocked_scan_folders.retain(|p| match path {
        Some(path) => p != path,
        None => !under(p, root),
    });
    Ok(())
}
