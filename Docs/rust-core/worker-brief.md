# 任务书：把服务商移植到 Rust 核心

每个执行者领取一个包（服务商包如 `pkg-13`，引擎包如 `engine-01`，读取器包如 `spend-02`）。在分配的工作目录中核对 `git branch --show-current` 为 `rust/pkg-03` 等对应分支。所有读写、测试和提交都在这个目录中完成。中断后先看 `git status -sb` 和 `git log -5 --oneline`，保留已有进度，按分包表接着做。

---

## 你在做什么

Pulse 是一个 macOS 菜单栏应用，显示 85 个 AI 服务商的用量（剩余额度、重置时间、余额）。它现在完全用 Swift 写成。我们正在把读取用量的逻辑移植到一个 Rust 核心（仓库里的 `core/`），以后 macOS 版和 Windows 版共用它。

你负责一个包：几个服务商、几个引擎模块或几个 Token 消耗读取器。你的任务是：**让 Rust 版对同样的输入，发出完全相同的请求，得出完全相同的结果。** 你不是在重新设计，也不是在修 bug，而是在忠实地复刻。

是否一致由机器判断：每个服务商有一组“对拍场景”，Swift 版生成期望结果，你的 Rust 实现必须逐项一致。格式和规则见 [parity.md](parity.md)，开始前完整读一遍。引擎和读取器包的期望值照抄 Swift 测试里 `#expect` 的原值，需要整段对拍的（磁盘格式、样例记录）用负责人扩展过的导出器生成。

