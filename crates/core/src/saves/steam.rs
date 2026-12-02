//! Associate numeric cloud-save folders only with an AppID supplied by local configuration.
use super::{SaveReport, add, display_path};
use std::{
    collections::BTreeSet,
    fs,
    path::{Path, PathBuf},
};

use crate::steam::identity::app_ids;

fn existing(report: &mut SaveReport, path: PathBuf) {
    report.searched.push(display_path(&path));
    if fs::symlink_metadata(&path)
        .is_ok_and(|metadata| metadata.is_dir() && !metadata.file_type().is_symlink())
    {
        add(report, path, "config", "configured");
    }
}

pub(super) fn discover(folder: &Path, roots: &[(String, PathBuf)], report: &mut SaveReport) {
    let ids = app_ids(folder);
    if ids.is_empty() {
        return;
    }
    let mut userdata = BTreeSet::new();
    for (source, root) in roots {
        match source.as_str() {
            "roaming" => {
                for id in &ids {
                    existing(
                        report,
                        root.join("Goldberg SteamEmu Saves").join(id).join("remote"),
                    );
                }
            }
            "steam" => {
                userdata.insert(root.join("userdata"));
            }
            "steam-userdata" => {
                userdata.insert(root.clone());
            }
            _ => {}
        }
    }
    for steamapps in folder.ancestors().filter(|path| {
        path.file_name()
            .is_some_and(|name| name.eq_ignore_ascii_case("steamapps"))
    }) {
        if let Some(steam) = steamapps.parent() {
            userdata.insert(steam.join("userdata"));
        }
    }
    for root in userdata {
        report.searched.push(display_path(&root));
        for account in fs::read_dir(root)
            .into_iter()
            .flatten()
            .filter_map(Result::ok)
            .take(256)
        {
            if !account
                .file_type()
                .is_ok_and(|kind| kind.is_dir() && !kind.is_symlink())
                || !account
                    .file_name()
                    .to_string_lossy()
                    .bytes()
                    .all(|byte| byte.is_ascii_digit())
            {
                continue;
            }
            for id in &ids {
                existing(report, account.path().join(id).join("remote"));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{catalog, saves};

    #[test]
    fn appid_configuration_associates_only_its_own_numeric_emulator_directory() {
        let root = tempfile::tempdir().unwrap();
        let game = root.path().join("Unrelated display title");
        let roaming = root.path().join("Roaming");
        fs::create_dir_all(game.join("steam_settings")).unwrap();
        fs::write(
            game.join("steam_settings/steam_appid.txt"),
            "\u{feff}424242\r\n",
        )
        .unwrap();
        for id in ["424242", "131313"] {
            let save = roaming
                .join("Goldberg SteamEmu Saves")
                .join(id)
                .join("remote");
            fs::create_dir_all(&save).unwrap();
            fs::write(save.join("chapter.ksd"), b"data").unwrap();
        }
        let game =
            catalog::manual_game(&game.join("Novel.exe"), "Different localized title".into())
                .unwrap();
        let report = saves::discover_in(&game, None, &[("roaming".into(), roaming)]);
        assert_eq!(report.locations.len(), 1);
        assert!(report.locations[0].path.contains("424242"));
    }

    #[test]
    fn steam_userdata_uses_manifest_install_directory_and_all_local_accounts() {
        let root = tempfile::tempdir().unwrap();
        let steam = root.path().join("Steam library");
        let game = steam.join("steamapps/common/Moon Garden");
        fs::create_dir_all(&game).unwrap();
        fs::write(
            steam.join("steamapps/appmanifest_78901.acf"),
            "\"AppState\" { \"appid\" \"78901\" \"installdir\" \"Moon Garden\" }",
        )
        .unwrap();
        for account in ["101", "202"] {
            let save = steam.join("userdata").join(account).join("78901/remote");
            fs::create_dir_all(&save).unwrap();
            fs::write(save.join("slot.sav"), b"save").unwrap();
        }
        let game =
            catalog::manual_game(&game.join("Novel.exe"), "Localized garden".into()).unwrap();
        let report = saves::discover_in(&game, None, &[]);
        assert_eq!(report.locations.len(), 2);
    }

    #[test]
    fn malformed_or_path_like_appids_do_not_escape_the_emulator_root() {
        let root = tempfile::tempdir().unwrap();
        fs::write(root.path().join("steam_appid.txt"), "../../123").unwrap();
        let mut report = SaveReport::default();
        discover(
            root.path(),
            &[("roaming".into(), root.path().to_owned())],
            &mut report,
        );
        assert!(report.locations.is_empty());
    }
}
