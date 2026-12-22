//! Section navigation keeps each settings task in its own reading pane.
use crate::{
    accounts, ai, choices, cloud, downloads, features, models::BackgroundImage, requests::Pending,
    state::App, view::account_label, view::t, widgets::button, widgets::esc,
    widgets::icon,
};
use galgear_i18n::Language;
use serde::Deserialize;
use std::fmt::Write;

/// 根据保存的模式和系统外观解析当前亮暗；系统外观不写入用户配置。
pub(crate) fn is_dark(theme: &str, system_dark: bool) -> bool {
    theme == "dark" || (theme == "system" && system_dark)
}

pub(crate) fn preferred_source<'a>(app: &'a App, context: &str) -> &'a str {
    let source = app
        .settings
        .source_preferences
        .get(context)
        .map(String::as_str)
        .unwrap_or(&app.settings.metadata_provider);
    available_source(app, source)
}

pub(crate) fn remember_source(app: &mut App, context: &str, source: &str) {
    crate::requests::issue(
        app,
        crate::requests::Pending::Preferences,
        "set_data_source",
        serde_json::json!({"source":source,"context":context}),
    );
}

const SOURCES: [(&str, &str); 6] = [
    ("nextmoe", "sources.nextmoe"),
    ("2dfan", "sources.2dfan"),
    ("bangumi", "sources.bangumi"),
    ("vndb", "sources.vndb"),
    ("erogamescape", "sources.erogamescape"),
    ("ymgal", "sources.ymgal"),
];

pub(crate) fn source_icon(source: &str) -> &'static str {
    match source {
        "vndb" => "assets/vndb.ico",
        "erogamescape" => "assets/erogamescape.png",
        "bangumi" => "assets/bangumi.ico",
        "ymgal" => "assets/ymgal.ico",
        "nextmoe" => "assets/nextmoe.webp",
        _ => "assets/2dfan.png",
    }
}

pub(crate) fn background_url(image: &BackgroundImage) -> Option<String> {
    (image.id.len() == 64
        && image
            .id
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte)))
    .then(|| format!("http://galgear-background.localhost/{}", image.id))
}
#[derive(Clone, Default, Deserialize)]
pub(crate) struct SourceStatus {
    pub source: String,
    pub configured: bool,
    #[serde(default)]
    pub patch_configured: bool,
}

pub(crate) fn oauth_busy(app: &App) -> bool {
    app.requests
        .values()
        .any(|request| matches!(request, Pending::SourceOAuth(_)))
}

pub(crate) fn source_available(app: &App, source: &str) -> bool {
    // 公开查询无需凭据，首次语言选择的默认源也必须直接可用。
    matches!(source, "2dfan" | "nextmoe" | "vndb" | "erogamescape")
        || (SOURCES.iter().any(|(id, _)| *id == source)
            && app.data_sources.iter().any(|status| status.source == source && status.configured))
}

pub(crate) fn available_source<'a>(app: &'a App, preferred: &'a str) -> &'a str {
    if source_available(app, preferred) {
        preferred
    } else {
        "nextmoe"
    }
}

/// 按界面顺序返回可用的数据源 ID 及其本地化名称。
pub(crate) fn available_sources(app: &App) -> impl Iterator<Item = (&'static str, &'static str)> {
    SOURCES
        .into_iter()
        .filter(|(source, _)| source_available(app, source))
        .map(|(source, name_key)| (source, t(app, name_key)))
}

/// 返回游戏资料链接对应的数据源 ID 和名称翻译键。
pub(crate) fn source_for_url(url: &str) -> (&'static str, &'static str) {
    let source = if url.starts_with("https://vndb.org/") {
        "vndb"
    } else if url.starts_with("https://erogamescape.dyndns.org/~ap2/ero/toukei_kaiseki/game.php?game=")
        || url.starts_with("https://erogamescape.org/~ap2/ero/toukei_kaiseki/game.php?game=") {
        "erogamescape"
    } else if url.starts_with("https://bgm.tv/") || url.starts_with("https://bangumi.tv/") {
        "bangumi"
    } else if url.starts_with("https://www.ymgal.games/") {
        "ymgal"
    } else if url.starts_with("https://developer.nextmoe.dev/explore/work/")
        || url.starts_with("https://api.nextmoe.dev/v2/catalog/works/")
    {
        "nextmoe"
    } else {
        "2dfan"
    };
    SOURCES
        .into_iter()
        .find(|(id, _)| *id == source)
        .unwrap_or(SOURCES[0])
}

