//! `QueueManager` 的调度行为集成测试（真实 HTTP mock server）。

mod support;

use aria2rpc_scheduler::rpc_client::Aria2RpcClient;
use aria2rpc_scheduler::scheduler::QueueManager;
use aria2rpc_scheduler::task_manager::TaskManager;
use serde_json::json;
use std::time::Duration;
use support::{sample_task, MockServer};

fn manager(url: &str) -> QueueManager {
    QueueManager::new(TaskManager::new(Aria2RpcClient::new(url, "")))
}

/// 只轮询 1 次、不等待，便于测重试/强制暂停路径。
fn fast_manager(url: &str) -> QueueManager {
    manager(url)
        .with_status_attempts(1)
        .with_poll_delay(Duration::ZERO)
}

fn methods(server: &MockServer) -> Vec<String> {
    server
        .requests()
        .iter()
        .map(|request| request["method"].as_str().unwrap().to_string())
        .collect()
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
    assert_eq!(
        methods(&server),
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

    assert_eq!(
        methods(&server),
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

#[tokio::test]
async fn pause_not_effective_falls_back_to_force_pause() {
    let active = sample_task("active-gid", "active", 1000, 0, 0, "/d", "/d/a.bin", 1000);
    let waiting = sample_task("waiting-gid", "waiting", 1000, 0, 0, "/d", "/d/b.bin", 1000);
    // 普通 pause 之后两次仍是 active：超过重试次数后应改调 forcePause。
    let paused = sample_task("active-gid", "paused", 1000, 0, 0, "/d", "/d/a.bin", 1000);
    let resumed = sample_task("active-gid", "waiting", 1000, 0, 0, "/d", "/d/a.bin", 1000);

    let server = MockServer::start(vec![
        json!([active.clone()]),
        json!([waiting]),
        json!([]),
        json!("active-gid"),
        active.clone(),
        active,
        json!("active-gid"),
        paused,
        json!(0),
        json!("active-gid"),
        resumed,
    ]);

    let mut queue = fast_manager(&server.url());
    let (_tx, mut rx) = tokio::sync::watch::channel(false);
    queue.run(&mut rx).await.expect("run scheduler");

    assert_eq!(
        methods(&server),
        vec![
            "aria2.tellActive",
            "aria2.tellWaiting",
            "aria2.tellStopped",
            "aria2.pause",
            "aria2.tellStatus",
            "aria2.tellStatus",
            "aria2.forcePause",
            "aria2.tellStatus",
            "aria2.changePosition",
            "aria2.unpause",
            "aria2.tellStatus",
        ]
    );
}

#[tokio::test]
async fn stop_is_used_when_pause_and_force_pause_fail() {
    let active = sample_task("active-gid", "active", 1000, 0, 0, "/d", "/d/a.bin", 1000);
    let waiting = sample_task("waiting-gid", "waiting", 1000, 0, 0, "/d", "/d/b.bin", 1000);
    let paused = sample_task("active-gid", "paused", 1000, 0, 0, "/d", "/d/a.bin", 1000);
    let resumed = sample_task("active-gid", "waiting", 1000, 0, 0, "/d", "/d/a.bin", 1000);

    let server = MockServer::start(vec![
        json!([active.clone()]),
        json!([waiting]),
        json!([]),
        // pause 两次仍是 active
        json!("active-gid"),
        active.clone(),
        active.clone(),
        // forcePause 两次仍是 active
        json!("active-gid"),
        active.clone(),
        active,
        // stop 后进入 paused
        json!("active-gid"),
        paused,
        // 停止成功后：移到末尾 → start
        json!(0),
        json!("active-gid"),
        resumed,
    ]);

    let mut queue = fast_manager(&server.url());
    let (_tx, mut rx) = tokio::sync::watch::channel(false);
    queue.run(&mut rx).await.expect("run scheduler");

    assert_eq!(
        methods(&server),
        vec![
            "aria2.tellActive",
            "aria2.tellWaiting",
            "aria2.tellStopped",
            "aria2.pause",
            "aria2.tellStatus",
            "aria2.tellStatus",
            "aria2.forcePause",
            "aria2.tellStatus",
            "aria2.tellStatus",
            "aria2.stop",
            "aria2.tellStatus",
            "aria2.changePosition",
            "aria2.unpause",
            "aria2.tellStatus",
        ]
    );
}

#[tokio::test]
async fn all_pause_methods_fail_skips_task_without_moving_it() {
    let active = sample_task("active-gid", "active", 1000, 0, 0, "/d", "/d/a.bin", 1000);
    let waiting = sample_task("waiting-gid", "waiting", 1000, 0, 0, "/d", "/d/b.bin", 1000);
    // pause / forcePause / stop 之后都仍是 active：放弃该任务，不搬动、不 resume。
    let server = MockServer::start(vec![
        json!([active.clone()]),
        json!([waiting]),
        json!([]),
        json!("active-gid"),
        active.clone(),
        active.clone(),
        json!("active-gid"),
        active.clone(),
        active.clone(),
        json!("active-gid"),
        active.clone(),
        active,
    ]);

    let mut queue = fast_manager(&server.url());
    let (_tx, mut rx) = tokio::sync::watch::channel(false);
    queue.run(&mut rx).await.expect("run scheduler");

    let methods = methods(&server);
    assert!(methods.contains(&"aria2.forcePause".to_string()));
    assert!(methods.contains(&"aria2.stop".to_string()));
    assert!(!methods.contains(&"aria2.changePosition".to_string()));
    assert!(!methods.contains(&"aria2.unpause".to_string()));
}

#[tokio::test]
async fn failed_pause_does_not_block_next_task() {
    let first = sample_task("dead-gid", "active", 1000, 0, 0, "/d", "/d/a.bin", 1000);
    let second = sample_task("alive-gid", "active", 1000, 0, 0, "/d", "/d/b.bin", 1000);
    let waiting = sample_task("waiting-gid", "waiting", 1000, 0, 0, "/d", "/d/c.bin", 1000);
    let paused = sample_task("alive-gid", "paused", 1000, 0, 0, "/d", "/d/b.bin", 1000);
    let resumed = sample_task("alive-gid", "waiting", 1000, 0, 0, "/d", "/d/b.bin", 1000);

    let server = MockServer::start(vec![
        json!([first.clone(), second.clone()]),
        json!([waiting]),
        json!([]),
        // dead-gid：pause / forcePause / stop 全部不生效
        json!("dead-gid"),
        first.clone(),
        first.clone(),
        json!("dead-gid"),
        first.clone(),
        first.clone(),
        json!("dead-gid"),
        first.clone(),
        first,
        // alive-gid：普通 pause 就生效
        json!("alive-gid"),
        paused,
        json!(0),
        json!("alive-gid"),
        resumed,
    ]);

    let mut queue = fast_manager(&server.url());
    let (_tx, mut rx) = tokio::sync::watch::channel(false);
    queue.run(&mut rx).await.expect("run scheduler");

    let requests = server.requests();
    // dead-gid 三种手段都失败被放弃：不搬、不 resume；alive-gid 正常交换。
    let position = requests
        .iter()
        .find(|request| request["method"] == "aria2.changePosition")
        .expect("alive-gid should be moved");
    assert_eq!(position["params"][0], "alive-gid");

    let unpause: Vec<&serde_json::Value> = requests
        .iter()
        .filter(|request| request["method"] == "aria2.unpause")
        .collect();
    assert_eq!(unpause.len(), 1);
    assert_eq!(unpause[0]["params"][0], "alive-gid");
}
