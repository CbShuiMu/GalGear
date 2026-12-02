//! Steam 作品识别与 library_logo。只接受明确 AppID 或完整名称匹配，避免把续作 Logo 用到原作。
//! SteamDB 没有公开 API；通过 SteamCMD 的 app_info 镜像读取同一份 library_assets_full。
pub(crate) mod identity;

use crate::{Game, providers};
use galgear_i18n::{Language, Message};
use reqwest::{Url, blocking::Client};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeSet,
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

/// Steam library_logo 中一个语言和分辨率的透明图片候选。
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Logo {
    pub language: String,
    pub image_url: String,
    pub high_resolution: bool,
}

#[derive(Serialize, Deserialize)]
struct CachedLogos {
    checked: u64,
    options: Vec<Logo>,
}

fn network(error: impl ToString) -> Message {
    Message::detail("error.network", error)
}

fn read_json(client: &Client, url: &str, query: &[(&str, &str)]) -> Result<Value, Message> {
    let response = client
        .get(url)
        .query(query)
        .timeout(Duration::from_secs(12))
        .send()
        .map_err(network)?;
    if response.status() == reqwest::StatusCode::NOT_FOUND {
        return Ok(Value::Null);
    }
    let mut bytes = Vec::new();
    response
        .error_for_status()
        .map_err(network)?
        .take(4 * 1024 * 1024 + 1)
        .read_to_end(&mut bytes)
        .map_err(network)?;
    if bytes.len() > 4 * 1024 * 1024 {
        return Err(network("Steam response exceeds 4 MiB"));
    }
    serde_json::from_slice(&bytes).map_err(network)
}

fn linked_app_id(value: &str) -> Option<String> {
    let url = Url::parse(value).ok()?;
    if url.scheme() != "https"
        || !matches!(
            url.host_str()?,
            "store.steampowered.com" | "steamcommunity.com" | "steamdb.info"
        )
    {
        return None;
    }
    let mut parts = url.path_segments()?;
    if parts.next()? != "app" {
        return None;
    }
    identity::app_id(parts.next()?)
}

fn normalized_name(value: &str) -> String {
    value
        .chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

fn matched_app(value: &Value, names: &[&str]) -> Result<Option<String>, Message> {
    let ids: BTreeSet<_> = value["items"]
        .as_array()
        .ok_or_else(|| network("Invalid Steam search response"))?
        .iter()
        .filter_map(|item| {
            let name = normalized_name(item["name"].as_str()?);
            if name.is_empty()
                || !names
                    .iter()
                    .any(|candidate| normalized_name(candidate) == name)
            {
                return None;
            }
            let id = item["id"].as_u64()?;
            (id > 0 && id <= u32::MAX.into()).then(|| id.to_string())
        })
        .collect();
    Ok((ids.len() == 1).then(|| ids.into_iter().next()).flatten())
}

fn identify(
    client: &Client,
    game: &Game,
    local: BTreeSet<String>,
    language: Language,
) -> Result<Option<String>, Message> {
    let mut ids = local;
    if let Some(metadata) = &game.metadata {
        ids.extend(linked_app_id(&metadata.url));
        ids.extend(
            metadata
                .links
                .iter()
                .filter_map(|link| linked_app_id(&link.url)),
        );
    }
    if ids.len() == 1 {
        return Ok(ids.into_iter().next());
    }
    if !ids.is_empty() {
        return Ok(None);
    }
    let mut names = vec![game.title.as_str()];
    if let Some(metadata) = &game.metadata {
        names.push(&metadata.title);
    }
    names.extend(game.aliases.iter().map(String::as_str));
    let mut searched = BTreeSet::new();
    for name in names
        .iter()
        .copied()
        .filter(|name| !name.trim().is_empty())
        .take(6)
    {
        if !searched.insert(normalized_name(name)) {
            continue;
        }
        let locale = match language {
            Language::Chinese => "schinese",
            Language::Japanese => "japanese",
            Language::English => "english",
        };
        let value = read_json(
            client,
            "https://store.steampowered.com/api/storesearch/",
            &[("term", name), ("l", locale), ("cc", "US")],
        )?;
        if let Some(id) = matched_app(&value, &names)? {
            return Ok(Some(id));
        }
    }
    Ok(None)
}

fn asset_url(app_id: &str, path: &str) -> Option<String> {
    if path.is_empty()
        || path
            .split('/')
            .any(|part| part.is_empty() || part == "." || part == "..")
        || !path
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"/_-.".contains(&c))
        || !path.ends_with(".png")
    {
        return None;
    }
    Some(format!(
        "https://shared.steamstatic.com/store_item_assets/steam/apps/{app_id}/{path}"
    ))
}

fn parse_logos(common: &Value, app_id: &str) -> Vec<Logo> {
    let mut options = Vec::new();
    let mut seen = BTreeSet::new();
    for assets in ["library_assets_full", "library_assets"] {
        for (kind, high_resolution) in [("image2x", true), ("image", false)] {
            if let Some(images) = common[assets]["library_logo"][kind].as_object() {
                for (language, path) in images {
                    if let Some(image_url) = path.as_str().and_then(|path| asset_url(app_id, path))
                        && seen.insert(image_url.clone())
                    {
                        options.push(Logo {
                            language: language.clone(),
                            image_url,
                            high_resolution,
                        });
                    }
                }
            }
        }
    }
    options
}

/// 按界面语言选择默认 Logo，同语言优先 image2x，其次日文、英文与其他语言。
pub fn preferred_logo(options: &[Logo], language: Language) -> Option<&Logo> {
    let languages = match language {
        Language::Chinese => ["schinese", "tchinese", "japanese", "english"],
        Language::Japanese => ["japanese", "english", "schinese", "tchinese"],
        Language::English => ["english", "japanese", "schinese", "tchinese"],
    };
    options.iter().min_by_key(|logo| {
        (
            languages
                .iter()
                .position(|lang| *lang == logo.language)
                .unwrap_or(languages.len()),
            !logo.high_resolution,
        )
    })
}

