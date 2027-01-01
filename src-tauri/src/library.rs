//! Library scanning and membership commands.
pub(crate) mod blocked;
mod scan_log;
use crate::{
    covers::prepare_cover, dialogs, state::AppState, state::find_game, state::persist_game,
    state::snapshot,
};
use galgear_core::{
    Bootstrap, Game, ScanResult, Settings, catalog, config::normalize_folder, providers, scanner,
};
use galgear_i18n::{Message, tr};
use std::{path::PathBuf, sync::Arc, sync::atomic::AtomicBool, sync::atomic::Ordering};
use tauri::{Emitter, Manager, State};

#[derive(Default)]
pub(crate) struct ScanState {
    scanning: AtomicBool,
    sequence: std::sync::atomic::AtomicUsize,
    cancel: Arc<AtomicBool>,
    forgotten: std::sync::Mutex<std::collections::BTreeSet<String>>,
}

impl ScanState {
    pub(crate) fn is_scanning(&self) -> bool {
        self.scanning.load(Ordering::SeqCst)
    }
    pub(crate) fn forget(&self, ids: &std::collections::BTreeSet<String>) {
        if let Ok(mut forgotten) = self.forgotten.lock() {
            forgotten.extend(ids.iter().cloned());
        }
    }
    pub(crate) fn retain_current(&self, games: &mut Vec<Game>) {
        if let Ok(forgotten) = self.forgotten.lock() {
            games.retain(|game| !forgotten.contains(&game.id));
        }
    }
}

struct ScanGuard<'a>(&'a AtomicBool);
impl Drop for ScanGuard<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::SeqCst);
    }
}

#[tauri::command]
pub(crate) fn reorder_games(ids: Vec<String>, before: Option<String>, state: State<'_, AppState>) -> Result<galgear_core::Settings, Message> {
    let catalog = state.catalog.lock().map_err(|_| Message::new("error.catalog_state"))?.clone();
    crate::preferences::update(&state, |settings| {
        if settings.sort_by != "custom" { return Err(Message::new("error.sort")); }
        galgear_core::library_order::reorder(settings, &catalog.games, &ids, before.as_deref());
        Ok(())
    })
}

/// 扫描编号仅随本次命令响应返回，不写入目录缓存。
#[derive(serde::Serialize)]
pub(crate) struct ScanResponse {
    scan_id: usize,
    #[serde(flatten)]
    catalog: ScanResult,
}

async fn refresh(
    state: &AppState,
    app: &tauri::AppHandle,
    full: bool,
) -> Result<ScanResponse, Message> {
    if state.scan.scanning.swap(true, Ordering::SeqCst) {
        return Err(Message::new("error.scan_running"));
    }
    let _guard = ScanGuard(&state.scan.scanning);
    let scan_id = state.scan.sequence.fetch_add(1, Ordering::Relaxed) + 1;
    let started = std::time::Instant::now();
    log::info!("scan_start scan={scan_id} full={full}");
    let result = run_scan(state, app, full, scan_id).await;
    let elapsed = started.elapsed().as_millis();
    match &result {
        Ok(data) => log::info!(
            "scan_end scan={scan_id} cancelled={} folders={} catalog={} warnings={} elapsed_ms={elapsed}",
            state.scan.cancel.load(Ordering::SeqCst),
            data.folders_scanned,
            data.games.len(),
            data.warnings.len()
        ),
        Err(error) => log::warn!(
            "scan_failed scan={scan_id} code={} elapsed_ms={elapsed}",
            error.key
        ),
    }
    result.map(|catalog| ScanResponse { scan_id, catalog })
}

