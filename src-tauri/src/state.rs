//! Shared persistence and exclusive write coordination.
use crate::{
    accounts, covers::prepare_cover, downloads, library, patch_commands, save_commands, tools,
};
use galgear_core::{Game, ScanResult, Settings, catalog, config::ConfigStore, playtime};
use galgear_i18n::Message;
use std::{path::PathBuf, sync::Mutex, sync::atomic::AtomicBool, sync::atomic::Ordering};

pub(crate) struct AppState {
    pub(crate) store: ConfigStore,
    pub(crate) settings: Mutex<Settings>,
    pub(crate) catalog: Mutex<ScanResult>,
    pub(crate) playtime: Mutex<playtime::Records>,
    pub(crate) scan: library::ScanState,
    pub(crate) aliases: crate::metadata::AliasState,
    pub(crate) setup_service: crate::game_setup::Service,
    pub(crate) metadata_search: crate::metadata::search::Service,
    pub(crate) source_oauth: crate::data_sources::OAuthState,
    pub(crate) account: accounts::AccountState,
    pub(crate) downloads: downloads::DownloadState,
    pub(crate) patches: patch_commands::PatchState,
    pub(crate) saves: save_commands::SaveState,
    pub(crate) tools: tools::RuntimeState,
    pub(crate) summaries: crate::ai_summary::Jobs,
    pub(crate) skills: crate::skill_package::Access,
    writing: AtomicBool,
    pub(crate) updates: crate::updater::Updates,
}

impl AppState {
    #[cfg(test)]
    pub(crate) fn load(data_dir: PathBuf) -> Result<Self, Message> {
        Self::load_with_preview(data_dir, |_| {})
    }

