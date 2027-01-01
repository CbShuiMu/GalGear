//! 独立保存游戏 ID 和原图内容哈希。桌面端在目录写锁内按提交顺序更新。
use super::{atomic_write, image_path, source_key, url, valid_key};
use crate::Game;
use galgear_i18n::Message;
use sha2::{Digest, Sha256};
use std::{collections::BTreeMap, fs, io, path::Path};

type Entries = BTreeMap<String, String>;

fn load(cache: &Path) -> Result<Entries, Message> {
    match fs::read(cache.join("cover-index.json")) {
        Ok(bytes) => serde_json::from_slice(&bytes).map_err(|e| Message::detail("error.cache", e)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Entries::new()),
        Err(e) => Err(Message::detail("error.cache", e)),
    }
}

/// 增量记录本地原图，部分扫描和离线条目不清空历史关联。仅显式删除的 ID 会被移除。
pub fn update<'a>(
    cache: &Path,
    games: &[Game],
    forgotten: impl IntoIterator<Item = &'a String>,
) -> Result<(), Message> {
    let mut entries = load(cache)?;
    let mut changed = false;
    for game in games {
        if let Some(key) = source_key(game)
            && entries.get(&game.id).map(String::as_str) != Some(key)
        {
            entries.insert(game.id.clone(), key.to_owned());
            changed = true;
        }
    }
    for id in forgotten {
        changed |= entries.remove(id).is_some();
    }
    if changed {
        let bytes = serde_json::to_vec(&entries).map_err(|e| Message::detail("error.cache", e))?;
        atomic_write(&cache.join("cover-index.json"), &bytes)
            .map_err(|e| Message::detail("error.cache", e))?;
    }
    Ok(())
}

/// 只补回缺失的封面，拒绝无效哈希和内容不匹配的文件。返回恢复数量。
pub fn restore_missing<'a>(
    cache: &Path,
    games: impl IntoIterator<Item = &'a mut Game>,
) -> Result<usize, Message> {
    let mut missing = games.into_iter().filter(|g| g.cover.is_none()).peekable();
    if missing.peek().is_none() {
        return Ok(0);
    }
    let entries = load(cache)?;
    let mut restored = 0;
    for game in missing {
        if let Some(key) = entries.get(&game.id).filter(|key| valid_key(key))
            && cache_matches(&image_path(cache, key), key)
        {
            game.cover = Some(url(key));
            game.cover_artwork = None;
            restored += 1;
        }
    }
    Ok(restored)
}

/// 流式校验渲染缓存是否仍与文件名中的 SHA-256 一致。
pub fn cache_matches(path: &Path, key: &str) -> bool {
    let Ok(mut file) = fs::File::open(path) else {
        return false;
    };
    let mut digest = Sha256::new();
    io::copy(&mut file, &mut digest).is_ok() && format!("{:x}", digest.finalize()) == key
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Settings, catalog, cover_art, scanner};

    #[test]
    fn lost_sources_survive_both_scans_and_catalog_rebuild() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("games");
        let cache = temp.path().join("rendered");
        let sources = temp.path().join("sources");
        fs::create_dir(&sources).unwrap();
        for name in ["First", "Second", "Third"] {
            let dir = root.join(name);
            fs::create_dir_all(&dir).unwrap();
            fs::write(dir.join("game.exe"), b"fixture").unwrap();
            fs::write(dir.join("data.xp3"), b"fixture").unwrap();
        }
        let mut settings = Settings {
            library_folders: vec![root.display().to_string()],
            ..Default::default()
        };
        for g in scanner::scan(&settings).games {
            let file = sources.join(format!("{}.png", g.id));
            image::RgbImage::new(8, 8).save(&file).unwrap();
            settings
                .cover_overrides
                .insert(g.id, file.display().to_string());
        }
        let mut previous = scanner::scan(&settings);
        assert_eq!(previous.games.len(), 3);
        for (i, game) in previous.games.iter_mut().enumerate() {
            assert!(game.cover.is_some());
            let img = image::RgbImage::from_pixel(8, 8, image::Rgb([i as u8 * 80, 0, 0]));
            let key = cover_art::publish(&cache, &img.into()).unwrap();
            game.cover = Some(url(&key));
        }
        update(&cache, &previous.games, &[]).unwrap();
        fs::rename(&sources, temp.path().join("offline")).unwrap();
        let path = temp.path().join("catalog.json");
        for full in [false, true] {
            let fresh = if full {
                scanner::scan_refresh(&settings, &previous, &Default::default(), &mut |_| {})
            } else {
                scanner::scan_incremental(&settings, &previous, &Default::default(), &mut |_| {})
            };
            assert!(fresh.games.iter().all(|game| game.cover.is_none()));
            let merged = catalog::merge(fresh, &previous, &settings);
            catalog::save(&path, &merged).unwrap();
            let saved = catalog::load(&path).unwrap();
            assert_eq!(saved.games.len(), 3);
            assert_eq!(saved.warnings.len(), 1);
            assert_eq!(saved.warnings[0].key, "warnings.cover_retained");
            assert_eq!(saved.warnings[0].args["count"], "3");
            for (saved, old) in saved.games.iter().zip(&previous.games) {
                assert_eq!(saved.cover, old.cover);
            }
        }
        fs::remove_file(path).unwrap();
        let mut rebuilt = scanner::scan(&settings);
        assert_eq!(restore_missing(&cache, &mut rebuilt.games).unwrap(), 3);
        for (game, old) in rebuilt.games.iter().zip(&previous.games) {
            assert_eq!(game.cover, old.cover);
        }
    }

    #[test]
    fn partial_snapshots_preserve_links_but_reset_corruption_and_new_choices_block_restore() {
        let temp = tempfile::tempdir().unwrap();
        let cache = temp.path();
        let mut game = catalog::manual_game(&cache.join("game.exe"), "Game".into()).unwrap();
        let key = cover_art::publish(cache, &image::DynamicImage::new_rgb8(4, 4)).unwrap();
        game.cover = Some(url(&key));
        update(cache, std::slice::from_ref(&game), &[]).unwrap();
        game.cover = Some("new".into());
        assert_eq!(restore_missing(cache, [&mut game]).unwrap(), 0);
        assert_eq!(game.cover.as_deref(), Some("new"));
        game.cover = None;
        update(cache, std::slice::from_ref(&game), &[]).unwrap();
        assert_eq!(restore_missing(cache, [&mut game]).unwrap(), 1);
        update(cache, &[], std::slice::from_ref(&game.id)).unwrap();
        let original = game.cover.take();
        assert_eq!(restore_missing(cache, [&mut game]).unwrap(), 0);
        game.cover = original;
        update(cache, std::slice::from_ref(&game), &[]).unwrap();
        game.cover = None;
        fs::write(image_path(cache, &key), b"corrupt").unwrap();
        assert_eq!(restore_missing(cache, [&mut game]).unwrap(), 0);
        fs::write(cache.join("cover-index.json"), b"{").unwrap();
        assert!(restore_missing(cache, [&mut game]).is_err());
        assert!(update(cache, &[], &[]).is_err());
        assert_eq!(fs::read(cache.join("cover-index.json")).unwrap(), b"{");
    }
}
