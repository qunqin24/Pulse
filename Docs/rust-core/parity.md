# 对拍：证明 Rust 与 Swift 的结果一致

总规划见 [README.md](README.md)。本文规定场景文件的格式、期望结果怎么生成、两边怎么比较。场景是 Rust 核心正确与否的唯一判据：对拍通过才能合并，期望结果不手写。

## 一个场景是什么

一个场景描述一次（或连续几次）读取：给定的凭据和设置、服务商的服务器会怎么回答、Swift 实际发出了哪些请求、最后得到什么读数。

文件位置：`core/parity/scenarios/<provider-id>/<场景名>.json`。`provider-id` 是 Swift `Provider` 的原始值（如 `moonshot`、`claudeCode`）；场景名用小写英文加连字符，说明它测的是什么（如 `china-key-falls-back.json`）。

```json
{
  "provider": "moonshot",
  "description": "国际站拒绝的密钥改问中国站，并在本次运行内记住",
  "swiftTests": ["MoonshotTests.china"],
  "input": {
    "account": "moonshot",
    "credential": "<<KEY>>",
    "serverAddress": null,
    "site": null,
    "source": "automatic",
    "settings": {},
    "now": "2026-12-20T08:00:00.000Z",
    "home": "/home/user",
    "files": {
      "/home/user/.codex/auth.json": { "fixture": "codex-auth.json" }
    }
  },
  "steps": [
    {
      "exchanges": [
        {
          "request": {
            "method": "GET",
            "url": "https://api.moonshot.ai/v1/users/me/balance",
            "headers": { "Authorization": "Bearer <<KEY>>" }
          },
          "response": { "status": 401, "headers": {}, "body": { "text": "" } }
        },
        {
          "request": {
            "method": "GET",
            "url": "https://api.moonshot.cn/v1/users/me/balance",
            "headers": { "Authorization": "Bearer <<KEY>>" }
          },
          "response": {
            "status": 200,
            "headers": { "Content-Type": "application/json" },
            "body": { "fixture": "moonshot-balance.json" }
          }
        }
      ],
      "expected": { "usage": { "...": "由 Swift 导出器写入" } }
    }
  ]
}
```

### 字段说明

第 0 阶段实际输入以 `core/parity/scenarios/` 的示范文件为准。`<<ADDRESS>>` 展开为测试网关（含 `/v1`），`<<BARE_ADDRESS>>` 为无协议的同一地址，`<<HTTP_ADDRESS>>` 为公网明文地址。`<<EMPTY>>` 和 `<<BLANK>>` 分别测试空串和空格，未填写用 `null`。回复里的用户、团队和不相干的标识用 `<<USER>>`、`<<TEAM>>`、`<<OTHER>>`。离线模拟连接失败写 `"response": {"error": "unreachable"}`。非空家目录只允许写入测试临时目录内的相对内容。

- **`swiftTests`**：这个场景对应的 Swift 测试，写成 `测试结构体名.函数名`。审查时用它核对覆盖范围。
- **`input`**：读取开始前的全部条件。
  - `credential`、`serverAddress` 只能用占位符：`<<KEY>>`、`<<KEY2>>`、`<<COOKIE>>`、`<<TOKEN>>`、`<<ADDRESS>>`。**永远不放真实凭据。** 运行时占位符被替换成固定的假值（如 `test-key-0001`），请求和响应里的占位符按同样的规则替换。
  - `now`：固定的当前时间，UTC，精确到毫秒。
  - `home` 与 `files`：虚拟的家目录和其中存在的文件。内容用 `{ "fixture": "文件名" }` 引用 `Tests/PulseTests/Fixtures/` 里的样例，或用 `{ "text": "..." }` 直接写。不列出的文件视为不存在。
  - `settings`：影响请求内容的设置，键名与 Swift 的属性名相同。没有的写 `{}`。
- **`steps`**：按顺序执行的几次读取，共享同一个 `LaunchMemo`（本次运行内的记忆），用来测试“记住地区”“第二次不再重试”这类行为。大多数场景只有一步。每一步的 `now` 可以用 `"advance": 秒数` 推进。
- **`exchanges`**：这一步里服务器会收到的请求，以及它的回答，按 Swift 实际发出的顺序排列。响应体用 `fixture` 引用样例文件，或用 `text`、`json` 直接写。
- **`expected`**：Swift 导出器写入的结果。**执行者不手写、不修改。**

### 本机工具与子进程

C 类服务商会读其他工具的文件、启动其他工具的命令行。文件放在 `input.files`；子进程写在 `input.processes`：

```json
"processes": [
  {
    "command": "codex",
    "arguments": ["app-server"],
    "stdin": { "text": "..." },
    "stdout": { "fixture": "codex-app-server-reply.jsonl" },
    "exitCode": 0
  }
]
```

