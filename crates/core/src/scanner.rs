use crate::catalog::{blocked, identity::InstalledGames};
use crate::config::display_path;
use crate::{Game, ScanResult, Settings};
use base64::Engine;
use galgear_i18n::Message;
use image::ImageReader;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::io::Cursor;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::UNIX_EPOCH;

const MAX_DEPTH: usize = 12;
const MAX_FOLDERS: usize = 30_000;

pub fn scan(settings: &Settings) -> ScanResult {
    scan_with(settings, &AtomicBool::new(false), &mut |_| {})
}

pub fn scan_with(
    settings: &Settings,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(&ScanResult),
) -> ScanResult {
    scan_refresh(settings, &ScanResult::default(), cancel, progress)
}
/// 增量扫描复用已有身份和未变化的文件缓存，手动条目也参与身份匹配。
pub fn scan_incremental(
    settings: &Settings,
    previous: &ScanResult,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(&ScanResult),
) -> ScanResult {
    scan_with_diagnostics(settings, previous, cancel, progress, true, &|_, _, _| {}).0
}

/// 全量重新读取文件与封面，同时沿用已有安装记录的身份及启动项。
pub fn scan_refresh(
    settings: &Settings,
    previous: &ScanResult,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(&ScanResult),
) -> ScanResult {
    scan_with_diagnostics(settings, previous, cancel, progress, false, &|_, _, _| {}).0
}

/// 在全量刷新中同步报告目录和启动程序的判定。回调依次接收库根、相关路径和诊断信息。
/// 路径可能包含个人信息，调用方负责在写入日志前脱敏。
pub fn scan_refresh_with_diagnostics(
    settings: &Settings,
    previous: &ScanResult,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(&ScanResult),
    report: &dyn Fn(&Path, &Path, std::fmt::Arguments<'_>),
) -> ScanResult {
    scan_with_diagnostics(settings, previous, cancel, progress, false, report).0
}

struct ScanCache<'a> {
    report: &'a dyn Fn(&Path, &Path, std::fmt::Arguments<'_>),
    installed: InstalledGames<'a>,
    reuse_files: bool,
}

/// 仅统计实际遍历的目录和文件。计数不写入游戏库缓存。
#[derive(Default)]
pub struct ScanStats {
    pub exe_found: usize,
    pub exe_filtered: usize,
    pub duplicates: usize,
    pub blocked: usize,
    pub cache_hits: usize,
}

