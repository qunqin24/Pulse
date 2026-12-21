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

第 0 阶段实际输入以 `core/parity/scenarios/` 的示范文件为准。`<<ADDRESS>>` 展开为测试网关（含 `/v1`），`<<BARE_ADDRESS>>` 为无协议的同一地址，`<<HTTP_ADDRESS>>` 为公网明文地址。`<<EMPTY>>` 和 `<<BLANK>>` 分别测试空串和空格，未填写用 `null`。回复里的用户、团队和不相干的标识用 `<<USER>>`、`<<TEAM>>`、`<<OTHER>>`。离线模拟连接失败写 `"response": {"error": "unreachable"}`。非空家目录只允许写入测试临时目录内的相对内容。第 1 阶段不运行本机程序，Swift 导出器拒绝非空进程列表；C 类服务商需要的进程回放，由负责人在第 2 步分发前加进导出器。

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