async fn run_scan(
    state: &AppState,
    app: &tauri::AppHandle,
    full: bool,
    scan_id: usize,
) -> Result<ScanResult, Message> {
    state
        .scan
        .forgotten
        .lock()
        .map_err(|_| Message::new("error.catalog_state"))?
        .clear();
    state.scan.cancel.store(false, Ordering::SeqCst);
    let settings = snapshot(state)?;
    let previous = state
        .catalog
        .lock()
        .map_err(|_| Message::new("error.catalog_state"))?
        .clone();
    let previous_covers: std::collections::BTreeMap<_, _> = previous
        .games
        .iter()
        .map(|g| (g.id.clone(), g.cover.clone()))
        .collect();
    let known = previous.games.iter().map(|game| game.id.clone()).collect();
    let cancel = state.scan.cancel.clone();
    let handle = app.clone();
    let cover_dir = state.store.path.with_file_name("covers").join("rendered");
    let result = tauri::async_runtime::spawn_blocking(move || {
        let mut last = std::time::Instant::now() - std::time::Duration::from_secs(1);
        let mut progress = |data: &ScanResult| {
            if last.elapsed() < std::time::Duration::from_millis(120) && data.units_completed != data.units_total { return; }
            let _ = handle.emit("scan-progress", serde_json::json!({"folders_scanned":data.folders_scanned,"completed":data.units_completed,"total":data.units_total}));
            last = std::time::Instant::now();
        };
        let started = std::time::Instant::now();
        let roots: std::collections::HashMap<_, _> = settings.library_folders.iter()
            .enumerate().map(|(i, root)| (std::path::Path::new(root), i + 1)).collect();
        for (i, root) in settings.library_folders.iter().enumerate() {
            log::info!("scan_detail scan={scan_id} library={} root_path path={root}", i + 1);
        }
        let (mut result, stats) = scanner::scan_with_diagnostics(
            &settings, &previous, &cancel, &mut progress, !full,
            &|root, path, event| {
                let library = roots.get(root).copied().unwrap_or_default();
                let relative = path.strip_prefix(root).unwrap_or(std::path::Path::new("[external]"));
                log::info!("scan_detail scan={scan_id} library={library} {event} path={}", relative.display());
            },
        );
        scan_log::stage(scan_id, "traversal", started);
        let covers = std::time::Instant::now();
        let imported: std::collections::HashMap<_, _> = settings.manual_games.iter()
            .filter(|game| game.cover.is_some() && !settings.cover_overrides.contains_key(&game.id))
            .map(|game| (game.id.as_str(), game))
            .collect();
        log::info!("scan_candidates scan={scan_id} count={} cancelled={}",
            result.games.len(), cancel.load(Ordering::Relaxed));
        let previous_ids: std::collections::HashSet<_> = previous.games.iter()
            .filter(|game| game.cover.is_some()).map(|game| game.id.as_str()).collect();
        // 已有记录在合并时使用最新内存值；只有缺失记录才使用独立索引。
        let missing = result.games.iter_mut().filter(|g| !previous_ids.contains(g.id.as_str()));
        match galgear_core::cover_art::index::restore_missing(&cover_dir, missing) {
            Ok(count) if count > 0 => log::info!("scan_cover_index_restored scan={scan_id} count={count}"),
            Ok(_) => {}
            Err(error) => result.warnings.push(error),
        }
        for game in &mut result.games {
            if let Some(original) = imported.get(game.id.as_str())
                && game.cover != original.cover
                && game.cover.as_deref().is_some_and(|url| url.starts_with("data:image/"))
            {
                crate::covers::preserve_imported_cover(game, original, &cover_dir);
            }
            if let Err(e) = prepare_cover(game, &cover_dir) {
                log::warn!("scan_cover_error scan={scan_id} id={} code={}", game.id, e.key);
                result.warnings.push(e);
            }
        }
        scan_log::stage(scan_id, "covers", covers);
        (result, stats)
    })
    .await;
    let (mut fresh, stats) = result.map_err(|e| Message::detail("error.scan", e))?;
    let (catalog, audit, merge_ms, saving) = {
        let mut settings = state
            .settings
            .lock()
            .map_err(|_| Message::new("error.config_state"))?;
        // 封面变更检查与目录提交共用同一把锁，避免扫描覆盖刚完成的重置。
        let mut current = state
            .catalog
            .lock()
            .map_err(|_| Message::new("error.catalog_state"))?;
        let mut current_by_id = std::collections::HashMap::new();
        for game in &current.games {
            current_by_id.entry(game.id.as_str()).or_insert(game);
        }
        for game in &mut fresh.games {
            if let Some(updated) = current_by_id.get(game.id.as_str())
                && previous_covers
                    .get(&game.id)
                    .is_none_or(|before| before != &updated.cover)
            {
                game.cover.clone_from(&updated.cover);
                game.cover_artwork.clone_from(&updated.cover_artwork);
            }
        }
        let mut next = settings.clone();
        let merge_started = std::time::Instant::now();
        let mut audit = scan_log::Audit::new(&fresh, &current, &settings);
        state.scan.retain_current(&mut fresh.games);
        state.scan.retain_current(&mut current.games);
        let retained = current.clone();
        galgear_core::game_setup::mark_new(&mut next, &fresh.games, &known);
        let catalog = catalog::merge_with_diagnostics(fresh, &retained, &next, |game, status| {
            audit.record(game, status, &next);
        });
        let merge_ms = merge_started.elapsed().as_millis();
        let saving = std::time::Instant::now();
        if next != *settings {
            state.store.save(&next)?;
            *settings = next;
        }
        catalog::save(&state.store.path.with_file_name("catalog.json"), &catalog)?;
        crate::covers::record_index(&state.store.path, &catalog.games, &[]);
        *current = catalog.clone();
        (catalog, audit, merge_ms, saving)
    };
    if let Some(warning) = catalog
        .warnings
        .iter()
        .find(|w| w.key == "warnings.cover_retained")
    {
        log::warn!("scan_cover_fallback scan={scan_id} full={full} {warning}");
    }
    log::info!("scan_stage scan={scan_id} stage=merge elapsed_ms={merge_ms}");
    scan_log::stage(scan_id, "save", saving);
    // 只报告已提交的结果，旧目录的磁盘检查和日志写入都在释放锁后执行。
    if let Err(e) = tauri::async_runtime::spawn_blocking(move || audit.finish(scan_id, stats)).await {
        log::warn!("scan_log_failed scan={scan_id} error={e}");
    }
    Ok(catalog)
}