`Processes` 的测试实现按命令名和参数匹配，返回预设的输出，并记录实际启动了什么。实际启动的命令也是比较内容之一。

第 2 步把所有调用按顺序放在一个 `input.processes` 数组里。只写命令名，例如 `security`、`dim`、`bl`、`arkcli`、`agy`、`ps`、`lsof`、`kiro-cli`、`codex`。`find` 只在剩余脚本里查找；查不到即视为未安装。固定路径的 `ps`、`lsof` 要明确给出调用。没有标准输入就省略 `stdin`。失败可用 `"error":"timedOut"` 或 `"error":"failed"` 代替 `exitCode`。RPC 以一次子进程为单位，`stdin.text` 是逐行按键排序、无多余空格、斜杠不转义的 JSON，每行末尾包括最后一行都带 `\n`，`stdout.text` 也要带行尾。Codex 和 Kiro 的服务商场景每步使用新客户端，持续连接的状态另用单元测试覆盖。两个回放器都不启动本机程序。

Cookie 可以写 `token_v2=<<COOKIE>>; session=<<TOKEN>>` 这样的模板，值只接受 `COOKIE`、`TOKEN`、`SESSION`、`USER`、`TEAM`、`ORG`、`KEY` 占位符。Cursor 的合成登录用 `<<SESSION>>`，Windsurf 的合成存储用 `<<WINDSURF>>`。固定为 `browserSession` 时把会话放进 `credential`；OpenCode Go 和 DeepSeek 的 `automatic` 可同时在 `credential` 传密钥、在 `settings.console` 传备用会话。Qoder 用 `settings.showsParts`。Claude 主账号用虚拟家目录里的文件或脚本中的 `security`，桌面路线用显式合成 Cookie；自动模式没有桌面授权。WorkBuddy 的桌面连接默认模拟应用未运行。禁止访问真实浏览器、桌面进程和钥匙串。二进制样例可用 `{"base64":"…"}`，仍只允许合成数据。

多步场景的 `memo` 以导出值为准。`typeSafe.action` 和 `typeSafe.foundAt` 保存动作和发现时间；`openCodeGo.workspace.<Cookie 的 SHA256 小写十六进制>` 保存工作区标识；`claudeCode.<账号 id>.plan`、`.checked` 保存套餐与查询时间，`claudeCode.desktop.organization`、`.plan`、`.at` 保存桌面会话选择。时间用带三位毫秒的 UTC 字符串，没有值的键省略。DeepSeek 的离线回放不从浏览器续期。

WorkBuddy 可用 `settings.userAgents: ["<<AGENT1>>", "<<AGENT2>>"]` 注入两条固定的浏览器标识。粘贴路线另接受两种固定的 `credential` 模板：`Cookie: _ga=<<KEY>>; sid=<<COOKIE>>\nUser-Agent: <<PASTED_AGENT>>`（JSON 中的 `\n` 表示换行）和 `sid=<<COOKIE>> User-Agent: <<PASTED_AGENT>>`。这两种情况下只使用粘贴的标识，所有请求都要核对 `User-Agent` 和 `Cookie`。

交互式进程用 `env.processes.start`，传入的 `Command.stdin` 为 `None`。逐条 `write` 包含换行的请求，`read_line` 返回不含换行的完整行，忽略被截断的末行；读到 `None` 后检查 `exit_code()`，超时返回 `ProcessError::TimedOut`。最终核对整个输入流。一次性调用可用 `run_bounded` 检查启动授权并限制输出。场景内的重试延迟不改变固定时间，只有步骤的 `advance` 推进时间。

Qwen Cloud 的 `feTraceId` 由 `(ctx.env.trace_id)()` 提供。Swift 和 Rust 回放都返回 `00000000-0000-4000-8000-000000000001`，原始请求仍逐项核对。应用的默认实现每次生成新的 UUID。

Codebuff 的 CLI 登录并发请求按用量、订阅顺序回放。两条请求都到达 Swift 回放器后才返回第一条响应，避免模拟的 401 过早取消订阅任务。Rust 另测用量被拒绝时不等待未完成的订阅请求。Helmcode 的 NaN Builders 路线可用 `<<NAN_SESSION>>` 验证域名和路径范围，`/api/usage` 的请求头只包含 `api=<<TOKEN>>; session=<<COOKIE>>`。

Codex 的用量历史、重置额度和关闭接口由 `pulse_providers::codex_account` 导出，与重置提醒共用额度类型。交互式子进程非零退出时不消费标准输出中的回复。Antigravity 通过 `Processes::network_offline()` 判断是否应跳过 CLI；测试脚本默认模拟网络可用，但不会发出实际请求。