/// 全量或增量扫描并同步报告判定，返回本次扫描统计。调用方须脱敏路径。
pub fn scan_with_diagnostics(
    settings: &Settings,
    previous: &ScanResult,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(&ScanResult),
    reuse_files: bool,
    report: &dyn Fn(&Path, &Path, std::fmt::Arguments<'_>),
) -> (ScanResult, ScanStats) {
    let mut stats = ScanStats::default();
    let cache = ScanCache {
        report,
        installed: InstalledGames::new(&previous.games, settings),
        reuse_files,
    };
    // 以每个库的直属目录作为进度单位，避免资源子目录挤占游戏导入进度。
    let root_units: Vec<_> = settings
        .library_folders
        .iter()
        .map(|root| {
            if blocked::contains(settings, Path::new(root)) {
                return 1;
            }
            fs::read_dir(root)
                .map(|entries| {
                    entries
                        .filter_map(Result::ok)
                        .filter(|entry| {
                            entry
                                .file_type()
                                .is_ok_and(|kind| kind.is_dir() && !kind.is_symlink())
                                && skip_folder(&entry.file_name().to_string_lossy()).is_none()
                                && !blocked::contains(settings, &entry.path())
                        })
                        .count()
                        .max(1)
                })
                .unwrap_or(1)
        })
        .collect();
    let mut result = ScanResult {
        units_total: root_units.iter().sum(),
        ..Default::default()
    };
    progress(&result);
    let mut seen = HashSet::new();
    for (root, units) in settings.library_folders.iter().zip(root_units) {
        if cancel.load(Ordering::Relaxed) {
            break;
        }
        let root = Path::new(root);
        let completed_before = result.units_completed;
        report(root, root, format_args!("root units={units}"));
        if blocked::contains(settings, root) {
            stats.blocked += 1;
            report(root, root, format_args!("skip reason=user_blocked"));
            result.units_completed += 1;
            progress(&result);
            continue;
        }
        if !root.is_dir() {
            report(
                root,
                root,
                format_args!("skip reason=missing_or_inaccessible_root"),
            );
            result
                .warnings
                .push(Message::new("warnings.library").arg("path", root.display()));
            result.units_completed += 1;
            progress(&result);
            continue;
        }
        visit(
            root,
            root,
            None,
            0,
            settings,
            &mut seen,
            &mut result,
            cancel,
            progress,
            &cache,
            &mut stats,
        );
        if !cancel.load(Ordering::Relaxed) {
            result.units_completed = completed_before + units;
            progress(&result);
        }
    }
    if !cancel.load(Ordering::Relaxed) {
        result.units_completed = result.units_total;
    }
    progress(&result);
    // Nested executable folders belonging to one game share its identity.
    let mut grouped: BTreeMap<String, Game> = BTreeMap::new();
    for game in result.games.drain(..) {
        match grouped.get(&game.id) {
            Some(previous) if previous.executable.is_some() => {
                stats.duplicates += 1;
                report(
                    Path::new(&game.library),
                    Path::new(&game.folder),
                    format_args!("skip reason=duplicate_id id={}", game.id),
                );
            }
            _ => {
                grouped.insert(game.id.clone(), game);
            }
        }
    }
    // 手动添加和第三方导入的游戏可能不在任何扫描根目录内。仅主动刷新时补读，
    // 没有可用图片则留给合并阶段保留原记录，不把离线目录当成新发现的游戏。
    if !reuse_files {
        for manual in &settings.manual_games {
            if cancel.load(Ordering::Relaxed) {
                break;
            }
            if grouped.contains_key(&manual.id) || crate::catalog::is_excluded(manual, settings) {
                continue;
            }
            let dir = Path::new(&manual.folder);
            if let Some(cover) = read_cover(settings.cover_overrides.get(&manual.id), dir, dir) {
                let mut game = manual.clone();
                game.cover = Some(cover);
                game.cover_artwork = None;
                grouped.insert(game.id.clone(), game);
            }
        }
    }
    result.games = grouped.into_values().collect();
    result
        .games
        .sort_by(|a, b| a.title.to_lowercase().cmp(&b.title.to_lowercase()));
    (result, stats)
}

#[allow(clippy::too_many_arguments)] // A bounded recursive visitor sharing scan state.
fn visit(
    root: &Path,
    dir: &Path,
    unit: Option<&Path>,
    depth: usize,
    settings: &Settings,
    seen: &mut HashSet<(PathBuf, bool)>,
    result: &mut ScanResult,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(&ScanResult),
    cache: &ScanCache<'_>,
    stats: &mut ScanStats,
) {
    if cancel.load(Ordering::Relaxed) {
        return;
    }
    let trace = |path: &Path, message: std::fmt::Arguments<'_>| (cache.report)(root, path, message);
    if depth > MAX_DEPTH || result.folders_scanned >= MAX_FOLDERS {
        if depth > MAX_DEPTH {
            trace(dir, format_args!("skip reason=depth_limit depth={depth}"));
        }
        if result.folders_scanned == MAX_FOLDERS {
            trace(
                dir,
                format_args!("stop reason=folder_limit limit={MAX_FOLDERS}"),
            );
            result.warnings.push(Message::new("warnings.limit"));
            result.folders_scanned += 1;
        }
        return;
    }
    let canonical = match fs::canonicalize(dir) {
        Ok(path) => path,
        Err(e) => {
            trace(
                dir,
                format_args!(
                    "error operation=canonicalize kind={:?} os={:?}",
                    e.kind(),
                    e.raw_os_error()
                ),
            );
            result.warnings.push(
                Message::new("warnings.access")
                    .arg("path", dir.display())
                    .arg("detail", e),
            );
            return;
        }
    };
    // 浅层扫描时，作为一级目录访问过的子库仍需以根目录身份枚举自己的一级目录。
    let shallow_root = !settings.recursive_scan && depth == 0;
    if !seen.insert((canonical, shallow_root)) {
        trace(dir, format_args!("skip reason=already_visited"));
        return;
    }
    result.folders_scanned += 1;
    if result.folders_scanned.is_multiple_of(100) {
        progress(result);
    }
    let reader = match fs::read_dir(dir) {
        Ok(reader) => reader,
        Err(e) => {
            trace(
                dir,
                format_args!(
                    "error operation=read_dir kind={:?} os={:?}",
                    e.kind(),
                    e.raw_os_error()
                ),
            );
            result.warnings.push(
                Message::new("warnings.scan")
                    .arg("path", dir.display())
                    .arg("detail", e),
            );
            return;
        }
    };
    let mut files = Vec::new();
    let mut children = Vec::new();
    for entry in reader {
        let entry = match entry {
            Ok(entry) => entry,
            Err(e) => {
                trace(
                    dir,
                    format_args!(
                        "error operation=read_entry kind={:?} os={:?}",
                        e.kind(),
                        e.raw_os_error()
                    ),
                );
                continue;
            }
        };
        let kind = match entry.file_type() {
            Ok(kind) => kind,
            Err(e) => {
                trace(
                    &entry.path(),
                    format_args!(
                        "error operation=file_type kind={:?} os={:?}",
                        e.kind(),
                        e.raw_os_error()
                    ),
                );
                continue;
            }
        };
        if kind.is_symlink() {
            trace(&entry.path(), format_args!("skip reason=symlink"));
        } else if kind.is_file() {
            files.push(entry.path());
        } else if kind.is_dir() {
            if blocked::contains(settings, &entry.path()) {
                stats.blocked += 1;
                trace(&entry.path(), format_args!("skip reason=user_blocked"));
            } else if let Some(rule) = skip_folder(&entry.file_name().to_string_lossy()) {
                trace(
                    &entry.path(),
                    format_args!("skip reason=folder_rule rule={rule}"),
                );
            } else {
                children.push(entry.path());
            }
        }
    }
    files.sort();
    children.sort();
    let executable = choose_executable(&files, stats, &trace);
    // 根目录可能混放安装包。普通游戏目录仍在发现 EXE 时停止下钻。
    if depth == 0 || (settings.recursive_scan && executable.is_none()) {
        let container =
            depth > 0 && (is_collection(&file_name(dir)) || looks_like_container(&children));
        let previous = result.games.len();
        if executable.is_none() {
            trace(
                dir,
                format_args!(
                    "no_eligible_exe children={} container={container}",
                    children.len()
                ),
            );
        }
        for child in &children {
            if cancel.load(Ordering::Relaxed) {
                break;
            }
            let child_unit = if depth == 0 || container {
                if is_collection(&file_name(child)) {
                    None
                } else {
                    Some(child.as_path())
                }
            } else {
                unit
            };
            visit(
                root,
                child,
                child_unit,
                depth + 1,
                settings,
                seen,
                result,
                cancel,
                progress,
                cache,
                stats,
            );
            if depth == 0 {
                result.units_completed = (result.units_completed + 1).min(result.units_total);
                progress(result);
            }
        }
        if shallow_root {
            return;
        }
        let Some(candidate) = &executable else { return };
        if cancel.load(Ordering::Relaxed) {
            return;
        }
        // 重叠库的子目录可能已由前一个根扫描，不能因此误触发兜底。
        let key = crate::config::path_key(&display_path(root));
        if result.games.len() > previous
            || result
                .games
                .iter()
                .any(|g| Path::new(&crate::config::path_key(&g.folder)).starts_with(&key))
        {
            trace(candidate, format_args!("skip reason=child_game"));
            return;
        }
        trace(candidate, format_args!("root_fallback"));
    }
    if let Some(selected) = &executable {
        let folder = unit.unwrap_or(dir);
        let identity = fs::canonicalize(folder).unwrap_or_else(|_| folder.to_owned());
        let id = format!(
            "{:x}",
            Sha256::digest(crate::config::path_key(&display_path(&identity)).as_bytes())
        );
        let detected_executable = executable.as_deref().map(display_path);
        let existing = cache
            .installed
            .find(&display_path(dir), detected_executable.as_deref());
        let id = existing.map(|game| game.id.clone()).unwrap_or(id);
        let skipped = if depth == 0 { &[][..] } else { &children[..] };
        trace(
            selected,
            format_args!(
                "selected id={id} existing={} children_skipped={}",
                existing.is_some(),
                skipped.len()
            ),
        );
        for child in skipped {
            trace(child, format_args!("skip reason=parent_executable id={id}"));
        }
        let title = crate::catalog::title::from_directory(dir);
        let mut stamp = Sha256::new();
        let override_path = settings.cover_overrides.get(&id).map(PathBuf::from);
        let cover_paths: Vec<_> = [find_cover(dir), find_cover(folder)]
            .into_iter()
            .flatten()
            .collect();
        for path in files
            .iter()
            .chain(override_path.iter())
            .chain(cover_paths.iter())
        {
            stamp.update(path.to_string_lossy().as_bytes());
            if let Ok(meta) = fs::metadata(path) {
                stamp.update(meta.len().to_le_bytes());
                stamp.update(
                    meta.modified()
                        .ok()
                        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                        .map_or(0, |t| t.as_nanos())
                        .to_le_bytes(),
                );
            }
        }
        let scan_stamp = format!("{:x}", stamp.finalize());
        let hit = cache.reuse_files && existing.is_some_and(|game| game.scan_stamp == scan_stamp);
        let decision = match existing {
            None => "miss",
            Some(_) if !cache.reuse_files => "refresh",
            Some(_) if hit => "hit",
            Some(_) => "invalidated",
        };
        let changed = existing.is_some_and(|g| g.executable != detected_executable);
        trace(
            selected,
            format_args!("cache id={id} decision={decision} candidate_changed={changed}"),
        );
        if changed && let Some(path) = existing.and_then(|g| g.executable.as_deref()) {
            trace(
                Path::new(path),
                format_args!("preserved_executable id={id}"),
            );
        }
        if let Some(game) = existing
            && hit
        {
            stats.cache_hits += 1;
            let mut game = game.clone();
            // 文件缓存可复用，尚未关联资料的扫描名称仍按当前命名规则生成。
            if game.metadata.is_none()
                && settings
                    .game_edits
                    .get(&id)
                    .is_none_or(|edit| edit.title.is_none())
            {
                game.title = title;
            }
            result.games.push(game);
            progress(result);
        } else {
            let cover = read_cover(settings.cover_overrides.get(&id), dir, folder);
            result.games.push(Game {
                id,
                title,
                folder: display_path(dir),
                library: display_path(root),
                executable: existing
                    .and_then(|game| game.executable.clone())
                    .or(detected_executable),
                engine: detect_engine(&files, &children),
                play_status: Default::default(),
                cover,
                cover_artwork: None,
                modified: fs::metadata(dir)
                    .ok()
                    .and_then(|m| m.modified().ok())
                    .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                    .map_or(0, |t| t.as_secs()),
                playtime_seconds: 0,
                last_played: None,
                cg_unlock_status: "unsupported".into(),
                auto_unlock: Default::default(),
                aliases: Vec::new(),
                tags: Vec::new(),
                available: true,
                metadata: None,
                scan_stamp,
                metadata_warning: None,
            });
            progress(result);
        }
    }
}

fn looks_like_container(children: &[PathBuf]) -> bool {
    // A publisher/group folder with several independent game directories.
    // Nested installation directories inside one game are not a group.
    children
        .iter()
        .filter(|path| {
            let name = file_name(path).to_lowercase();
            ![
                "iso+",
                "mdf+",
                "mds",
                "パッケージ",
                "光盘",
                "安装",
                "disc",
                "image",
                "data",
                "voice",
                "sound",
                "video",
                "font",
                "movie",
                "www",
                "renpy",
                "gamedata",
                "bg",
            ]
            .iter()
            .any(|word| name.contains(word))
        })
        .take(2)
        .count()
        >= 2
}

fn is_collection(name: &str) -> bool {
    let name = name.to_lowercase();
    ["合集", "collection", "episode", "bundle", "游戏库"]
        .iter()
        .any(|s| name.contains(s))
}

fn skip_folder(name: &str) -> Option<&'static str> {
    let lower = name.to_lowercase();
    if matches!(
        lower.as_str(),
        "savedata"
            | "save"
            | "saves"
            | "runtime"
            | "redist"
            | "_commonredist"
            | "manual"
            | "node_modules"
            | ".git"
            | "image"
    ) {
        return Some("reserved_name");
    }
    if lower.starts_with('.') {
        return Some("dot_prefix");
    }
    ["crack", "patch"].into_iter().find(|s| lower.contains(s))
}

