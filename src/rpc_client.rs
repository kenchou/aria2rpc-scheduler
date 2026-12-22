//! aria2 JSON-RPC 2.0 客户端。
//!
//! 对应 Python 端 `aria2p.Client` 的最小子集，覆盖 CLI 需要的全部方法。
//! 所有带 secret 的请求都会自动在 params 首位插入 `token:<secret>`。

use serde_json::{json, Value};
use std::collections::HashMap;
use std::fmt;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

/// JSON-RPC / 传输层错误。
#[derive(Debug, Clone)]
pub struct RpcError {
    pub code: Option<i64>,
    pub message: String,
    pub data: Option<Value>,
}

impl fmt::Display for RpcError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.code {
            Some(code) => write!(f, "aria2 RPC error {code}: {}", self.message),
            None => write!(f, "aria2 RPC error: {}", self.message),
        }
    }
}

impl std::error::Error for RpcError {}

impl RpcError {
    fn transport(message: impl Into<String>) -> Self {
        Self {
            code: None,
            message: message.into(),
            data: None,
        }
    }
}

/// aria2 RPC 客户端。
pub struct Aria2RpcClient {
    http: reqwest::Client,
    url: String,
    secret: Option<String>,
    request_id: AtomicU64,
}

impl Aria2RpcClient {
    /// `url` 形如 `http://localhost:6800/jsonrpc`；`token` 为空表示无鉴权。
    pub fn new(url: impl Into<String>, token: impl Into<String>) -> Self {
        let token = token.into();
        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs(30))
            .build()
            .unwrap_or_else(|_| reqwest::Client::new());