/// 启动时修复旧版空白扫描副本。此时尚无运行任务，备份与目录不会并发写入。
pub(crate) fn repair_scan_duplicates(
    config_path: &std::path::Path,
    settings: &galgear_core::Settings,
    catalog: &mut ScanResult,
) -> Result<(), Message> {
    let candidates = catalog::empty_scan_duplicates(&catalog.games, settings);
    let mut removed = std::collections::BTreeSet::new();
    for id in candidates {
        let Some(game) = catalog.games.iter().find(|game| game.id == id) else {
            continue;
        };
        match duplicate_has_backups(config_path, settings, game) {
            Ok(false) => {
                removed.insert(id);
            }
            Ok(true) => {}
            Err(error) => catalog.warnings.push(error),
        }
    }
    if !removed.is_empty() {
        catalog.games.retain(|game| !removed.contains(&game.id));
        // 仅更新原子目录缓存，旧配置和备份索引保留，避免跨文件迁移半途失败。
        catalog::save(&config_path.with_file_name("catalog.json"), catalog)?;
    }
    Ok(())
}

fn duplicate_has_backups(
    config_path: &std::path::Path,
    settings: &galgear_core::Settings,
    game: &Game,
) -> Result<bool, Message> {
    let mut roots = vec![
        config_path.with_file_name("save-backups"),
        galgear_core::snapshots::game_data(std::path::Path::new(&game.folder)),
    ];
    for root in std::iter::once(&settings.backup_folder)
        .chain(&settings.backup_legacy_folders)
        .filter(|root| !root.is_empty())
    {
        let path = PathBuf::from(root);
        // 配置过的外部备份盘离线时，无法证明副本没有历史。
        if !path.is_dir() {
            return Ok(true);
        }
        roots.push(path);
    }
    for root in roots {
        if galgear_core::snapshots::has_game_data(&root, &game.id)? {
            return Ok(true);
        }
    }
    Ok(false)
}

pub(crate) async fn bootstrap(state: State<'_, AppState>) -> Result<Bootstrap, Message> {
    Ok(Bootstrap {
        update_complete: std::env::args().any(|arg| arg == "--galgear-update-complete"),
        ai_available: crate::skill_package::available(&state),
        settings: snapshot(&state)?,
        catalog: state
            .catalog
            .lock()
            .map_err(|_| Message::new("error.catalog_state"))?
            .clone(),
        config_path: state.store.path.to_string_lossy().into_owned(),
        version: env!("CARGO_PKG_VERSION").into(),
        cg_engines: Vec::new(),
    })
}

#[tauri::command]
pub(crate) async fn scan_library(
    state: State<'_, AppState>,
    app: tauri::AppHandle,
    full: Option<bool>,
) -> Result<ScanResponse, Message> {
    refresh(&state, &app, full.unwrap_or(false)).await
}

#[tauri::command]
pub(crate) fn cancel_scan(state: State<'_, AppState>) {
    state.scan.cancel.store(true, Ordering::SeqCst);
}

#[tauri::command]
pub(crate) async fn choose_library_folder(
    state: State<'_, AppState>,
) -> Result<Option<String>, Message> {
    let language = snapshot(&state)?.language;
    let start = dialogs::start(
        &state,
        "library",
        &snapshot(&state)?
            .library_folders
            .iter()
            .map(PathBuf::from)
            .collect::<Vec<_>>(),
    )?;
    let path = tauri::async_runtime::spawn_blocking(move || {
        dialogs::dialog(start)
            .set_title(tr(language, "dialog.library"))
            .pick_folder()
    })
    .await
    .map_err(|e| Message::detail("error.operation", e))?;
    if let Some(path) = &path {
        dialogs::remember(&state, "library", path)?;
    }
    Ok(path.map(|p| galgear_core::config::display_path(&p)))
}