    /// 从同一份本地数据发布首屏快照，随后完成恢复，调用方必须在后台线程执行。
    pub(crate) fn load_with_preview(
        data_dir: PathBuf,
        preview: impl FnOnce(galgear_core::Bootstrap),
    ) -> Result<Self, Message> {
        let mut stage = std::time::Instant::now();
        let store = ConfigStore::new(data_dir.join("settings.json"));
        let mut settings = store.load()?;
        let mut cached =
            catalog::load(&store.path.with_file_name("catalog.json")).unwrap_or_else(|error| {
                ScanResult {
                    warnings: vec![error],
                    ..Default::default()
                }
            });
        let mut play_records = playtime::load(&store.path.with_file_name("playtime.json"))?;
        // Manual entries also retain imported metadata/time if a derived cache write failed.
        for game in &settings.manual_games {
            if !cached.games.iter().any(|g|g.id==game.id) { cached.games.push(game.clone()); }
            play_records.entry(game.id.clone()).or_insert_with(||playtime::Record::from_game(game));
        }
        let mut visible = cached.clone();
        visible
            .games
            .retain(|game| !catalog::is_excluded(game, &settings));
        for game in &mut visible.games {
            catalog::apply_saved_edits(game, &settings);
            if let Some(record) = play_records.get(&game.id) {
                record.apply(game);
            }
        }
        let mut preview_settings = settings.clone();
        // 旧缓存也沿用资料确认规则，首屏不短暂显示尚待确认的扫描条目。
        galgear_core::game_setup::mark_new(&mut preview_settings, &visible.games, &Default::default());
        preview(galgear_core::Bootstrap {
            update_complete: std::env::args().any(|arg| arg == "--galgear-update-complete"),
            ai_available: false,
            settings: preview_settings,
            catalog: visible,
            config_path: store.path.to_string_lossy().into_owned(),
            version: env!("CARGO_PKG_VERSION").into(),
            cg_engines: Vec::new(),
        });
        record_startup_stage("cache", &mut stage);
        let sandbox_warnings = galgear_core::ai_summary::recover_sandboxes();
        for warning in &sandbox_warnings {
            log::warn!("ai_sandbox_recovery_failed {warning:?}");
        }
        cached.warnings.extend(sandbox_warnings);
        record_startup_stage("ai_sandbox_recovery", &mut stage);
        catalog::refresh_availability(&settings, &mut cached);
        let pending_changed = galgear_core::game_setup::mark_new(&mut settings, &cached.games, &Default::default());
        cached.games.retain(|game| !catalog::is_excluded(game, &settings));
        if pending_changed {
            store.save(&settings)?;
            catalog::save(&store.path.with_file_name("catalog.json"), &cached)?;
        }
        let mut summary_disabled = false;
        for (id, edit) in &mut settings.game_edits {
            if !edit.ai_summary {
                continue;
            }
            let game = settings
                .manual_games
                .iter()
                .find(|game| &game.id == id)
                .or_else(|| cached.games.iter().find(|game| &game.id == id))
                .or_else(|| settings.excluded_entries.get(id));
            if let Some(game) = game
                && std::path::Path::new(&game.folder).is_dir()
                && !PathBuf::from(&game.folder)
                    .join(galgear_core::ai_summary::FOLDER)
                    .is_dir()
            {
                edit.ai_summary = false;
                summary_disabled = true;
            }
        }
        if summary_disabled {
            store.save(&settings)?;
        }
        record_startup_stage("paths_and_settings", &mut stage);
        patch_commands::recover(
            &store.path.with_file_name("patches"),
            &settings,
            &mut cached,
        );
        record_startup_stage("patch_recovery", &mut stage);
        let cover_dir = store.path.with_file_name("covers").join("rendered");
        for game in &mut cached.games {
            if game.cover.is_none()
                && let Some(path) = settings.cover_overrides.get(&game.id)
            {
                match galgear_core::scanner::poster_data(std::path::Path::new(path)) {
                    Ok(cover) => game.cover = Some(cover),
                    Err(error) => game.metadata_warning = Some(error),
                }
            }
        }
        match galgear_core::cover_art::index::restore_missing(&cover_dir, &mut cached.games) {
            Ok(count) if count > 0 => log::info!("startup_cover_index_restored count={count}"),
            Ok(_) => {}
            Err(error) => cached.warnings.push(error),
        }
        for game in &mut cached.games {
            if let Err(error) = prepare_cover(game, &cover_dir) {
                cached.warnings.push(error);
            }
            catalog::apply_edits(game, &settings);
            if let Some(record) = play_records.get(&game.id) {
                record.apply(game);
            }
        }
        crate::covers::record_index(&store.path, &cached.games, &[]);
        record_startup_stage("covers", &mut stage);
        library::repair_scan_duplicates(&store.path, &settings, &mut cached)?;
        record_startup_stage("duplicate_repair", &mut stage);
        cached.warnings.extend(save_commands::migrate_known_backups(
            &store.path,
            &settings,
            &cached.games,
        ));
        record_startup_stage("backup_migration", &mut stage);
        let account = accounts::AccountState::load(&store, &settings);
        record_startup_stage("account_cache", &mut stage);
        log::info!("state_loaded games={} warnings={} language={} theme={}", cached.games.len(), cached.warnings.len(), settings.language.code(), settings.theme);
        for warning in &cached.warnings {
            log::warn!("state_warning key={} detail={warning}", warning.key);
        }
        Ok(Self {
            store,
            settings: Mutex::new(settings),
            catalog: Mutex::new(cached),
            playtime: Mutex::new(play_records),
            scan: library::ScanState::default(),
            aliases: Default::default(),
            metadata_search: Default::default(),
            setup_service: Default::default(),
            account,
            source_oauth: Default::default(),
            downloads: downloads::DownloadState::default(),
            patches: patch_commands::PatchState::default(),
            saves: save_commands::SaveState::default(),
            tools: tools::RuntimeState::default(),
            summaries: crate::ai_summary::Jobs::default(),
            skills: crate::skill_package::Access::default(),
            writing: AtomicBool::new(false),
            updates: crate::updater::Updates::default(),
        })
    }
}

fn record_startup_stage(stage: &str, started: &mut std::time::Instant) {
    log::info!(
        "startup_stage stage={stage} elapsed_ms={}",
        started.elapsed().as_millis()
    );
    *started = std::time::Instant::now();
}

pub(crate) fn snapshot(state: &AppState) -> Result<Settings, Message> {
    Ok(state
        .settings
        .lock()
        .map_err(|_| Message::new("error.config_state"))?
        .clone())
}

