//! 隔离 WebView、配置和 PNG 缓存，验证原生协议、真实 WASM 交互及选择持久化。
use crate::state::AppState;
use galgear_core::{Game, GameEdit, ScanResult, catalog, steam::Logo};
use galgear_i18n::Language;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeSet,
    fs,
    sync::mpsc,
    time::{Duration, Instant},
};
use tauri::Manager;

#[tauri::command]
fn report_logo(value: Value, sender: tauri::State<'_, mpsc::Sender<Value>>) {
    sender.send(value).unwrap();
}

fn seed(cache: &std::path::Path, game: &Game, options: &[Logo]) {
    // 写入真实网络缓存格式，所有请求都命中隔离夹具，不访问 Steam 或真实游戏。
    let identity = serde_json::to_vec(&(
        &game.title,
        &game.aliases,
        &game.metadata,
        BTreeSet::<String>::new(),
        Language::Chinese,
    ))
    .unwrap();
    let key = format!("{:x}", Sha256::digest(identity));
    let checked = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs();
    fs::write(
        cache.join(format!("{key}.json")),
        serde_json::to_vec(&json!({"checked":checked,"options":options})).unwrap(),
    )
    .unwrap();
}

#[test]
#[ignore = "需要 Windows 桌面和 WebView2；仅使用临时配置、PNG 与独立 profile，不访问网络"]
fn native_home_logo_selection_fallback_focus_and_persistence() {
    let root = tempfile::tempdir().unwrap();
    let data = root.path().join("data");
    let state = AppState::load(data.clone()).unwrap();
    let game =
        catalog::manual_game(&root.path().join("one/game.exe"), "Logo fixture".into()).unwrap();
    let empty =
        catalog::manual_game(&root.path().join("two/game.exe"), "Text fixture".into()).unwrap();
    let games = vec![game.clone(), empty.clone()];
    state.catalog.lock().unwrap().games = games.clone();
    let settings = crate::preferences::update(&state, |settings| {
        settings.initial_setup_pending = false;
        for game in &games {
            settings.game_edits.insert(
                game.id.clone(),
                GameEdit {
                    setup_confirmed: true,
                    ..Default::default()
                },
            );
        }
        Ok(())
    })
    .unwrap();
    let options = vec![
        Logo {
            language: "english".into(),
            image_url: "https://shared.steamstatic.com/store_item_assets/steam/apps/123/one.png"
                .into(),
            high_resolution: true,
        },
        Logo {
            language: "japanese".into(),
            image_url: "https://shared.steamstatic.com/store_item_assets/steam/apps/123/two.png"
                .into(),
            high_resolution: true,
        },
    ];
    let cache = data.join("logos");
    fs::create_dir_all(&cache).unwrap();
    let png = include_bytes!("../../../web/assets/2dfan.png");
    for logo in &options {
        fs::write(
            cache.join(format!(
                "{:x}.png",
                Sha256::digest(logo.image_url.as_bytes())
            )),
            png,
        )
        .unwrap();
    }
    seed(&cache, &game, &options);
    seed(&cache, &empty, &[]);
    let first = galgear_core::steam::preferred_logo(&options, Language::Chinese).unwrap();
    let second = options
        .iter()
        .find(|logo| logo.image_url != first.image_url)
        .unwrap();
    let second_url = second.image_url.clone();
    let fixture = json!({"empty":empty.id,"second":second.image_url,"second_key":format!("{:x}",Sha256::digest(second.image_url.as_bytes()))});
    let bootstrap = json!({"settings":settings,"catalog":ScanResult{games,..Default::default()},"config_path":data.join("settings.json"),"version":"0.6.7"});
    let (sender, receiver) = mpsc::channel::<Value>();
    let mut context = tauri::generate_context!();
    context.config_mut().app.windows.clear();
    let commands: Box<dyn Fn(tauri::ipc::Invoke<tauri::Wry>) -> bool + Send + Sync> =
        Box::new(tauri::generate_handler![
            super::home_logos,
            super::select_home_logo,
            report_logo
        ]);
    let mut app = tauri::Builder::default()
        .any_thread()
        .manage(state)
        .manage(sender)
        .register_uri_scheme_protocol("galgear-logo", move |_, request| {
            super::response(&cache, request.uri().path().trim_start_matches('/'))
        })
        .invoke_handler(move |invoke| {
            let command = invoke.message.command();
            if matches!(command, "home_logos" | "select_home_logo" | "report_logo") {
                return commands(invoke);
            }
            let response = match command {
                "bootstrap" => bootstrap.clone(),
                "scan_library" => bootstrap["catalog"].clone(),
                "get_preferences" | "set_theme" => bootstrap["settings"].clone(),
                "load_game_icons" => json!({}),
                "get_data_sources" => json!([]),
                "get_ai_runtime" => json!({"available":false}),
                _ => Value::Null,
            };
            invoke.resolver.resolve(response);
            true
        })
        .build(context)
        .unwrap();
    let window =
        tauri::WebviewWindowBuilder::new(&app, "main", tauri::WebviewUrl::App("index.html".into()))
            .data_directory(root.path().join("profile"))
            .inner_size(1000., 740.)
            .visible(false)
            .build()
            .unwrap();
    let script = format!(
        "const fixture = {}; {}",
        fixture,
        r#"
      (async()=>{
        const wait = async fn => { const end=Date.now()+10000; while(Date.now()<end){if(fn())return;await new Promise(r=>setTimeout(r,25));}throw Error('Timed out: '+fn); };
        const title=()=>document.querySelector('.home-title-button');
        await wait(()=>title()?.dataset.logoReady==='true');
        const bounds=title().querySelector('img').getBoundingClientRect();
        if(bounds.width>520.5||bounds.height>180.5||!bounds.width||!bounds.height)throw Error('Logo size');
        title().focus();title().click();
        await wait(()=>document.querySelectorAll('.logo-option').length===2);
        document.querySelector('.logo-option').focus();
        document.activeElement.dispatchEvent(new KeyboardEvent('keydown',{key:'Escape',bubbles:true}));
        await wait(()=>!document.querySelector('.logo-picker-dialog')&&document.activeElement===title());
        title().click();
        await wait(()=>document.querySelectorAll('.logo-option').length===2);
        [...document.querySelectorAll('.logo-option')].find(node=>node.dataset.value===fixture.second).click();
        await wait(()=>!document.querySelector('.logo-picker-dialog')&&title()?.dataset.logoReady==='true'&&title().querySelector('img').src.endsWith(fixture.second_key));
        if(document.activeElement!==title())throw Error('Focus not restored');
        title().querySelector('img').src='http://galgear-logo.localhost/'+ 'f'.repeat(64);
        await wait(()=>title()?.dataset.logoReady==='false');
        if(getComputedStyle(title().querySelector('.home-title-text')).display==='none')throw Error('Missing text fallback');
        document.getElementById('home-game-'+fixture.empty).click();
        await wait(()=>title()?.dataset.value===fixture.empty&&!title().dataset.logoLoad);
        title().click();
        await wait(()=>document.querySelector('.logo-picker-dialog .cover-empty')?.textContent.includes('未找到'));
        document.querySelector('.logo-picker-dialog [data-action="editor-close"]').click();
        await wait(()=>!document.querySelector('.logo-picker-dialog'));
        return {ok:true,width:bounds.width,height:bounds.height};
      })().then(value=>window.__TAURI__.core.invoke('report_logo',{value})).catch(error=>window.__TAURI__.core.invoke('report_logo',{value:{error:String(error)}}));
    "#
    );
    window.eval(script).unwrap();
    let deadline = Instant::now() + Duration::from_secs(35);
    let mut report = None;
    #[allow(deprecated)]
    while Instant::now() < deadline {
        app.run_iteration(|_, _| {});
        if let Ok(value) = receiver.try_recv() {
            report = Some(value);
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    window.destroy().unwrap();
    let report = report.expect("Native Logo test did not report");
    assert_eq!(report["ok"], true, "{report}");
    let saved = app.state::<AppState>().store.load().unwrap();
    assert_eq!(saved.home_logo_overrides.get(&game.id), Some(&second_url));
}