#[tauri::command]
pub(crate) async fn add_library_folder(
    path: String,
    state: State<'_, AppState>,
) -> Result<Bootstrap, Message> {
    let path = tauri::async_runtime::spawn_blocking(move || normalize_folder(&path))
        .await
        .map_err(|e| Message::detail("error.operation", e))??;
    {
        let mut settings = state
            .settings
            .lock()
            .map_err(|_| Message::new("error.config_state"))?;
        let mut next = settings.clone();
        catalog::add_library_folder(&mut next, path);
        state.store.save(&next)?;
        *settings = next;
    }
    bootstrap(state).await
}

#[tauri::command]
pub(crate) async fn choose_library_folders(
    app: tauri::AppHandle,
) -> Result<Option<Vec<String>>, Message> {
    // 起始目录检查也可能访问离线磁盘，连同原生对话框一起放到后台。
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let settings = snapshot(&state)?;
        let context = settings
            .library_folders
            .iter()
            .map(PathBuf::from)
            .collect::<Vec<_>>();
        let start = dialogs::start(&state, "library", &context)?;
        let paths = pick_library_folders(start, settings.language);
        if let Some(path) = paths.as_ref().and_then(|paths| paths.first()) {
            dialogs::remember(&state, "library", path)?;
        }
        Ok(paths.map(|paths| {
            paths
                .iter()
                .map(|path| galgear_core::config::display_path(path))
                .collect()
        }))
    })
    .await
    .map_err(|error| Message::detail("error.operation", error))?
}

fn pick_library_folders(
    start: Option<PathBuf>,
    language: galgear_i18n::Language,
) -> Option<Vec<PathBuf>> {
    dialogs::dialog(start)
        .set_title(tr(language, "dialog.library_multiple"))
        .pick_folders()
}

#[derive(serde::Serialize)]
pub(crate) struct LibraryFolderFailure {
    path: String,
    error: Message,
}

#[derive(serde::Serialize)]
pub(crate) struct LibraryFoldersResult {
    settings: galgear_core::Settings,
    added: usize,
    unchanged: usize,
    failed: Vec<LibraryFolderFailure>,
}

fn persist_library_folders(
    state: &AppState,
    paths: Vec<String>,
) -> Result<LibraryFoldersResult, Message> {
    let total = paths.len();
    let mut normalized = Vec::new();
    let mut failed = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for path in paths {
        if !seen.insert(path.clone()) {
            continue;
        }
        match normalize_folder(&path) {
            Ok(path) => normalized.push(path),
            Err(error) => failed.push(LibraryFolderFailure { path, error }),
        }
    }
    let mut settings = state
        .settings
        .lock()
        .map_err(|_| Message::new("error.config_state"))?;
    let mut next = settings.clone();
    let added = catalog::add_library_folders(&mut next, normalized);
    // 整批仅提交一次。保存失败时内存与磁盘都保持此前已提交的配置。
    if added > 0 {
        state.store.save(&next)?;
        *settings = next.clone();
    }
    Ok(LibraryFoldersResult {
        settings: next,
        added,
        unchanged: total - added - failed.len(),
        failed,
    })
}

#[tauri::command]
pub(crate) async fn add_library_folders(
    paths: Vec<String>,
    app: tauri::AppHandle,
) -> Result<LibraryFoldersResult, Message> {
    // 数量再多也只占用一个后台任务，不为每个目录启动线程或扫描。
    tauri::async_runtime::spawn_blocking(move || {
        persist_library_folders(&app.state::<AppState>(), paths)
    })
    .await
    .map_err(|error| Message::detail("error.operation", error))?
}

#[cfg(test)]
mod folder_tests {
    use super::{persist_library_folders, pick_library_folders, remove_folder};
    use crate::state::AppState;
    use galgear_core::config::display_path;
    use std::fs;

