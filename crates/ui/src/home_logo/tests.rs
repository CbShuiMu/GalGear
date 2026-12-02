use super::{dispatch, resolve, title};
use crate::{bridge, models::Game, requests::Pending, state::App};
use serde_json::json;

fn fixture() -> App {
    let mut app = App {
        initialized: true,
        ..Default::default()
    };
    for id in ["one", "two"] {
        app.catalog.games.push(serde_json::from_value::<Game>(json!({"id":id,"title":format!("Title <{id}>"),"folder":"X:/Fixture","modified":0,"engine":"unknown"})).unwrap());
    }
    app
}

fn result(url: &str) -> String {
    json!({"options":[{"language":"english","image_url":url,"high_resolution":true}],"selected":url,"image_url":"http://galgear-logo.localhost/cached"}).to_string()
}

#[test]
fn automatic_lookup_is_nonblocking_and_keeps_late_results_with_their_own_game() {
    let mut app = fixture();
    dispatch(&mut app, "home-logo-load", "one");
    let requests = bridge::take_requests();
    assert_eq!(requests.len(), 1);
    assert!(!app.busy());
    dispatch(&mut app, "home-logo-load", "two");
    assert!(bridge::take_requests().is_empty());
    app.home_selected = Some("two".into());
    let request = requests[0].0;
    let kind = app.requests.complete(request).unwrap();
    resolve(
        &mut app,
        &kind,
        request,
        true,
        &result("https://shared.steamstatic.com/one.png"),
    );
    let mut html = String::new();
    title(&mut html, &app, &app.catalog.games[1]);
    assert!(html.contains("data-logo-load=\"two\""));
    assert!(!html.contains("localhost/cached"));
    title(&mut html, &app, &app.catalog.games[0]);
    assert!(html.contains("localhost/cached"));
}

#[test]
fn failed_refresh_preserves_the_existing_title_logo_and_allows_retry() {
    let mut app = fixture();
    dispatch(&mut app, "home-logo-picker", "one");
    let first = bridge::take_requests()[0].0;
    let kind = app.requests.complete(first).unwrap();
    resolve(
        &mut app,
        &kind,
        first,
        true,
        &result("https://shared.steamstatic.com/one.png"),
    );
    dispatch(&mut app, "home-logo-retry", "");
    let retry = bridge::take_requests()[0].0;
    let kind = app.requests.complete(retry).unwrap();
    resolve(&mut app, &kind, retry, false, r#"{"key":"error.network"}"#);
    assert!(app.home_logo.entries["one"].error.is_some());
    let mut html = String::new();
    title(&mut html, &app, &app.catalog.games[0]);
    assert!(html.contains("localhost/cached"));
}

#[test]
fn metadata_changes_discard_a_late_logo_response_and_escape_the_text_title() {
    let mut app = fixture();
    dispatch(&mut app, "home-logo-load", "one");
    let request = bridge::take_requests()[0].0;
    app.catalog.games[0].title = "Other <title>".into();
    let kind = app.requests.complete(request).unwrap();
    resolve(
        &mut app,
        &kind,
        request,
        true,
        &result("https://shared.steamstatic.com/old.png"),
    );
    assert!(!app.home_logo.entries.contains_key("one"));
    let mut html = String::new();
    title(&mut html, &app, &app.catalog.games[0]);
    assert!(html.contains("Other &lt;title&gt;"));
    assert!(!html.contains("localhost/cached"));
}

#[test]
fn selecting_a_candidate_closes_only_after_success_and_keeps_other_game_state() {
    let mut app = fixture();
    dispatch(&mut app, "home-logo-picker", "one");
    let request = bridge::take_requests()[0].0;
    let kind = app.requests.complete(request).unwrap();
    let url = "https://shared.steamstatic.com/one.png";
    resolve(&mut app, &kind, request, true, &result(url));
    dispatch(&mut app, "home-logo-select", "https://evil/missing.png");
    assert!(bridge::take_requests().is_empty());
    dispatch(&mut app, "home-logo-select", url);
    let save = bridge::take_requests()[0].0;
    assert!(app.busy());
    assert_eq!(app.home_logo.open.as_deref(), Some("one"));
    let kind = app.requests.complete(save).unwrap();
    assert!(matches!(kind, Pending::HomeLogoSave(_)));
    resolve(
        &mut app,
        &kind,
        save,
        false,
        r#"{"key":"error.config_write"}"#,
    );
    assert_eq!(app.home_logo.open.as_deref(), Some("one"));
    dispatch(&mut app, "home-logo-select", url);
    let save = bridge::take_requests()[0].0;
    let kind = app.requests.complete(save).unwrap();
    resolve(&mut app, &kind, save, true, &result(url));
    assert!(app.home_logo.open.is_none());
    assert!(app.detail.selected.is_none());
    assert!(app.catalog.games[0].cover.is_none());
}
