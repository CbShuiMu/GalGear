//! 首页 Logo 的查询、候选弹窗与响应隔离，不修改详情或封面选择状态。
use crate::{
    models::Game,
    requests::{Pending, issue},
    state::{App, show_toast},
    view::{f, t},
    widgets::{button, esc},
};
use galgear_i18n::Message;
use serde::Deserialize;
use serde_json::json;
use std::{collections::BTreeMap, fmt::Write};

#[derive(Default)]
pub(crate) struct State {
    entries: BTreeMap<String, Entry>,
    open: Option<String>,
}

struct Entry {
    identity: String,
    request: Option<u32>,
    result: Option<Logos>,
    error: Option<Message>,
}

#[derive(Deserialize)]
struct Logos {
    options: Vec<Logo>,
    selected: Option<String>,
    image_url: Option<String>,
}

#[derive(Deserialize)]
struct Logo {
    language: String,
    image_url: String,
    high_resolution: bool,
    preview_url: Option<String>,
}

fn identity(game: &Game) -> String {
    json!([
        game.title,
        game.aliases,
        game.metadata.as_ref().map(|metadata| &metadata.url)
    ])
    .to_string()
}

fn entry<'a>(app: &'a App, game: &Game) -> Option<&'a Entry> {
    app.home_logo
        .entries
        .get(&game.id)
        .filter(|entry| entry.identity == identity(game))
}

fn load(app: &mut App, id: &str, force: bool) {
    let Some(game) = app.catalog.games.iter().find(|game| game.id == id) else {
        return;
    };
    if entry(app, game).is_some_and(|entry| entry.request.is_some() || !force) {
        return;
    }
    // 自动加载始终只有一个在途任务；快速切换时，完成后由当前标题继续派发最新目标。
    if !force
        && app
            .requests
            .values()
            .any(|pending| matches!(pending, Pending::HomeLogos(_)))
    {
        return;
    }
    let identity = identity(game);
    let request = app.requests.next_id();
    let entry = app
        .home_logo
        .entries
        .entry(id.into())
        .or_insert_with(|| Entry {
            identity: identity.clone(),
            request: None,
            result: None,
            error: None,
        });
    if entry.identity != identity {
        entry.identity = identity;
        entry.result = None;
    }
    entry.error = None;
    entry.request = Some(request);
    issue(
        app,
        Pending::HomeLogos(id.into()),
        "home_logos",
        json!({"id":id,"force":force}),
    );
}

pub(crate) fn dispatch(app: &mut App, action: &str, value: &str) -> bool {
    match action {
        "home-logo-load" => load(app, value, false),
        "home-logo-picker" if app.catalog.games.iter().any(|game| game.id == value) => {
            app.home_logo.open = Some(value.into());
            load(app, value, false);
        }
        "home-logo-retry" => {
            if let Some(id) = app.home_logo.open.clone() {
                load(app, &id, true);
            }
        }
        "home-logo-select" => {
            let Some(id) = app.home_logo.open.clone() else {
                return true;
            };
            if let Some(entry) = app.home_logo.entries.get_mut(&id)
                && entry.request.is_none()
                && entry
                    .result
                    .as_ref()
                    .is_some_and(|result| result.options.iter().any(|logo| logo.image_url == value))
            {
                entry.request = Some(app.requests.next_id());
                issue(
                    app,
                    Pending::HomeLogoSave(id.clone()),
                    "select_home_logo",
                    json!({"id":id,"imageUrl":value}),
                );
            }
        }
        "editor-close" if app.home_logo.open.is_some() => app.home_logo.open = None,
        _ => return false,
    }
    true
}

pub(crate) fn resolve(
    app: &mut App,
    kind: &Pending,
    request: u32,
    success: bool,
    payload: &str,
) -> bool {
    let (Pending::HomeLogos(id) | Pending::HomeLogoSave(id)) = kind else {
        return false;
    };
    let Some(entry) = app.home_logo.entries.get_mut(id) else {
        return true;
    };
    if entry.request != Some(request) {
        return true;
    }
    entry.request = None;
    if !app
        .catalog
        .games
        .iter()
        .any(|game| game.id == *id && identity(game) == entry.identity)
    {
        app.home_logo.entries.remove(id);
        return true;
    }
    let result = if success {
        serde_json::from_str(payload).map_err(|error| Message::detail("error.read_data", error))
    } else {
        Err(Message::from_error(payload))
    };
    match result {
        Ok(result) => {
            entry.result = Some(result);
            entry.error = None;
            if matches!(kind, Pending::HomeLogoSave(_)) {
                if app.home_logo.open.as_deref() == Some(id) {
                    app.home_logo.open = None;
                }
                show_toast(app, Message::new("logo.saved"), false);
            }
        }
        Err(error) => {
            entry.error = Some(error.clone());
            if app.home_logo.open.as_deref() == Some(id) {
                show_toast(app, error, true);
            }
        }
    }
    true
}

