//! 对照扫描前、磁盘候选和实际合并结果。只保存诊断所需字段，不复制封面或资料。
use galgear_core::{Game, ScanResult, Settings, scanner::ScanStats};
use std::{
    collections::{BTreeMap, HashSet},
    time::Instant,
};

pub(super) fn stage(scan: usize, name: &str, start: Instant) {
    log::info!(
        "scan_stage scan={scan} stage={name} elapsed_ms={}",
        start.elapsed().as_millis()
    );
}

#[derive(Default)]
struct Entry {
    previous: Option<bool>,
    pending: bool,
    confirmed: bool,
    candidate: bool,
    status: Option<&'static str>,
    available: Option<bool>,
    folder: Option<String>,
    configured_exe: bool,
}

pub(super) struct Audit {
    entries: BTreeMap<String, Entry>,
    manual: HashSet<String>,
    libraries: usize,
    folders: usize,
}

impl Audit {
    pub(super) fn new(fresh: &ScanResult, old: &ScanResult, settings: &Settings) -> Self {
        let mut entries = BTreeMap::new();
        for game in &old.games {
            let edit = settings.game_edits.get(&game.id);
            entries.insert(
                game.id.clone(),
                Entry {
                    previous: Some(game.available),
                    folder: Some(game.folder.clone()),
                    pending: edit.is_some_and(|e| e.setup_pending),
                    confirmed: edit.is_some_and(|e| e.setup_confirmed),
                    ..Entry::default()
                },
            );
        }
        for game in &fresh.games {
            entries.entry(game.id.clone()).or_default().candidate = true;
        }
        Self {
            entries,
            manual: settings.manual_games.iter().map(|g| g.id.clone()).collect(),
            libraries: settings.library_folders.len(),
            folders: fresh.folders_scanned,
        }
    }

    pub(super) fn record(&mut self, game: &Game, status: &'static str, settings: &Settings) {
        let entry = self.entries.entry(game.id.clone()).or_default();
        entry.status = Some(status);
        if status == "superseded_root" {
            return;
        }
        entry.available = Some(status != "missing_pending_folder" && game.available);
        entry.configured_exe = settings
            .game_edits
            .get(&game.id)
            .is_some_and(|e| e.executable.is_some());
        if entry.folder.is_none() && (!game.available || !entry.candidate) {
            entry.folder = Some(game.folder.clone());
        }
    }

    pub(super) fn finish(self, scan: usize, stats: ScanStats) {
        self.report(scan, stats, |message| log::info!("{message}"));
    }

