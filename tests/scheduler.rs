//! `QueueManager` 的调度行为集成测试（真实 HTTP mock server）。

mod support;

use aria2rpc_scheduler::rpc_client::Aria2RpcClient;
use aria2rpc_scheduler::scheduler::QueueManager;
use aria2rpc_scheduler::task_manager::TaskManager;
use serde_json::json;
use support::{sample_task, MockServer};

fn manager(url: &str) -> QueueManager {
    QueueManager::new(TaskManager::new(Aria2RpcClient::new(url, "")))
}

#[tokio::test]
async fn stalled_active_task_is_paused_moved_and_resumed() {
    let active = sample_task("active-gid", "active", 1000, 0, 0, "/d", "/d/a.bin", 1000);
    let waiting = sample_task("waiting-gid", "waiting", 1000, 0, 0, "/d", "/d/b.bin", 1000);
    let paused = sample_task("active-gid", "paused", 1000, 0, 0, "/d", "/d/a.bin", 1000);
    let resumed = sample_task("active-gid", "active", 1000, 0, 0, "/d", "/d/a.bin", 1000);

    let server = MockServer::start(vec![
        json!([active]),
        json!([waiting]),
        json!([]),
        json!("active-gid"),
        paused,
        json!(0),
        json!("active-gid"),
        resumed,
    ]);

    let mut queue = manager(&server.url());
    let (_tx, mut rx) = tokio::sync::watch::channel(false);
    queue.run(&mut rx).await.expect("run scheduler");

    let requests = server.requests();
    let methods: Vec<&str> = requests
        .iter()
        .map(|request| request["method"].as_str().unwrap())
        .collect();
    assert_eq!(
        methods,
        vec![
            "aria2.tellActive",
            "aria2.tellWaiting",
            "aria2.tellStopped",
            "aria2.pause",
            "aria2.tellStatus",
            "aria2.changePosition",
            "aria2.unpause",
            "aria2.tellStatus",
        ]
    );

    let position = &requests[5]["params"];
    assert_eq!(position[0], "active-gid");
    assert_eq!(position[1], 0);
    assert_eq!(position[2], "POS_END");
}

#[tokio::test]
async fn progressing_task_is_not_swapped() {
    let active = sample_task(
        "active-gid",
        "active",
        1000,
        100,
        10,
        "/d",
        "/d/a.bin",
        1000,
    );
    let waiting = sample_task("waiting-gid", "waiting", 1000, 0, 0, "/d", "/d/b.bin", 1000);

    let server = MockServer::start(vec![json!([active]), json!([waiting]), json!([])]);

    let mut queue = manager(&server.url());
    let (_tx, mut rx) = tokio::sync::watch::channel(false);
    queue.run(&mut rx).await.expect("run scheduler");

    let methods: Vec<String> = server
        .requests()
        .iter()
        .map(|request| request["method"].as_str().unwrap().to_string())
        .collect();
    assert_eq!(
        methods,
        vec!["aria2.tellActive", "aria2.tellWaiting", "aria2.tellStopped"]
    );
}

#[tokio::test]
async fn no_waiting_tasks_skips_update() {
    let active = sample_task("active-gid", "active", 1000, 0, 0, "/d", "/d/a.bin", 1000);

    let server = MockServer::start(vec![json!([active]), json!([]), json!([])]);

    let mut queue = manager(&server.url());
    let (_tx, mut rx) = tokio::sync::watch::channel(false);
    queue.run(&mut rx).await.expect("run scheduler");

    assert_eq!(server.requests().len(), 3);
}

#[tokio::test]
async fn shutdown_stops_waiting_for_paused_status() {
    let active = sample_task("active-gid", "active", 1000, 0, 0, "/d", "/d/a.bin", 1000);
    let waiting = sample_task("waiting-gid", "waiting", 1000, 0, 0, "/d", "/d/b.bin", 1000);
    // 状态始终是 active，pause 之后条件永远不满足；用 shutdown 中断轮询。
    let still_active = sample_task("active-gid", "active", 1000, 0, 0, "/d", "/d/a.bin", 1000);

    let server = MockServer::start(vec![
        json!([active]),
        json!([waiting]),
        json!([]),
        json!("active-gid"),
        still_active.clone(),
        still_active.clone(),
        still_active,
    ]);

    let mut queue = manager(&server.url());
    let (tx, mut rx) = tokio::sync::watch::channel(false);
    tokio::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        let _ = tx.send(true);
    });

    let started = std::time::Instant::now();
    queue.run(&mut rx).await.expect("run scheduler");
    assert!(started.elapsed() < std::time::Duration::from_secs(5));
}