pub(crate) fn title(html: &mut String, app: &App, game: &Game) {
    let entry = entry(app, game);
    let loading = app.initialized
        && entry.is_none()
        && !app
            .requests
            .values()
            .any(|pending| matches!(pending, Pending::HomeLogos(_)));
    let _ = write!(
        html,
        r#"<h2 class="home-title"><button type="button" id="home-logo-{}" class="home-title-button" data-action="home-logo-picker" data-value="{}" data-logo-load="{}" title="{}" aria-label="{}"><span class="home-title-text">{}</span>"#,
        esc(&game.id),
        esc(&game.id),
        if loading {
            esc(&game.id)
        } else {
            String::new()
        },
        t(app, "logo.change"),
        esc(&f(app, "logo.change_named", &[("name", &game.title)])),
        esc(&game.title)
    );
    if let Some(url) = entry
        .and_then(|entry| entry.result.as_ref())
        .and_then(|result| result.image_url.as_ref())
    {
        let _ = write!(
            html,
            r#"<img class="home-title-logo" src="{}" alt="" decoding="async"/>"#,
            esc(url)
        );
    }
    html.push_str("</button></h2>");
}

fn label(app: &App, logo: &Logo) -> String {
    let language = match logo.language.as_str() {
        "schinese" => t(app, "logo.schinese"),
        "tchinese" => t(app, "logo.tchinese"),
        "japanese" => t(app, "logo.japanese"),
        "english" => t(app, "logo.english"),
        other => other,
    };
    format!(
        "{language} · {}",
        if logo.high_resolution { "2×" } else { "1×" }
    )
}

pub(crate) fn render(html: &mut String, app: &App) {
    let Some(game) = app
        .home_logo
        .open
        .as_ref()
        .and_then(|id| app.catalog.games.iter().find(|game| &game.id == id))
    else {
        return;
    };
    let entry = entry(app, game);
    let loading = entry.is_none_or(|entry| entry.request.is_some());
    let _ = write!(
        html,
        r#"<div class="editor-overlay"><section class="editor-dialog cover-picker-dialog logo-picker-dialog" role="dialog" aria-modal="true" aria-labelledby="editor-title"><header><h2 id="editor-title">{}</h2>{}</header><p class="logo-source">{}</p><div class="editor-body cover-results" aria-busy="{}">"#,
        t(app, "logo.change"),
        button(
            "editor-close",
            "",
            t(app, "common.close"),
            "close",
            "quiet",
            app.busy()
        ),
        t(app, "logo.source"),
        loading
    );
    if loading {
        let _ = write!(
            html,
            r#"<p class="cover-empty" role="status">{}</p>"#,
            t(app, "logo.loading")
        );
    } else if let Some(error) = entry.and_then(|entry| entry.error.as_ref()) {
        let _ = write!(
            html,
            r#"<p class="cover-empty" role="alert">{}</p>"#,
            esc(&error.render(app.settings.language))
        );
    } else if let Some(result) = entry.and_then(|entry| entry.result.as_ref()) {
        if result.options.is_empty() {
            let _ = write!(
                html,
                r#"<p class="cover-empty">{}</p>"#,
                t(app, "logo.empty")
            );
        } else {
            html.push_str(r#"<div class="cover-options logo-options">"#);
            for logo in &result.options {
                let name = label(app, logo);
                let _ = write!(
                    html,
                    r#"<button type="button" class="cover-option logo-option" data-action="home-logo-select" data-value="{}" aria-pressed="{}" aria-label="{}" {}><div class="cover-option-image"><img src="{}" alt="{}" loading="lazy" referrerpolicy="no-referrer"/><span class="cover-resolution" hidden></span></div><span>{}</span></button>"#,
                    esc(&logo.image_url),
                    result.selected.as_deref() == Some(&logo.image_url),
                    esc(&f(app, "logo.select", &[("name", &name)])),
                    if app.busy() { "disabled" } else { "" },
                    esc(logo.preview_url.as_deref().unwrap_or(&logo.image_url)),
                    esc(&name),
                    esc(&name)
                );
            }
            html.push_str("</div>");
        }
    }
    let _ = write!(
        html,
        r#"</div><footer class="cover-picker-footer">{}</footer></section></div>"#,
        button(
            "home-logo-retry",
            "",
            t(app, "logo.refresh"),
            "refresh",
            "quiet",
            loading || app.busy()
        )
    );
}

#[cfg(test)]
mod tests;
