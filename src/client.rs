//! Typed Z-AgentHub client over the unified LingoFuse JSON protocol.

use std::fmt;
use std::time::Duration;

use lingofuse::{data_handle::DataHandle, framework, io, network_events, options};
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};

/// Default LingoFuse IPC endpoint of Z-AgentHub.
pub const DEFAULT_ENDPOINT: &str = "ipc:z_agenthub";
/// Default LingoFuse application name exposed by Z-AgentHub.
pub const DEFAULT_APP_NAME: &str = "ZAgentHub";
/// Default per-call timeout.
pub const DEFAULT_TIMEOUT: Duration = Duration::from_secs(10);

/// Client configuration.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Options {
    pub endpoint: String,
    pub app_name: String,
    pub timeout: Duration,
    pub token: String,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            endpoint: DEFAULT_ENDPOINT.to_string(),
            app_name: DEFAULT_APP_NAME.to_string(),
            timeout: DEFAULT_TIMEOUT,
            token: String::new(),
        }
    }
}

impl Options {
    fn normalized(mut self) -> Self {
        self.endpoint = self.endpoint.trim().to_string();
        if self.endpoint.is_empty() {
            self.endpoint = DEFAULT_ENDPOINT.to_string();
        }
        self.app_name = self.app_name.trim().to_string();
        if self.app_name.is_empty() {
            self.app_name = DEFAULT_APP_NAME.to_string();
        }
        if self.timeout.is_zero() {
            self.timeout = DEFAULT_TIMEOUT;
        }
        self.token = self.token.trim().to_string();
        self
    }

    fn timeout_ms(&self) -> u64 {
        self.timeout.as_millis().max(1) as u64
    }
}

/// Error returned for protocol, transport and service failures.
#[derive(Debug, Clone)]
pub struct APIError {
    pub api: String,
    pub code: String,
    pub status: Option<i64>,
    pub message: String,
    pub payload: Option<Value>,
}

impl APIError {
    fn new(api: &str, code: &str, message: impl Into<String>) -> Self {
        Self {
            api: api.to_string(),
            code: code.to_string(),
            status: None,
            message: message.into(),
            payload: None,
        }
    }

    fn with_payload(mut self, payload: Value) -> Self {
        self.payload = Some(payload);
        self
    }
}

impl fmt::Display for APIError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "agenthub: {}", self.message)?;
        if let Some(status) = self.status {
            if !self.api.is_empty() {
                return write!(f, " (API {}, status {})", self.api, status);
            }
        }
        if !self.api.is_empty() {
            write!(f, " (API {})", self.api)?;
        }
        Ok(())
    }
}

impl std::error::Error for APIError {}

/// A Z-AgentHub conversation session.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Session {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub agent: String,
    #[serde(default)]
    pub created_at: String,
    #[serde(default)]
    pub updated_at: String,
    #[serde(default)]
    pub messages: Vec<Value>,
}

/// Response of `list_sessions`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SessionList {
    #[serde(default)]
    pub sessions: Vec<Session>,
    #[serde(default)]
    pub count: usize,
}

/// A Z-AgentHub task record.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Task {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub status: String,
    #[serde(default)]
    pub result: Option<Value>,
    #[serde(default)]
    pub error: String,
    #[serde(default)]
    pub answer: String,
}

/// Controls a chat request.
#[derive(Debug, Clone, Default)]
pub struct ChatOptions {
    pub session_id: Option<String>,
    pub agent: Option<String>,
    /// Defaults to `true` when `None`, matching the Z-AgentHub protocol.
    pub wait: Option<bool>,
}

/// Normalized result of a chat call.
#[derive(Debug, Clone, Default)]
pub struct ChatResult {
    pub session_id: String,
    pub task_id: String,
    pub task: Task,
    pub answer: String,
}

/// Transport boundary for LingoFuse calls; mockable in tests.
pub trait Transport {
    fn call(
        &mut self,
        api_name: &str,
        payload: &Value,
        timeout_ms: u64,
    ) -> Result<Value, APIError>;
    fn close(&mut self) -> Result<(), APIError>;
}

/// Z-AgentHub protocol client.
pub struct Client {
    opts: Options,
    transport: Option<Box<dyn Transport>>,
}

impl Client {
    /// Creates a client; the LingoFuse connection opens lazily.
    pub fn new(opts: Options) -> Self {
        Self {
            opts: opts.normalized(),
            transport: None,
        }
    }