    #[test]
    fn removing_library_cleans_only_detached_game_covers() {
        let temp = tempfile::tempdir().unwrap();
        let state = AppState::load(temp.path().join("config")).unwrap();
        let library = temp.path().join("Library");
        let shared = library.join("Shared");
        fs::create_dir_all(&shared).unwrap();
        let removed = display_path(&library);
        let kept = display_path(&shared);
        let added = persist_library_folders(&state, vec![removed.clone(), kept.clone()]).unwrap();
        assert_eq!(added.added, 2);

        let detached = library.join("Nested").join("Game");
        let manual = library.join("Manual");
        let sibling = temp.path().join("Library-other");
        for folder in [&detached, &manual, &shared, &sibling] {
            fs::create_dir_all(folder).unwrap();
            let exe = folder.join("game.exe");
            for path in [&exe, &folder.join("cover.jpg"), &folder.join("poster.png")] {
                fs::write(path, b"fixture").unwrap();
            }
            let mut game = galgear_core::catalog::manual_game(&exe, "Game".into()).unwrap();
            if folder == &manual {
                state
                    .settings
                    .lock()
                    .unwrap()
                    .manual_games
                    .push(game.clone());
            } else if folder.starts_with(&library) {
                game.library.clone_from(&removed);
            }
            state.catalog.lock().unwrap().games.push(game);
        }
        let result = remove_folder(&state, &removed).unwrap();
        assert!(result.warning.is_none());
        assert_eq!(result.settings.library_folders, vec![kept.clone()]);
        assert_eq!(result.catalog.games.len(), 3);
        assert!(
            result
                .catalog
                .games
                .iter()
                .any(|game| game.folder == kept && game.library == kept)
        );
        assert!(!detached.join("cover.jpg").exists());
        assert!(detached.join("game.exe").is_file());
        assert!(detached.join("poster.png").is_file());
        for folder in [&manual, &shared, &sibling] {
            assert!(folder.join("cover.jpg").is_file());
        }
        assert!(remove_folder(&state, &removed).unwrap().warning.is_none());
    }

    #[test]
    fn removing_library_reports_cover_failure_after_committing_settings() {
        let temp = tempfile::tempdir().unwrap();
        let state = AppState::load(temp.path().join("config")).unwrap();
        let library = temp.path().join("Library");
        let folder = library.join("Game");
        let cover = folder.join("cover.jpg");
        fs::create_dir_all(&folder).unwrap();
        fs::write(&cover, b"fixture").unwrap();
        let removed = display_path(&library);
        persist_library_folders(&state, vec![removed.clone()]).unwrap();
        let game =
            galgear_core::catalog::manual_game(&folder.join("game.exe"), "Game".into()).unwrap();
        state.catalog.lock().unwrap().games.push(game);

        fs::remove_file(&state.store.path).unwrap();
        fs::create_dir(&state.store.path).unwrap();
        assert!(remove_folder(&state, &removed).is_err());
        assert!(cover.is_file());
        assert_eq!(state.catalog.lock().unwrap().games.len(), 1);

        fs::remove_dir(&state.store.path).unwrap();
        fs::remove_file(&cover).unwrap();
        fs::create_dir(&cover).unwrap();
        let result = remove_folder(&state, &removed).unwrap();
        assert!(state.store.load().unwrap().library_folders.is_empty());
        assert!(result.catalog.games.is_empty());
        let warning = result.warning.unwrap();
        assert_eq!(warning.key, "error.library_cover_cleanup");
        assert_eq!(warning.args["path"], folder.display().to_string());
        assert!(cover.is_dir());
    }

    #[test]
    fn many_folders_deduplicate_and_keep_valid_paths_when_some_fail() {
        let temp = tempfile::tempdir().unwrap();
        let state = AppState::load(temp.path().join("data")).unwrap();
        let mut paths = Vec::new();
        for index in 0..600 {
            let folder = temp.path().join(format!("库 {index}"));
            fs::create_dir(&folder).unwrap();
            paths.push(display_path(&folder));
        }
        let first = paths[0].clone();
        paths.extend([first.clone(), format!("{first}/."), first.to_uppercase()]);
        let missing = display_path(&temp.path().join("missing"));
        let file = temp.path().join("file.txt");
        fs::write(&file, "fixture").unwrap();
        paths.extend([missing.clone(), display_path(&file), String::new()]);
        let result = persist_library_folders(&state, paths).unwrap();
        assert_eq!(result.added, 600);
        if cfg!(windows) {
            assert_eq!(result.unchanged, 3);
            assert_eq!(result.failed.len(), 3);
            assert_eq!(result.failed[0].path, missing);
        } else {
            // 大写后的临时目录在区分大小写的平台上是另一条不存在的路径。
            assert_eq!(result.unchanged, 2);
            assert_eq!(result.failed.len(), 4);
            assert_eq!(result.failed[0].path, first.to_uppercase());
            assert_eq!(result.failed[1].path, missing);
        }
        assert_eq!(
            state.store.load().unwrap().library_folders,
            result.settings.library_folders
        );
        let repeated = persist_library_folders(&state, result.settings.library_folders).unwrap();
        assert_eq!((repeated.added, repeated.unchanged), (0, 600));
        let empty = persist_library_folders(&state, Vec::new()).unwrap();
        assert_eq!(empty.added, 0);
    }

