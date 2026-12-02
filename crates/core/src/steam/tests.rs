use super::{
    Logo, asset_url, linked_app_id, logo_cache_path, matched_app, parse_logos, preferred_logo,
    validate_png,
};
use galgear_i18n::Language;
use serde_json::json;

#[test]
fn hashed_localized_logos_keep_both_resolutions_and_prefer_the_current_language() {
    let common = json!({"library_assets_full":{"library_logo":{
        "image":{"english":"hash/logo.png","schinese":"cn/logo_schinese.png"},
        "image2x":{"english":"hash/logo_2x.png","schinese":"cn/logo_schinese_2x.png"},
        "logo_position":{"width_pct":"39.6"}
    }}});
    let options = parse_logos(&common, "123");
    assert_eq!(options.len(), 4);
    let preferred = preferred_logo(&options, Language::Chinese).unwrap();
    assert!(preferred.high_resolution);
    assert_eq!(
        preferred.image_url,
        "https://shared.steamstatic.com/store_item_assets/steam/apps/123/cn/logo_schinese_2x.png"
    );
    assert_eq!(
        preferred_logo(&options, Language::English)
            .unwrap()
            .language,
        "english"
    );
}

#[test]
fn old_assets_and_regular_resolution_remain_usable_without_a_high_resolution_logo() {
    let options = parse_logos(
        &json!({"library_assets":{"library_logo":{"image":{"japanese":"logo_japanese.png"}}}}),
        "123",
    );
    assert_eq!(
        preferred_logo(&options, Language::Chinese)
            .unwrap()
            .language,
        "japanese"
    );
    assert!(!options[0].high_resolution);
    assert!(
        parse_logos(
            &json!({"library_assets":{"library_hero":{"image":{"english":"hero.jpg"}}}}),
            "123"
        )
        .is_empty()
    );
}

#[test]
fn matching_requires_a_unique_full_name_and_never_chooses_a_sequel() {
    let results = json!({"items":[{"id":1,"name":"Senren＊Banka"},{"id":2,"name":"Senren Banka Trial version"}]});
    assert_eq!(
        matched_app(&results, &["Senren Banka"]).unwrap(),
        Some("1".into())
    );
    assert_eq!(matched_app(&results, &["Senren"]).unwrap(), None);
    assert_eq!(
        matched_app(
            &json!({"items":[{"id":1,"name":"Game"},{"id":2,"name":"Game"}]}),
            &["Game"]
        )
        .unwrap(),
        None
    );
    assert!(matched_app(&json!({"error":"unavailable"}), &["Game"]).is_err());
    assert_eq!(matched_app(&json!({"items":[]}), &["Game"]).unwrap(), None);
}

#[test]
fn only_explicit_steam_app_links_and_bounded_asset_paths_are_accepted() {
    assert_eq!(
        linked_app_id("https://steamdb.info/app/123/info/"),
        Some("123".into())
    );
    assert_eq!(
        linked_app_id("https://store.steampowered.com/app/123/Game/"),
        Some("123".into())
    );
    assert_eq!(linked_app_id("https://steamdb.info.evil/app/123/"), None);
    assert_eq!(linked_app_id("https://steamdb.info/app/0/"), None);
    for path in [
        "../logo.png",
        "https://evil/logo.png",
        "/logo.png",
        "a/../../logo.png",
        "logo.png?redirect=evil",
        "hero.jpg",
    ] {
        assert!(asset_url("123", path).is_none(), "{path}");
    }
    let temp = tempfile::tempdir().unwrap();
    assert!(logo_cache_path(temp.path(), "../logo").is_none());
    assert!(
        logo_cache_path(temp.path(), &"a".repeat(64))
            .unwrap()
            .starts_with(temp.path())
    );
}

#[test]
fn transparent_png_is_preserved_and_invalid_images_are_rejected() {
    let image = image::RgbaImage::from_pixel(3, 2, image::Rgba([255, 100, 50, 0]));
    let mut bytes = std::io::Cursor::new(Vec::new());
    image.write_to(&mut bytes, image::ImageFormat::Png).unwrap();
    validate_png(bytes.get_ref()).unwrap();
    assert!(validate_png(b"not a png").is_err());
    let options = [Logo {
        language: "english".into(),
        image_url: "https://evil/logo.png".into(),
        high_resolution: true,
    }];
    let temp = tempfile::tempdir().unwrap();
    assert!(super::cache_logo(&options[0], temp.path()).is_err());
}

#[test]
fn old_settings_default_to_no_manual_logo_overrides() {
    let settings: crate::Settings = serde_json::from_str("{}").unwrap();
    assert!(settings.home_logo_overrides.is_empty());
}
