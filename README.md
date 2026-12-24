# LingoFuse-rustAgent — Rust Client for Z-AgentHub

> **Z 系开源项目导航**：本项目属于 Z 系开源生态。项目入口 [github.com/PassByYou888/Z-AgentHub](https://github.com/PassByYou888/Z-AgentHub) · 能力与下载总览 [zpascal.net](https://zpascal.net/) · 桌面工作台 [Z-Studio](https://zpascal.net/zstudio.html) · 开源主页 [GitHub @PassByYou888](https://github.com/PassByYou888) · 问题反馈 [Issues](https://github.com/PassByYou888/LingoFuse-rustAgent/issues)

English | [简体中文](README_zh.md)

**Official Rust client for [Z-AgentHub](https://github.com/PassByYou888/Z-AgentHub).** It connects to the unified LingoFuse JSON protocol and does not contain a self-hosted Python LLM or agent service.

All agent capabilities — local or remote models, multimodal input, structured output, sessions, task orchestration, MCP and authentication — are provided by Z-AgentHub. This crate supplies the typed Rust client, a mockable transport boundary and an interoperability probe.

---

<!-- z-agenthub-language-fit-start -->

## Rust: put real guardrails around autonomy

A reliable Agent runtime is less about clever prompts and more about what happens when a tool call goes wrong. Rust teams already think in explicit ownership, typed errors and hard boundaries; this client lets that discipline wrap Agent-driven work.

### Why dynamic Agent tools strain Rust teams

- Ownership, lifetimes and async types make generated tool code hard to review, especially when parameters arrive as dynamic JSON.
- Compile times and a fast-moving ecosystem punish throwaway adapters and loose error handling.
- The risky part is rarely the model call; it is the filesystem, process or network action that follows it.

### A typed boundary around each Agent action

```mermaid
flowchart LR
    Hub["Z-AgentHub plan"] --> Req["JSON tool request"]
    Req --> Validate["Typed validation"]
    Validate --> Policy{"Capability allowed?"}
    Policy -- "no" --> Deny["Structured error"]
    Policy -- "yes" --> Exec["Sandboxed execution"]
    Exec --> Audit["Result and audit record"]
    Audit --> Hub
```

### What the Rust client makes practical

- Validate incoming tool arguments into typed requests, then run only the filesystem, process or network actions your policy allows.
- Keep long-running services alive under load and surface failures as structured errors instead of panics or silent timeouts.
- Let Z-AgentHub handle planning, models and sessions while Rust remains the executor with explicit capability boundaries and audit fields.

### Risk: prompt-only vs. Rust boundary

| Risk | Prompt-only Agent | Rust client + Hub |
| --- | --- | --- |
| Bad parameters | Model may retry blindly | Typed validation rejects early |
| File write | Trust the generated path | Policy checks capability |
| Long outage | Process dies silently | Structured error and restart |

Z-AgentHub owns reasoning and orchestration; this repository supplies the typed Rust client, mockable transport and probe. Rust owns the last mile where reliability is observable.

---

## Architecture

```mermaid
flowchart LR
    subgraph CLIENT["Rust side (this repository)"]
        APP["Rust application"]
        SDK["agenthub::Client<br/>src/client.rs"]
        PROBE["Interoperability probe<br/>src/bin/z_agenthub_probe.rs"]
        BIND["Vendored LingoFuse binding<br/>vendor/lingofuse"]
    end
    subgraph LF["LingoFuse"]
        EP["ipc:z_agenthub"]
        NAME["ZAgentHub"]
    end
    subgraph HUB["Z-AgentHub server"]
        RT["HubRuntime"]
        CAP["Model gateway / multimodal / sessions / orchestration / MCP"]
    end
    APP --> SDK --> BIND --> EP --> NAME --> RT
    PROBE --> SDK
    RT --> CAP
```

| Layer | Responsibility |
| --- | --- |
| Z-AgentHub | Agent loop, models, sessions, tasks, MCP, auth |
| LingoFuse | IPC transport, JSON Call and error envelope |
| Vendored binding | Low-level Rust FFI and DataHandle access |
| This crate | Z-AgentHub protocol client and probe |

---

## Unified protocol

- Default endpoint: `ipc:z_agenthub`
- Target application: `ZAgentHub`
- Transport: LingoFuse JSON Call
- Success envelope: `{"ok":true,"status":200,"data":{...}}`
- Error envelope: `{"ok":false,"status":<code>,"error":"...","data":{...}}`
- Authentication: add a `token` field when the server enables auth
- Capabilities: 22 JSON APIs for discovery, sessions, tasks and orchestration

`service_info` returns service information directly; every other business API uses the envelope. The client calls `service_info`, `health` and `manifest` first, then creates a session or submits tasks.

### Client API

```rust
use agenthub::{ChatOptions, Client, Options};
use std::time::Duration;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut client = Client::new(Options {
        endpoint: "ipc:z_agenthub".to_string(),
        app_name: "ZAgentHub".to_string(),
        timeout: Duration::from_secs(10),
        token: String::new(),
    });
    client.connect()?;

    let info = client.service_info()?;
    let session = client.create_session("rust-demo", "default")?;
    let reply = client.chat(
        "Summarize the current task",
        ChatOptions {
            session_id: Some(session.id.clone()),
            agent: None,
            wait: None,
        },
    )?;
    println!("{:?} {}", info.get("version"), reply.answer);
    client.delete_session(&session.id)?;
    client.close()?;
    Ok(())
}
```

Methods:

- `connect()` / `close()`: manage the LingoFuse IPC connection
- `call_raw(api, payload)`: generic raw call returning the full JSON object
- `service_info()` / `health()` / `manifest()` / `tools()`: discovery
- `create_session(title, agent)`: create a session
- `list_sessions(limit)` / `get_session(id)` / `delete_session(id)`: sessions
- `chat(message, options)`: send a message, return task id, task and answer

Any of the 22 APIs can be called through `call_raw`. Implement `Transport` to inject a mock transport in tests.

---

## Quick start

### 1. Start the Z-AgentHub LingoFuse server

Follow the [Z-AgentHub client integration guide](https://github.com/PassByYou888/Z-AgentHub/blob/main/docs/CLIENT_INTEGRATION.md) and start the server on `ipc:z_agenthub`.

### 2. Requirements

- Rust 1.70 or later
- `LingoFuse64.dll` / `liblingofuse.so` / `liblingofuse.dylib` on the loader search path
- Network access to crates.io on the first build for `serde`, `serde_json` and `libloading`

The LingoFuse Rust binding is vendored under `vendor/lingofuse`, so this crate does not depend on a local LingoFuse checkout being present.

### 3. Build and test

```powershell
cargo test
cargo build --release
```

### 4. Run the interoperability probe

```powershell
cargo run --release --bin z_agenthub_probe
```

Or pass arguments:

```powershell
cargo run --release --bin z_agenthub_probe -- --endpoint ipc:z_agenthub --app ZAgentHub --timeout 10000 --chat "Hello"
```

Use `--session <id>` to join an existing session, `--keep-session` to keep a created session, and `--delete-session` to delete the target session before exit. Environment variables: `Z_AGENTHUB_ENDPOINT`, `Z_AGENTHUB_APP`, `Z_AGENTHUB_TOKEN`, `Z_AGENTHUB_SESSION`.

Successful output puts one JSON object on the final stdout line (the LingoFuse native library may print a `Quiet = True` status line before it). The object contains `service`, `version`, `apis_count`, `health_ok`, `tools_count`, `session_ok`, `list_contains_session`, `roundtrip` and `session_deleted`.

---

## Repository layout

| Path | Description |
| --- | --- |
| `src/lib.rs` | Crate exports |
| `src/client.rs` | Z-AgentHub client, types and transport |
| `src/bin/z_agenthub_probe.rs` | Unified-protocol probe |
| `vendor/lingofuse/` | Vendored LingoFuse Rust binding |
| `Cargo.toml` | Crate manifest |

---

## Cross-language interoperability

The Pascal, C++, C#, TypeScript, Go, Rust and Java clients share the same endpoint, application name and JSON contract:

- [LingoFuse-pasAgent](https://github.com/PassByYou888/LingoFuse-pasAgent) (Pascal v1)
- [LingoFuse-pasAgent-v3](https://github.com/PassByYou888/LingoFuse-pasAgent-v3) (Pascal v3)
- [LingoFuse-cppAgent](https://github.com/PassByYou888/LingoFuse-cppAgent) (C++)
- [LingoFuse-csharpAgent](https://github.com/PassByYou888/LingoFuse-csharpAgent) (C#)
- [LingoFuse-tsAgent](https://github.com/PassByYou888/LingoFuse-tsAgent) (TypeScript)
- [LingoFuse-goAgent](https://github.com/PassByYou888/LingoFuse-goAgent) (Go)
- [LingoFuse-rustAgent](https://github.com/PassByYou888/LingoFuse-rustAgent) (Rust, this repository)
- [LingoFuse-javaAgent](https://github.com/PassByYou888/LingoFuse-javaAgent) (Java)

Sessions and tasks created by one language client are stored in the same Z-AgentHub instance and can be inspected or continued by any other client.

---

## Boundaries

- This crate does not contain model inference, the agent loop, provider gateway, session storage, task orchestration or an MCP server. Those belong to Z-AgentHub.
- Server capabilities are defined by the live `manifest` response.
- The vendored `lingofuse` crate is the low-level LingoFuse binding; this crate adds the Z-AgentHub protocol client on top of it.

## License

MIT. See [LICENSE](LICENSE) and [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).

## 授权与法律风险自评清单

> 本清单为工程自评，不构成法律意见，也不构成权利无瑕疵担保；使用或分发前请阅读根 `LICENSE`、`THIRD_PARTY_NOTICES.md` 与 `LICENSES/`。

- **根许可**：MIT（见根目录 `LICENSE`）；第三方组件（如有）保留其原许可。
- **源码再分发**：保留根 `LICENSE`、版权声明、源文件头归属与第三方许可提示；修改第三方文件须保留原声明并注明修改。
- **二进制与模型分发**：随包附带本仓库的许可与第三方声明；若 Release 附件包含第三方库/模型，按上游要求附带其许可全文与归属。
- **商业/闭源分发**：可保留版权与许可声明后使用原创部分；如包含 GPL/LGPL/专有第三方文件，须先逐项核对其义务并替换或取得授权。
- **专利与标准**：如涉及编解码、算法、模型或行业标准，仓库许可不授予专利许可，商业分发前自行做 FTO/专利评估。
- **无担保**：软件按“现状”提供，不附带适销性、特定用途适用性或不侵权担保，使用风险自担。
- **结论**：如不能接受上述任一残余风险，请先替换相关组件、取得授权或停止使用/分发。