    #[test]
    fn failed_batch_save_leaves_memory_unchanged_and_can_retry() {
        let temp = tempfile::tempdir().unwrap();
        let state = AppState::load(temp.path().join("data")).unwrap();
        fs::create_dir_all(&state.store.path).unwrap();
        let paths = vec![display_path(temp.path())];
        assert!(persist_library_folders(&state, paths.clone()).is_err());
        assert!(state.settings.lock().unwrap().library_folders.is_empty());
        fs::remove_dir(&state.store.path).unwrap();
        assert_eq!(persist_library_folders(&state, paths).unwrap().added, 1);
        assert_eq!(state.store.load().unwrap().library_folders.len(), 1);
    }

    #[test]
    #[ignore = "真实目录批量性能测试，使用 --release --ignored --nocapture"]
    fn batch_library_disk_stress() {
        let temp = tempfile::tempdir().unwrap();
        let state = AppState::load(temp.path().join("data")).unwrap();
        let mut paths = Vec::new();
        for index in 0..2_000 {
            let path = temp.path().join(format!("Library {index}"));
            fs::create_dir(&path).unwrap();
            paths.push(display_path(&path));
        }
        let mut selected: Vec<_> = paths.iter().cycle().take(10_000).cloned().collect();
        selected
            .extend((0..1_000).map(|i| display_path(&temp.path().join(format!("Missing {i}")))));
        let start = std::time::Instant::now();
        let result = persist_library_folders(&state, selected).unwrap();
        eprintln!(
            "11,000 selections, 2,000 real folders, 1,000 failures: {:?}",
            start.elapsed()
        );
        assert_eq!(
            (result.added, result.unchanged, result.failed.len()),
            (2_000, 8_000, 1_000)
        );
        assert_eq!(state.store.load().unwrap().library_folders, paths);
        let start = std::time::Instant::now();
        let scan = galgear_core::scanner::scan(&result.settings);
        eprintln!("single scan of 2,000 empty folders: {:?}", start.elapsed());
        assert!(scan.warnings.is_empty());
        assert!(scan.games.is_empty());
        assert_eq!(scan.units_completed, scan.units_total);
    }

    #[test]
    fn concurrent_batches_merge_without_losing_folders() {
        let temp = tempfile::tempdir().unwrap();
        let state = AppState::load(temp.path().join("data")).unwrap();
        let child = temp.path().join("child");
        fs::create_dir(&child).unwrap();
        std::thread::scope(|scope| {
            let first = scope.spawn(|| {
                persist_library_folders(&state, vec![display_path(temp.path())]).unwrap()
            });
            let second = scope
                .spawn(|| persist_library_folders(&state, vec![display_path(&child)]).unwrap());
            assert_eq!(
                first.join().unwrap().added + second.join().unwrap().added,
                2
            );
        });
        assert_eq!(state.store.load().unwrap().library_folders.len(), 2);
    }

    #[test]
    #[ignore = "需要交互式桌面，第一次选择全部测试目录，第二次取消"]
    fn native_multiple_folder_picker_and_cancel() {
        let temp = tempfile::tempdir().unwrap();
        for index in 0..80 {
            fs::create_dir(temp.path().join(format!("Library {index:03}"))).unwrap();
        }
        let paths = pick_library_folders(
            Some(temp.path().to_owned()),
            galgear_i18n::Language::Chinese,
        )
        .unwrap();
        assert_eq!(paths.len(), 80);
        assert!(paths.iter().all(|path| path.parent() == Some(temp.path())));
        assert!(
            pick_library_folders(
                Some(temp.path().to_owned()),
                galgear_i18n::Language::Chinese
            )
            .is_none()
        );
    }
}

#[derive(serde::Serialize)]
pub(crate) struct RemovedLibrary {
    settings: Settings,
    catalog: ScanResult,
    warning: Option<Message>,
}

#[tauri::command]
pub(crate) async fn remove_library_folder(
    path: String,
    app: tauri::AppHandle,
) -> Result<RemovedLibrary, Message> {
    tauri::async_runtime::spawn_blocking(move || remove_folder(&app.state::<AppState>(), &path))
        .await
        .map_err(|error| Message::detail("error.operation", error))?
}