    /// Creates a client with [`Options::default()`].
    pub fn default_client() -> Self {
        Self::new(Options::default())
    }

    /// Creates a client with an injected transport for protocol tests.
    pub fn with_transport(opts: Options, transport: Box<dyn Transport>) -> Self {
        Self {
            opts: opts.normalized(),
            transport: Some(transport),
        }
    }

    pub fn options(&self) -> &Options {
        &self.opts
    }

    /// Opens the process-wide LingoFuse connection if not already open.
    pub fn connect(&mut self) -> Result<(), APIError> {
        if self.transport.is_some() {
            return Ok(());
        }
        self.transport = Some(Box::new(LingoFuseTransport::connect(&self.opts)?));
        Ok(())
    }

    fn ensure_transport(&mut self) -> Result<&mut Box<dyn Transport>, APIError> {
        self.connect()?;
        self.transport
            .as_mut()
            .ok_or_else(|| APIError::new("", "CONNECT_FAILED", "transport unavailable"))
    }

    /// Releases the LingoFuse connection.
    pub fn close(&mut self) -> Result<(), APIError> {
        match self.transport.take() {
            Some(mut transport) => transport.close(),
            None => Ok(()),
        }
    }

    /// Invokes any of the 22 Z-AgentHub APIs and returns the decoded object.
    /// Business APIs return an envelope; `service_info` returns the service object directly.
    pub fn call_raw(&mut self, api_name: &str, payload: Value) -> Result<Value, APIError> {
        let api = api_name.trim();
        if api.is_empty() {
            return Err(APIError::new(
                "",
                "INVALID_ARGUMENT",
                "api name must not be empty",
            ));
        }
        let mut request = match payload {
            Value::Null => Map::new(),
            Value::Object(map) => map,
            _ => {
                return Err(APIError::new(
                    api,
                    "INVALID_ARGUMENT",
                    "payload must be a JSON object",
                ))
            }
        };
        if !self.opts.token.is_empty() && !request.contains_key("token") {
            request.insert("token".to_string(), Value::String(self.opts.token.clone()));
        }
        let timeout_ms = self.opts.timeout_ms();
        let transport = self.ensure_transport()?;
        transport.call(api, &Value::Object(request), timeout_ms)
    }

    fn request_data(&mut self, api: &str, payload: Value) -> Result<Map<String, Value>, APIError> {
        let raw = self.call_raw(api, payload)?;
        let obj = raw
            .as_object()
            .ok_or_else(|| {
                APIError::new(api, "INVALID_RESPONSE", "response is not a JSON object")
                    .with_payload(raw.clone())
            })?
            .clone();
        let ok = obj.get("ok").and_then(Value::as_bool).ok_or_else(|| {
            APIError::new(api, "INVALID_RESPONSE", "response is missing the ok field")
                .with_payload(raw.clone())
        })?;
        if !ok {
            let mut err = APIError::new(
                api,
                "API_ERROR",
                obj.get("error")
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
                    .map(str::to_string)
                    .unwrap_or_else(|| format!("API {} failed", api)),
            );
            err.status = obj.get("status").and_then(Value::as_i64);
            err.payload = Some(raw);
            return Err(err);
        }
        match obj.get("data") {
            None | Some(Value::Null) => Ok(Map::new()),
            Some(Value::Object(data)) => Ok(data.clone()),
            Some(_) => Err(APIError::new(
                api,
                "INVALID_RESPONSE",
                "data field is not a JSON object",
            )
            .with_payload(raw)),
        }
    }

    /// Calls `service_info`; returns the service object directly.
    pub fn service_info(&mut self) -> Result<Map<String, Value>, APIError> {
        let raw = self.call_raw("service_info", Value::Object(Map::new()))?;
        let obj = raw.as_object().ok_or_else(|| {
            APIError::new(
                "service_info",
                "INVALID_RESPONSE",
                "response is not a JSON object",
            )
            .with_payload(raw.clone())
        })?;
        if obj.get("ok").and_then(Value::as_bool) == Some(false) {
            let mut err = APIError::new(
                "service_info",
                "API_ERROR",
                obj.get("error")
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
                    .map(str::to_string)
                    .unwrap_or_else(|| "service_info failed".to_string()),
            );
            err.status = obj.get("status").and_then(Value::as_i64);
            err.payload = Some(raw);
            return Err(err);
        }
        Ok(obj.clone())
    }

    pub fn health(&mut self) -> Result<Map<String, Value>, APIError> {
        self.request_data("health", Value::Object(Map::new()))
    }