    fn report(self, scan: usize, stats: ScanStats, mut emit: impl FnMut(std::fmt::Arguments<'_>)) {
        let (
            mut pending,
            mut confirmed,
            mut excluded,
            mut retained,
            mut unavailable,
            mut missing,
            mut new,
            mut existing,
        ) = (0, 0, 0, 0, 0, 0, 0, 0);
        for (id, e) in self.entries {
            let manual = self.manual.contains(&id);
            let status = e.status.unwrap_or(if e.candidate {
                "removed_during_scan"
            } else {
                "not_retained"
            });
            let source = if manual {
                "manual"
            } else if e.candidate {
                "scan"
            } else if e.previous.is_some() {
                "cache"
            } else {
                "excluded_entry"
            };
            let kept = matches!(status, "pending" | "confirmed");
            if e.candidate {
                if e.previous.is_some() || manual {
                    existing += 1;
                } else {
                    new += 1;
                }
            }
            match status {
                "pending" => pending += 1,
                "confirmed" => confirmed += 1,
                "excluded" => excluded += 1,
                _ => {}
            }
            if kept && !e.candidate {
                retained += 1;
            }
            if kept && e.available == Some(false) {
                unavailable += 1;
            }
            if (!e.candidate || e.available == Some(false))
                && let Some(folder) = &e.folder
            {
                emit(format_args!(
                    "scan_detail scan={scan} catalog_folder id={id} path={folder}"
                ));
            }
            let directory = match e.folder.filter(|_| e.available == Some(false)) {
                None => "unchecked",
                Some(folder) => match std::fs::metadata(folder) {
                    Ok(m) if m.is_dir() => "present",
                    Ok(_) => "not_directory",
                    Err(err) if err.kind() == std::io::ErrorKind::NotFound => "missing",
                    Err(_) => "inaccessible",
                },
            };
            if kept && directory == "missing" {
                missing += 1;
            }
            let previous = if e.previous.is_none() {
                "absent"
            } else if e.pending {
                "pending"
            } else if e.confirmed {
                "confirmed"
            } else {
                "unconfirmed"
            };
            let reason = match (kept, e.candidate, manual) {
                (false, _, _) => status,
                (_, _, true) => "manual_entry",
                (_, true, _) => "detected",
                _ => "missing_from_scan",
            };
            let flag = |v| match v {
                Some(true) => "true",
                Some(false) => "false",
                None => "unknown",
            };
            emit(format_args!(
                "scan_result scan={scan} id={id} status={status} source={source} candidate={} previous_status={previous} reason={reason} previous_available={} available={} directory={directory} configured_exe={} retained={}",
                e.candidate,
                flag(e.previous),
                flag(e.available),
                e.configured_exe,
                kept && !e.candidate
            ));
        }
        emit(format_args!(
            "scan_summary scan={scan} libraries={} folders_scanned={} exe_found={} exe_filtered={} duplicates={} blocked_folders={} cache_hits={} detected={} new={new} existing={existing} retained={retained} unavailable={unavailable} missing={missing} excluded={excluded} pending={pending} confirmed={confirmed} catalog={}",
            self.libraries,
            self.folders,
            stats.exe_found,
            stats.exe_filtered,
            stats.duplicates,
            stats.blocked,
            stats.cache_hits,
            new + existing,
            pending + confirmed
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use galgear_core::{catalog, config::display_path, game_setup, scanner};

    #[test]
    fn deleted_pending_game_is_dropped_but_confirmed_game_is_retained() {
        for confirmed in [false, true] {
            check_deleted_game(confirmed);
        }
    }

    fn check_deleted_game(confirmed: bool) {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path().join("Game");
        std::fs::create_dir(&dir).unwrap();
        std::fs::write(dir.join("game.exe"), []).unwrap();
        let mut settings = Settings {
            library_folders: vec![display_path(temp.path())],
            ..Settings::default()
        };
        let old = scanner::scan(&settings);
        game_setup::mark_new(&mut settings, &old.games, &Default::default());
        if confirmed {
            let edit = settings.game_edits.get_mut(&old.games[0].id).unwrap();
            edit.setup_confirmed = true;
            edit.setup_pending = false;
        }
        std::fs::remove_file(dir.join("game.exe")).unwrap();
        std::fs::remove_dir(&dir).unwrap();
        let fresh = scanner::scan(&settings);
        let mut audit = Audit::new(&fresh, &old, &settings);
        let merged = catalog::merge_with_diagnostics(fresh, &old, &settings, |game, status| {
            audit.record(game, status, &settings)
        });
        assert_eq!(merged.games.len(), usize::from(confirmed));
        let mut lines = Vec::new();
        audit.report(7, ScanStats::default(), |message| {
            lines.push(message.to_string())
        });
        let text = lines.join(" ");
        assert!(text.contains("previous_available=true available=false directory=missing"));
        let expected = if confirmed {
            [
                "status=confirmed source=cache",
                "reason=missing_from_scan",
                "detected=0 new=0 existing=0 retained=1 unavailable=1 missing=1",
                "pending=0 confirmed=1 catalog=1",
            ]
        } else {
            [
                "status=missing_pending_folder source=cache",
                "previous_status=pending",
                "detected=0 new=0 existing=0 retained=0 unavailable=0 missing=0",
                "pending=0 confirmed=0 catalog=0",
            ]
        };
        for expected in expected {
            assert!(text.contains(expected), "{expected}: {text}");
        }
    }
}