fn choose_executable(
    files: &[PathBuf],
    stats: &mut ScanStats,
    trace: &dyn Fn(&Path, std::fmt::Arguments<'_>),
) -> Option<PathBuf> {
    let mut choices: Vec<_> = files
        .iter()
        .filter(|p| extension(p) == "exe")
        .filter(|p| {
            stats.exe_found += 1;
            if let Some(rule) = tool_executable(p) {
                stats.exe_filtered += 1;
                trace(p, format_args!("skip reason=tool_executable rule={rule}"));
                return false;
            }
            true
        })
        .collect();
    let priority = |p: &Path| {
        let name = file_name(p).to_lowercase();
        // 汉化补丁也可能是唯一的启动入口，有普通候选时再让位。
        if name
            .split(|c: char| !c.is_ascii_alphanumeric())
            .any(|part| part == "patch")
        {
            (4, "patch")
        } else if name == "launcher.exe" {
            (0, "launcher")
        } else if name.contains("chs") || name.contains("_cn") || name.contains("中文") {
            (1, "localized")
        } else if name.contains("new") {
            (2, "new")
        } else {
            (3, "default")
        }
    };
    choices.sort_by_key(|p| priority(p).0);
    let winner = choices.first()?;
    trace(
        winner,
        format_args!(
            "exe_choice priority={} eligible={} tie_break=path",
            priority(winner).1,
            choices.len()
        ),
    );
    for other in choices.iter().skip(1) {
        trace(
            other,
            format_args!("skip reason=lower_priority priority={}", priority(other).1),
        );
    }
    Some((*winner).clone())
}

fn tool_executable(path: &Path) -> Option<&'static str> {
    let name = path.file_stem()?.to_str()?.to_ascii_lowercase();
    // Inno Setup 的卸载器通常为 unins000.exe，避免前缀误伤游戏名。
    if name
        .strip_prefix("unins")
        .is_some_and(|suffix| suffix.len() == 3 && suffix.bytes().all(|b| b.is_ascii_digit()))
    {
        return Some("unins");
    }
    [
        "unins",
        "uninst",
        "uninstall",
        "uninstaller",
        "setup",
        "install",
        "installer",
        "update",
        "updater",
        "config",
        "settings",
        "dxsetup",
        "vcredist_x86",
        "vcredist_x64",
        "vc_redist.x86",
        "vc_redist.x64",
        "unitycrashhandler32",
        "unitycrashhandler64",
        "crashreporter",
    ]
    .into_iter()
    .find(|s| name == *s)
}