fn remove_folder(state: &AppState, path: &str) -> Result<RemovedLibrary, Message> {
    // 扫描使用设置快照，移除期间独占扫描入口，防止旧扫描重新发布已移除条目。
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
    let mut warning = None;
    if settings.library_folders.iter().any(|root| root == path) {
        let mut next = settings.clone();
        next.library_folders.retain(|root| root != path);
        state.store.save(&next)?;
        *settings = next;

        // 下载封面也要取得目录锁并重新确认条目，迟到的结果无法重建已清理的封面。
        let mut detached_ids: std::collections::BTreeSet<_> =
            list.games.iter().map(|g| g.id.clone()).collect();
        for folder in catalog::detach_library_games(&mut list, &settings, path) {
            if let Err(error) = providers::remove_local_cover(&folder) {
                let failure = Message::detail("error.library_cover_cleanup", error)
                    .arg("path", folder.display());
                log::warn!("{failure}");
                warning.get_or_insert(failure);
            }
        }
        for game in &list.games {
            detached_ids.remove(&game.id);
        }
        crate::covers::record_index(&state.store.path, &[], &detached_ids);
        let cache_warning =
            catalog::save(&state.store.path.with_file_name("catalog.json"), &list).err();
        warning = warning.or(cache_warning);
    }
    Ok(RemovedLibrary {
        settings: settings.clone(),
        catalog: list.clone(),
        warning,
    })
}

#[tauri::command]
pub(crate) async fn add_manual_game(state: State<'_, AppState>) -> Result<Option<Game>, Message> {
    let settings = snapshot(&state)?;
    let context = settings
        .dialog_directories
        .get("manual-game")
        .map(PathBuf::from)
        .into_iter()
        .chain(settings.library_folders.iter().map(PathBuf::from))
        .collect::<Vec<_>>();
    let start = dialogs::start(&state, "manual-game", &context)?;
    let path = tauri::async_runtime::spawn_blocking(move || {
        dialogs::dialog(start)
            .add_filter("Game", &["exe"])
            .pick_file()
    })
    .await
    .map_err(|e| Message::detail("error.operation", e))?;
    let Some(path) = path else {
        return Ok(None);
    };
    dialogs::remember(&state, "manual-game", &path)?;
    let title = catalog::title::from_directory(path.parent().unwrap_or(&path));
    let game = catalog::manual_game(&path, title)?;
    {
        let mut settings = state
            .settings
            .lock()
            .map_err(|_| Message::new("error.config_state"))?;
        let mut next = settings.clone();
        catalog::allow_import(&mut next, &game);
        if !next.manual_games.iter().any(|g| g.id == game.id) {
            next.manual_games.push(game.clone());
        }
        galgear_core::game_setup::mark_new(
            &mut next,
            std::slice::from_ref(&game),
            &Default::default(),
        );
        state.store.save(&next)?;
        *settings = next;
    }
    let mut list = state
        .catalog
        .lock()
        .map_err(|_| Message::new("error.catalog_state"))?;
    if !list.games.iter().any(|g| g.id == game.id) {
        list.games.push(game.clone());
    }
    catalog::save(&state.store.path.with_file_name("catalog.json"), &list)?;
    Ok(Some(game))
}

#[tauri::command]
pub(crate) async fn relocate_game(
    id: String,
    state: State<'_, AppState>,
) -> Result<Option<Game>, Message> {
    let mut game = find_game(&state, &id)?;
    let role = format!("relocate:{id}");
    let settings = snapshot(&state)?;
    let context = std::iter::once(PathBuf::from(&game.folder))
        .chain(settings.library_folders.iter().map(PathBuf::from))
        .collect::<Vec<_>>();
    let start = dialogs::start(&state, &role, &context)?;
    let path = tauri::async_runtime::spawn_blocking(move || {
        dialogs::dialog(start)
            .add_filter("Game", &["exe"])
            .pick_file()
    })
    .await
    .map_err(|e| Message::detail("error.operation", e))?;
    let Some(path) = path else {
        return Ok(None);
    };
    dialogs::remember(&state, &role, &path)?;
    let mut replacement = catalog::manual_game(&path, game.title.clone())?;
    replacement.id.clone_from(&game.id);
    replacement.cover.clone_from(&game.cover);
    replacement.tags.clone_from(&game.tags);
    replacement.play_status = game.play_status;
    replacement.metadata.clone_from(&game.metadata);
    let mut settings = state
        .settings
        .lock()
        .map_err(|_| Message::new("error.config_state"))?;
    let mut next = settings.clone();
    next.manual_games.retain(|g| g.id != id);
    next.manual_games.push(replacement.clone());
    let edit = next.game_edits.entry(id).or_default();
    edit.executable.clone_from(&replacement.executable);
    edit.working_directory = Some(replacement.folder.clone());
    state.store.save(&next)?;
    *settings = next;
    drop(settings);
    game = replacement;
    persist_game(&state, game).map(Some)
}