pub(crate) fn find_game(state: &AppState, id: &str) -> Result<Game, Message> {
    state
        .catalog
        .lock()
        .map_err(|_| Message::new("error.catalog_state"))?
        .games
        .iter()
        .find(|game| game.id == id)
        .cloned()
        .ok_or_else(|| Message::new("error.game_missing"))
}

pub(crate) fn persist_game(state: &AppState, mut game: Game) -> Result<Game, Message> {
    prepare_cover(
        &mut game,
        &state.store.path.with_file_name("covers").join("rendered"),
    )?;
    commit_game(state, game, false)
}

/// 只有明确重置才删除索引，普通资料编辑中的空值不能清除封面。
pub(crate) fn persist_cover_reset(state: &AppState, mut game: Game) -> Result<Game, Message> {
    game.cover = None;
    game.cover_artwork = None;
    commit_game(state, game, true)
}

fn commit_game(state: &AppState, mut game: Game, reset_cover: bool) -> Result<Game, Message> {
    let mut list = state
        .catalog
        .lock()
        .map_err(|_| Message::new("error.catalog_state"))?;
    let Some(entry) = list.games.iter_mut().find(|g| g.id == game.id) else {
        return Err(Message::new("error.game_missing"));
    };
    if !reset_cover && game.cover.is_none() {
        game.cover.clone_from(&entry.cover);
        game.cover_artwork.clone_from(&entry.cover_artwork);
    }
    game.aliases.clone_from(&entry.aliases);
    game.playtime_seconds = entry.playtime_seconds;
    game.last_played = entry.last_played;
    *entry = game.clone();
    catalog::save(&state.store.path.with_file_name("catalog.json"), &list)?;
    if reset_cover {
        crate::covers::record_index(&state.store.path, &[], std::slice::from_ref(&game.id));
    } else if game.cover.is_some() {
        crate::covers::record_index(&state.store.path, std::slice::from_ref(&game), &[]);
    }
    Ok(game)
}

pub(crate) struct WriteGuard<'a>(&'a AppState);
impl Drop for WriteGuard<'_> {
    fn drop(&mut self) {
        self.0.writing.store(false, Ordering::SeqCst);
    }
}
impl AppState {
    pub(crate) fn is_writing(&self) -> bool { self.writing.load(Ordering::SeqCst) }
}
pub(crate) fn begin_write(state: &AppState) -> Result<WriteGuard<'_>, Message> {
    if state.updates.active.load(Ordering::SeqCst) { return Err(Message::new("update.busy")); }
    if state.writing.swap(true, Ordering::SeqCst) {
        return Err(Message::new("backup.busy"));
    }
    if state.updates.active.load(Ordering::SeqCst) {
        state.writing.store(false, Ordering::SeqCst);
        return Err(Message::new("update.busy"));
    }
    Ok(WriteGuard(state))
}

#[cfg(test)]
mod tests {
    use super::{AppState, begin_write};
    use galgear_core::{
        Game, GameEdit, ScanResult, Settings, ai_summary, catalog, config::ConfigStore,
    };
    use galgear_i18n::Message;
    use std::{fs, path::Path};

    fn summary_game(directory: &Path, name: &str) -> Game {
        let folder = directory.join(name);
        fs::create_dir(&folder).unwrap();
        let executable = folder.join("game.exe");
        fs::write(&executable, []).unwrap();
        catalog::manual_game(&executable, name.into()).unwrap()
    }

    #[test]
    fn startup_recovers_missing_cover_until_it_is_explicitly_reset() {
        let temp = tempfile::tempdir().unwrap();
        let data = temp.path().join("config");
        let mut game = summary_game(temp.path(), "cover-recovery");
        let path = data.join("catalog.json");
        let list = ScanResult {
            games: vec![game.clone()],
            ..Default::default()
        };
        catalog::save(&path, &list).unwrap();
        let state = AppState::load(data.clone()).unwrap();
        game.cover = Some("data:image/jpeg;base64,YWJj".into());
        let saved = super::persist_game(&state, game).unwrap();
        drop(state);
        // 模拟目录记录丢失，只有独立索引和原图缓存仍存在。
        catalog::save(&path, &list).unwrap();
        let state = AppState::load(data.clone()).unwrap();
        let recovered = state.catalog.lock().unwrap().games[0].clone();
        assert_eq!(recovered.cover, saved.cover);
        let edited = super::persist_game(&state, list.games[0].clone()).unwrap();
        assert_eq!(edited.cover, saved.cover);
        super::persist_cover_reset(&state, recovered).unwrap();
        drop(state);
        let state = AppState::load(data).unwrap();
        assert!(state.catalog.lock().unwrap().games[0].cover.is_none());
    }

