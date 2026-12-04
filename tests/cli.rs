mod support;

use serde_json::json;
use support::{run_cli, sample_task, MockServer};

fn run(port: u16, args: &[&str]) -> std::process::Output {
    let port = port.to_string();
    let mut all = vec![
        "--host",
        "http://127.0.0.1",
        "--port",
        port.as_str(),
        "--token",
        "",
    ];
    all.extend_from_slice(args);
    run_cli(&all)
}

fn stdout(output: &std::process::Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

#[test]
fn list_defaults_to_active_tasks() {
    let active = sample_task(
        "active-gid",
        "active",
        1000,
        500,
        100,
        "/downloads",
        "/downloads/file.bin",
        1000,
    );
    let waiting = sample_task(
        "waiting-gid",
        "waiting",
        2000,
        0,
        0,
        "/downloads",
        "/downloads/other.iso",
        2000,
    );
    let server = MockServer::start(vec![json!([active]), json!([waiting]), json!([])]);

    let output = run(server.port(), &["list"]);
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );

    let stdout = stdout(&output);
    let lines: Vec<&str> = stdout.lines().collect();
    assert_eq!(lines.len(), 1, "stdout = {stdout}");
    assert!(lines[0].starts_with("active-gid"), "line = {}", lines[0]);
    assert!(lines[0].contains("50.00%"));
    assert!(lines[0].contains("file.bin"));
    assert!(!stdout.contains("waiting-gid"));
}

#[test]
fn list_all_shows_every_status() {
    let active = sample_task(
        "active-gid",
        "active",
        1000,
        500,
        100,
        "/d",
        "/d/a.bin",
        1000,
    );
    let waiting = sample_task("waiting-gid", "waiting", 2000, 0, 0, "/d", "/d/b.bin", 2000);
    let stopped = sample_task(
        "stopped-gid",
        "complete",
        3000,
        3000,
        0,
        "/d",
        "/d/c.bin",
        3000,
    );
    let server = MockServer::start(vec![json!([active]), json!([waiting]), json!([stopped])]);

    let output = run(server.port(), &["list", "-a"]);
    assert!(output.status.success());
    let stdout = stdout(&output);
    assert_eq!(stdout.lines().count(), 3, "stdout = {stdout}");
    assert!(stdout.contains("active-gid"));
    assert!(stdout.contains("waiting-gid"));
    assert!(stdout.contains("stopped-gid"));
}

#[test]
fn add_sends_add_uri_and_prints_gid() {
    let server = MockServer::start(vec![json!("gid-123")]);

    let output = run(server.port(), &["add", "http://example.com/file"]);
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );

    let stdout = stdout(&output);
    assert!(stdout.contains("Create task gid-123"), "stdout = {stdout}");
    assert!(stdout.contains("Estimated file size (torrent): 0.0 bytes"));

    let requests = server.requests();
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0]["method"], "aria2.addUri");
    assert_eq!(requests[0]["params"][0], json!(["http://example.com/file"]));
    assert_eq!(requests[0]["params"][1]["continue"], "true");
}

#[test]
fn add_dry_run_does_not_talk_to_rpc() {
    let output = run_cli(&["add", "--dry-run", "http://example.com/file"]);
    assert!(output.status.success());
    assert_eq!(
        stdout(&output),
        "Estimated file size (torrent): 0.0 bytes\n"
    );
}

#[test]
fn info_prints_python_style_fields() {
    let task = sample_task(
        "gid-1",
        "active",
        1000,
        500,
        100,
        "/downloads",
        "/downloads/file.bin",
        1000,
    );
    let server = MockServer::start(vec![task]);

    let output = run(server.port(), &["info", "gid-1"]);
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );

    let stdout = stdout(&output);
    assert!(stdout.contains("+ name=file.bin"), "stdout = {stdout}");
    assert!(stdout.contains("  - error_code=task.error_code='0'"));
    assert!(stdout.contains("  - dir=/downloads"));
    assert!(stdout.contains("  - root_files_paths=['/downloads/file.bin']"));
    assert!(stdout.contains("50.00%"));
}

#[test]
fn remove_complete_task_purges_result() {
    let task = sample_task(
        "gid-1",
        "complete",
        1000,
        1000,
        0,
        "/downloads",
        "/downloads/file.bin",
        1000,
    );
    let server = MockServer::start(vec![task, json!("OK")]);

    let output = run(server.port(), &["remove", "gid-1"]);
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(stdout(&output), "r=True\n");

    let requests = server.requests();
    assert_eq!(requests.len(), 2);
    assert_eq!(requests[0]["method"], "aria2.tellStatus");
    assert_eq!(requests[1]["method"], "aria2.removeDownloadResult");
}

#[test]
fn add_torrent_dry_run_filters_files() {
    let dir = std::env::temp_dir().join(format!("aria2rpc-torrent-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let torrent = dir.join("sample.torrent");
    std::fs::write(
        &torrent,
        b"d4:infod4:name3:dir5:filesld6:lengthi10e4:pathl5:a.txteed6:lengthi20e4:pathl3:sub5:b.txteeeee",
    )
    .unwrap();
    let exclude = dir.join("exclude.yml");
    std::fs::write(&exclude, "remove: |\n  sub/*\n").unwrap();

    let output = run_cli(&[
        "add",
        "--dry-run",
        "-x",
        exclude.to_str().unwrap(),
        torrent.to_str().unwrap(),
    ]);
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );

    let stdout = stdout(&output);
    assert!(
        stdout.contains(&format!("add {}", torrent.display())),
        "stdout = {stdout}"
    );
    assert!(stdout.contains("+ \"a.txt\" (file_length=10)"));
    assert!(stdout.contains("- \"sub/b.txt\" (file_length=20)"));
    assert!(stdout.contains("Estimated file size (torrent): 10.0 bytes"));
    assert!(!stdout.contains("Create task"));

    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn remove_active_task_deletes_control_file() {
    let dir = std::env::temp_dir().join(format!("aria2rpc-remove-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("file.bin");
    std::fs::write(&file, b"data").unwrap();
    let control = dir.join("file.bin.aria2");
    std::fs::write(&control, b"control").unwrap();

    let task = sample_task(
        "gid-1",
        "active",
        1000,
        0,
        0,
        dir.to_str().unwrap(),
        file.to_str().unwrap(),
        1000,
    );
    let server = MockServer::start(vec![task, json!("gid-1"), json!("OK")]);

    let output = run(server.port(), &["remove", "gid-1"]);
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(stdout(&output), "r=True\n");

    let methods: Vec<String> = server
        .requests()
        .iter()
        .map(|request| request["method"].as_str().unwrap_or("").to_string())
        .collect();
    assert_eq!(
        methods,
        [
            "aria2.tellStatus",
            "aria2.remove",
            "aria2.removeDownloadResult"
        ]
    );
    assert!(!control.exists(), "control file should be deleted");

    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn pause_all_prints_python_bool() {
    let server = MockServer::start(vec![json!("OK")]);

    let output = run(server.port(), &["pause-all"]);
    assert!(output.status.success());
    assert_eq!(stdout(&output), "True\n");
    assert_eq!(server.requests()[0]["method"], "aria2.pauseAll");
}

#[test]
fn save_session_prints_rpc_result() {
    let server = MockServer::start(vec![json!("OK")]);

    let output = run(server.port(), &["save-session"]);
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(stdout(&output), "OK\n");
    assert_eq!(server.requests()[0]["method"], "aria2.saveSession");
}
