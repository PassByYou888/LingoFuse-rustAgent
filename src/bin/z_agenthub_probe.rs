//! Interoperability probe for LingoFuse-rustAgent.

use std::env;
use std::process::ExitCode;
use std::time::Duration;

use agenthub::{ChatOptions, Client, Options};
use serde_json::{json, Map, Value};

#[derive(Debug)]
struct ProbeOptions {
    endpoint: String,
    app_name: String,
    token: String,
    timeout_ms: u64,
    session_id: String,
    title: String,
    keep_session: bool,
    delete_session: bool,
    chat: String,
    help: bool,
}

impl Default for ProbeOptions {
    fn default() -> Self {
        Self {
            endpoint: env_or("Z_AGENTHUB_ENDPOINT", agenthub::client::DEFAULT_ENDPOINT),
            app_name: env_or("Z_AGENTHUB_APP", agenthub::client::DEFAULT_APP_NAME),
            token: env_or("Z_AGENTHUB_TOKEN", ""),
            timeout_ms: 10_000,
            session_id: env_or("Z_AGENTHUB_SESSION", ""),
            title: "rust-agent probe".to_string(),
            keep_session: false,
            delete_session: false,
            chat: String::new(),
            help: false,
        }
    }
}

fn env_or(name: &str, fallback: &str) -> String {
    env::var(name)
        .ok()
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| fallback.to_string())
}

fn next_value(args: &[String], i: &mut usize, flag: &str) -> Result<String, String> {
    *i += 1;
    args.get(*i)
        .cloned()
        .ok_or_else(|| format!("missing value for {flag}"))
}

fn parse_args(args: &[String]) -> Result<ProbeOptions, String> {
    let mut opts = ProbeOptions::default();
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--endpoint" => opts.endpoint = next_value(args, &mut i, "--endpoint")?,
            "--app" => opts.app_name = next_value(args, &mut i, "--app")?,
            "--token" => opts.token = next_value(args, &mut i, "--token")?,
            "--timeout" => {
                let raw = next_value(args, &mut i, "--timeout")?;
                opts.timeout_ms = raw
                    .parse::<u64>()
                    .map_err(|_| format!("invalid --timeout value: {raw}"))?;
            }
            "--session" => opts.session_id = next_value(args, &mut i, "--session")?,
            "--title" => opts.title = next_value(args, &mut i, "--title")?,
            "--chat" => opts.chat = next_value(args, &mut i, "--chat")?,
            "--keep-session" => opts.keep_session = true,
            "--delete-session" => opts.delete_session = true,
            "--help" | "-h" => opts.help = true,
            other => return Err(format!("unexpected argument: {other}")),
        }
        i += 1;
    }
    Ok(opts)
}

fn usage() {
    eprintln!(
        "Usage: z_agenthub_probe [--endpoint ADDR] [--app APP] [--token TOKEN]\n  [--timeout MS] [--session ID] [--title TEXT] [--keep-session] [--chat MESSAGE]\n  [--delete-session]"
    );
}

fn arr_len(value: Option<&Value>) -> usize {
    value.and_then(Value::as_array).map(Vec::len).unwrap_or(0)
}

fn run(opts: ProbeOptions) -> Result<Value, String> {
    let timeout_ms = if opts.timeout_ms == 0 {
        10_000
    } else {
        opts.timeout_ms
    };
    let mut client = Client::new(Options {
        endpoint: opts.endpoint.clone(),
        app_name: opts.app_name.clone(),
        timeout: Duration::from_millis(timeout_ms),
        token: opts.token.clone(),
    });
    client.connect().map_err(|e| e.to_string())?;

    let info = client.service_info().map_err(|e| e.to_string())?;
    let health = client.health().map_err(|e| e.to_string())?;
    let manifest = client.manifest().map_err(|e| e.to_string())?;
    let tools = client.tools().map_err(|e| e.to_string())?;

    let mut created_here = false;
    let mut session_id = opts.session_id.trim().to_string();
    if session_id.is_empty() {
        let created = client
            .create_session(&opts.title, "default")
            .map_err(|e| e.to_string())?;
        session_id = created.id;
        created_here = true;
    }

    let session = client
        .get_session(&session_id)
        .map_err(|e| e.to_string())?;
    let listed = client.list_sessions(100).map_err(|e| e.to_string())?;
    let list_contains = listed.sessions.iter().any(|item| item.id == session_id);

    let mut result = Map::new();
    result.insert("language".to_string(), json!("rust"));
    result.insert("client".to_string(), json!("LingoFuse-rustAgent"));
    result.insert("endpoint".to_string(), json!(opts.endpoint));
    result.insert("app".to_string(), json!(opts.app_name));
    result.insert("service".to_string(), info.get("name").cloned().unwrap_or(Value::Null));
    result.insert("version".to_string(), info.get("version").cloned().unwrap_or(Value::Null));
    result.insert(
        "app_name".to_string(),
        info.get("app_name").cloned().unwrap_or(Value::Null),
    );
    result.insert("apis_count".to_string(), json!(arr_len(info.get("apis"))));
    result.insert("health_ok".to_string(), json!(health.get("ok") == Some(&Value::Bool(true))));
    result.insert(
        "manifest_kind".to_string(),
        manifest.get("kind").cloned().unwrap_or(Value::Null),
    );
    result.insert("tools_count".to_string(), json!(arr_len(tools.get("tools"))));
    result.insert("session_id".to_string(), json!(session.id));
    result.insert("session_title".to_string(), json!(session.title));
    result.insert("session_ok".to_string(), json!(session.id == session_id));
    result.insert("list_count".to_string(), json!(listed.count));
    result.insert("list_contains_session".to_string(), json!(list_contains));
    result.insert("roundtrip".to_string(), json!(true));

    if !opts.chat.trim().is_empty() {
        match client.chat(
            &opts.chat,
            ChatOptions {
                session_id: Some(session_id.clone()),
                agent: None,
                wait: None,
            },
        ) {
            Ok(chat_result) => {
                result.insert("chat_ok".to_string(), json!(true));
                result.insert("chat_task_id".to_string(), json!(chat_result.task_id));
                result.insert("chat_answer".to_string(), json!(chat_result.answer));
            }
            Err(err) => {
                result.insert("chat_ok".to_string(), json!(false));
                result.insert("chat_error".to_string(), json!(err.to_string()));
            }
        }
    }

    if (created_here && !opts.keep_session) || opts.delete_session {
        client
            .delete_session(&session_id)
            .map_err(|e| e.to_string())?;
        result.insert("session_deleted".to_string(), json!(true));
    }

    client.close().map_err(|e| e.to_string())?;
    Ok(Value::Object(result))
}

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    let opts = match parse_args(&args) {
        Ok(opts) => opts,
        Err(err) => {
            eprintln!("[rust-agent probe] {err}");
            usage();
            return ExitCode::from(2);
        }
    };
    if opts.help {
        usage();
        return ExitCode::SUCCESS;
    }
    match run(opts) {
        Ok(result) => {
            println!("{}", serde_json::to_string(&result).unwrap_or_else(|_| "{}".to_string()));
            ExitCode::SUCCESS
        }
        Err(err) => {
            eprintln!("[rust-agent probe] ERROR: {err}");
            ExitCode::from(1)
        }
    }
}