    #[test]
    fn offline_visible_and_hidden_directories_keep_records_across_restart() {
        let directory = tempfile::tempdir().unwrap();
        let data = directory.path().join("config");
        let visible = summary_game(directory.path(), "visible");
        let hidden = summary_game(directory.path(), "hidden");
        let mut settings = Settings::default();
        for game in [&visible, &hidden] { settings.game_edits.entry(game.id.clone()).or_default().setup_confirmed = true; }
        settings.excluded_games.push(hidden.id.clone());
        settings.excluded_entries.insert(hidden.id.clone(), hidden.clone());
        ConfigStore::new(data.join("settings.json")).save(&settings).unwrap();
        catalog::save(&data.join("catalog.json"), &ScanResult { games: vec![visible.clone()], ..Default::default() }).unwrap();
        let records = [visible.id.clone(), hidden.id.clone()].into_iter()
            .map(|id| (id, galgear_core::playtime::Record { playtime_seconds: 60, last_played: Some(1) })).collect();
        galgear_core::playtime::save(&data.join("playtime.json"), &records).unwrap();
        fs::remove_dir_all(&visible.folder).unwrap();
        fs::remove_dir_all(&hidden.folder).unwrap();
        for _ in 0..2 {
            let state = AppState::load(data.clone()).unwrap();
            assert_eq!(state.catalog.lock().unwrap().games[0].id, visible.id);
            assert!(!state.catalog.lock().unwrap().games[0].available);
            assert_eq!(state.settings.lock().unwrap().excluded_entries.len(), 1);
            assert_eq!(state.settings.lock().unwrap().game_edits.len(), 2);
            assert_eq!(state.playtime.lock().unwrap()[&visible.id].playtime_seconds, 60);
        }
    }

    #[test]
    fn startup_restores_independent_play_records_even_if_the_catalog_is_stale() {
        let directory = tempfile::tempdir().unwrap();
        let game = summary_game(directory.path(), "game");
        catalog::save(
            &directory.path().join("catalog.json"),
            &ScanResult {
                games: vec![game.clone()],
                ..Default::default()
            },
        )
        .unwrap();
        let record = galgear_core::playtime::Record {
            playtime_seconds: 5400,
            last_played: Some(1730000000),
        };
        galgear_core::playtime::save(
            &directory.path().join("playtime.json"),
            &std::collections::BTreeMap::from([(game.id, record)]),
        )
        .unwrap();
        let state = AppState::load(directory.path().to_owned()).unwrap();
        assert_eq!(
            galgear_core::playtime::Record::from_game(&state.catalog.lock().unwrap().games[0]),
            record
        );
    }

    #[test]
    fn saving_stale_metadata_keeps_the_latest_play_record() {
        let directory = tempfile::tempdir().unwrap();
        let mut game = summary_game(directory.path(), "game");
        let mut stale = game.clone();
        stale.title = "Edited title".into();
        game.playtime_seconds = 7200;
        game.last_played = Some(1730000000);
        let state = AppState::load(directory.path().to_owned()).unwrap();
        state.catalog.lock().unwrap().games.push(game.clone());
        let updated = super::persist_game(&state, stale).unwrap();
        assert_eq!(
            galgear_core::playtime::Record::from_game(&updated),
            galgear_core::playtime::Record::from_game(&game)
        );
    }

    #[test]
    fn startup_disables_missing_summary_setup_and_persists_other_game_options() {
        let directory = tempfile::tempdir().unwrap();
        let game = summary_game(directory.path(), "game");
        let store = ConfigStore::new(directory.path().join("settings.json"));
        let mut settings = Settings::default();
        settings.game_edits.insert(
            game.id.clone(),
            GameEdit {
                ai_summary: true,
                upscale: true,
                title: Some("Custom title".into()),
                ..Default::default()
            },
        );
        store.save(&settings).unwrap();
        catalog::save(
            &directory.path().join("catalog.json"),
            &ScanResult {
                games: vec![game.clone()],
                ..Default::default()
            },
        )
        .unwrap();
        settings.game_edits.get_mut(&game.id).unwrap().ai_summary = false;
        settings.game_edits.get_mut(&game.id).unwrap().setup_pending = true;

        let state = AppState::load(directory.path().to_owned()).unwrap();

        assert_eq!(*state.settings.lock().unwrap(), settings);
        assert_eq!(store.load().unwrap(), settings);
    }

