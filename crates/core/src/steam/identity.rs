//! 本地 Steam 配置与安装清单提供的明确 AppID，供 Logo 与存档发现共用。
use std::{collections::BTreeSet, fs, path::Path};

fn small_text(path: &Path) -> Option<String> {
    let file = fs::File::open(path).ok()?;
    if file.metadata().ok()?.len() > 128 * 1024 {
        return None;
    }
    use std::io::Read;
    let mut text = String::new();
    file.take(128 * 1024 + 1).read_to_string(&mut text).ok()?;
    (text.len() <= 128 * 1024).then_some(text)
}

pub(super) fn app_id(text: &str) -> Option<String> {
    let text = text.trim().trim_start_matches('\u{feff}').trim();
    if text.is_empty() || text.len() > 10 || !text.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    text.parse::<u32>()
        .ok()
        .filter(|id| *id > 0)
        .map(|id| id.to_string())
}

pub(crate) fn app_ids(folder: &Path) -> BTreeSet<String> {
    let mut ids = BTreeSet::new();
    for name in ["steam_appid.txt", "steam_settings/steam_appid.txt"] {
        if let Some(id) = small_text(&folder.join(name)).as_deref().and_then(app_id) {
            ids.insert(id);
        }
    }
    for (name, expected_section) in [
        ("steam_settings/configs.app.ini", "app"),
        ("steam_emu.ini", "steam"),
    ] {
        let Some(text) = small_text(&folder.join(name)) else {
            continue;
        };
        let mut section = String::new();
        for line in text.lines().map(str::trim) {
            if let Some(value) = line.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
                section = value.to_ascii_lowercase();
            } else if section == expected_section
                && let Some((name, value)) = line.split_once('=')
                && name.trim().eq_ignore_ascii_case("appid")
                && let Some(id) = app_id(value.split(';').next().unwrap_or("").trim())
            {
                ids.insert(id);
            }
        }
    }
    // A Steam library's manifest binds installdir to AppID even when the game
    // ships no steam_appid.txt. Do not infer identity from a numeric folder alone.
    let Ok(expression) = regex::Regex::new(r#""(appid|installdir)"\s*"([^"\r\n]+)""#) else {
        return ids;
    };
    for common in folder.ancestors().filter(|path| {
        path.file_name()
            .is_some_and(|name| name.eq_ignore_ascii_case("common"))
    }) {
        let Some(steamapps) = common.parent().filter(|path| {
            path.file_name()
                .is_some_and(|name| name.eq_ignore_ascii_case("steamapps"))
        }) else {
            continue;
        };
        for entry in fs::read_dir(steamapps)
            .into_iter()
            .flatten()
            .filter_map(Result::ok)
            .take(1024)
        {
            let filename = entry.file_name();
            let name = filename.to_string_lossy();
            let Some(filename_id) = name
                .strip_prefix("appmanifest_")
                .and_then(|name| name.strip_suffix(".acf"))
                .and_then(app_id)
            else {
                continue;
            };
            let Some(text) = small_text(&entry.path()) else {
                continue;
            };
            let mut manifest_id = None;
            let mut installed = None;
            for fields in expression.captures_iter(&text) {
                match &fields[1] {
                    "appid" => manifest_id = app_id(&fields[2]),
                    "installdir" => installed = Some(fields[2].to_owned()),
                    _ => {}
                }
            }
            if manifest_id.as_ref() == Some(&filename_id)
                && installed.as_ref().is_some_and(|name| {
                    let path = Path::new(name);
                    path.components().count() == 1 && folder.starts_with(common.join(path))
                })
            {
                ids.insert(filename_id);
            }
        }
    }
    ids
}