JetBrains AI 的 `settings.expiringLogin: true` 把合成登录的剩余有效期设为 30 秒，核对续期顺序、新身份的使用和拒绝续期后的停止条件。每一步重新注入登录。

Qoder 的 `settings.creditDays: true` 模拟刷新后打开明细。回放器另行调用 `fetch_qoder_credit_days`，与 Swift 一起核对逐页请求和 `expected.creditDays`。完整月份包含 31 个本地日的 `date`、`used`、`charged`，无记录的日期为零；未取得完整月份时返回空对象。普通刷新不会请求明细。

## 引擎和读取器的样例

离线样例里的本地时间使用 UTC；应用仍按系统时区解析。LM Studio 缺少消息标识时，计算去重摘要前，Swift 导出器先把临时目录映射到与 Rust 相同的 `/home/user`。本地时间转换由 `Clock::local_instant` 和 `Clock::start_of_day` 处理。账本的夏令时测试用 `FixedClock::in_zone` 指定时区。

每包只写 `core/parity/samples/<包名>/*.json`。同一组 `ParityExport` 命令导出和核对。文件顶层写 `swiftTests`（字符串数组）和 `input`，由导出器添加 `expected`。`input.now` 必填，格式同上。每个样例使用全新的临时目录。

| `input.kind` | 输入和结果 |
|---|---|
| `records` | `client` 用 `AgentRecordReaders` 的标识；`roots` 是相对路径数组，`files` 是相对路径到文件内容的映射，例如 `{"logs/a.jsonl":{"text":"…"}}`。路径相对 `/home/user`，文件修改时间是 `now`。对比 `records` 全部字段、`readsOwnLog` 和 `noteCount`。 |
| `cache`、`history`、`report` | `account` 是账号 id，`disk` 可用 `{"json":…}` 或 `{"text":"…"}` 提供旧文件、损坏文件或 Rust 写出的文件；`report` 可用 `{"json":{"schemaVersion":1,"limits":[{"label":"sample","usedPercent":25}]}}` 提供一次合成读数。分别导出缓存文件与读数、历史文件、`UsageReport.encode` 的结果。输出包可传 `labels`、`pinnedWindows`。 |
| `ledger` | `disk.json` 是 Swift `FileCache`，或指定 `binary:true`、用 `disk.base64` 提供待解码的二进制文件。导出是否有效和经 Swift 编解码的 `json`；对只有单条记录、无需字典排序的样例，`exportBinary:true` 也导出 Swift 写出的 `base64`。 |
| `extension` | `account` 用 `extension#sample`，`report` 为合成程序输出；调用 `ExtensionReport.reading`，不运行程序。 |

读取器的 `records` 样例由 `cargo test` 自动比对。`devin-desktop` 配合 `ledger: true` 时，额外检查同一虚拟家目录中的 CLI 会话数据库，避免重复计入桌面镜像。`mcode` 先试原生日志，有记录时忽略捕获文件。每份样例连续读取两次，都要与 Swift 一致；再分别清空文件、截断一半，检查空文件不产生读数、损坏文件不触发崩溃。这两次破坏性测试只改内存副本，不计入对拍数。

引擎包在自己模块的单元测试中用 `include_str!("../../../parity/samples/engine-01/文件名.json")`（按包改目录）读入样例，比较 Swift 输出；反向测试把 Rust 写出的内容放到另一份样例的 `input.disk`，再由 Swift 导出，并在 Rust 测试里核对写出的内容与这份输入一致。其他纯函数按 Swift 测试的原值写单元测试。

## 期望结果怎么生成

由 Swift 生成，Rust 只负责追上：

```bash
PULSE_PARITY=export swift test --filter ParityExport
```

`ParityExport` 读入 `core/parity/scenarios/` 下的每个场景，按 `input` 设置好 Swift 的读取（回放 `URLProtocol`、固定时间、虚拟家目录），逐步执行，把结果写回场景文件的 `expected`，并把 Swift **实际发出的请求**与 `exchanges` 核对：

- Swift 发出了场景里没有的请求：导出失败，说明场景漏了一个回答，执行者要补上。
- 场景里有、Swift 没有发出的请求：导出失败，说明场景写错了。

所以 `exchanges` 由执行者根据 Swift 代码和 Swift 测试写出，再由导出器核实；`expected` 完全由导出器写。

离线回放固定系统版本为 `15.4.1`，应用版本为 `0`，按 UTC 日界归并同日到期的额度。Warp 的请求头和请求体都要核对系统版本，GitKraken 核对应用版本。Swift 导出时将 JSON 请求体按键排序，确保不同进程导出的结果一致；其他类型的请求体保留原文。实际运行的 Mac 版仍取本机版本和日历。