fn detect_engine(files: &[PathBuf], children: &[PathBuf]) -> String {
    if files.iter().any(|p| extension(p) == "noa") {
        "Entis GLS"
    } else if files.iter().any(|p| extension(p) == "xp3") {
        "KiriKiri"
    } else if files
        .iter()
        .any(|p| file_name(p).to_lowercase().starts_with("advhd"))
    {
        "AdvHD"
    } else if children
        .iter()
        .any(|p| file_name(p).to_lowercase() == "renpy")
    {
        "Ren’Py"
    } else if children
        .iter()
        .any(|p| file_name(p).to_lowercase() == "www")
    {
        "RPG Maker"
    } else {
        "unknown"
    }
    .into()
}

fn read_cover(selected: Option<&String>, dir: &Path, folder: &Path) -> Option<String> {
    selected
        .and_then(|path| poster_data(Path::new(path)).ok())
        .or_else(|| find_cover(dir).and_then(|p| poster_data(&p).ok()))
        .or_else(|| {
            if folder != dir {
                find_cover(folder).and_then(|p| poster_data(&p).ok())
            } else {
                None
            }
        })
}

fn find_cover(folder: &Path) -> Option<PathBuf> {
    for name in ["cover", "poster", "folder", "front", "封面", "title"] {
        for extension in ["jpg", "png", "jpeg", "webp", "bmp"] {
            for parent in [
                folder.to_owned(),
                folder.join("image"),
                folder.join("images"),
            ] {
                let path = parent.join(format!("{name}.{extension}"));
                if path.is_file() {
                    return Some(path);
                }
                let upper = parent.join(format!("{name}.{}", extension.to_uppercase()));
                if upper.is_file() {
                    return Some(upper);
                }
            }
        }
    }
    None
}