pub(crate) fn render(html: &mut String, app: &App) {
    write!(
        html,
        r#"<div class="preferences-workspace"><nav class="preferences-nav" aria-label="{}">"#,
        t(app, "settings.title")
    )
    .unwrap();
    for (section, key) in [
        ("account", "settings.section_account"),
        ("ai", "settings.section_ai"),
        ("cloud", "settings.section_cloud"),
        ("library", "settings.section_library"),
        ("display", "settings.section_display"),
        ("sound", "settings.section_sound"),
        ("system", "settings.section_system"),
        ("paths", "settings.section_paths"),
        ("about", "settings.section_update"),
    ] {
        write!(html,r#"<button class="preference-tab {}" data-action="settings-section" data-value="{}" aria-current="{}"><span>{}</span>"#,if app.settings_section==section{"active"}else{""},section,if app.settings_section==section{"page"}else{"false"},t(app,key)).unwrap();
        let count = crate::updates::pending_count(app);
        if section == "about" && count > 0 {
            write!(
                html,
                r#"<span class="update-count" aria-label="{}">{count}</span>"#,
                crate::view::f(
                    app,
                    "update.pending_count",
                    &[("count", &count.to_string())]
                )
            )
            .unwrap();
        }
        html.push_str("</button>");
    }
    let section_label = match app.settings_section.as_str() {
        "ai" => "settings.section_ai",
        "cloud" => "settings.section_cloud",
        "library" => "settings.section_library",
        "display" => "settings.section_display",
        "sound" => "settings.section_sound",
        "system" => "settings.section_system",
        "paths" => "settings.section_paths",
        "about" => "settings.section_update",
        _ => "settings.section_account",
    };
    write!(
        html,
        r#"</nav><div class="preferences-content" role="region" aria-label="{}">"#,
        t(app, section_label)
    )
    .unwrap();
    match app.settings_section.as_str() {
        "ai" => ai::render(html, app),
        "cloud" => cloud::render(html, app),
        "library" => library(html, app),
        "display" => display(html, app),
        "sound" => sound(html, app),
        "system" => system(html, app),
        "paths" => paths(html, app),
        "about" => about(html, app),
        _ => account(html, app),
    }
    html.push_str("</div></div>");
}
fn sound(html: &mut String, app: &App) {
    let enabled = app.settings.switch_sound_enabled;
    let volume = app.settings.switch_sound_volume.min(100);
    let label = t(app, "settings.switch_sound");
    let volume_label = t(app, "settings.switch_volume");
    let _ = write!(
        html,
        r#"<section class="settings-card">
        <div class="preference-row"><h3>{label}</h3>
        <button id="switch-sound" class="preference-switch" role="switch" aria-label="{label}" aria-checked="{enabled}" data-action="switch-sound" {}><span></span></button></div>
        <div class="preference-row"><h3><label for="switch-volume">{volume_label}</label></h3>
        <div class="switch-volume"><input id="switch-volume" type="range" min="0" max="100" value="{volume}" data-select="switch-volume" aria-busy="{}" {}>
        <output for="switch-volume">{volume}%</output></div></div></section>"#,
        if app.busy() { "disabled" } else { "" },
        app.busy(),
        if enabled { "" } else { "disabled" },
    );
}

fn options_start(html: &mut String, id: &str, label: &str) {
    write!(html,r#"<div id="settings-{}" class="segmented-control" role="group" aria-label="{}"><span class="segmented-thumb" data-render-key="selected-background" aria-hidden="true"></span>"#,esc(id),esc(label)).unwrap();
}

fn option(
    html: &mut String,
    action: &str,
    value: &str,
    label: &str,
    selected: bool,
    disabled: bool,
) {
    write!(html,r#"<button type="button" class="segment" data-action="{}" data-value="{}" aria-pressed="{}" tabindex="{}" {}>"#,esc(action),esc(value),selected,if selected{"0"}else{"-1"},if disabled{"disabled"}else{""}).unwrap();
    if matches!(
        action,
        "source-default" | "metadata-provider" | "cover-provider"
    ) {
        write!(
            html,
            r#"<img class="source-icon" src="{}" alt=""/>"#,
            source_icon(value)
        )
        .unwrap();
    }
    if action == "library-display" {
        write!(html, r#"<span class="display-mode-preview mode-{}" role="img" aria-label="{}" title="{}"><i></i><i></i><i></i></span>"#, esc(value), esc(label), esc(label)).unwrap();
    } else {
        html.push_str(&esc(label));
    }
    html.push_str("</button>");
}
pub(crate) fn source_picker(
    html: &mut String,
    app: &App,
    action: &str,
    selected: &str,
    disabled: bool,
) {
    options_start(html, action, t(app, "sources.default"));
    for (source, name) in available_sources(app) {
        option(html, action, source, name, source == selected, disabled);
    }
    html.push_str("</div>");
}
fn account(html: &mut String, app: &App) {
    write!(
        html,
        "<section class=\"settings-card\"><h2>{}</h2>",
        t(app, "sources.default")
    )
    .unwrap();
    options_start(html, "source-default", t(app, "sources.default"));
    for (source, name_key) in SOURCES {
        option(
            html,
            "source-default",
            source,
            t(app, name_key),
            app.settings.metadata_provider == source,
            app.busy(),
        );
    }
    html.push_str("</div></section>");
    for (source, name_key) in SOURCES {
        if source == "2dfan" {
            fan_account_card(html, app);
        } else {
            source_card(html, app, source, t(app, name_key));
        }
    }
}

fn fan_account_card(html: &mut String, app: &App) {
    write!(html,r#"<section class="account-panel"><div class="panel-heading"><h2 class="source-card-title"><img src="{}" alt=""/>{}</h2><span class="connection-status {}">{}</span></div><div class="account-summary"><div><strong>{}</strong><small>{}</small></div><div class="account-balance"><span>{}</span><strong>{}</strong></div></div>"#,source_icon("2dfan"),t(app,"auth.title"),if app.account.status.status=="authenticated"{"connected"}else{""},account_label(app),esc(app.account.status.username.as_deref().unwrap_or(t(app,"auth.account"))),esc(&app.settings.fan_domain),t(app,"auth.points"),app.account.status.balance.map(|balance|balance.to_string()).unwrap_or_else(||t(app,"auth.unknown").into())).unwrap();
    if let Some(reason) = &app.account.status.reason {
        write!(
            html,
            "<p class=\"account-notice\" role=\"status\">{}</p>",
            esc(&reason.render(app.settings.language))
        )
        .unwrap();
    }
    write!(html,r#"<label class="edit-field" for="fan-token"><span>Token</span><input type="password" id="fan-token" data-input="fan-token" value="{}" autocomplete="off" spellcheck="false" placeholder="{}"/></label><details class="session-fields"><summary>{}</summary><p class="field-help">{}</p><label class="edit-field" for="fan-cookie"><span>Cookie</span><input type="password" id="fan-cookie" data-input="fan-cookie" value="{}" autocomplete="off" spellcheck="false" placeholder="_session=…"/></label><label class="edit-field" for="fan-mode"><span>{}</span>{}</label></details><div class="account-actions">{}{}</div><p class="field-help vault-note">{}</p>"#,
        esc(&app.account.credentials.token),t(app,"auth.token_placeholder"),t(app,"auth.session"),t(app,"auth.session_help"),esc(&app.account.credentials.cookie),t(app,"auth.token_type"),{let mut control=String::new();choices::control(&mut control,app,"fan-mode",t(app,"auth.token_type"),app.busy()||accounts::busy(&app.account, &app.requests)||downloads::busy(&app.requests));control},button("save-fan","",t(app,if accounts::busy(&app.account, &app.requests){"auth.checking"}else{"auth.save_check"}),"save","primary",app.busy()||accounts::busy(&app.account, &app.requests)||downloads::busy(&app.requests)),button("clear-fan","",t(app,"auth.clear"),"close","quiet",app.busy()||accounts::busy(&app.account, &app.requests)||downloads::busy(&app.requests)),t(app,"auth.vault")).unwrap();
    write!(
        html,
        "<p class=\"field-help\">{}</p>",
        t(app, "auth.cache_help")
    )
    .unwrap();
    if let Some(error) = &app.account.error {
        write!(
            html,
            "<p class=\"account-notice\">{} {}</p>",
            t(app, "auth.cache_error"),
            esc(&error.render(app.settings.language))
        )
        .unwrap();
    }

    html.push_str("</section>");
}

fn source_card(html: &mut String, app: &App, source: &str, name: &str) {
    let configured = app
        .data_sources
        .iter()
        .any(|status| status.source == source && status.configured);
    let status = match (source, configured) {
        ("nextmoe", true) => "sources.logged_in",
        (_, true) => "sources.saved",
        _ => "sources.public",
    };
    write!(html,r#"<section class="settings-card source-card" data-render-key="source-{}"><div class="panel-heading"><h2 class="source-card-title"><img src="{}" alt=""/>{}</h2><span class="connection-status {}">{}</span></div>"#,source,source_icon(source),name,if configured{"connected"}else{""},t(app,status)).unwrap();
    if source == "erogamescape" {
        write!(
            html,
            r#"<p class="field-help">{}</p><div class="account-actions">{}</div></section>"#,
            t(app, "sources.erogamescape_help"),
            button(
                "open-resource",
                "https://erogamescape.dyndns.org/~ap2/ero/toukei_kaiseki/",
                name,
                "link",
                "quiet",
                app.busy(),
            )
        )
        .unwrap();
        return;
    }
    if source == "ymgal" {
        write!(
            html,
            "<p class=\"field-help\">{}</p>",
            t(app, "sources.ymgal_help")
        )
        .unwrap();
        for (field, label, password) in [
            ("client-id", "Client ID", false),
            ("client-secret", "Client Secret", true),
        ] {
            source_field(html, app, source, field, label, password, configured);
        }
    } else if source == "nextmoe" {
        let patch_configured = app
            .data_sources
            .iter()
            .any(|s| s.source == source && s.patch_configured);
        source_field(
            html,
            app,
            source,
            "patch-key",
            t(app, "sources.patch_key"),
            true,
            patch_configured,
        );
        write!(
            html,
            "<p class=\"field-help vault-note\">{}</p>",
            t(app, "auth.vault")
        )
        .unwrap();
    } else {
        source_field(html, app, source, "token", "Token", true, configured);
    }
    if matches!(source, "nextmoe" | "bangumi") {
        write!(
            html,
            "<p class=\"field-help\">{}</p>",
            t(app, "sources.oauth_help")
        )
        .unwrap();
    }
    write!(
        html,
        "<div class=\"account-actions\">{}{}{}</div></section>",
        button(
            "source-save",
            source,
            t(app, "auth.save_check"),
            "save",
            "primary",
            app.busy() || oauth_busy(app)
        ),
        if matches!(source, "nextmoe" | "bangumi") {
            if app
                .requests
                .values()
                .any(|r| matches!(r, Pending::SourceOAuth(s) if s == source))
            {
                button(
                    "source-oauth-cancel",
                    source,
                    t(app, "sources.oauth_cancel"),
                    "close",
                    "quiet",
                    false,
                )
            } else {
                button(
                    "source-oauth",
                    source,
                    t(app, "sources.oauth_login"),
                    "link",
                    "secondary",
                    app.busy() || oauth_busy(app),
                )
            }
        } else {
            String::new()
        },
        button(
            "source-clear",
            source,
            t(app, "auth.clear"),
            "close",
            "quiet",
            app.busy() || oauth_busy(app)
        )
    )
    .unwrap();

}

fn source_field(
    html: &mut String,
    app: &App,
    source: &str,
    field: &str,
    label: &str,
    password: bool,
    saved: bool,
) {
    let key = format!("source-{source}-{field}");
    write!(html,r#"<label class="edit-field" for="{}"><span>{}</span><input id="{}" data-input="{}" type="{}" value="{}" autocomplete="off" spellcheck="false" placeholder="{}"/></label>"#,key,label,key,key,if password{"password"}else{"text"},esc(&features::form(app,&key)),if field == "patch-key" && !saved {"nmk_live_…"} else {t(app,if saved{"sources.keep_saved"}else{"sources.optional"})}).unwrap();
}
fn library(html: &mut String, app: &App) {
    write!(html,r#"<section class="settings-card"><div class="panel-heading"><div><h2>{}</h2><p>{}</p></div><div class="library-settings-actions">{}{}</div></div>"#,t(app,"settings.folders"),t(app,"settings.folders_help"),button("import-open","",t(app,"import.button"),"database","secondary",app.busy()),button("choose-folder","",t(app,"settings.add_folder"),"create_new_folder","primary",app.busy())).unwrap();
    let label = t(app, "settings.recursive_scan");
    write!(html, r#"<div class="preference-row"><h3>{label}</h3><button id="recursive-scan" class="preference-switch" role="switch" aria-label="{label}" aria-checked="{}" data-action="recursive-scan" {}><span></span></button></div>"#,
        app.settings.recursive_scan, if app.busy() { "disabled" } else { "" }).unwrap();
    for path in &app.settings.library_folders {
        write!(html,r#"<div class="folder-row"><span class="folder-symbol">{}</span><div><strong>{}</strong></div><span class="folder-actions">{}{}</span></div>"#,icon("folder"),esc(path),button("blocked-open",path,t(app,"library.blocked"),"block","quiet",app.busy()),button("remove-folder",path,t(app,"settings.remove_folder"),"close","quiet",app.busy())).unwrap();
    }
    if app.settings.library_folders.is_empty() {
        write!(html, "<p>{}</p>", t(app, "settings.no_folders")).unwrap();
    }
    write!(html,r#"<div class="path-entry"><input id="library-path" data-input="library-path" value="{}" placeholder="{}" aria-label="{}"/>{}</div></section>"#,esc(&app.library.path_input),t(app,"settings.path_placeholder"),t(app,"settings.path_label"),button("add-folder","",t(app,"common.add"),"plus","secondary",app.busy())).unwrap();
    html.push_str(&button(
        "excluded-open",
        "",
        t(app, "library.restore"),
        "refresh",
        "secondary",
        app.busy(),
    ));
}
fn display(html: &mut String, app: &App) {
    html.push_str("<section class=\"settings-card\">");
    write!(
        html,
        r#"<div class="preference-row"><h3>{}</h3>"#,
        t(app, "settings.language")
    )
    .unwrap();
    options_start(html, "language", t(app, "settings.language"));
    for (language, key) in [
        (Language::Chinese, "settings.language_zh"),
        (Language::Japanese, "settings.language_ja"),
        (Language::English, "settings.language_en"),
    ] {
        option(
            html,
            "language",
            language.code(),
            t(app, key),
            app.settings.language == language,
            app.busy(),
        );
    }
    write!(
        html,
        r#"</div></div><div class="preference-row theme-preference"><h3>{}</h3>"#,
        t(app, "settings.theme")
    )
    .unwrap();
    options_start(html, "color-theme", t(app, "settings.theme"));
    let theme_pending = app.requests.values().any(|p| matches!(p, Pending::Theme));
    for (theme, label) in [
        ("pink", "theme.pink"),
        ("white-pink", "theme.white_pink"),
        ("white", "theme.white"),
    ] {
        option(
            html,
            "set-color-theme",
            theme,
            t(app, label),
            app.settings.color_theme == theme,
            theme_pending,
        );
    }
    write!(
        html,
        r#"</div></div><div class="preference-row"><h3>{}</h3>"#,
        t(app, "theme.mode")
    )
    .unwrap();
    options_start(html, "mode", t(app, "theme.mode"));
    for (mode, label) in [
        ("light", "theme.light"),
        ("dark", "theme.dark"),
        ("system", "theme.system"),
    ] {
        option(
            html,
            "set-theme",
            mode,
            t(app, label),
            app.settings.theme == mode,
            theme_pending,
        );
    }
    write!(
        html,
        r#"</div></div><div class="preference-row"><h3>{}</h3>"#,
        t(app, "display.font")
    )
    .unwrap();
    options_start(html, "font", t(app, "display.font"));
    for size in [14, 16, 18] {
        option(
            html,
            "font-size",
            &size.to_string(),
            &format!("{size}px"),
            app.settings.font_size == size,
            app.busy(),
        );
    }
    write!(
        html,
        r#"</div></div><div class="preference-row"><h3 class="preference-with-help">{}<span class="settings-help"><button type="button" class="settings-help-trigger" aria-label="{}" aria-describedby="library-size-help">?</button><span id="library-size-help" role="tooltip" class="settings-help-popup">{}</span></span></h3>"#,
        t(app, "display.cards"),
        t(app, "display.cards_help_label"),
        t(app, "display.cards_help")
    )
    .unwrap();
    options_start(html, "library-size", t(app, "display.cards"));
    for (size, label) in crate::library::size::OPTIONS {
        option(
            html,
            "library-size",
            size,
            t(app, label),
            crate::library::size::current(&app.settings.library_card_size) == size,
            app.busy() || crate::library::size::pending(app),
        );
    }
    write!(
        html,
        r#"</div></div><div class="preference-row"><h3>{}</h3>"#,
        t(app, "display.library_mode")
    )
    .unwrap();
    options_start(html, "library-display", t(app, "display.library_mode"));
    for (mode, label) in crate::library::display::OPTIONS {
        option(
            html,
            "library-display",
            mode,
            t(app, label),
            crate::library::display::current(&app.settings.library_display_mode) == mode,
            app.busy() || crate::library::display::pending(app),
        );
    }
    html.push_str("</div></div></section>");
    navigation(html, app);
    background(html, app);
}

fn background(html: &mut String, app: &App) {
    write!(
        html,
        r#"<section class="settings-card background-card"><h2>{}</h2><p>{}</p>"#,
        t(app, "background.title"),
        t(app, "background.help")
    )
    .unwrap();
    let image = app
        .settings
        .background_image
        .as_ref()
        .and_then(|image| background_url(image).map(|url| (image, url)));
    if let Some((image, url)) = &image {
        write!(
            html,
            r#"<div class="background-preview"><img src="{}" alt=""/></div><p class="directory-value background-name">{}</p>"#,
            url,
            esc(&image.name)
        )
        .unwrap();
    } else {
        write!(
            html,
            r#"<div class="background-preview background-empty">{}<span>{}</span></div>"#,
            icon("image"),
            t(app, "background.none")
        )
        .unwrap();
    }
    write!(
        html,
        r#"<div class="background-actions">{}{}</div></section>"#,
        button(
            "background-choose",
            "",
            t(
                app,
                if image.is_some() {
                    "background.change"
                } else {
                    "background.select"
                }
            ),
            "image",
            "primary",
            app.busy()
        ),
        button(
            "background-clear",
            "",
            t(app, "background.reset"),
            "refresh",
            "quiet",
            app.busy() || app.settings.background_image.is_none()
        )
    )
    .unwrap();
}

fn navigation(html: &mut String, app: &App) {
    let _ = write!(html, r#"<section class="settings-card"><h2>{}</h2><p>{}</p>"#,
        t(app, "settings.navigation"), t(app, "settings.navigation_help"));
    for (action, title, label, visible) in [
        ("collection-tab", "folders.title", "settings.collection_tab", app.settings.show_collections),
        ("patch-tab", "nav.patches", "settings.patch_tab", app.settings.show_patches),
    ] {
        let _ = write!(html, r#"<div class="preference-row"><h3>{}</h3><button id="{action}-toggle" class="preference-switch" role="switch" aria-label="{}" aria-checked="{visible}" data-action="{action}" data-value="{}" {}><span></span></button></div>"#,
            t(app, title), t(app, label), !visible, if app.busy() { "disabled" } else { "" });
    }
    html.push_str("</section>");
}

fn system(html: &mut String, app: &App) {
    html.push_str("<section class=\"settings-card\">");
    for (label, action, selected, options) in [
        (
            "settings.launch_behavior",
            "launch-behavior",
            app.settings.launch_behavior.as_str(),
            vec![
                ("keep", "settings.keep"),
                ("minimize", "settings.minimize"),
                ("exit", "settings.exit"),
            ],
        ),
        (
            "settings.close_behavior",
            "close-behavior",
            app.settings.close_behavior.as_str(),
            vec![("exit", "settings.exit"), ("tray", "settings.tray")],
        ),
    ] {
        write!(
            html,
            r#"<div class="preference-row"><h3>{}</h3>"#,
            t(app, label)
        )
        .unwrap();
        options_start(html, action, t(app, label));
        for (value, key) in options {
            option(
                html,
                action,
                value,
                t(app, key),
                selected == value,
                app.busy(),
            );
        }
        html.push_str("</div></div>");
    }
    html.push_str("</section>");
}
fn paths(html: &mut String, app: &App) {
    let backup_folder = if app.settings.backup_folder.is_empty() {
        app.config_path
            .rsplit_once(['/', '\\'])
            .map(|(parent, _)| format!("{parent}/save-backups"))
            .unwrap_or_else(|| "save-backups".into())
    } else {
        app.settings.backup_folder.clone()
    };
    write!(html, r#"<section class="settings-card"><div class="panel-heading"><h2>{}</h2><div class="settings-card-actions">{}{}</div></div><p class="directory-value">{}</p><p>{}</p></section>"#,
        t(app,"backup.folder"),button("open-backups","",t(app,"download.open_folder"),"folder_open","quiet",app.busy()),button("backup-folder","",t(app,"download.change_folder"),"edit","quiet",app.busy()),esc(&backup_folder),t(app,"backup.folder_help")).unwrap();

    write!(html,r#"<section class="settings-card"><div class="panel-heading"><h2>{}</h2><div class="settings-card-actions">{}{}</div></div><p class="directory-value">{}</p></section><section class="settings-card"><div class="panel-heading"><h2>{}</h2>{}</div><div class="edit-grid">"#,t(app,"download.folder"),button("open-downloads","",t(app,"download.open_folder"),"folder_open","quiet",app.busy()),button("download-folder","",t(app,"download.change_folder"),"edit","quiet",app.busy()),esc(&downloads::folder(&app.config_path, &app.settings)),t(app,"tools.title"),button("configure-tools","",t(app,"common.save"),"save","primary",app.busy())).unwrap();
    for (key, label, fallback) in [
        (
            "tool-locale",
            "tools.locale",
            app.settings.locale_emulator.clone(),
        ),
        ("tool-magpie", "tools.magpie", app.settings.magpie.clone()),

    ] {
        write!(html,r#"<label class="edit-field" for="{}"><span>{}</span><input id="{}" data-input="{}" value="{}"/></label>"#,key,t(app,label),key,key,esc(&features::setting(app,key,&fallback))).unwrap();
    }
    crate::shortcut_picker::field(html, app, "tool-hotkey");
    crate::tool_preferences::render(html, app);
    crate::shortcut_picker::field(html, app, "font-hotkey");
    crate::screenshots::render(html, app);
    write!(
        html,
        "<label class=\"edit-field\" for=\"backup-retention\"><span>{}</span><input id=\"backup-retention\" data-input=\"backup-retention\" value=\"{}\" type=\"number\" min=\"1\" max=\"1000\"/></label></div><p class=\"tools-help\">{}</p></section><div class=\"config-export-row\"><p class=\"config-note\">{}<br>{}</p>{}</div><p class=\"muted\">{}</p>",
        t(app, "backup.retention"),
        esc(&features::setting(app,"backup-retention",&app.settings.backup_retention.to_string())),
        t(app, "tools.help"),
        t(app, "settings.config_path"),
        esc(&app.config_path),
        button("export-potatovn","",t(app,"export.button"),"download","quiet",app.busy()),
        t(app,"export.help")
    )
    .unwrap();
}
fn about(html: &mut String, app: &App) {
    write!(html,r#"<section class="settings-card"><div class="panel-heading"><h2>GalGear</h2><div class="update-badges">{}<span class="version-pill">v{}</span></div></div>"#,crate::widgets::pending_update_badge(t(app, "update.pending"), crate::updates::update_available(app)),esc(&app.version)).unwrap();
    write!(html,r#"<label class="edit-field" for="release-page"><span>{}</span><input id="release-page" data-input="release-page" value="{}" placeholder="https://github.com/CbShuiMu/GalGear/releases"/></label>"#,t(app,"settings.release_page"),esc(&features::setting(app,"release-page",&app.settings.release_page))).unwrap();
    write!(
        html,
        r#"<div class="detail-actions">{}{}</div>"#,
        button(
            "save-release",
            "",
            t(app, "common.save"),
            "save",
            "secondary",
            app.busy()
        ),
        button(
            "check-update",
            "",
            t(app, "settings.update"),
            "update",
            "quiet",
            crate::updates::checking(app) || app.update.installing
        )
    )
    .unwrap();
    crate::updates::render_check_error(html, app);
    html.push_str("</section>");
    crate::skill_update::render(html, app);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn first_run_sources_are_usable_without_credentials() {
        let app = App::default();
        for source in ["nextmoe", "vndb", "erogamescape"] {
            assert!(source_available(&app, source));
            assert_eq!(available_source(&app, source), source);
        }
        assert_eq!(source_for_url("https://erogamescape.org/~ap2/ero/toukei_kaiseki/game.php?game=123").0, "erogamescape");
    }

    #[test]
    fn source_pickers_only_offer_verified_credentials_and_public_sources() {
        let app = App {
            data_sources: serde_json::from_str(
                r#"[
                {"source":"vndb","configured":true},
                {"source":"ymgal","configured":false},
                {"source":"bangumi","configured":true},
                {"source":"nextmoe","configured":false}
            ]"#,
            )
            .unwrap(),
            ..Default::default()
        };
        for action in ["metadata-provider", "cover-provider"] {
            let mut html = String::new();
            source_picker(&mut html, &app, action, "2dfan", false);
            let sources: Vec<_> = html
                .split("data-value=\"")
                .skip(1)
                .map(|value| value.split_once('"').unwrap().0)
                .collect();
            assert_eq!(
                sources,
                ["nextmoe", "2dfan", "bangumi", "vndb", "erogamescape"]
            );
            assert!(html.contains("批评空间"));
            assert!(!html.contains("ErogameScape"));
        }
    }

    #[test]
    fn background_url_cannot_escape_the_managed_image_cache() {
        for id in [
            "../image".into(),
            "a".repeat(63),
            "A".repeat(64),
            format!("{}?key=value", "a".repeat(64)),
        ] {
            assert!(
                background_url(&BackgroundImage {
                    id,
                    name: "image.png".into()
                })
                .is_none()
            );
        }
        assert_eq!(
            background_url(&BackgroundImage {
                id: "a".repeat(64),
                name: "image.png".into()
            }),
            Some(format!(
                "http://galgear-background.localhost/{}",
                "a".repeat(64)
            ))
        );
    }
}