fn atomic_write(path: &Path, bytes: &[u8]) -> Result<(), Message> {
    let parent = path
        .parent()
        .ok_or_else(|| Message::new("error.config_path"))?;
    fs::create_dir_all(parent).map_err(|e| Message::detail("error.cache", e))?;
    let mut temporary =
        tempfile::NamedTempFile::new_in(parent).map_err(|e| Message::detail("error.cache", e))?;
    temporary
        .write_all(bytes)
        .map_err(|e| Message::detail("error.cache", e))?;
    temporary
        .as_file()
        .sync_all()
        .map_err(|e| Message::detail("error.cache", e))?;
    temporary
        .persist(path)
        .map_err(|e| Message::detail("error.cache", e))?;
    Ok(())
}

/// 后台读取 Steam Logo 候选；成功结果缓存一周，未匹配缓存一天。网络失败不记为空结果。
/// force 用于用户显式刷新；缓存按作品身份隔离，重新匹配后不会沿用旧作品候选。
pub fn logo_options(
    game: &Game,
    cache: &Path,
    language: Language,
    force: bool,
) -> Result<Vec<Logo>, Message> {
    let local = identity::app_ids(Path::new(&game.folder));
    let identity =
        serde_json::to_vec(&(&game.title, &game.aliases, &game.metadata, &local, language))
            .map_err(network)?;
    let key = format!("{:x}", Sha256::digest(identity));
    let path = cache.join(format!("{key}.json"));
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    // 这是可重建的网络缓存；损坏或过期时重新查询，不影响用户配置。
    if !force
        && let Ok(bytes) = fs::read(&path)
        && let Ok(cached) = serde_json::from_slice::<CachedLogos>(&bytes)
        && now.saturating_sub(cached.checked)
            < if cached.options.is_empty() {
                86400
            } else {
                7 * 86400
            }
    {
        return Ok(cached.options);
    }
    let client = providers::client()?;
    let options = if let Some(id) = identify(&client, game, local, language)? {
        let value = read_json(
            &client,
            &format!("https://api.steamcmd.net/v1/info/{id}"),
            &[],
        )?;
        if !value.is_null() && value["status"] != "success" {
            return Err(network("Steam app_info request failed"));
        }
        if !value.is_null() && !value["data"][&id].is_object() {
            return Err(network("Invalid Steam app_info response"));
        }
        parse_logos(&value["data"][&id]["common"], &id)
    } else {
        Vec::new()
    };
    atomic_write(
        &path,
        &serde_json::to_vec(&CachedLogos {
            checked: now,
            options: options.clone(),
        })
        .map_err(network)?,
    )?;
    Ok(options)
}

/// 缓存原始透明 PNG，不缩放。只允许 Steam 图片主机，限制下载量和解码尺寸。
pub fn cache_logo(logo: &Logo, cache: &Path) -> Result<String, Message> {
    let url = Url::parse(&logo.image_url).map_err(network)?;
    if url.scheme() != "https"
        || url.host_str() != Some("shared.steamstatic.com")
        || url.port().is_some()
        || !url.username().is_empty()
        || url.password().is_some()
        || !url.path().starts_with("/store_item_assets/steam/apps/")
    {
        return Err(Message::new("error.site_url"));
    }
    let key = format!("{:x}", Sha256::digest(logo.image_url.as_bytes()));
    let path = cache.join(format!("{key}.png"));
    if path.is_file() {
        return Ok(format!("http://galgear-logo.localhost/{key}"));
    }
    let client = Client::builder()
        .user_agent("GalGear")
        .timeout(Duration::from_secs(20))
        .connect_timeout(Duration::from_secs(8))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(network)?;
    let response = client
        .get(url)
        .send()
        .map_err(network)?
        .error_for_status()
        .map_err(network)?;
    let mut bytes = Vec::new();
    response
        .take(16 * 1024 * 1024 + 1)
        .read_to_end(&mut bytes)
        .map_err(network)?;
    if bytes.len() > 16 * 1024 * 1024 {
        return Err(Message::new("error.image"));
    }
    validate_png(&bytes)?;
    atomic_write(&path, &bytes)?;
    Ok(format!("http://galgear-logo.localhost/{key}"))
}

/// 已下载的 Logo 可直接用于离线预览；缺失时由展示端使用 Steam CDN 地址。
pub fn cached_logo_url(logo: &Logo, cache: &Path) -> Option<String> {
    let key = format!("{:x}", Sha256::digest(logo.image_url.as_bytes()));
    cache
        .join(format!("{key}.png"))
        .is_file()
        .then(|| format!("http://galgear-logo.localhost/{key}"))
}

fn validate_png(bytes: &[u8]) -> Result<(), Message> {
    let mut reader =
        image::ImageReader::with_format(std::io::Cursor::new(bytes), image::ImageFormat::Png);
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(8192);
    limits.max_image_height = Some(8192);
    limits.max_alloc = Some(128 * 1024 * 1024);
    reader.limits(limits);
    reader
        .decode()
        .map_err(|e| Message::detail("error.image", e))?;
    Ok(())
}

/// 将自定义协议中的内容键解析为缓存路径；拒绝路径穿越或额外扩展名。
pub fn logo_cache_path(cache: &Path, key: &str) -> Option<PathBuf> {
    (key.len() == 64 && key.bytes().all(|byte| byte.is_ascii_hexdigit()))
        .then(|| cache.join(format!("{key}.png")))
}

#[cfg(test)]
mod tests;
