//! 集成测试共用的小型 JSON-RPC mock 服务器。

#![allow(dead_code)]

use serde_json::{json, Value};
use std::collections::VecDeque;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

pub struct MockServer {
    port: u16,
    pub requests: Arc<Mutex<Vec<Value>>>,
    shutdown: Arc<AtomicBool>,
    handle: Option<thread::JoinHandle<()>>,
}

impl MockServer {
    /// 按顺序返回给定的 `result`；请求数超过队列时返回 `null`。
    pub fn start(results: Vec<Value>) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind mock server");
        listener.set_nonblocking(true).expect("set nonblocking");
        let port = listener.local_addr().expect("local addr").port();

        let requests = Arc::new(Mutex::new(Vec::new()));
        let results = Arc::new(Mutex::new(VecDeque::from(results)));
        let shutdown = Arc::new(AtomicBool::new(false));

        let handle = {
            let requests = Arc::clone(&requests);
            let results = Arc::clone(&results);
            let shutdown = Arc::clone(&shutdown);
            thread::spawn(move || {
                while !shutdown.load(Ordering::Relaxed) {
                    match listener.accept() {
                        Ok((mut stream, _)) => {
                            // macOS 上 accept 出来的 socket 可能继承 non-blocking，
                            // 不显式改回阻塞模式会在请求尚未到达时读到 WouldBlock 并断开。
                            let _ = stream.set_nonblocking(false);
                            let body = read_body(&mut stream);
                            let Ok(payload) = serde_json::from_slice::<Value>(&body) else {
                                continue;
                            };
                            requests.lock().unwrap().push(payload.clone());

                            let result = results.lock().unwrap().pop_front().unwrap_or(Value::Null);
                            let id = payload.get("id").cloned().unwrap_or(json!(1));
                            let response = json!({
                                "jsonrpc": "2.0",
                                "id": id,
                                "result": result,
                            });
                            write_response(&mut stream, &response);
                        }
                        Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                            thread::sleep(Duration::from_millis(2));
                        }
                        Err(_) => break,
                    }
                }
            })
        };

        Self {
            port,
            requests,
            shutdown,
            handle: Some(handle),
        }
    }

    pub fn port(&self) -> u16 {
        self.port
    }

    pub fn url(&self) -> String {
        format!("http://127.0.0.1:{}/jsonrpc", self.port)
    }

    pub fn requests(&self) -> Vec<Value> {
        self.requests.lock().unwrap().clone()
    }
}

impl Drop for MockServer {
    fn drop(&mut self) {
        self.shutdown.store(true, Ordering::Relaxed);
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

fn read_body(stream: &mut TcpStream) -> Vec<u8> {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
    let mut buffer = Vec::new();
    let mut chunk = [0u8; 1024];

    let header_end = loop {
        let read = match stream.read(&mut chunk) {
            Ok(0) | Err(_) => return Vec::new(),
            Ok(read) => read,
        };
        buffer.extend_from_slice(&chunk[..read]);
        if let Some(position) = find_subslice(&buffer, b"\r\n\r\n") {
            break position + 4;
        }
    };

    let headers = String::from_utf8_lossy(&buffer[..header_end]);
    let content_length = headers
        .lines()
        .find_map(|line| {
            let (name, value) = line.split_once(':')?;
            if name.eq_ignore_ascii_case("content-length") {
                value.trim().parse::<usize>().ok()
            } else {
                None
            }
        })
        .unwrap_or(0);

    while buffer.len() < header_end + content_length {
        let read = match stream.read(&mut chunk) {
            Ok(0) | Err(_) => break,
            Ok(read) => read,
        };
        buffer.extend_from_slice(&chunk[..read]);
    }

    let end = (header_end + content_length).min(buffer.len());
    buffer[header_end..end].to_vec()
}

fn write_response(stream: &mut TcpStream, response: &Value) {
    let body = serde_json::to_vec(response).expect("serialize response");
    let header = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    let _ = stream.write_all(header.as_bytes());
    let _ = stream.write_all(&body);
    let _ = stream.flush();
}

fn find_subslice(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack
        .windows(needle.len())
        .position(|window| window == needle)
}

/// 运行真实 CLI 二进制。
pub fn run_cli(args: &[&str]) -> std::process::Output {
    std::process::Command::new(env!("CARGO_BIN_EXE_aria2rpc-cli"))
        .args(args)
        .output()
        .expect("run aria2rpc-cli")
}

/// 生成一个 aria2 `tellStatus` 风格的 JSON 对象。
#[allow(clippy::too_many_arguments)]
pub fn sample_task(
    gid: &str,
    status: &str,
    total_length: u64,
    completed_length: u64,
    download_speed: u64,
    dir: &str,
    file_path: &str,
    file_length: u64,
) -> Value {
    let file_name = std::path::Path::new(file_path)
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("file.bin");

    json!({
        "gid": gid,
        "status": status,
        "totalLength": total_length.to_string(),
        "completedLength": completed_length.to_string(),
        "uploadLength": "0",
        "downloadSpeed": download_speed.to_string(),
        "uploadSpeed": "0",
        "dir": dir,
        "files": [{
            "index": "1",
            "path": file_path,
            "length": file_length.to_string(),
            "completedLength": completed_length.to_string(),
            "selected": "true",
            "uris": [{"uri": format!("http://example.com/{file_name}"), "status": "used"}]
        }],
        "uris": [{"uri": format!("http://example.com/{file_name}"), "status": "used"}],
        "errorCode": "0",
        "errorMessage": ""
    })
}
