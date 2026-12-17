//! 屏蔽只更新扫描偏好与派生缓存，不走移除游戏或删除封面的流程。
use super::{RemovedLibrary, ScanGuard};
use crate::state::AppState;
use galgear_core::catalog::{self, blocked};
use galgear_i18n::Message;
use std::sync::atomic::Ordering;
use tauri::{Manager, State};

#[tauri::command]
pub(crate) fn list_blocked_folders(
    root: String,
    state: State<'_, AppState>,
) -> Result<Vec<String>, Message> {
    let settings = state
        .settings
        .lock()
        .map_err(|_| Message::new("error.config_state"))?;
    blocked::list(&settings, &root)
}

#[derive(serde::Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
pub(crate) enum Change {
    Block { id: String },
    Restore { root: String, path: Option<String> },
}

#[tauri::command]
pub(crate) async fn change_blocked_folders(
    change: Change,
    app: tauri::AppHandle,
) -> Result<RemovedLibrary, Message> {
    let action = match &change {
        Change::Block { .. } => "block",
        Change::Restore { path: None, .. } => "restore_all",
        Change::Restore { .. } => "restore",
    };
    tauri::async_runtime::spawn_blocking(move || apply(&app.state::<AppState>(), change))
        .await
        .map_err(|e| Message::detail("error.operation", e))?
        .inspect_err(|error| {
            log::warn!(
                "scan_detail folder_action={action} failed code={}",
                error.key
            )
        })
}

fn apply(state: &AppState, change: Change) -> Result<RemovedLibrary, Message> {
    // 扫描快照必须在偏好提交之后再获取，避免旧结果重新插入刚屏蔽的条目。
    if state.scan.scanning.swap(true, Ordering::SeqCst) {
        return Err(Message::new("error.scan_running"));
    }
    let _guard = ScanGuard(&state.scan.scanning);
    let mut settings = state
        .settings
        .lock()
        .map_err(|_| Message::new("error.config_state"))?;
    let mut list = state
        .catalog
        .lock()
        .map_err(|_| Message::new("error.catalog_state"))?;
    let mut next = settings.clone();
    let previous_count = settings.blocked_scan_folders.len();
    let (action, target) = match change {
        Change::Block { id } => {
            let game = list
                .games
                .iter()
                .find(|g| g.id == id)
                .ok_or_else(|| Message::new("error.game_missing"))?;
            blocked::block(&mut next, game)?;
            ("block", game.folder.clone())
        }
        Change::Restore { root, path } => {
            blocked::restore(&mut next, &root, path.as_deref())?;
            if let Some(path) = path {
                ("restore", path)
            } else {
                ("restore_all", root)
            }
        }
    };
    state.store.save(&next)?;
    *settings = next;
    let before = list.games.len();
    list.games
        .retain(|game| !catalog::is_excluded(game, &settings));
    let warning = if list.games.len() != before {
        catalog::save(&state.store.path.with_file_name("catalog.json"), &list).err()
    } else {
        None
    };
    let saved = RemovedLibrary {
        settings: settings.clone(),
        catalog: list.clone(),
        warning,
    };
    drop(list);
    drop(settings);
    log::info!(
        "scan_detail folder_action={action} before={previous_count} after={} catalog_removed={} cache_warning={} path={target}",
        saved.settings.blocked_scan_folders.len(),
        before - saved.catalog.games.len(),
        saved.warning.is_some()
    );
    Ok(saved)
}

#[cfg(test)]
mod tests {
    use super::*;
    use galgear_core::{config::display_path, game_setup, scanner};
    use std::fs;

    #[test]
    fn blocking_persists_across_restart_and_restore_rescans_only_that_library() {
        let temp = tempfile::tempdir().unwrap();
        let data = temp.path().join("config");
        let root = temp.path().join("lib");
        let other = temp.path().join("lib2");
        let folder = root.join("Game");
        for dir in [&folder, &root.join("Game2"), &other.join("Game")] {
            fs::create_dir_all(dir).unwrap();
            fs::write(dir.join("game.exe"), []).unwrap();
        }
        let state = AppState::load(data.clone()).unwrap();
        let mut settings = state.settings.lock().unwrap();
        settings.library_folders = vec![display_path(&root), display_path(&other)];
        let scan = scanner::scan(&settings);
        game_setup::mark_new(&mut settings, &scan.games, &Default::default());
        drop(settings);
        let ids: Vec<_> = [&folder, &other.join("Game")]
            .iter()
            .map(|dir| {
                scan.games
                    .iter()
                    .find(|g| g.folder == display_path(dir))
                    .unwrap()
                    .id
                    .clone()
            })
            .collect();
        *state.catalog.lock().unwrap() = scan;
        fs::write(folder.join("cover.jpg"), b"preserve").unwrap();
        for id in &ids {
            apply(&state, Change::Block { id: id.clone() }).unwrap();
        }
        drop(state);
        let state = AppState::load(data).unwrap();
        let settings = state.settings.lock().unwrap().clone();
        assert_eq!(
            blocked::list(&settings, &display_path(&root)).unwrap(),
            [display_path(&folder)]
        );
        assert_eq!(state.catalog.lock().unwrap().games.len(), 1);
        fs::create_dir(folder.join("nested")).unwrap();
        fs::write(folder.join("nested/game.exe"), []).unwrap();
        let previous = scanner::scan(&settings);
        assert_eq!(previous.games.len(), 1);
        assert_eq!(previous.games[0].title, "Game2");
        assert!(
            apply(
                &state,
                Change::Restore {
                    root: display_path(&root),
                    path: Some(display_path(&other.join("Game")))
                }
            )
            .is_err()
        );
        let restored = apply(
            &state,
            Change::Restore {
                root: display_path(&root),
                path: None,
            },
        )
        .unwrap();
        let scan = scanner::scan_incremental(
            &restored.settings,
            &previous,
            &Default::default(),
            &mut |_| {},
        );
        assert_eq!(scan.games.len(), 2);
        assert!(scan.games.iter().any(|game| game.id == ids[0]));
        assert_eq!(fs::read(folder.join("cover.jpg")).unwrap(), b"preserve");
    }
}