pub fn poster_data(path: &Path) -> Result<String, Message> {
    let length = fs::metadata(path)
        .map_err(|e| Message::detail("error.image", e))?
        .len();
    if length > 32 * 1024 * 1024 {
        return Err(Message::new("error.image_size"));
    }
    let image = ImageReader::open(path)
        .map_err(|e| Message::detail("error.image", e))?
        .with_guessed_format()
        .map_err(|e| Message::detail("error.image", e))?
        .decode()
        .map_err(|e| Message::detail("error.image", e))?;
    let image = image.thumbnail(540, 720);
    let mut output = Cursor::new(Vec::new());
    image
        .write_to(&mut output, image::ImageFormat::Jpeg)
        .map_err(|e| Message::detail("error.image", e))?;
    Ok(format!(
        "data:image/jpeg;base64,{}",
        base64::engine::general_purpose::STANDARD.encode(output.into_inner())
    ))
}

pub fn cache_poster(source: &Path, destination: &Path) -> Result<String, Message> {
    let data = poster_data(source)?;
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(data.trim_start_matches("data:image/jpeg;base64,"))
        .map_err(|e| Message::detail("error.image", e))?;
    let parent = destination
        .parent()
        .ok_or_else(|| Message::new("error.cover_path"))?;
    fs::create_dir_all(parent).map_err(|e| Message::detail("error.image", e))?;
    let mut file =
        tempfile::NamedTempFile::new_in(parent).map_err(|e| Message::detail("error.image", e))?;
    file.write_all(&bytes)
        .map_err(|e| Message::detail("error.image", e))?;
    file.as_file()
        .sync_all()
        .map_err(|e| Message::detail("error.image", e))?;
    file.persist(destination)
        .map_err(|e| Message::detail("error.image", e))?;
    Ok(data)
}

fn file_name(path: &Path) -> String {
    path.file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned()
}

