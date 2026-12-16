//! Library actions.
use crate::{
    bridge::reset_scroll, features, library::Dialog, library::clear_selection,
    library::filter_brands, library::filter_tags, library::matching, requests::Pending,
    requests::issue, state::App,
};
use serde_json::json;

fn batch(app: &mut App, operation: &str, ids: Vec<String>, collection: Option<String>) {
    if ids.is_empty() {
        return;
    }
    if operation == "add"
        && !collection.as_deref().is_some_and(|id| super::accepts_games(&app.settings.collections, id))
    {
        crate::state::show_toast(app, galgear_i18n::Message::new("folders.leaf_only"), true);
        return;
    }
    app.library.last_batch = Some((operation.into(), collection.clone()));
    issue(
        app,
        Pending::Batch,
        "batch_games",
        json!({"operation":operation,"ids":ids,"collection":collection}),
    );
}

fn open_edit(app: &mut App, id: Option<String>, parent: Option<String>) {
    let name = id
        .as_ref()
        .and_then(|id| app.settings.collections.iter().find(|f| &f.id == id))
        .map(|f| f.name.clone())
        .unwrap_or_default();
    app.form.insert("folder-name".into(), name);
    app.form
        .insert("folder-parent".into(), parent.unwrap_or_default());
    app.library.dialog = Some(Dialog::Edit { id });
}

