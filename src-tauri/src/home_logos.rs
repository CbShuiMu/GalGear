//! 首页 Logo 的后台查询与显式选择；与封面及资料关联分别保存。
use crate::{
    preferences,
    state::{AppState, find_game, snapshot},
};
use galgear_core::{
    Game,
    steam::{self, Logo},
};
use galgear_i18n::Message;
use serde::Serialize;
use tauri::Manager;

#[derive(Serialize)]
pub(crate) struct Logos {
    options: Vec<LogoOption>,
    selected: Option<String>,
    image_url: Option<String>,
}

#[derive(Serialize)]
struct LogoOption {
    #[serde(flatten)]
    logo: Logo,
    preview_url: String,
}

fn displayed_logos(
    options: Vec<Logo>,
    selected: Option<String>,
    image_url: Option<String>,
    cache: &std::path::Path,
) -> Logos {
    let options = options
        .into_iter()
        .map(|logo| {
            let preview_url =
                steam::cached_logo_url(&logo, cache).unwrap_or_else(|| logo.image_url.clone());
            LogoOption { logo, preview_url }
        })
        .collect();
    Logos {
        options,
        selected,
        image_url,
    }
}

fn same_work(left: &Game, right: &Game) -> bool {
    left.folder == right.folder
        && left.title == right.title
        && left.aliases == right.aliases
        && left.metadata == right.metadata
}

fn ensure_current(state: &AppState, game: &Game) -> Result<(), Message> {
    if same_work(&find_game(state, &game.id)?, game) {
        Ok(())
    } else {
        Err(Message::new("logo.changed"))
    }
}

fn load(state: &AppState, id: &str, force: bool) -> Result<Logos, Message> {
    let game = find_game(state, id)?;
    let settings = snapshot(state)?;
    let cache = state.store.path.with_file_name("logos");
    let options = steam::logo_options(&game, &cache, settings.language, force)?;
    let preferred = settings
        .home_logo_overrides
        .get(id)
        .and_then(|url| options.iter().find(|logo| &logo.image_url == url))
        .or_else(|| steam::preferred_logo(&options, settings.language));
    let mut selected = None;
    let mut image_url = None;
    if let Some(preferred) = preferred {
        // 某些作品声明了不可用的 2x 图；优先降到同语言普通图，再尝试其余候选。
        let mut fallbacks: Vec<_> = options
            .iter()
            .filter(|logo| logo.image_url != preferred.image_url)
            .collect();
        fallbacks.sort_by_key(|logo| (logo.language != preferred.language, !logo.high_resolution));
        let mut last_error = None;
        for logo in std::iter::once(preferred).chain(fallbacks) {
            match steam::cache_logo(logo, &cache) {
                Ok(url) => {
                    selected = Some(logo.image_url.clone());
                    image_url = Some(url);
                    break;
                }
                Err(error) => last_error = Some(error),
            }
        }
        if image_url.is_none()
            && let Some(error) = last_error
        {
            return Err(error);
        }
    }
    ensure_current(state, &game)?;
    Ok(displayed_logos(options, selected, image_url, &cache))
}

#[tauri::command]
pub(crate) async fn home_logos(
    id: String,
    force: bool,
    app: tauri::AppHandle,
) -> Result<Logos, Message> {
    tauri::async_runtime::spawn_blocking(move || load(&app.state::<AppState>(), &id, force))
        .await
        .map_err(|e| Message::detail("error.operation", e))?
}

#[tauri::command]
pub(crate) async fn select_home_logo(
    id: String,
    image_url: String,
    app: tauri::AppHandle,
) -> Result<Logos, Message> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let game = find_game(&state, &id)?;
        let settings = snapshot(&state)?;
        let cache = state.store.path.with_file_name("logos");
        let options = steam::logo_options(&game, &cache, settings.language, false)?;
        let logo = options
            .iter()
            .find(|logo| logo.image_url == image_url)
            .ok_or_else(|| Message::new("logo.changed"))?;
        let cached_url = steam::cache_logo(logo, &cache)?;
        preferences::update(&state, |settings| {
            ensure_current(&state, &game)?;
            settings.home_logo_overrides.insert(id, image_url.clone());
            Ok(())
        })?;
        Ok(displayed_logos(
            options,
            Some(image_url),
            Some(cached_url),
            &cache,
        ))
    })
    .await
    .map_err(|e| Message::detail("error.operation", e))?
}

/// 只读取经过校验的 Logo 内容键，保留 PNG 透明度。
pub(crate) fn response(cache: &std::path::Path, key: &str) -> tauri::http::Response<Vec<u8>> {
    let bytes = steam::logo_cache_path(cache, key).and_then(|path| std::fs::read(path).ok());
    tauri::http::Response::builder()
        .status(if bytes.is_some() { 200 } else { 404 })
        .header("Content-Type", "image/png")
        .header("Access-Control-Allow-Origin", "*")
        .header("Cache-Control", "private, max-age=31536000, immutable")
        .body(bytes.unwrap_or_default())
        .expect("Static logo response")
}

#[cfg(all(test, windows))]
mod tests;