    pub fn manifest(&mut self) -> Result<Map<String, Value>, APIError> {
        self.request_data("manifest", Value::Object(Map::new()))
    }

    pub fn tools(&mut self) -> Result<Map<String, Value>, APIError> {
        self.request_data("tools", Value::Object(Map::new()))
    }

    /// Creates a session; an empty agent defaults to `"default"`.
    pub fn create_session(&mut self, title: &str, agent: &str) -> Result<Session, APIError> {
        let agent = if agent.trim().is_empty() {
            "default"
        } else {
            agent.trim()
        };
        let data = self.request_data(
            "create_session",
            json!({ "title": title, "agent": agent }),
        )?;
        let raw = data
            .get("session")
            .and_then(Value::as_object)
            .ok_or_else(|| {
                APIError::new(
                    "create_session",
                    "INVALID_RESPONSE",
                    "response contains no session",
                )
            })?;
        let session: Session = serde_json::from_value(Value::Object(raw.clone()))
            .map_err(|e| APIError::new("create_session", "INVALID_RESPONSE", e.to_string()))?;
        if session.id.trim().is_empty() {
            return Err(APIError::new(
                "create_session",
                "INVALID_RESPONSE",
                "session id is empty",
            ));
        }
        Ok(session)
    }

    /// Lists sessions; `limit <= 0` omits the limit field.
    pub fn list_sessions(&mut self, limit: i64) -> Result<SessionList, APIError> {
        let payload = if limit > 0 {
            json!({ "limit": limit })
        } else {
            Value::Object(Map::new())
        };
        let data = self.request_data("list_sessions", payload)?;
        let mut list: SessionList = serde_json::from_value(Value::Object(data))
            .map_err(|e| APIError::new("list_sessions", "INVALID_RESPONSE", e.to_string()))?;
        if list.count == 0 {
            list.count = list.sessions.len();
        }
        Ok(list)
    }

    /// Reads one session by id.
    pub fn get_session(&mut self, session_id: &str) -> Result<Session, APIError> {
        let data = self.request_data("get_session", json!({ "session_id": session_id }))?;
        let raw = data
            .get("session")
            .and_then(Value::as_object)
            .ok_or_else(|| {
                APIError::new(
                    "get_session",
                    "INVALID_RESPONSE",
                    "response contains no session",
                )
            })?;
        let session: Session = serde_json::from_value(Value::Object(raw.clone()))
            .map_err(|e| APIError::new("get_session", "INVALID_RESPONSE", e.to_string()))?;
        if session.id.trim().is_empty() {
            return Err(APIError::new(
                "get_session",
                "INVALID_RESPONSE",
                "session id is empty",
            ));
        }
        Ok(session)
    }

    /// Deletes a session by id.
    pub fn delete_session(&mut self, session_id: &str) -> Result<(), APIError> {
        self.request_data("delete_session", json!({ "session_id": session_id }))?;
        Ok(())
    }

    /// Sends a chat message and returns the normalized task result.
    pub fn chat(&mut self, message: &str, opts: ChatOptions) -> Result<ChatResult, APIError> {
        let wait = opts.wait.unwrap_or(true);
        let mut payload = Map::new();
        payload.insert("message".to_string(), Value::String(message.to_string()));
        payload.insert("wait".to_string(), Value::Bool(wait));
        if let Some(session_id) = opts.session_id.as_deref().map(str::trim) {
            if !session_id.is_empty() {
                payload.insert(
                    "session_id".to_string(),
                    Value::String(session_id.to_string()),
                );
            }
        }
        if let Some(agent) = opts.agent.as_deref().map(str::trim) {
            if !agent.is_empty() {
                payload.insert("agent".to_string(), Value::String(agent.to_string()));
            }
        }
        let data = self.request_data("chat", Value::Object(payload))?;
        let mut task = match data.get("task") {
            Some(Value::Object(raw)) => serde_json::from_value(Value::Object(raw.clone()))
                .map_err(|e| APIError::new("chat", "INVALID_RESPONSE", e.to_string()))?,
            _ => Task::default(),
        };
        let mut task_id = data
            .get("task_id")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        if task_id.is_empty() {
            task_id = task.id.clone();
        }
        if task_id.is_empty() {
            return Err(APIError::new(
                "chat",
                "INVALID_RESPONSE",
                "chat returned no task id",
            ));
        }
        if task.id.is_empty() {
            task.id = task_id.clone();
        }
        let answer = extract_answer(&task);
        Ok(ChatResult {
            session_id: data
                .get("session_id")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string(),
            task_id,
            task,
            answer,
        })
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        let _ = self.close();
    }
}

