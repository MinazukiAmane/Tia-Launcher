use std::{fs,sync::{Arc,Mutex}};
use tia_launcher::{store::Store,paths,game::transaction};
#[test]
fn failed_commit_restores_replaced_and_removed_files() {
 let temp=tempfile::tempdir().unwrap();let root=temp.path().join("game");fs::create_dir(&root).unwrap();
 fs::write(root.join("first"),b"old first").unwrap();fs::write(root.join("second"),b"old second").unwrap();fs::write(root.join("removed"),b"keep if failure").unwrap();
 let staged=temp.path().join("new");fs::write(&staged,b"new first").unwrap();
 let store=Arc::new(Mutex::new(Store::open(&temp.path().join("profile"),&[9;32]).unwrap()));
 assert!(transaction::commit(&root,&[("first".into(),staged),("second".into(),temp.path().join("missing-stage"))],&[root.join("removed")],Some(&store)).is_err());
 assert_eq!(fs::read(root.join("first")).unwrap(),b"old first");
 assert_eq!(fs::read(root.join("second")).unwrap(),b"old second");
 assert_eq!(fs::read(root.join("removed")).unwrap(),b"keep if failure");
}
#[test]
fn restart_recovers_an_interrupted_commit_from_authenticated_state() {
 let temp=tempfile::tempdir().unwrap();let root=temp.path().join("game");fs::create_dir(&root).unwrap();
 let directory=".csore_download_tmp/rollback-0123456789abcdef";fs::create_dir_all(root.join(directory)).unwrap();
 fs::write(root.join(directory).join("0"),b"old").unwrap();fs::write(root.join("client"),b"new").unwrap();fs::write(root.join("unrelated"),b"user file").unwrap();
 let profile=temp.path().join("profile");
 let journal=serde_json::json!({"directory":directory,"committed":false,"entries":[{"path":"client","original":true}]});
 {let store=Store::open(&profile,&[9;32]).unwrap();store.put(&paths::scope(&root).unwrap(),"patchCommit",&journal).unwrap();}
 let store=Arc::new(Mutex::new(Store::open(&profile,&[9;32]).unwrap()));
 transaction::recover(&root,&store).unwrap();
 assert_eq!(fs::read(root.join("client")).unwrap(),b"old");assert_eq!(fs::read(root.join("unrelated")).unwrap(),b"user file");assert!(!root.join(directory).exists());
}
#[test]
fn recovery_never_accepts_paths_outside_the_game_or_an_unowned_backup_folder() {
 let temp=tempfile::tempdir().unwrap();let root=temp.path().join("game");fs::create_dir(&root).unwrap();let outside=temp.path().join("outside");fs::write(&outside,b"user file").unwrap();
 let store=Arc::new(Mutex::new(Store::open(&temp.path().join("profile"),&[9;32]).unwrap()));
 store.lock().unwrap().put(&paths::scope(&root).unwrap(),"patchCommit",&serde_json::json!({"directory":"../outside","committed":true,"entries":[]})).unwrap();
 assert!(transaction::recover(&root,&store).is_err());assert_eq!(fs::read(outside).unwrap(),b"user file");
}

#[test]
fn committed_recovery_keeps_updated_files_and_removes_backups() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("game");
    let directory = ".csore_download_tmp/rollback-0123456789abcdef";
    fs::create_dir_all(root.join(directory)).unwrap();
    fs::write(root.join(directory).join("0"), b"old").unwrap();
    fs::write(root.join("client"), b"new").unwrap();
    let store = Arc::new(Mutex::new(Store::open(&temp.path().join("profile"), &[9; 32]).unwrap()));
    store.lock().unwrap().put(&paths::scope(&root).unwrap(), "patchCommit", &serde_json::json!({
        "directory": directory, "committed": true,
        "entries": [{"path": "client", "original": true}]
    })).unwrap();
    transaction::recover(&root, &store).unwrap();
    transaction::recover(&root, &store).unwrap();
    assert_eq!(fs::read(root.join("client")).unwrap(), b"new");
    assert!(!root.join(directory).exists());
}

#[test]
fn failed_commit_removes_new_files_and_restores_deleted_files() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("game");
    fs::create_dir(&root).unwrap();
    fs::write(root.join("removed"), b"original").unwrap();
    let staged = temp.path().join("staged");
    fs::write(&staged, b"new").unwrap();
    let store = Arc::new(Mutex::new(Store::open(&temp.path().join("profile"), &[9; 32]).unwrap()));
    assert!(transaction::commit(&root, &[
        ("added".into(), staged),
        ("missing".into(), temp.path().join("absent")),
    ], &[root.join("removed")], Some(&store)).is_err());
    assert!(!root.join("added").exists());
    assert_eq!(fs::read(root.join("removed")).unwrap(), b"original");
    transaction::recover(&root, &store).unwrap();
}
