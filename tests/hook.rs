mod support;

use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};
use support::MockServer;

fn temp_dir(tag: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!(
        "aria2-hook-it-{tag}-{}-{nanos}",
        std::process::id()
    ));
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn run_hook(port: u16, gid: &str, destination: &str) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_on-download-complete"))
        .args([
            "--host",
            "http://127.0.0.1",
            "--port",
            &port.to_string(),
            "--token",
            "",
            gid,
            "1",
            destination,
        ])
        .output()
        .expect("run on-download-complete")
}

fn task(dir: &Path, file: &Path, status: &str) -> Value {
    json!({
        "gid": "hook-gid",
        "status": status,
        "totalLength": "5",
        "completedLength": "5",
        "uploadLength": "0",
        "downloadSpeed": "0",
        "uploadSpeed": "0",
        "dir": dir.to_string_lossy(),
        "files": [{
            "index": "1",
            "path": file.to_string_lossy(),
            "length": "5",
            "completedLength": "5",
            "selected": "true",
            "uris": []
        }],
        "errorCode": "0",
        "errorMessage": ""
    })
}

#[test]
fn metadata_task_is_purged() {
    let server = MockServer::start(vec![
        json!({
            "gid": "meta-gid",
            "status": "complete",
            "totalLength": "0",
            "completedLength": "0",
            "dir": "/downloads/.tmp",
            "files": [{
                "index": "1",
                "path": "[METADATA]abc",
                "length": "0",
                "selected": "true"
            }],
            "errorCode": "0",
            "errorMessage": ""
        }),
        json!("OK"),
    ]);

    let output = run_hook(server.port(), "meta-gid", "/ignored");
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(String::from_utf8_lossy(&output.stdout).contains("+ [METADATA]abc"));

    let requests = server.requests();
    assert_eq!(requests.len(), 2);
    assert_eq!(requests[1]["method"], "aria2.removeDownloadResult");
    let params = requests[1]["params"].as_array().unwrap();
    assert_eq!(params.last().unwrap(), "meta-gid");
}

#[test]
fn tmp_task_moves_root_and_deletes_control_file() {
    let root = temp_dir("move");
    let tmp = root.join(".tmp");
    fs::create_dir_all(&tmp).unwrap();
    fs::write(tmp.join("show.bin"), b"hello").unwrap();
    fs::write(tmp.join("show.bin.aria2"), b"control").unwrap();

    let server = MockServer::start(vec![task(&tmp, &tmp.join("show.bin"), "complete")]);
    let output = run_hook(server.port(), "hook-gid", &root.to_string_lossy());
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );

    assert_eq!(fs::read(root.join("show.bin")).unwrap(), b"hello");
    assert!(!tmp.join("show.bin").exists());
    assert!(!tmp.join("show.bin.aria2").exists());
    assert_eq!(server.requests().len(), 1);

    fs::remove_dir_all(&root).unwrap();
}

#[test]
fn conflict_uses_rsync_and_preserves_destination_content() {
    if !Path::new("/usr/bin/rsync").exists() {
        return;
    }

    let root = temp_dir("merge");
    let tmp = root.join(".tmp");
    fs::create_dir_all(&tmp).unwrap();
    // 长度不同，确保 rsync 的 quick-check 不会因为大小/时间相同而跳过。
    fs::write(root.join("show.bin"), b"old").unwrap();
    fs::write(tmp.join("show.bin"), b"new-content").unwrap();

    let server = MockServer::start(vec![task(&tmp, &tmp.join("show.bin"), "complete")]);
    let output = run_hook(server.port(), "hook-gid", &root.to_string_lossy());
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );

    assert_eq!(fs::read(root.join("show.bin")).unwrap(), b"new-content");
    assert!(!tmp.join("show.bin").exists());

    fs::remove_dir_all(&root).unwrap();
}
