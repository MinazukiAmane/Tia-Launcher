use md5::{Digest, Md5};
use std::{
    io::{Cursor, Write},
    sync::Arc,
};
use tia_launcher::{
    game::{Control, Progress, archive},
    manifest::ManifestFile,
};
fn md5(bytes: &[u8]) -> String {
    hex::encode(Md5::digest(bytes))
}
#[test]
fn retry_skips_outputs_already_at_the_target_hash_without_reading_the_delta() {
    let root = tempfile::tempdir().unwrap();
    std::fs::create_dir(root.path().join("Bin")).unwrap();
    let output = b"already patched";
    std::fs::write(root.path().join("Bin/client.exe"), output).unwrap();
    let manifest = serde_json::json!({"entries":[{"path":"Bin/client.exe","action":"modified","old_md5":md5(b"old client"),"new_md5":md5(output),"size":output.len(),"delta_file":"not-present.bsdiff"}]});
    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    zip.start_file("manifest.json", zip::write::SimpleFileOptions::default())
        .unwrap();
    zip.write_all(manifest.to_string().as_bytes()).unwrap();
    let part = root.path().join("patch.zip");
    std::fs::write(&part, zip.finish().unwrap().into_inner()).unwrap();
    let target = ManifestFile {
        path: "Bin/client.exe".into(),
        md5: md5(output),
        size: output.len() as u64,
        url: None,
    };
    let progress: Progress = Arc::new(|_, _, _| {});
    let cache = archive::patch(
        &[part],
        root.path(),
        "csore_global",
        &[target],
        &[],
        &Control::default(),
        &progress,
    )
    .unwrap();
    assert_eq!(
        std::fs::read(root.path().join("Bin/client.exe")).unwrap(),
        output
    );
    assert!(cache.contains_key("Bin/client.exe"));
}

#[cfg(any(feature = "desktop", feature = "patch-worker"))]
#[test]
fn child_worker_prepares_verified_output_without_changing_the_installation() {
    use std::{
        io::BufRead,
        process::{Command, Stdio},
    };
    let temporary = tempfile::tempdir().unwrap();
    let root = temporary.path().canonicalize().unwrap();
    let stage = root.join(".csore_download_tmp/stage-0123456789abcdef");
    std::fs::create_dir_all(&stage).unwrap();
    let wanted = b"verified client";
    let digest = md5(wanted);
    let mut archive = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let options = zip::write::SimpleFileOptions::default();
    archive.start_file("manifest.json", options).unwrap();
    write!(archive, "{}", serde_json::json!({"entries":[{"path":"client.exe","action":"added","new_md5":digest,"size":wanted.len()}]})).unwrap();
    archive.start_file("client.exe", options).unwrap();
    archive.write_all(wanted).unwrap();
    let part = root.join("patch.zip");
    std::fs::write(&part, archive.finish().unwrap().into_inner()).unwrap();
    #[cfg(feature = "patch-worker")]
    let executable = env!("CARGO_BIN_EXE_tia-patch-worker");
    #[cfg(not(feature = "patch-worker"))]
    let executable = env!("CARGO_BIN_EXE_tia-launcher");
    let mut child = Command::new(executable)
        .arg("--patch-worker")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = child.stdin.take().unwrap();
    writeln!(
        input,
        "{}",
        serde_json::json!({
            "parts":[part], "root":root, "game":"csore_global",
            "target":[{"path":"client.exe","md5":digest,"size":wanted.len(),"url":null}],
            "old":[], "stage":stage
        })
    )
    .unwrap();
    let output = std::io::BufReader::new(child.stdout.take().unwrap());
    let events: Vec<serde_json::Value> = output
        .lines()
        .map(|line| serde_json::from_str(&line.unwrap()).unwrap())
        .collect();
    assert!(child.wait().unwrap().success());
    assert!(events.last().unwrap().get("Done").is_some(), "{events:?}");
    assert_eq!(std::fs::read(stage.join("file-0")).unwrap(), wanted);
    assert!(!root.join("client.exe").exists());
}