fn extension(path: &Path) -> String {
    path.extension()
        .unwrap_or_default()
        .to_string_lossy()
        .to_lowercase()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(path: &Path) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, []).unwrap();
    }

    #[test]
    fn generic_executables_without_resources_are_imported_for_setup() {
        let temp = tempfile::tempdir().unwrap();
        let executables = [
            "AdvHDDD.exe",
            "game.exe",
            "launcher.exe",
            "SiglusEngine.exe",
        ];
        for name in executables {
            file(&temp.path().join(name).join(name));
        }
        let mut settings = Settings {
            library_folders: vec![display_path(temp.path())],
            ..Default::default()
        };
        let cancel = AtomicBool::new(false);
        let previous = ScanResult::default();
        let full = scan(&settings);
        let incremental = scan_incremental(&settings, &previous, &cancel, &mut |_| {});
        let cached = scan_incremental(&settings, &incremental, &cancel, &mut |_| {});
        for result in [&full, &incremental, &cached] {
            assert_eq!(result.games.len(), executables.len());
            for name in executables {
                let path = display_path(&temp.path().join(name).join(name));
                assert!(result.games.iter().any(|game| {
                    game.title == name && game.executable.as_deref() == Some(path.as_str())
                }));
            }
        }
        crate::game_setup::mark_new(&mut settings, &incremental.games, &Default::default());
        for game in &incremental.games {
            let edit = &settings.game_edits[&game.id];
            assert!(edit.setup_pending && !edit.setup_confirmed);
        }
    }

    #[test]
    fn diagnostics_explain_missing_games_without_changing_selection() {
        let tmp = tempfile::tempdir().unwrap();
        for path in [
            "Game/launcher.exe",
            "Game/story.exe",
            "Game/sub/game.exe",
            "Patch v2/game.exe",
            "Tools/config.exe",
            "Tools/README.txt",
        ] {
            file(&tmp.path().join(path));
        }
        let settings = Settings {
            library_folders: vec![
                display_path(tmp.path()),
                display_path(&tmp.path().join("Game")),
            ],
            ..Default::default()
        };
        let events = std::cell::RefCell::new(Vec::new());
        let result = scan_refresh_with_diagnostics(
            &settings,
            &ScanResult::default(),
            &AtomicBool::new(false),
            &mut |_| {},
            &|root, path, message| {
                events.borrow_mut().push((
                    path.strip_prefix(root).unwrap().to_owned(),
                    message.to_string(),
                ));
            },
        );
        assert_eq!(result.games, scan(&settings).games);
        let events = events.into_inner();
        for (path, reason) in [
            ("Game/launcher.exe", "selected id="),
            (
                "Game/launcher.exe",
                "exe_choice priority=launcher eligible=2",
            ),
            ("Game/story.exe", "reason=lower_priority"),
            ("Game/sub", "reason=parent_executable"),
            ("Patch v2", "reason=folder_rule rule=patch"),
            ("Tools/config.exe", "reason=tool_executable rule=config"),
            ("Tools", "no_eligible_exe"),
            ("", "reason=already_visited"),
        ] {
            assert!(
                events
                    .iter()
                    .any(|(p, message)| p == Path::new(path) && message.contains(reason)),
                "{path} {reason}: {events:?}"
            );
        }
        assert!(!events.iter().any(|(p, _)| p.ends_with("README.txt")));
    }

    #[test]
    fn incremental_diagnostics_distinguish_changed_files_and_cached_launchers() {
        let temp = tempfile::tempdir().unwrap();
        let game = temp.path().join("Game");
        file(&game.join("story.exe"));
        file(&game.join("config.exe"));
        let settings = Settings {
            library_folders: vec![display_path(temp.path())],
            ..Default::default()
        };
        let previous = scan(&settings);
        for changed in [false, true] {
            if changed {
                file(&game.join("launcher.exe"));
            }
            let events = std::cell::RefCell::new(Vec::new());
            let (result, stats) = scan_with_diagnostics(
                &settings,
                &previous,
                &AtomicBool::new(false),
                &mut |_| {},
                true,
                &|_, _, message| events.borrow_mut().push(message.to_string()),
            );
            assert_eq!(result.games[0].executable, previous.games[0].executable);
            assert_eq!(stats.exe_found, if changed { 3 } else { 2 });
            assert_eq!(stats.exe_filtered, 1);
            assert_eq!(stats.cache_hits, usize::from(!changed));
            let events = events.into_inner().join(" ");
            assert!(events.contains(if changed {
                "decision=invalidated"
            } else {
                "decision=hit"
            }));
            assert_eq!(events.contains("preserved_executable"), changed);
        }
    }

    #[test]
    fn chinese_release_notes_in_folder_names_do_not_hide_games() {
        let temp = tempfile::tempdir().unwrap();
        let names = [
            "樱花，萌放 v1.08(已打H补丁)",
            "游戏（已破解）",
            "游戏（解压码1234）",
        ];
        for name in names {
            file(&temp.path().join(name).join("game.exe"));
        }
        let settings = Settings {
            library_folders: vec![display_path(temp.path())],
            ..Default::default()
        };
        let full = scan(&settings);
        let incremental = scan_incremental(&settings, &full, &AtomicBool::new(false), &mut |_| {});
        for result in [&full, &incremental] {
            assert_eq!(result.games.len(), names.len());
            for name in names {
                let executable = display_path(&temp.path().join(name).join("game.exe"));
                assert!(result.games.iter().any(|game| {
                    game.title == name && game.executable.as_deref() == Some(executable.as_str())
                }));
            }
            assert_eq!(result.units_total, names.len());
            assert_eq!(result.units_completed, result.units_total);
        }
    }

    #[test]
    fn resource_free_imports_keep_executable_priority_and_tool_filtering() {
        let temp = tempfile::tempdir().unwrap();
        let cases: &[(&[&str], Option<&str>)] = &[
            (
                &[
                    "MyGame.exe",
                    "story_new.exe",
                    "story_chs.exe",
                    "launcher.exe",
                ],
                Some("launcher.exe"),
            ),
            (
                &["MyGame.exe", "story_new.exe", "story_chs.exe"],
                Some("story_chs.exe"),
            ),
            (&["MyGame.exe", "story_new.exe"], Some("story_new.exe")),
            (&["B.exe", "A.exe", "patch_chs.exe"], Some("A.exe")),
            (
                &["setup.exe", "patch_chs.exe", "config.exe"],
                Some("patch_chs.exe"),
            ),
            (&["Game_Patch.exe"], Some("Game_Patch.exe")),
            (&["CN_PATCH.EXE"], Some("CN_PATCH.EXE")),
            (&["GameProtect.exe"], Some("GameProtect.exe")),
            (&["noa32.exe"], Some("noa32.exe")),
            (&["ericomp.exe"], Some("ericomp.exe")),
            (&["Dispatch_chs.exe", "Game.exe"], Some("Dispatch_chs.exe")),
            (
                &[
                    "Setup.exe",
                    "config.exe",
                    "Unins001.exe",
                    "UnityCrashHandler64.exe",
                    "VC_redist.x64.exe",
                ],
                None,
            ),
        ];
        for (index, (names, expected)) in cases.iter().enumerate() {
            let folder = temp.path().join(format!("Game {index}"));
            for name in *names {
                file(&folder.join(name));
            }
            let settings = Settings {
                library_folders: vec![display_path(&folder)],
                ..Default::default()
            };
            let result = scan(&settings);
            let actual: Vec<_> = result
                .games
                .iter()
                .map(|game| game.executable.clone())
                .collect();
            let expected: Vec<_> = expected
                .iter()
                .map(|name| Some(display_path(&folder.join(name))))
                .collect();
            assert_eq!(actual, expected, "case {index}");
        }
    }

    #[test]
    fn imports_use_executable_directory_name_regardless_of_selected_library_root() {
        let temp = tempfile::tempdir().unwrap();
        let name = "8  援女交際 ～亜梨紗の情事～";
        let title = temp.path().join(name);
        let folder = title.join("game");
        let executable = folder.join("game.exe");
        file(&executable);
        file(&folder.join("data.xp3"));
        for root in [temp.path(), title.as_path(), folder.as_path()] {
            let settings = Settings {
                library_folders: vec![display_path(root)],
                ..Default::default()
            };
            let result = scan(&settings);
            assert_eq!(result.games.len(), 1);
            assert_eq!(result.games[0].title, "game");
            assert_eq!(result.games[0].folder, display_path(&folder));
            assert_eq!(
                result.games[0].executable.as_deref(),
                Some(display_path(&executable).as_str())
            );
        }
        let manual = crate::catalog::manual_game(
            &executable,
            crate::catalog::title::from_directory(executable.parent().unwrap()),
        )
        .unwrap();
        assert_eq!(manual.title, "game");
        assert_eq!(manual.folder, manual.library);
    }

    #[test]
    fn incremental_import_refreshes_directory_names_and_preserves_manual_titles() {
        let temp = tempfile::tempdir().unwrap();
        let folder = temp.path().join("人妻俱乐部/game");
        file(&folder.join("game.exe"));
        file(&folder.join("data.xp3"));
        let mut settings = Settings {
            library_folders: vec![display_path(&folder)],
            ..Default::default()
        };
        let mut previous = scan(&settings);
        previous.games[0].title = "人妻俱乐部".into();
        let cancel = AtomicBool::new(false);
        let result = scan_incremental(&settings, &previous, &cancel, &mut |_| {});
        let result = crate::catalog::merge(result, &previous, &settings);
        assert_eq!(result.games[0].title, "game");
        assert_eq!(result.games[0].id, previous.games[0].id);
        settings.manual_games.push(previous.games[0].clone());
        let result = crate::catalog::merge(ScanResult::default(), &previous, &settings);
        assert_eq!(result.games[0].title, "人妻俱乐部");
        settings
            .game_edits
            .entry(previous.games[0].id.clone())
            .or_default()
            .title = Some("手动标题".into());
        let result = scan_incremental(&settings, &previous, &cancel, &mut |_| {});
        let result = crate::catalog::merge(result, &previous, &settings);
        assert_eq!(result.games[0].title, "手动标题");
    }

    #[test]
    fn large_library_reports_all_folders_and_supports_cancellation() {
        let temp = tempfile::tempdir().unwrap();
        for index in 0..600 {
            let dir = temp.path().join(format!("Game {index:03}"));
            fs::create_dir(&dir).unwrap();
            fs::write(dir.join("game.exe"), b"fixture").unwrap();
            fs::write(dir.join("data.xp3"), b"fixture").unwrap();
        }
        let settings = Settings {
            library_folders: vec![display_path(temp.path())],
            ..Default::default()
        };
        let cancel = AtomicBool::new(false);
        let mut last = 0;
        let result = scan_with(&settings, &cancel, &mut |progress| {
            assert_eq!(progress.units_total, 600);
            assert!(progress.units_completed >= last && progress.units_completed <= 600);
            last = progress.units_completed;
        });
        assert_eq!(result.games.len(), 600);
        assert_eq!(last, 600);
        let partial = scan_with(&settings, &cancel, &mut |progress| {
            if progress.units_completed >= 12 {
                cancel.store(true, Ordering::Relaxed);
            }
        });
        assert_eq!(partial.units_completed, 12);
        assert_eq!(partial.games.len(), 12);
    }

    #[test]
    fn nested_collection_ignores_patch_executables_and_image_only_games() {
        let tmp = tempfile::tempdir().unwrap();
        file(&tmp.path().join("Angel Tear/angeltear.exe"));
        file(&tmp.path().join("Angel Tear/script.noa"));
        file(&tmp.path().join("8Episode/作一/安装目录/AdvHD.exe"));
        file(&tmp.path().join("8Episode/作一/安装目录/data.arc"));
        file(&tmp.path().join("8Episode/作一/光盘/GAME.ISO"));
        file(&tmp.path().join("8Episode/作一/crack/AdvHD.exe"));
        file(&tmp.path().join("8Episode/作二/光盘/DISC.mdf"));
        file(&tmp.path().join("8Episode/作二/patch/setup.exe"));
        let settings = Settings {
            library_folders: vec![display_path(tmp.path())],
            ..Default::default()
        };
        let result = scan(&settings);
        assert_eq!(result.games.len(), 2);
        let first = result.games.iter().find(|g| g.title == "安装目录").unwrap();
        assert_eq!(
            first.executable.as_deref().map(Path::new),
            Some(
                tmp.path()
                    .join("8Episode/作一/安装目录/AdvHD.exe")
                    .as_path()
            )
        );
        assert!(!result.games.iter().any(|g| g.title == "作二"));
    }

    #[test]
    fn shallow_scan_limits_discovery_and_pending_cache_to_direct_children() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        file(&root.join("SetupGame.exe"));
        file(&root.join("Pack/Translation/Game.exe"));
        let mut settings = Settings {
            library_folders: vec![display_path(root)],
            ..Default::default()
        };
        let old = scan(&settings);
        assert_eq!(old.games.len(), 1);
        crate::game_setup::mark_new(&mut settings, &old.games, &Default::default());
        settings.recursive_scan = false;
        let fresh = scan(&settings);
        assert_eq!(fresh.folders_scanned, 2);
        assert!(fresh.games.is_empty());
        assert!(
            crate::catalog::merge(fresh.clone(), &old, &settings)
                .games
                .is_empty()
        );
        let edit = settings.game_edits.get_mut(&old.games[0].id).unwrap();
        edit.setup_confirmed = true;
        edit.setup_pending = false;
        assert_eq!(crate::catalog::merge(fresh, &old, &settings).games.len(), 1);

        file(&root.join("Direct/Game.exe"));
        assert_eq!(
            scan(&settings).games[0].folder,
            display_path(&root.join("Direct"))
        );
        settings
            .library_folders
            .push(display_path(&root.join("Pack")));
        for _ in 0..2 {
            let result = scan(&settings);
            assert_eq!(result.games.len(), 2);
            assert_eq!(result.units_completed, result.units_total);
            settings.library_folders.reverse();
        }
    }

    #[test]
    fn root_exe_is_only_a_fallback_and_cannot_block_the_library() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        file(&root.join("第1步 Voicemeeter8Setup 英文版.exe"));
        file(&root.join("第2步 Voicemeeter 汉化补丁.exe"));
        file(&root.join("Tools/config.exe"));
        let mut settings = Settings {
            library_folders: vec![display_path(root)],
            ..Default::default()
        };
        let old = scan(&settings);
        assert_eq!(old.games.len(), 1);
        let fallback = &old.games[0];
        assert_eq!(fallback.folder, display_path(root));
        crate::game_setup::mark_new(&mut settings, &old.games, &Default::default());
        assert!(blocked::block(&mut settings, fallback).is_err());
        assert!(settings.blocked_scan_folders.is_empty());
        settings.blocked_scan_folders.push(display_path(root));
        file(&root.join("任性highspec 汉化双版本/Game.exe"));
        file(&root.join("任性highspec 汉化双版本/bin/helper.exe"));
        file(&root.join("樱花，萌放/Game.exe"));
        let fresh = scan(&settings);
        assert_eq!(fresh.games.len(), 2);
        assert_eq!(fresh.units_completed, fresh.units_total);
        assert!(
            fresh
                .games
                .iter()
                .all(|g| g.executable.as_deref().unwrap().ends_with("Game.exe"))
        );
        assert_eq!(
            crate::catalog::merge(fresh.clone(), &old, &settings)
                .games
                .len(),
            2
        );
        let edit = settings.game_edits.get_mut(&fallback.id).unwrap();
        edit.setup_confirmed = true;
        edit.setup_pending = false;
        assert_eq!(crate::catalog::merge(fresh, &old, &settings).games.len(), 3);
    }

    #[test]
    fn missing_and_overlapping_libraries_do_not_duplicate_games() {
        let tmp = tempfile::tempdir().unwrap();
        file(&tmp.path().join("中文游戏/game.exe"));
        file(&tmp.path().join("中文游戏/data.xp3"));
        let settings = Settings {
            library_folders: vec![
                display_path(tmp.path()),
                display_path(&tmp.path().join("中文游戏")),
                display_path(&tmp.path().join("missing")),
            ],
            ..Default::default()
        };
        let result = scan(&settings);
        assert_eq!(result.games.len(), 1);
        assert_eq!(result.warnings.len(), 1);
    }

    #[test]
    fn unnamed_publisher_container_keeps_independent_games() {
        let tmp = tempfile::tempdir().unwrap();
        file(&tmp.path().join("发行商/游戏一/game.exe"));
        file(&tmp.path().join("发行商/游戏一/data.xp3"));
        file(&tmp.path().join("发行商/游戏二/game.exe"));
        file(&tmp.path().join("发行商/游戏二/data.xp3"));
        let settings = Settings {
            library_folders: vec![display_path(tmp.path())],
            ..Default::default()
        };
        let result = scan(&settings);
        assert_eq!(result.games.len(), 2);
        assert!(result.games.iter().any(|game| game.title == "游戏一"));
        assert!(result.games.iter().any(|game| game.title == "游戏二"));
    }

    #[test]
    fn cached_cover_survives_the_source_being_moved() {
        let tmp = tempfile::tempdir().unwrap();
        let source = tmp.path().join("original.png");
        let cache = tmp.path().join("covers/game.jpg");
        image::RgbImage::from_pixel(24, 32, image::Rgb([220, 100, 160]))
            .save(&source)
            .unwrap();
        let original = cache_poster(&source, &cache).unwrap();
        fs::rename(&source, tmp.path().join("moved.png")).unwrap();
        assert!(cache.is_file());
        assert!(original.starts_with("data:image/jpeg;base64,"));
        assert!(poster_data(&cache).is_ok());
    }
}
