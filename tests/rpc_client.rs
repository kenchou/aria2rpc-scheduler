mod support;

use aria2rpc_scheduler::rpc_client::Aria2RpcClient;
use serde_json::json;
use std::collections::HashMap;

#[tokio::test]
async fn tell_active_sends_token_first() {
    let server = support::MockServer::start(vec![json!([])]);
    let client = Aria2RpcClient::new(server.url(), "secret");

    let tasks = client.tell_active().await.expect("tell_active");
    assert!(tasks.is_empty());

    let requests = server.requests();
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0]["method"], "aria2.tellActive");
    assert_eq!(requests[0]["params"], json!(["token:secret"]));
}

#[tokio::test]
async fn add_uri_sends_options_without_token() {
    let server = support::MockServer::start(vec![json!("gid-1")]);
    let client = Aria2RpcClient::new(server.url(), "");
    let options = HashMap::from([("dir".to_string(), "/tmp".to_string())]);

    let gid = client
        .add_uri(&["http://example.com/a".to_string()], &options)
        .await
        .expect("add_uri");
    assert_eq!(gid, "gid-1");

    let requests = server.requests();
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0]["method"], "aria2.addUri");
    assert_eq!(requests[0]["params"][0], json!(["http://example.com/a"]));
    assert_eq!(requests[0]["params"][1], json!({"dir": "/tmp"}));
}

#[tokio::test]
async fn tell_waiting_includes_range_after_token() {
    let server = support::MockServer::start(vec![json!([])]);
    let client = Aria2RpcClient::new(server.url(), "t");

    client.tell_waiting(0, 1000).await.expect("tell_waiting");

    let requests = server.requests();
    assert_eq!(requests[0]["method"], "aria2.tellWaiting");
    assert_eq!(requests[0]["params"], json!(["token:t", 0, 1000]));
}
