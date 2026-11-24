use crate::{paths, store::Store};
use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use std::{collections::HashSet, fs, path::{Path, PathBuf}, sync::{Arc, Mutex}};

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Entry { path: String, original: bool }
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Journal { directory: String, committed: bool, entries: Vec<Entry> }
fn backup(root: &Path, journal: &Journal) -> Result<PathBuf> {
    let id = journal.directory.strip_prefix(".csore_download_tmp/rollback-").context("Invalid patch recovery folder")?;
    ensure!(id.len() == 16 && id.bytes().all(|b| b.is_ascii_hexdigit()), "Invalid patch recovery folder");
    ensure!(journal.entries.len() <= 100_000, "Invalid patch recovery state");
    let mut seen = HashSet::new();
    for entry in &journal.entries {
        paths::within(root, &entry.path)?;
        ensure!(!entry.path.to_ascii_lowercase().starts_with(".csore_download_tmp/") && seen.insert(entry.path.to_lowercase()), "Invalid patch recovery entry");
    }
    paths::within(root, &journal.directory)
}
fn save(root: &Path, journal: Option<&Journal>, store: Option<&Arc<Mutex<Store>>>) -> Result<()> {
    if let Some(store) = store {
        store.lock().unwrap().put(&paths::scope(root)?, "patchCommit", &serde_json::to_value(journal)?)?;
    }
    Ok(())
}
fn rollback(root: &Path, journal: &Journal) -> Result<()> {
    let directory = backup(root, journal)?;
    for (index, entry) in journal.entries.iter().enumerate().rev() {
        let destination = paths::within(root, &entry.path)?;
        let source = paths::within(root, &format!("{}/{index}", journal.directory))?;
        if source.is_file() {
            paths::ensure_directory(destination.parent().context("Invalid recovery path")?)?;
            if destination.exists() { ensure!(destination.is_file(), "A recovery target is not a regular file"); }
            paths::replace(&source, &destination).with_context(|| format!("Could not restore {}. Close apps using the game folder and retry.", entry.path))?;
        } else if !entry.original && destination.exists() {
            ensure!(destination.is_file(), "A recovery target is not a regular file");
            fs::remove_file(&destination)?;
        }
    }
    if directory.exists() { fs::remove_dir_all(directory)?; }
    Ok(())
}
pub fn recover(root: &Path, store: &Arc<Mutex<Store>>) -> Result<()> {
    let value = store.lock().unwrap().get(&paths::scope(root)?, "patchCommit")?;
    let Some(value) = value.filter(|value| !value.is_null()) else { return Ok(()); };
    let journal: Journal = serde_json::from_value(value)?;
    let directory = backup(root, &journal)?;
    if journal.committed {
        if directory.exists() { fs::remove_dir_all(directory)?; }
    } else { rollback(root, &journal)?; }
    save(root, None, Some(store))
}
pub fn commit(root: &Path, replacements: &[(String, PathBuf)], removals: &[PathBuf], store: Option<&Arc<Mutex<Store>>>) -> Result<()> {
    if let Some(store) = store { recover(root, store)?; }
    if replacements.is_empty() && removals.is_empty() { return Ok(()); }
    let mut entries = Vec::new();
    for path in removals {
        let relative = path.strip_prefix(root)?.to_str().context("Unsupported removal path")?.replace('\\', "/");
        ensure!(!path.exists() || path.is_file(), "A removed game file is not a regular file");
        entries.push(Entry { path: relative, original: path.is_file() });
    }
    for (path, _) in replacements {
        let destination = paths::within(root, path)?;
        ensure!(!destination.exists() || destination.is_file(), "A patch destination is not a regular file");
        paths::ensure_directory(destination.parent().context("Invalid patch path")?)?;
        entries.push(Entry { path: path.clone(), original: destination.is_file() });
    }
    let mut journal = Journal { directory: format!(".csore_download_tmp/rollback-{:016x}", rand::random::<u64>()), committed: false, entries };
    let directory = backup(root, &journal)?;
    paths::ensure_directory(directory.parent().unwrap())?;
    fs::create_dir(&directory)?;
    if let Err(error) = save(root, Some(&journal), store) {
        let _ = fs::remove_dir(&directory);
        return Err(error);
    }
    let result = (|| -> Result<()> {
        for (index, entry) in journal.entries.iter().enumerate() {
            let destination = paths::within(root, &entry.path)?;
            if entry.original {
                let saved = paths::within(root, &format!("{}/{index}", journal.directory))?;
                fs::rename(&destination, saved)?;
            }
            if index >= removals.len() {
                paths::replace(&replacements[index - removals.len()].1, &destination)?;
            }
        }
        Ok(())
    })();
    if let Err(error) = result {
        if let Err(recovery) = rollback(root, &journal) {
            bail!("The patch could not finish. Previous files were retained for recovery. Update error: {error:#}; recovery error: {recovery:#}");
        }
        save(root, None, store)?;
        return Err(error.context("The patch could not finish. Previous files were restored; close apps using the folder and retry."));
    }
    journal.committed = true;
    save(root, Some(&journal), store)?;
    fs::remove_dir_all(directory)?;
    save(root, None, store)
}
