# LingoFuse-rustAgent — Z-AgentHub 的 Rust 客户端

> **Z 系开源项目导航**：本项目属于 Z 系开源生态。项目入口 [github.com/PassByYou888/Z-AgentHub](https://github.com/PassByYou888/Z-AgentHub) · 能力与下载总览 [zpascal.net](https://zpascal.net/) · 桌面工作台 [Z-Studio](https://zpascal.net/zstudio.html) · 开源主页 [GitHub @PassByYou888](https://github.com/PassByYou888) · 问题反馈 [Issues](https://github.com/PassByYou888/LingoFuse-rustAgent/issues)

> 中文版：[readme_zh.md](readme_zh.md) | English version: [readme.md](readme.md)

**LingoFuse-rustAgent 是 [Z-AgentHub](https://github.com/PassByYou888/Z-AgentHub) 的官方 Rust 客户端。** 它通过统一的 LingoFuse JSON 协议连接服务端，不包含自建 Python LLM/Agent 服务。

所有智能体能力——本地/远程模型、多模态输入、结构化输出、会话、任务编排、MCP 与鉴权——统一由 Z-AgentHub 提供；本 crate 提供类型化 Rust 客户端、可替换的传输层边界与互通探针。

---

<!-- z-agenthub-language-fit-start -->

## Rust：在交给 Agent 自主执行前，先把护栏做实

可靠的 Agent 运行时，关键不在提示词多聪明，而在工具调用出错时会发生什么。Rust 团队习惯用明确的归属、类型化错误和硬边界思考问题，这个客户端让同样的纪律包住 Agent 驱动的工作。

### 动态工具为什么让 Rust 团队难受

- 所有权、生命周期和异步类型让生成的工具代码难评审，尤其当参数以动态 JSON 进来时。
- 编译时间和快速变化的生态，不奖励一次性适配器，也不宽容松散的错误处理。
- 真正危险的地方很少是模型调用本身，而是之后的文件、进程或网络动作。

### 给每个 Agent 动作套上类型化边界

```mermaid
flowchart LR
    Hub["Z-AgentHub 计划"] --> Req["JSON 工具请求"]
    Req --> Validate["类型化校验"]
    Validate --> Policy{"能力边界允许？"}
    Policy -- "否" --> Deny["结构化错误"]
    Policy -- "是" --> Exec["沙箱内执行"]
    Exec --> Audit["结果与审计记录"]
    Audit --> Hub
```

### Rust 客户端能落地什么

- 把传入的工具参数校验成类型化请求，只执行策略允许的文件、进程或网络动作。
- 让长时服务在高负载下保持存活，把失败呈现为结构化错误，而不是 panic 或静默超时。
- 规划、模型和会话交给 Z-AgentHub，Rust 继续做有明确能力边界和审计字段的执行器。

### 风险：只会提示词与 Rust 边界

| 风险 | 仅提示词 Agent | Rust 客户端加 Hub |
| --- | --- | --- |
| 参数错误 | 模型可能盲目重试 | 类型校验提前拒绝 |
| 写文件 | 相信生成的路径 | 策略检查能力边界 |
| 长时故障 | 进程静默退出 | 结构化错误并重启 |

推理和编排归 Z-AgentHub；本仓库提供类型化 Rust 客户端、可替换传输和探针。Rust 守住最后一段可观测的可靠性。

---

## 架构

```mermaid
flowchart LR
    subgraph CLIENT["Rust 侧（本仓库）"]
        APP["Rust 应用"]
        SDK["agenthub::Client<br/>src/client.rs"]
        PROBE["互通探针<br/>src/bin/z_agenthub_probe.rs"]
        BIND["内置 LingoFuse 绑定<br/>vendor/lingofuse"]
    end
    subgraph LF["LingoFuse"]
        EP["ipc:z_agenthub"]
        NAME["ZAgentHub"]
    end
    subgraph HUB["Z-AgentHub 服务端"]
        RT["HubRuntime"]
        CAP["模型网关 / 多模态 / 会话 / 编排 / MCP"]
    end
    APP --> SDK --> BIND --> EP --> NAME --> RT
    PROBE --> SDK
    RT --> CAP
```

| 层 | 职责 |
| --- | --- |
| Z-AgentHub | 智能体主循环、模型 Provider、会话、任务编排、MCP、鉴权与审计 |
| LingoFuse | 跨语言 IPC 传输、JSON Call 与统一错误信封 |
| 内置绑定 | Rust 底层 FFI 加载与 DataHandle 访问 |
| 本 crate | Z-AgentHub 协议客户端与互通探针 |

---

## 统一协议

- 默认端点：`ipc:z_agenthub`
- 目标应用：`ZAgentHub`
- 传输：LingoFuse JSON Call
- 成功信封：`{"ok":true,"status":200,"data":{...}}`
- 失败信封：`{"ok":false,"status":<code>,"error":"...","data":{...}}`
- 鉴权：服务端启用鉴权时，请求 JSON 增加 `token` 字段
- 默认能力：22 个 JSON API，覆盖发现、会话、任务与编排

`service_info` 直接返回服务信息；其余业务接口返回统一信封。客户端先调用 `service_info`、`health`、`manifest`，再创建会话或提交任务。

### 客户端 API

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
        "总结当前任务",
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

- `connect()` / `close()`：初始化与清理 LingoFuse IPC 连接
- `call_raw(api, payload)`：通用原始调用，返回完整 JSON 对象
- `service_info()` / `health()` / `manifest()` / `tools()`：能力发现
- `create_session(title, agent)`：创建会话
- `list_sessions(limit)` / `get_session(id)` / `delete_session(id)`：会话管理
- `chat(message, options)`：发送消息，返回 `task_id`、`task` 与 `answer`

全部 22 个 API 都可以通过 `call_raw` 调用；测试中可实现 `Transport` 注入模拟传输层。

---

## 快速开始

### 1. 启动 Z-AgentHub LingoFuse 服务端

按 [Z-AgentHub 客户端接入文档](https://github.com/PassByYou888/Z-AgentHub/blob/main/docs/CLIENT_INTEGRATION.md) 启动服务端，默认监听 `ipc:z_agenthub`。

### 2. 环境要求

- Rust 1.70 或更高版本
- `LingoFuse64.dll` / `liblingofuse.so` / `liblingofuse.dylib` 位于加载器搜索路径
- 首次构建需要访问 crates.io 获取 `serde`、`serde_json`、`libloading`

LingoFuse Rust 绑定已内置于 `vendor/lingofuse`，本 crate 不要求本机预先存在 LingoFuse 源码目录。

### 3. 构建与测试

```powershell
cargo test
cargo build --release
```

### 4. 运行互通探针

```powershell
cargo run --release --bin z_agenthub_probe
```

也可以传参：

```powershell
cargo run --release --bin z_agenthub_probe -- --endpoint ipc:z_agenthub --app ZAgentHub --timeout 10000 --chat "Hello"
```

使用 `--session <id>` 可加入已有会话，`--keep-session` 保留新建会话，`--delete-session` 在退出前删除目标会话。环境变量：`Z_AGENTHUB_ENDPOINT`、`Z_AGENTHUB_APP`、`Z_AGENTHUB_TOKEN`、`Z_AGENTHUB_SESSION`。

成功时最后一行标准输出为 JSON 对象（LingoFuse 原生库可能先打印一行 `Quiet = True` 状态信息），包含 `service`、`version`、`apis_count`、`health_ok`、`tools_count`、`session_ok`、`list_contains_session`、`roundtrip`、`session_deleted` 等字段。

---

## 仓库结构

| 路径 | 说明 |
| --- | --- |
| `src/lib.rs` | crate 导出 |
| `src/client.rs` | Z-AgentHub Rust 客户端、类型与 LingoFuse 传输层 |
| `src/bin/z_agenthub_probe.rs` | 统一协议互通探针 |
| `vendor/lingofuse/` | 内置 LingoFuse Rust 绑定 |
| `Cargo.toml` | crate 清单 |

---

## 跨语言互通

Pascal、C++、C#、TypeScript、Go、Rust、Java 客户端共享同一个端点、应用名与 JSON 契约：

- [LingoFuse-pasAgent](https://github.com/PassByYou888/LingoFuse-pasAgent)（Pascal v1）
- [LingoFuse-pasAgent-v3](https://github.com/PassByYou888/LingoFuse-pasAgent-v3)（Pascal v3）
- [LingoFuse-cppAgent](https://github.com/PassByYou888/LingoFuse-cppAgent)（C++）
- [LingoFuse-csharpAgent](https://github.com/PassByYou888/LingoFuse-csharpAgent)（C#）
- [LingoFuse-tsAgent](https://github.com/PassByYou888/LingoFuse-tsAgent)（TypeScript）
- [LingoFuse-goAgent](https://github.com/PassByYou888/LingoFuse-goAgent)（Go）
- [LingoFuse-rustAgent](https://github.com/PassByYou888/LingoFuse-rustAgent)（Rust，本仓库）
- [LingoFuse-javaAgent](https://github.com/PassByYou888/LingoFuse-javaAgent)（Java）

任一语言客户端创建的会话与任务都保存在同一个 Z-AgentHub 实例中，可被其他语言客户端读取或继续。

---

## 边界

- 本 crate 不包含模型推理、Agent 主循环、Provider 网关、会话存储、任务编排或 MCP 服务端实现，这些由 Z-AgentHub 负责。
- 服务端能力以 `manifest` 实时响应为准。
- 内置的 `lingofuse` crate 是底层 LingoFuse 绑定，本 crate 在其上实现 Z-AgentHub 协议客户端。

## 许可证

MIT，见 [LICENSE](LICENSE) 与 [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md)。