    #[test]
    fn startup_keeps_existing_summary_directory_and_rechecks_it_on_every_launch() {
        let directory = tempfile::tempdir().unwrap();
        let game = summary_game(directory.path(), "game");
        let setup = Path::new(&game.folder).join(ai_summary::FOLDER);
        fs::create_dir(&setup).unwrap();
        let store = ConfigStore::new(directory.path().join("settings.json"));
        let mut settings = Settings::default();
        settings.manual_games.push(game.clone());
        settings.game_edits.insert(
            game.id.clone(),
            GameEdit {
                ai_summary: true,
                ..Default::default()
            },
        );
        store.save(&settings).unwrap();

        let first = AppState::load(directory.path().to_owned()).unwrap();
        assert!(first.settings.lock().unwrap().game_edits[&game.id].ai_summary);
        drop(first);
        fs::remove_dir(&setup).unwrap();
        let second = AppState::load(directory.path().to_owned()).unwrap();

        assert!(!second.settings.lock().unwrap().game_edits[&game.id].ai_summary);
        assert!(!store.load().unwrap().game_edits[&game.id].ai_summary);
        assert!(!setup.exists());
    }

    #[test]
    fn startup_disables_summary_when_setup_path_is_a_regular_file() {
        let directory = tempfile::tempdir().unwrap();
        let game = summary_game(directory.path(), "game");
        fs::write(Path::new(&game.folder).join(ai_summary::FOLDER), []).unwrap();
        let store = ConfigStore::new(directory.path().join("settings.json"));
        let mut settings = Settings::default();
        settings.manual_games.push(game.clone());
        settings.game_edits.insert(
            game.id.clone(),
            GameEdit {
                ai_summary: true,
                ..Default::default()
            },
        );
        store.save(&settings).unwrap();

        let state = AppState::load(directory.path().to_owned()).unwrap();

        assert!(!state.settings.lock().unwrap().game_edits[&game.id].ai_summary);
    }

    #[test]
    fn startup_checks_manual_and_excluded_games_without_a_catalog() {
        let directory = tempfile::tempdir().unwrap();
        let manual = summary_game(directory.path(), "manual");
        let excluded = summary_game(directory.path(), "excluded");
        let mut settings = Settings::default();
        settings.manual_games.push(manual.clone());
        settings.excluded_games.push(excluded.id.clone());
        settings
            .excluded_entries
            .insert(excluded.id.clone(), excluded.clone());
        for game in [&manual, &excluded] {
            settings.game_edits.insert(
                game.id.clone(),
                GameEdit {
                    ai_summary: true,
                    ..Default::default()
                },
            );
        }
        let store = ConfigStore::new(directory.path().join("settings.json"));
        store.save(&settings).unwrap();

        let state = AppState::load(directory.path().to_owned()).unwrap();

        assert!(
            state
                .settings
                .lock()
                .unwrap()
                .game_edits
                .values()
                .all(|edit| !edit.ai_summary)
        );
        assert!(
            store
                .load()
                .unwrap()
                .game_edits
                .values()
                .all(|edit| !edit.ai_summary)
        );
    }

    #[test]
    fn shared_write_coordination_rejects_overlap_and_releases_after_an_error() {
        let directory = tempfile::tempdir().unwrap();
        let state = AppState::load(directory.path().to_owned()).unwrap();
        let guard = begin_write(&state).unwrap();
        assert!(matches!(begin_write(&state), Err(error) if error.key == "backup.busy"));
        drop(guard);

        let failed = (|| -> Result<(), Message> {
            let _guard = begin_write(&state)?;
            Err(Message::new("error.operation"))
        })();
        assert!(failed.is_err());
        assert!(begin_write(&state).is_ok());
    }
}