/// Returns the answer from `result.answer` or the top-level task answer.
pub fn extract_answer(task: &Task) -> String {
    if let Some(Value::Object(result)) = task.result.as_ref() {
        if let Some(Value::String(answer)) = result.get("answer") {
            return answer.clone();
        }
    }
    task.answer.clone()
}

/// Extracts `answer` from a task value; helper for [`ExtractAnswer`] re-export naming.
pub fn extract_answer_value(task: &Task) -> String {
    extract_answer(task)
}

/// Production LingoFuse IPC transport.
struct LingoFuseTransport {
    app_name: String,
}

impl LingoFuseTransport {
    fn connect(opts: &Options) -> Result<Self, APIError> {
        options::set_quiet(true)
            .map_err(|e| APIError::new("", "CONNECT_FAILED", e.to_string()))?;
        options::set_console_output(false)
            .map_err(|e| APIError::new("", "CONNECT_FAILED", e.to_string()))?;
        options::set_wait_connection_ready_ok(true)
            .map_err(|e| APIError::new("", "CONNECT_FAILED", e.to_string()))?;
        options::set_overlap_connection(true)
            .map_err(|e| APIError::new("", "CONNECT_FAILED", e.to_string()))?;
        options::set_wait_connection_timeout(opts.timeout_ms())
            .map_err(|e| APIError::new("", "CONNECT_FAILED", e.to_string()))?;
        framework::reset_prepare();
        let rc = framework::prepare_client(&opts.endpoint, None)
            .map_err(|e| APIError::new("", "CONNECT_FAILED", e.to_string()))?;
        if rc < 0 {
            return Err(APIError::new(
                "",
                "CONNECT_FAILED",
                format!(
                    "LF_PrepareClient rejected endpoint {:?} (duplicate address?)",
                    opts.endpoint
                ),
            ));
        }
        let ok = framework::prepare_done()
            .map_err(|e| APIError::new("", "CONNECT_FAILED", e.to_string()))?;
        if !ok {
            return Err(APIError::new(
                "",
                "CONNECT_FAILED",
                "LF_PrepareDone returned false",
            ));
        }
        Ok(Self {
            app_name: opts.app_name.clone(),
        })
    }
}

impl Transport for LingoFuseTransport {
    fn call(
        &mut self,
        api_name: &str,
        payload: &Value,
        timeout_ms: u64,
    ) -> Result<Value, APIError> {
        let mut param = DataHandle::new(api_name)
            .map_err(|e| APIError::new(api_name, "CALL_FAILED", e.to_string()))?;
        io::write_json(&mut param, payload)
            .map_err(|e| APIError::new(api_name, "CALL_FAILED", e.to_string()))?;
        let mut response = framework::call(&self.app_name, &param, timeout_ms)
            .map_err(|e| APIError::new(api_name, "CALL_FAILED", e.to_string()))?;
        let size = response
            .size()
            .map_err(|e| APIError::new(api_name, "CALL_FAILED", e.to_string()))?;
        if size <= 0 {
            return Err(APIError::new(
                api_name,
                "CALL_TIMEOUT",
                "API timed out or target unreachable",
            ));
        }
        let value: Value = io::read_json(&mut response)
            .map_err(|e| APIError::new(api_name, "INVALID_RESPONSE", e.to_string()))?;
        Ok(value)
    }