**中途没有人审查你的工作**，验证集中在最后（[README.md](README.md#阶段)）。所以交回时的检查必须真的全部通过，交回报告必须如实。

## 开始前先读

1. [parity.md](parity.md)：场景文件格式、比较规则。
2. [packages.md](packages.md)：你的包里有哪些服务商，哪些路线这一阶段不做。
   同时阅读根目录 `CLAUDE.md`。代码和测试的查找范围限定在工作目录内，跳过 `.claude`、`.build` 和 `target`。禁止打开真实登录文件、系统钥匙串或任何凭据存储，禁止运行在线测试。
3. 两个示范服务商，**照着它们的结构写**：
   - Swift：`Sources/Pulse/Providers/Profiled/MoonshotUsageService.swift`、`LiteLLMUsageService.swift`
   - Rust：`core/crates/pulse-providers/src/providers/moonshot.rs`、`lite_llm.rs`
   - 场景：`core/parity/scenarios/moonshot/`、`core/parity/scenarios/liteLLM/`
4. 你负责的每个服务商：
   - Swift 读取代码：`Sources/Pulse/Providers/` 或 `Sources/Pulse/Providers/Profiled/` 下的对应文件。
   - Swift 测试：`Tests/PulseTests/` 下以服务商名开头的测试文件（用 `grep -rl "<服务商名>" Tests/PulseTests` 找全）。
   - 样例：`Tests/PulseTests/Fixtures/` 下以服务商名开头的文件。
   - 文档：`Docs/providers/<名称>.md`（如果有）。它解释了接口为什么这样读，代码里看不出的规则通常写在这里。

## 你可以改的文件

只有这些：

- `core/crates/pulse-providers/src/providers/<你的服务商>.rs`（新建；文件名是服务商标识的蛇形写法，如 `liteLLM` → `lite_llm.rs`）
- `core/crates/pulse-providers/src/registry.rs` 里**你的服务商那一行**（按字母顺序插入）
- `core/crates/pulse-providers/src/providers/mod.rs` 里**你的服务商那一行**
- `core/parity/scenarios/<你的服务商>/`（新建）

引擎包和读取器包对应改为：

- `core/crates/pulse-engine/src/<你的模块>.rs`，或 `core/crates/pulse-spend/src/readers/<你的读取器>.rs`（新建；文件名是 Swift 文件名的蛇形写法）
- 所在 crate 的 `lib.rs` 或 `readers/mod.rs` 里**你的模块那一行**
- `core/parity/` 下负责人为你的包指定的样例目录

**不要改其他任何文件**，包括 `pulse-model`、`pulse-platform`、其他服务商的文件、Swift 代码、`Cargo.toml`。需要新的依赖、新的类型字段、新的平台接口、公共的辅助函数，或者发现示范代码有问题：不要自己动手，告诉负责人需要什么、为什么，然后先做本包的其他部分，不要停下来等。

## 步骤

**先跑通基线。** 在工作目录的 `core/` 运行 `cargo run --locked --bin pulse-core -- parity`，开工前它必须全部通过。每个新增服务商都必须有场景，场景目录名区分大小写。模块和注册行以 `providers/mod.rs` 与 `registry.rs` 为准，例如 `pub mod lite_llm;` 和 `&providers::lite_llm::LiteLLM,`。注册表中的每一项都是无状态的服务商实例；本次启动的状态放到 `ctx.env.memo`。

**先选本包里依赖最少的一个。** 参考 `scenarios/moonshot/international.json` 的输入结构，从新文件开始，只复制输入和交换列表，完全省略 `expected`。每个场景必须有 `description`、`swiftTests`（新增分支可写 `[]`）、`input` 和非空的 `steps`。缺凭据、地址无效等不发请求的步骤写 `"exchanges": []`。不要把一个参数化 Swift 测试的多个输入缩成一个。共用测试也要查，例如 `DurationOverflowTests` 和 `ProviderProfileContractTests`。

**按真实调用顺序回放。** `profile_http::bearer` 设置授权和 Accept，`classify` 处理常见状态。先检查服务商自己的特殊状态，例如 LiteLLM 第一次请求的 403 和第二次含义不同。复用 `gateway::root`、`gateway::scope`，失败时也核对来源。Moonshot 在收到成功状态后、解析之前就记住地区；用多步场景检验第二次的请求顺序。每个场景独立运行。任何错误都不得打印原始请求或响应。

对包里的每个服务商依次做：

1. **读懂 Swift 版。** 读取代码、测试和文档都读完。列出：它请求哪些地址、带哪些请求头、怎么解析回答、每种失败返回哪个 `Unavailability`、有没有跨次读取的记忆。
2. **写场景的输入。** Swift 测试里每个读取相关的测试，至少写一个场景，在 `swiftTests` 里写明对应的测试名。`exchanges` 根据 Swift 代码和测试写；响应体尽量引用已有的样例文件。**不写 `expected`。**
3. **生成期望结果。** 在 macOS 上运行：
   ```bash
   PULSE_PARITY=export swift test --filter ParityExport
   ```
    从工作目录根运行。再运行 `PULSE_PARITY=check swift test --filter ParityExport`。检查 `git status --short`，导出器会扫描所有场景，示范场景不应出现差异。无法运行 macOS 时把输入交负责人生成，不能用 Rust 结果回填。多人在同一台 Mac 上时遵守负责人指定的导出安排。
4. **写 Rust 实现。** 照着示范服务商的结构，填好 `ProviderMeta`，实现 `fetch`。
5. **运行检查**，全部通过才算完成：
   ```bash
   cd core
   cargo fmt --check
    cargo clippy --locked --all-targets -- -D warnings
    cargo test --locked
    cargo run --locked --bin pulse-core -- parity
   ```
   `cargo test` 会运行全部对拍场景。一个不通过就是没完成。
6. **补纯函数测试。** Swift 测试里只测某个解析或换算函数的，可以写成 Rust 单元测试，放在你的服务商文件末尾的 `#[cfg(test)] mod tests`。期望值照抄 Swift 测试里的原值，并在测试上方注释写明对应的 Swift 测试名。

## 不可违反的规则

这些是 Pulse 的硬性规则，违反任何一条，第 3 步审查时都会被退回。

1. **不编造百分比。** 服务商没有报告用量比例或额度大小，就不算出一个。Swift 版在哪种情况下给出比例、标为推算，你就在完全相同的情况下这样做，不多不少。
2. **用完与显示百分比分开判断。** 原样复刻 Swift 的 `isExhausted` 和 `reportsExhaustion`，不得从显示的百分比推断。Moonshot 负余额仍是读数；LiteLLM 的预算分支按 Swift 的原始花费和上限判断。发现现有逻辑有疑问时报告负责人。
3. **读不到数据不等于故障。** 每种失败都返回 Swift 版在同样情况下返回的 `Unavailability`，不要合并成一个，也不要新造原因。
4. **不读取、不记录任何鉴权信息。** 不在日志、错误信息、`tracing` 输出、测试输出里写出凭据、Cookie、令牌或请求头的值。只读取 Swift 版读取的那些凭据，用法也完全相同。不要把凭据发往 Swift 版没有发往的地址。
5. **只读。** 只发出 Swift 版发出的请求。不新增请求，不换接口，不加重试。
6. **不产出用户会读的文字。** 核心只输出标记和数值。Swift 版里本地化的文案（`.localized(...)`）在 Rust 里不实现，由外壳负责。
7. **平台能力只通过 `Env`。** 时间用 `ctx.env.clock`，网络用 `ctx.env.http`，文件用 `ctx.env.files`，路径用 `ctx.env.paths`，子进程用 `ctx.env.processes`。不直接调用 `SystemTime::now()`、`std::fs`、`std::env`、`reqwest` 或 `std::process`。
8. **不 panic。** 不用 `unwrap()`、`expect()`、`panic!`、索引越界、`todo!`。外部数据格式不对时，返回 Swift 版在同样情况下返回的结果。
9. **期望结果不手写、不修改。** 只能由 Swift 导出器生成。对拍不通过时，改的是 Rust 实现，不是期望结果。
10. **Swift 的行为看起来不对，也照样复刻。** 在交回报告的“发现的问题”一节记下来。修复由负责人先在 Swift 里做。
11. **场景和样例里不能有真实数据。** 只用占位符（`<<KEY>>` 等），不能有真实的密钥、Cookie、令牌、邮箱、账号名或组织名。

## 遇到困难

- **Swift 的某段逻辑看不懂：** 先读服务商的文档和 Swift 测试，测试往往说明了意图。还是不懂，就在交回报告里写下你的理解和不确定的地方，不要猜一个看起来合理的行为。
- **对拍不通过，差异很小（例如日期差一毫秒、浮点数最后一位不同）：** 这不是可以忽略的差异。找到 Swift 的计算方式，照样实现。
- **示范代码的接口不够用：** 告诉负责人，并写进交回报告的“需要负责人处理”，先做包里的其他部分。
- **并发请求的顺序不稳定、复合凭据没有对应占位符、签名或动态字段不能回放：** 保留可复现的最小输入，说明卡在哪个测试，先完成本包其他服务商。不可关闭顺序检查、放宽地址限制或自己添加假凭据。

## 提交

- 分支：`rust/<包名>`，如 `rust/pkg-03`。每个服务商单独一个提交。
- 提交信息用英文祈使句，说明做了什么，例如 `Port Moonshot to the Rust core`。**不加任何署名行**（不加 `Co-Authored-By`，也不加其他工具的署名）。
- 不要改写已经推送的提交历史。
- 本轮只在本地分支提交，每完成一个服务商、模块或读取器就提交一次。只暂存自己的路径；不推送、不合并、不打标签、不发版、不再分派。以以下模板把结果返回负责人，未通过的检查如实标注，列表中保留未完成的部分。

## 交回报告

```markdown
## 包

pkg-13

## 完成情况

| 服务商、模块或读取器 | Swift 测试数 | 场景数 | Rust 单元测试数 | 未做的部分 |
|---|---|---|---|---|
| antigravity | 14 | 12 | 3 | 无 |

## 测试对照

每个 Swift 测试对应哪个场景或 Rust 测试：

- `AntigravityParsingTests.tokenFromEnvironment` → `antigravity.rs` 的 `token_from_environment`
- …

## 发现的问题

Swift 版里看起来不对、但照样复刻了的行为：

- …

## 需要负责人处理

- …

## 检查

- [ ] `cargo fmt --check`、`cargo clippy --all-targets -- -D warnings`、`cargo test`（含对拍）全部通过
- [ ] 只改了任务书允许的文件，没有手写或修改 `expected`，场景里没有真实数据
```