#[tauri::command]
pub(crate) async fn exclude_game(
    id: String,
    app: tauri::AppHandle,
) -> Result<crate::collections::BatchResult, Message> {
    crate::collections::batch_games("exclude".into(), vec![id], None, app).await
}

#[cfg(test)]
mod tests {
    use crate::state::AppState;
    use galgear_core::{
        GameEdit, Settings, catalog,
        config::{ConfigStore, display_path},
        cover_art, playtime, scanner, snapshots,
    };
    use std::fs;

    #[test]
    fn startup_repairs_only_empty_scan_duplicates_and_keeps_original_backup_identity() {
        for protected in [
            "empty",
            "cover_cache",
            "cover_override",
            "playtime",
            "backup",
            "offline",
            "configured",
        ] {
            let temp = tempfile::tempdir().unwrap();
            let folder = temp.path().join("Game");
            let data = temp.path().join("config");
            fs::create_dir(&folder).unwrap();
            fs::write(folder.join("AdvHD.exe"), b"fixture").unwrap();
            fs::write(folder.join("data.arc"), b"fixture").unwrap();
            let mut settings = Settings {
                library_folders: vec![display_path(temp.path())],
                ..Default::default()
            };
            let mut catalog = scanner::scan(&settings);
            let duplicate = catalog.games[0].id.clone();
            let manual = catalog::manual_game(&folder.join("AdvHD.exe"), "Game".into()).unwrap();
            settings.manual_games.push(manual.clone());
            settings.game_edits.insert(
                duplicate.clone(),
                GameEdit {
                    setup_pending: true,
                    ..Default::default()
                },
            );
            if protected == "configured" {
                settings.game_edits.get_mut(&duplicate).unwrap().title = Some("My title".into());
            }
            if matches!(protected, "cover_cache" | "cover_override") {
                let cache = data.join("covers").join("rendered");
                fs::create_dir_all(&cache).unwrap();
                let artwork = cover_art::Artwork {
                    pipeline: cover_art::PIPELINE.into(),
                    source: "a".repeat(64),
                    cover: "b".repeat(64),
                    background: "c".repeat(64),
                };
                for key in [&artwork.source, &artwork.cover, &artwork.background] {
                    fs::write(cover_art::image_path(&cache, key), b"cached image").unwrap();
                }
                artwork.apply(&mut catalog.games[0]);
                if protected == "cover_override" {
                    settings
                        .cover_overrides
                        .insert(duplicate.clone(), display_path(&folder.join("cover.jpg")));
                }
            }
            if protected == "offline" {
                settings
                    .backup_legacy_folders
                    .push(display_path(&temp.path().join("offline")));
            }
            catalog.games.push(manual.clone());
            ConfigStore::new(data.join("settings.json"))
                .save(&settings)
                .unwrap();
            catalog::save(&data.join("catalog.json"), &catalog).unwrap();
            if protected == "playtime" {
                let records = [(
                    duplicate.clone(),
                    playtime::Record {
                        playtime_seconds: 7,
                        last_played: Some(10),
                    },
                )]
                .into_iter()
                .collect();
                playtime::save(&data.join("playtime.json"), &records).unwrap();
            }
            let backup = data.join("save-backups");
            snapshots::register_game(&backup, &manual.id, "Game").unwrap();
            snapshots::register_game(&backup, &duplicate, "Game").unwrap();
            // 未完成的备份也必须保护其身份。
            if protected == "backup" {
                fs::create_dir_all(backup.join(&duplicate)).unwrap();
                fs::write(backup.join(&duplicate).join("partial.zip"), b"backup").unwrap();
            }
            let expected_count = if matches!(protected, "empty" | "cover_cache") {
                1
            } else {
                2
            };
            for _ in 0..2 {
                let state = AppState::load(data.clone()).unwrap();
                let current = state.catalog.lock().unwrap();
                assert_eq!(current.games.len(), expected_count, "{protected}");
                assert!(current.games.iter().any(|game| game.id == manual.id));
                assert_eq!(
                    snapshots::registered_games(&backup).unwrap()[&manual.id],
                    "Game"
                );
            }
            assert!(folder.join("AdvHD.exe").is_file());
        }
    }
}