复合输入只接受指定组合：Devin 用 `<<TOKEN>> <<ORG>>` 或 `<<TOKEN>> <<TEAM>>`，xAI API 用 `<<TEAM>>:<<KEY>>`，火山引擎用 `<<KEY>>:<<KEY2>>`，Grok Bot 用 `<<SESSION>>`（仅含测试用户和固定过期时间的无效签名样例）。火山引擎的授权头由 Swift 按场景时间和合成输入生成，之后两端都核对完整值。

Swift 测试回放按源码声明顺序调度同一批并发请求：Command Code 先查身份，再依次回放额度和订阅；火山引擎先 Coding Plan 再 Agent Plan；New API 依次为订阅、用量和公开配置。其他请求仍按到达顺序逐条核对，重复、缺失或跨批次的请求会导致失败。

只检查不写入（CI 用）：

```bash
PULSE_PARITY=check swift test --filter ParityExport
```

生成的结果与文件里的不同就失败。

### 期望结果的内容

```json
"expected": {
  "usage": { "ProviderUsage 的全部字段，按 Swift 的属性名" },
  "requests": [ { "method": "GET", "url": "...", "headers": { "...": "..." }, "body": null } ],
  "processes": [],
  "memo": { "本步结束时 LaunchMemo 里的内容" }
}
```

`usage` 的编码由 `ParityExport` 定义，第 0 阶段定稿后冻结：

- 日期一律是 ISO 8601、UTC、毫秒精度的字符串。
- 可选字段为空时写 `null`，不省略，便于看出差异。
- 枚举写原始值；带关联值的枚举写成 `{ "case": "...", "关联值名": ... }`。
- 返回文字的计算属性（`name`、`percentText` 等）不导出。
- `account` 写成 `provider` 和 `slot`，`state` 与窗口 `kind` 都带 `case`。`hasBalance` 保留 Swift 是否有余额文字这一事实；金额、币种和单位写在 `creditRemaining`、`unitBalance`，不导出格式化的余额文字。请求只保留 `exchanges` 中列明的请求头。日期和缺失值见示范场景。
- `responses`（`ResponseLog.Entry`）和 `attempts`（`ConnectionDiagnostic.Attempt`）照常导出，它们会显示在设置的连接诊断里。

## 比较规则

`pulse-parity` 运行同一场景的 Rust 实现，逐项比较：

| 内容 | 规则 |
|---|---|
| `usage` | 结构完全相同；浮点数的相对误差不超过 1e-9；数组顺序有意义 |
| 日期 | 毫秒精度完全相同 |
| 请求的数量和顺序 | 完全相同 |
| 子进程 | 命令、参数、标准输入完全相同 |
| `memo` | 完全相同 |

### 请求的比较

- **方法**相同。
- **URL**：协议、主机、路径完全相同；查询参数作为集合比较，不计顺序，但每个参数的值完全相同。
- **请求头**：只比较场景 `exchanges` 里列出的请求头（名称不区分大小写），值完全相同。`User-Agent`、`Accept-Encoding` 等由 HTTP 库自动加上的请求头，除非场景列出，否则不比较。
- **请求体**：`Content-Type` 是 JSON 时按 JSON 比较（键的顺序不计）；是表单时按参数集合比较；其他按字节比较。

回放 `Http` 在请求不匹配时不返回响应，而是让场景直接失败，并打印期望与实际的差异。

## 场景要写到什么程度

- **Swift 测试里的每一个读取相关的测试，至少对应一个场景**，在 `swiftTests` 里写明。只测纯函数（解析某个字段、换算某个单位）的 Swift 测试，可以改为 Rust 单元测试，期望值照抄 Swift 测试里 `#expect` 的原值，并在测试上方的注释里写明对应的 Swift 测试名。
- **每个服务商至少有这几类场景**：正常读数；凭据被拒绝；服务器返回错误或格式变了；凭据缺失。服务商的 Swift 测试已经覆盖的，不重复。
- **翻译时发现 Swift 测试没覆盖的分支**（例如某个 `if` 只有一边被测到），补一个场景。期望结果照样由导出器生成，这等于顺便给 Swift 也补了测试。

## 安全

- 场景和样例里只有占位符，不能有真实的密钥、Cookie、令牌、邮箱、账号名、组织名。提交前检查。
- `Tests/PulseTests/Fixtures/` 的规则同样适用：配额回复只保留桶的标识、显示名、比例和重置时间（见 [../testing.md](../testing.md#fixtures)）。
- 对拍不连接任何真实服务器。回放 `Http` 之外的网络访问在测试里一律失败。