pub(crate) fn dispatch(app: &mut App, action: &str, value: &str) -> bool {
    if action == "library-reorder" {
        if app.settings.sort_by == "custom" && !app.busy()
            && let Ok(payload) = serde_json::from_str::<serde_json::Value>(value) {
            issue(app, Pending::Preferences, "reorder_games", payload);
        }
        return true;
    }
    match action {
        "tag-clear" => {
            app.library.clear_filters();
            clear_selection(&mut app.library);
        }
        "tag-filter-open" => {
            app.library.dialog = Some(Dialog::Tags {
                selected: app.library.tag_filter.clone(),
                brands: app.library.brand_filter.clone(),
                status: app.library.status_filter,
            });
            app.form.insert("tag-query".into(), String::new());
            app.form.insert("brand-query".into(), String::new());
            app.choices.open = None;
        }
        "tag-filter" | "brand-filter" => {
            let Some(Dialog::Tags {
                selected, brands, ..
            }) = &mut app.library.dialog
            else {
                return true;
            };
            let key = galgear_tags::key(value);
            let games = app.catalog.games.iter();
            let same_name = |name: &String| galgear_tags::key(name) == key;
            let (names, candidate, field) = if action == "brand-filter" {
                (brands, games.flat_map(filter_brands).find(same_name), "brand-query")
            } else {
                (selected, games.flat_map(filter_tags).find(same_name), "tag-query")
            };
            if let Some(name) = candidate {
                if !names.iter().any(same_name) {
                    names.push(name);
                }
                app.form.insert(field.into(), String::new());
            }
        }
        "tag-filter-remove" | "brand-filter-remove" => {
            if let Some(Dialog::Tags {
                selected, brands, ..
            }) = &mut app.library.dialog
            {
                let names = if action == "brand-filter-remove" {
                    brands
                } else {
                    selected
                };
                let key = galgear_tags::key(value);
                names.retain(|name| galgear_tags::key(name) != key);
            }
        }
        "tag-status" => {
            if let Some(Dialog::Tags { status, .. }) = &mut app.library.dialog {
                status.toggle(value);
            }
        }
        "tag-filter-apply" => {
            if let Some(Dialog::Tags {
                selected,
                brands,
                status,
            }) = app.library.dialog.take()
            {
                app.library.tag_filter = selected;
                app.library.brand_filter = brands;
                app.library.status_filter = status;
                clear_selection(&mut app.library);
                #[cfg(target_arch = "wasm32")]
                reset_scroll();
            }
        }
        "detail-tag" => {
            clear_selection(&mut app.library);
            app.library.collection = None;
            app.library.batch = false;
            app.page = "games".into();
            app.detail.selected = None;
            app.detail.editing = false;
            app.detail.editor = None;
            app.library.dialog = None;
            app.choices.open = None;
            app.library.clear_filters();
            app.library.tag_filter = vec![value.into()];
            app.library.search.clear();
            #[cfg(target_arch = "wasm32")]
            reset_scroll();
        }
        "folder-tree" => app.library.tree_open = !app.library.tree_open,
        "folder-expand" | "folder-hover" => {
            if action == "folder-hover" || !app.library.expanded.remove(value) {
                app.library.expanded.insert(value.into());
            }
            app.library.tree_open = true;
        }
        "folder-open" => {
            if !app.settings.collections.iter().any(|f| f.id == value) {
                return true;
            }
            clear_selection(&mut app.library);
            app.library.batch = false;
            app.library.collection = Some(value.into());
            app.page = "collections".into();
            app.detail.selected = None;
            app.choices.open = None;
            app.library.search.clear();
            app.library.clear_filters();
            reset_scroll();
        }
        "folder-new" => {
            if value.is_empty() || super::parent_allowed(&app.settings.collections, value, None) {
                open_edit(app, None, (!value.is_empty()).then(|| value.into()));
            } else {
                crate::state::show_toast(app, galgear_i18n::Message::new("folders.depth_limit"), true);
            }
        }
        "folder-edit" => {
            let parent = app
                .settings
                .collections
                .iter()
                .find(|f| f.id == value)
                .and_then(|f| f.parent.clone());
            open_edit(app, Some(value.into()), parent);
        }
        "folder-parent" => {
            app.form.insert("folder-parent".into(), value.into());
        }
        "folder-save" => {
            if let Some(Dialog::Edit { id }) = &app.library.dialog {
                let id = id.clone();
                let parent = features::form(app, "folder-parent");
                issue(
                    app,
                    Pending::CollectionSave,
                    "edit_collection",
                    json!({"operation":if id.is_some(){"update"}else{"create"},"id":id.unwrap_or_default(),"name":features::form(app,"folder-name"),"parent":if parent.is_empty(){None}else{Some(parent)}}),
                );
            }
        }
        "folder-delete" => app.library.dialog = Some(Dialog::Delete { id: value.into() }),
        "blocked-open" => {
            if !app.busy() && app.settings.library_folders.iter().any(|root| root == value) {
                issue(app, Pending::BlockedFolders(value.into()), "list_blocked_folders", json!({"root":value}));
            }
        }
        "blocked-restore" | "blocked-restore-all" => {
            if !app.busy() && !app.library.scanning
                && let Some(Dialog::BlockedFolders { root, paths }) = &app.library.dialog
                && (action == "blocked-restore-all" || paths.iter().any(|p| p == value))
            {
                let path = (action == "blocked-restore").then_some(value);
                let payload = json!({"change":{"action":"restore","root":root,"path":path}});
                issue(app, Pending::RestoreFolders, "change_blocked_folders", payload);
            }
        }
        "remove-folder" => {
            if !app.busy() && app.settings.library_folders.iter().any(|path| path == value) {
                app.library.dialog = Some(Dialog::RemoveLibrary { path: value.into() });
            }
        }
        "remove-folder-confirm" => {
            if !app.busy()
                && !app.library.scanning
                && let Some(Dialog::RemoveLibrary { path }) = &app.library.dialog
            {
                let payload = json!({"path": path});
                app.library.dialog = None;
                issue(app, Pending::Remove, "remove_library_folder", payload);
            }
        }
        "folder-delete-confirm" => {
            if let Some(Dialog::Delete { id }) = &app.library.dialog {
                let id = id.clone();
                issue(
                    app,
                    Pending::CollectionSave,
                    "edit_collection",
                    json!({"operation":"delete","id":id,"name":"","parent":null}),
                );
            }
        }
        "library-close" => {
            let closed = app.library.dialog.take();
            app.choices.open = None;
            if matches!(closed, Some(Dialog::FolderFailures { .. } | Dialog::BlockedFolders { .. })) {
                // 扫描完成时为报告暂缓了资料确认，关闭后立即接续。
                crate::game_setup::sync(app);
            }
        }
        "batch-toggle" => {
            app.library.batch = !app.library.batch;
            let visible_count = app.library.visible_count;
            clear_selection(&mut app.library);
            app.library.visible_count = visible_count;
        }
        "batch-select" => {
            if app.library.batch && !app.library.checked.remove(value) {
                app.library.checked.insert(value.into());
            }
        }
        "folder-select" => {
            if app.library.batch && !app.library.checked_folders.remove(value) {
                app.library.checked_folders.insert(value.into());
            }
        }
        "card-remove-select" => {
            app.library.batch = true;
            app.library.checked.insert(value.into());
        }
        "folder-remove-select" => {
            app.library.batch = true;
            app.library.checked_folders.insert(value.into());
        }
        "folders-delete-selected" => {
            app.library.dialog = Some(Dialog::DeleteFolders {
                ids: app.library.checked_folders.iter().cloned().collect(),
            });
        }
        "folders-delete-confirm" => {
            if let Some(Dialog::DeleteFolders { ids }) = &app.library.dialog {
                let ids = ids.clone();
                issue(
                    app,
                    Pending::CollectionSave,
                    "delete_collections",
                    json!({"ids": ids}),
                );
            }
        }
        "folder-add-games" => {
            if app.library.collection.as_deref().is_some_and(|id| super::accepts_games(&app.settings.collections, id)) {
                app.library.picker_games.clear();
                app.form.insert("game-query".into(), String::new());
                app.library.dialog = Some(Dialog::AddGames);
            } else {
                crate::state::show_toast(app, galgear_i18n::Message::new("folders.leaf_only"), true);
            }
        }
        "picker-game" => {
            if !app.library.picker_games.remove(value) {
                app.library.picker_games.insert(value.into());
            }
        }
        "picker-games-save" => batch(
            app,
            "add",
            app.library.picker_games.iter().cloned().collect(),
            app.library.collection.clone(),
        ),
        "batch-all" => {
            app.library.checked = matching(&app.catalog, &app.settings, &app.library, &app.page)
                .iter()
                .map(|g| g.id.clone())
                .collect();
            if app.page == "collections" {
                app.library.checked_folders = app
                    .settings
                    .collections
                    .iter()
                    .filter(|f| f.parent == app.library.collection)
                    .map(|f| f.id.clone())
                    .collect();
            }
        }
        "batch-clear" => {
            app.library.checked.clear();
            app.library.checked_folders.clear();
            app.library.batch_failures.clear();
        }
        "collection-picker" => {
            let ids = if value.is_empty() {
                app.library.checked.iter().cloned().collect()
            } else {
                vec![value.into()]
            };
            app.form.insert("folder-query".into(), String::new());
            app.library.dialog = Some(Dialog::Picker { ids });
        }
        "collection-pick" => {
            if let Some(Dialog::Picker { ids }) = &app.library.dialog {
                batch(app, "add", ids.clone(), Some(value.into()));
            }
        }
        "batch-exclude" => {
            app.library.dialog = Some(Dialog::Exclude {
                ids: app.library.checked.iter().cloned().collect(),
            })
        }
        "batch-exclude-confirm" => {
            if let Some(Dialog::Exclude { ids }) = &app.library.dialog {
                batch(app, "exclude", ids.clone(), None);
            }
        }
        "batch-detach" => batch(
            app,
            "detach",
            app.library.checked.iter().cloned().collect(),
            app.library.collection.clone(),
        ),
        "batch-failures" => app.library.dialog = Some(Dialog::Failures),
        "batch-retry" => {
            if let Some((operation, folder)) = app.library.last_batch.clone() {
                batch(
                    app,
                    &operation,
                    app.library
                        .batch_failures
                        .iter()
                        .map(|f| f.id.clone())
                        .collect(),
                    folder,
                );
            }
        }
        "library-warnings" => app.library.dialog = Some(Dialog::Warnings),
        "excluded-open" => {
            app.library.dialog = Some(Dialog::Restore);
            issue(app, Pending::Excluded, "excluded_entries", json!({}));
        }
        "excluded-restore" => batch(app, "restore", vec![value.into()], None),
        "excluded-restore-all" => batch(
            app,
            "restore",
            app.library.excluded.iter().map(|g| g.id.clone()).collect(),
            None,
        ),
        _ => return false,
    }
    true
}