        Self {
            http,
            url: url.into(),
            secret: (!token.is_empty()).then_some(token),
            request_id: AtomicU64::new(1),
        }
    }

    pub fn url(&self) -> &str {
        &self.url
    }

    /// 发送一次 JSON-RPC 调用并返回 `result` 字段。
    async fn call(&self, method: &str, mut params: Vec<Value>) -> Result<Value, RpcError> {
        if let Some(secret) = &self.secret {
            params.insert(0, Value::String(format!("token:{secret}")));
        }

        let id = self.request_id.fetch_add(1, Ordering::Relaxed);
        let payload = json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": method,
            "params": params,
        });

        let response = self
            .http
            .post(&self.url)
            .json(&payload)
            .send()
            .await
            .map_err(|error| RpcError::transport(format!("{method}: {error}")))?;

        let status = response.status();
        let body = response
            .text()
            .await
            .map_err(|error| RpcError::transport(format!("{method}: {error}")))?;

        if !status.is_success() {
            return Err(RpcError::transport(format!(
                "{method}: HTTP {status}: {}",
                body.trim()
            )));
        }

        let value: Value = serde_json::from_str(&body)
            .map_err(|error| RpcError::transport(format!("{method}: invalid JSON: {error}")))?;

        if let Some(error) = value.get("error") {
            return Err(RpcError {
                code: error.get("code").and_then(Value::as_i64),
                message: error
                    .get("message")
                    .and_then(Value::as_str)
                    .unwrap_or("unknown error")
                    .to_string(),
                data: error.get("data").cloned(),
            });
        }

        value
            .get("result")
            .cloned()
            .ok_or_else(|| RpcError::transport(format!("{method}: response has no result")))
    }

    async fn call_array(&self, method: &str, params: Vec<Value>) -> Result<Vec<Value>, RpcError> {
        match self.call(method, params).await? {
            Value::Array(items) => Ok(items),
            other => Err(RpcError::transport(format!(
                "{method}: expected array result, got {other}"
            ))),
        }
    }

    async fn call_string(&self, method: &str, params: Vec<Value>) -> Result<String, RpcError> {
        match self.call(method, params).await? {
            Value::String(value) => Ok(value),
            other => Err(RpcError::transport(format!(
                "{method}: expected string result, got {other}"
            ))),
        }
    }

    async fn call_bool(&self, method: &str, params: Vec<Value>) -> Result<bool, RpcError> {
        // aria2 的 pauseAll 等方法返回字符串 "OK"。
        match self.call(method, params).await? {
            Value::String(value) => Ok(value == "OK"),
            Value::Bool(value) => Ok(value),
            other => Err(RpcError::transport(format!(
                "{method}: expected bool/\"OK\" result, got {other}"
            ))),
        }
    }

    /// `aria2.addUri([secret, ]uris[, options[, position]])`
    pub async fn add_uri(
        &self,
        uris: &[String],
        options: &HashMap<String, String>,
    ) -> Result<String, RpcError> {
        self.call_string(
            "aria2.addUri",
            vec![
                json!(uris),
                serde_json::to_value(options).unwrap_or_default(),
            ],
        )
        .await
    }

    /// `aria2.addTorrent([secret, ]torrent[, uris[, options[, position]]])`
    pub async fn add_torrent(
        &self,
        torrent_base64: &str,
        uris: &[String],
        options: &HashMap<String, String>,
    ) -> Result<String, RpcError> {
        self.call_string(
            "aria2.addTorrent",
            vec![
                json!(torrent_base64),
                json!(uris),
                serde_json::to_value(options).unwrap_or_default(),
            ],
        )
        .await
    }

    pub async fn tell_active(&self) -> Result<Vec<Value>, RpcError> {
        self.call_array("aria2.tellActive", vec![]).await
    }

    pub async fn tell_waiting(&self, offset: i64, num: i64) -> Result<Vec<Value>, RpcError> {
        self.call_array("aria2.tellWaiting", vec![json!(offset), json!(num)])
            .await
    }

    pub async fn tell_stopped(&self, offset: i64, num: i64) -> Result<Vec<Value>, RpcError> {
        self.call_array("aria2.tellStopped", vec![json!(offset), json!(num)])
            .await
    }

    pub async fn tell_status(&self, gid: &str) -> Result<Value, RpcError> {
        self.call_string_value("aria2.tellStatus", vec![json!(gid)])
            .await
    }

    async fn call_string_value(&self, method: &str, params: Vec<Value>) -> Result<Value, RpcError> {
        match self.call(method, params).await? {
            value @ Value::Object(_) => Ok(value),
            other => Err(RpcError::transport(format!(
                "{method}: expected object result, got {other}"
            ))),
        }
    }

    pub async fn pause(&self, gid: &str) -> Result<String, RpcError> {
        self.call_string("aria2.pause", vec![json!(gid)]).await
    }

    pub async fn force_pause(&self, gid: &str) -> Result<String, RpcError> {
        self.call_string("aria2.forcePause", vec![json!(gid)]).await
    }

    /// `aria2.stop`：停止任务（状态变 paused）。`pause` / `forcePause` 都不生效时
    /// 作为替代手段，成功后用 `unpause` 重新启动。
    pub async fn stop(&self, gid: &str) -> Result<String, RpcError> {
        self.call_string("aria2.stop", vec![json!(gid)]).await
    }

    pub async fn unpause(&self, gid: &str) -> Result<String, RpcError> {
        self.call_string("aria2.unpause", vec![json!(gid)]).await
    }

    pub async fn remove(&self, gid: &str) -> Result<String, RpcError> {
        self.call_string("aria2.remove", vec![json!(gid)]).await
    }

    pub async fn force_remove(&self, gid: &str) -> Result<String, RpcError> {
        self.call_string("aria2.forceRemove", vec![json!(gid)])
            .await
    }

    pub async fn remove_download_result(&self, gid: &str) -> Result<(), RpcError> {
        self.call_bool("aria2.removeDownloadResult", vec![json!(gid)])
            .await
            .map(|_| ())
    }

    pub async fn change_position(&self, gid: &str, pos: i64, how: &str) -> Result<i64, RpcError> {
        let value = self
            .call(
                "aria2.changePosition",
                vec![json!(gid), json!(pos), json!(how)],
            )
            .await?;
        value
            .as_i64()
            .ok_or_else(|| RpcError::transport("aria2.changePosition: expected integer result"))
    }

    pub async fn pause_all(&self) -> Result<bool, RpcError> {
        self.call_bool("aria2.pauseAll", vec![]).await
    }

    pub async fn unpause_all(&self) -> Result<bool, RpcError> {
        self.call_bool("aria2.unpauseAll", vec![]).await
    }

    pub async fn purge_download_result(&self) -> Result<bool, RpcError> {
        self.call_bool("aria2.purgeDownloadResult", vec![]).await
    }

    pub async fn save_session(&self) -> Result<String, RpcError> {
        self.call_string("aria2.saveSession", vec![]).await
    }

    pub async fn shutdown(&self) -> Result<String, RpcError> {
        self.call_string("aria2.shutdown", vec![]).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn client_url_and_secret() {
        let client = Aria2RpcClient::new("http://localhost:6800/jsonrpc", "secret");
        assert_eq!(client.url(), "http://localhost:6800/jsonrpc");
        assert!(client.secret.is_some());

        let client = Aria2RpcClient::new("http://localhost:6800/jsonrpc", "");
        assert!(client.secret.is_none());
    }
}
