use crate::{keystore, paths, store::Store};
use anyhow::{Context, Result, bail};
use std::{
    fs,
    path::{Path, PathBuf},
};

pub const REMOVE_DATA_FLAG: &str = "--tia-delete-launcher-data";
pub fn validate(directory: &Path, allowed: &Path) -> Result<()> {
    let info = fs::symlink_metadata(directory)?;
    if paths::linked(&info) || !info.is_dir() {
        bail!("The launcher data folder could not be confirmed.")
    }
    if fs::canonicalize(directory)? != fs::canonicalize(allowed)? {
        bail!("Only the current user's launcher data can be removed.")
    }
    let key = zeroize::Zeroizing::new(keystore::load_key(directory)?);
    let store = Store::open(directory, &key)?;
    if store.has_installation_under(&fs::canonicalize(directory)?)? {
        bail!("Move the game outside the launcher data folder before removing saved data.")
    }
    Ok(())
}
pub fn expected(profile: &Path) -> Result<PathBuf> {
    let root = dirs::config_dir().context("The current user's data folder is unavailable")?;
    let normal = root.join("tia-launcher-bootstrap");
    #[cfg(debug_assertions)]
    if profile
        .file_name()
        .is_some_and(|name| name == "tia-launcher-uninstall-test")
    {
        return Ok(root.join("tia-launcher-uninstall-test"));
    }
    let _ = profile;
    Ok(normal)
}
pub fn cleanup(directory: &Path) -> Result<()> {
    let allowed = expected(directory)?;
    if !directory.exists() {
        return Ok(());
    }
    validate(directory, &allowed)?;
    fs::remove_dir_all(directory)?;
    Ok(())
}

pub fn remove_tracked_games(executable: &Path) -> Result<()> {
    let profile = expected(Path::new(""))?;
    if !profile.join("launcher.tauri.key").is_file() {
        return Ok(());
    }
    let key = zeroize::Zeroizing::new(keystore::load_key(&profile)?);
    let store = std::sync::Arc::new(std::sync::Mutex::new(Store::open(&profile, &key)?));
    remove_from_store(&profile, executable, &store)
}

fn remove_from_store(
    profile: &Path,
    executable: &Path,
    store: &std::sync::Arc<std::sync::Mutex<Store>>,
) -> Result<()> {
    let launcher = fs::canonicalize(executable)?;
    let profile = fs::canonicalize(profile)?;
    let installations = store.lock().unwrap().tracked_installations()?;
    let mut plans = Vec::new();
    for (scope, installation) in installations {
        let directory = PathBuf::from(&installation.install_dir);
        if installation.files.is_empty() || !directory.try_exists()? {
            continue;
        }
        let root = fs::canonicalize(&directory)?;
        let home = dirs::home_dir().and_then(|path| fs::canonicalize(path).ok());
        if !directory.is_absolute()
            || paths::scope(&root)? != scope
            || root.parent().is_none()
            || home.as_ref().is_some_and(|home| home.starts_with(&root))
            || launcher.starts_with(&root)
            || profile.starts_with(&root)
            || root.starts_with(&profile)
        {
            bail!("A game folder could not be confirmed. Its files were kept.")
        }
        crate::game::transaction::recover(&root, store)?;
        let mut removals = Vec::new();
        let canonical = installation
            .files
            .iter()
            .any(|file| file.path == "Bin/renderer.dll");
        for file in installation.files {
            if !crate::game::verify::ignored(&file.path, &installation.game_biz, canonical) {
                let path = paths::within(&root, &file.path)?;
                match fs::symlink_metadata(&path) {
                    Ok(info) if info.is_file() && !paths::linked(&info) => removals.push(path),
                    Ok(_) => bail!("A tracked game path is no longer a regular file."),
                    Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                    Err(error) => return Err(error.into()),
                }
            }
        }
        for name in [".csore_install.json", ".csore_verify_cache.json"] {
            let path = paths::within(&root, name)?;
            if path.is_file() {
                removals.push(path);
            }
        }
        plans.push((root, scope, removals));
    }
    for (root, scope, removals) in plans {
        crate::game::transaction::commit(&root, &[], &removals, Some(store))
            .context("Could not remove a game file. Close the game and try again.")?;
        store
            .lock()
            .unwrap()
            .put(&scope, "install", &serde_json::Value::Null)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    #[test]
    fn optional_game_removal_keeps_custom_files_and_launcher_preferences() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let profile = temp.path().join("profile");
        let root = temp.path().join("game");
        fs::create_dir(&root)?;
        let exe = temp.path().join("launcher.exe");
        fs::write(&exe, b"launcher")?;
        fs::write(root.join("tracked.bin"), b"game file")?;
        fs::write(root.join("custom.cfg"), b"player file")?;
        let store = Arc::new(Mutex::new(Store::open(&profile, &[7; 32])?));
        let scope = paths::scope(&root)?;
        store.lock().unwrap().put(
            &scope,
            "install",
            &serde_json::json!({
                "gameBiz": "csore_global", "version": "1", "installDir": root,
                "files": [{"path": "tracked.bin", "md5": "unused"}],
            }),
        )?;
        store.lock().unwrap().put(
            "launcher",
            "preferences",
            &serde_json::json!({"theme":"dark"}),
        )?;
        remove_from_store(&profile, &exe, &store)?;
        assert!(!root.join("tracked.bin").exists());
        assert_eq!(fs::read(root.join("custom.cfg"))?, b"player file");
        assert!(
            store
                .lock()
                .unwrap()
                .get(&scope, "install")?
                .unwrap()
                .is_null()
        );
        assert_eq!(
            store
                .lock()
                .unwrap()
                .get("launcher", "preferences")?
                .unwrap()["theme"],
            "dark"
        );
        Ok(())
    }
}