    fn close(&mut self) -> Result<(), APIError> {
        let _ = network_events::clear_network_event();
        framework::exit_main_thread();
        framework::shutdown();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json as j;
    use std::collections::VecDeque;
    use std::sync::{Arc, Mutex};

    #[derive(Clone, Default)]
    struct MockState {
        calls: Arc<Mutex<Vec<(String, Value, u64)>>>,
        replies: Arc<Mutex<VecDeque<Result<Value, APIError>>>>,
        closed: Arc<Mutex<bool>>,
    }

    struct MockTransport(MockState);

    impl Transport for MockTransport {
        fn call(
            &mut self,
            api_name: &str,
            payload: &Value,
            timeout_ms: u64,
        ) -> Result<Value, APIError> {
            self.0
                .calls
                .lock()
                .unwrap()
                .push((api_name.to_string(), payload.clone(), timeout_ms));
            self.0
                .replies
                .lock()
                .unwrap()
                .pop_front()
                .unwrap_or_else(|| Err(APIError::new(api_name, "TEST", "no mock reply")))
        }

        fn close(&mut self) -> Result<(), APIError> {
            *self.0.closed.lock().unwrap() = true;
            Ok(())
        }
    }

    fn client_with(replies: Vec<Result<Value, APIError>>) -> (Client, MockState) {
        let state = MockState::default();
        for reply in replies {
            state.replies.lock().unwrap().push_back(reply);
        }
        let opts = Options {
            timeout: Duration::from_millis(2500),
            token: "secret".to_string(),
            ..Options::default()
        };
        let client = Client::with_transport(opts, Box::new(MockTransport(state.clone())));
        (client, state)
    }

    #[test]
    fn options_defaults_and_normalization() {
        let opts = Options {
            endpoint: "  ".to_string(),
            app_name: "".to_string(),
            timeout: Duration::ZERO,
            token: "  t  ".to_string(),
        }
        .normalized();
        assert_eq!(opts.endpoint, DEFAULT_ENDPOINT);
        assert_eq!(opts.app_name, DEFAULT_APP_NAME);
        assert_eq!(opts.timeout, DEFAULT_TIMEOUT);
        assert_eq!(opts.token, "t");
    }

    #[test]
    fn service_info_returns_direct_object() {
        let (mut client, state) = client_with(vec![Ok(j!({"name":"Z-AgentHub","version":"1.1.1","apis":[1,2]}))]);
        let info = client.service_info().unwrap();
        assert_eq!(info["name"], "Z-AgentHub");
        let calls = state.calls.lock().unwrap();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, "service_info");
        assert_eq!(calls[0].1["token"], "secret");
        assert_eq!(calls[0].2, 2500);
    }

    #[test]
    fn business_api_unwraps_data_and_reports_errors() {
        let (mut client, _) = client_with(vec![
            Ok(j!({"ok": true, "data": {"ok": true, "pid": 7}})),
            Ok(j!({"ok": false, "status": 503, "error": "busy"})),
            Ok(j!({"data": {}})),
        ]);
        let health = client.health().unwrap();
        assert_eq!(health["pid"], 7);
        let err = client.manifest().unwrap_err();
        assert_eq!(err.status, Some(503));
        assert_eq!(err.message, "busy");
        let err = client.tools().unwrap_err();
        assert_eq!(err.code, "INVALID_RESPONSE");
    }

    #[test]
    fn session_lifecycle_and_list_count() {
        let (mut client, _) = client_with(vec![
            Ok(j!({"ok":true,"data":{"session":{"id":"s1","title":"t","agent":"default"}}})),
            Ok(j!({"ok":true,"data":{"session":{"id":"s1","title":"t"}}})),
            Ok(j!({"ok":true,"data":{"sessions":[{"id":"s1"}],"count":0}})),
            Ok(j!({"ok":true,"data":{}})),
        ]);
        let created = client.create_session("t", " ").unwrap();
        assert_eq!(created.id, "s1");
        assert_eq!(created.agent, "default");
        assert_eq!(client.get_session("s1").unwrap().id, "s1");
        let listed = client.list_sessions(100).unwrap();
        assert_eq!(listed.count, 1);
        assert_eq!(listed.sessions[0].id, "s1");
        client.delete_session("s1").unwrap();
    }

    #[test]
    fn chat_normalizes_task_and_answer() {
        let (mut client, _) = client_with(vec![Ok(j!({
            "ok": true,
            "data": {
                "session_id": "s9",
                "task": {"id": "tk1", "status": "done", "result": {"answer": "hello"}}
            }
        }))]);
        let result = client
            .chat(
                "hi",
                ChatOptions {
                    session_id: Some("s9".to_string()),
                    agent: None,
                    wait: None,
                },
            )
            .unwrap();
        assert_eq!(result.task_id, "tk1");
        assert_eq!(result.answer, "hello");
        assert_eq!(result.session_id, "s9");
    }

    #[test]
    fn extract_answer_prefers_result_answer() {
        let task = Task {
            answer: "top".to_string(),
            result: Some(j!({"answer": "nested"})),
            ..Task::default()
        };
        assert_eq!(extract_answer(&task), "nested");
        let task = Task {
            answer: "top".to_string(),
            ..Task::default()
        };
        assert_eq!(extract_answer(&task), "top");
    }

    #[test]
    fn close_is_idempotent_and_notifies_transport() {
        let (mut client, state) = client_with(vec![]);
        client.close().unwrap();
        client.close().unwrap();
        assert!(*state.closed.lock().unwrap());
    }
}