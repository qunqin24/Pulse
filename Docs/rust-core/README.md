# Rust 核心迁移规划

状态（2027-01-02）：**24 个包已在本地合并，86 个服务商通过离线对拍。**（omp pass 于 2026-12-29 补上，共 87 个；Muse 于 2026-12-24 补上；它的期望结果由临时扩展过的导出器生成，仓库里的 `ParityExport.swift` 还缺 Muse 分支。） Mac 版已接入 UniFFI，默认使用 Rust 核心，可在「设置 → 实验性功能」中切回 Swift。构建和核对命令见 [Mac 接入](mac.md)，已启用的 4 个主账号的核对范围和限制见[集成审查](integration.md#真机验证进度)。

| 文档 | 内容 |
|---|---|
| 本文 | 目标、决定、架构、阶段、迁移期间的同步规则 |
| [parity.md](parity.md) | 对拍：怎么证明 Rust 与 Swift 的结果一致 |
| [integration.md](integration.md) | 本地合并、逐包检查、发现的问题和真机验证范围 |
| [smoke.md](smoke.md) | 在 Mac 上自行核对 13 个服务商的实时读数 |
| [windows.md](windows.md) | Windows 版的底层：联网、密钥、文件和命令行工具，以及试读一个服务商的命令 |
| [windows-paths.md](windows-paths.md) | 各服务商的本机文件在 Windows 上的位置，以及哪些现在还找不到 |
| [packages.md](packages.md) | 任务分包：每个执行者负责哪些服务商 |
| [lead-brief.md](lead-brief.md) | 负责人任务书：原样交给带领执行者的模型 |
| [worker-brief.md](worker-brief.md) | 执行者任务书：原样交给每个执行者 |

为什么这样决定：[../decisions/rust-core.md](../decisions/rust-core.md)。

## 已定的方向

用户 2026-12-20 决定：

- **核心用 Rust 写，两个平台共用。** 87 个服务商的读取、刷新调度、缓存、账本、预测和提醒判断都放进核心。
- **Mac 保留 SwiftUI 和 AppKit 外壳。** 最后一步通过 UniFFI 接入 Rust 核心，用一个总开关整体切换，Swift 的读取代码保留一个发版周期作后备（用户 2026-12-21 改定，原为按服务商逐个切换）。
- **Windows 外壳用 C#**：Win32 负责窗口和输入，Composition 与 Direct2D 负责面板绘制，WinUI 3 负责设置窗口。先做原型验证，另行规划，不在本目录范围内；只属于 Windows 的工作和待决定的问题记在 [windows-shell.md](../windows-shell.md)。
- **逐步替换，不推倒重写。** 任何时候 Mac 版都能照常发布。
- **验证集中在最后**（用户 2026-12-21 决定）。中途不设审查关卡、不逐阶段做冒烟测试，只要求每个包交回时自己的对拍通过。
- **多个执行者并行移植，用对拍判断对错。** 期望结果由 Swift 生成，不由人或模型手写。

## 目标与非目标

**目标：** Rust 核心对同一输入给出与 Swift 版完全一致的结果，包括请求了什么、得出什么读数、缓存怎么合并、什么时候提醒，以及 `--json` 的输出。

**非目标：**

- 迁移期间不加功能，也不顺手修 bug。Rust 只复刻 Swift 的行为。
- 不做 Windows 外壳，也不改 Mac 界面（第 3 步之前）。
- 不追求 Rust 代码比 Swift 更好看；结构可以不同，行为必须相同。

## 原则

1. **行为以 Swift 为准。** 发现 Swift 的行为看起来不对，照样复刻，并在 PR 里记下来。修复先在 Swift 里做，重新生成期望结果，Rust 再跟进。
2. **对错由机器判断。** 每一条行为都要有一个对拍场景或一个 Rust 单元测试。期望值只有两个来源：Swift 导出器生成的结果，或者 Swift 测试里 `#expect` 的原值。
3. **核心不产出用户会读的文字。** 只输出稳定的标记：窗口种类（`fiveHour`、`weekly` 等）、不可用原因（`Unavailability` 的原始值）、金额与币种的数值。翻译和数字格式由外壳负责，这样两个平台的文案只有一份来源，也不需要在 Rust 里处理本地化。
4. **平台能力全部通过接口注入。** 网络、时间、文件、路径、凭据、子进程、通知、设置都是接口。核心代码里不直接调用 `SystemTime::now()`、`std::env::home_dir()`、`std::process::Command` 或任何网络库；这些只出现在平台实现里。这样才能对拍，也才能在 Windows 上换实现。
5. **项目的硬性规则全部照搬**，见 [worker-brief.md](worker-brief.md#不可违反的规则)：不编造百分比；只有服务商说用完才算用完；读不到数据不等于故障；关闭的服务商不读取；不读取、不记录任何鉴权信息；Pulse 只读。
6. **公共部分只由负责人修改。** 执行者只改自己负责的服务商文件和场景目录。需要改公共代码时提出来，由负责人决定。

## 架构

Rust 代码放在仓库根目录的 `core/`，是一个 Cargo workspace。与 Swift 代码放在同一个仓库，原因是两边共用 `Tests/PulseTests/Fixtures/` 里的样例，同一个 PR 可以同时改 Swift 和 Rust，CI 也能同时跑两边。

```
core/
  Cargo.toml                    workspace
  crates/
    pulse-model/                数据类型，与 Swift 一一对应           负责人
    pulse-platform/             平台接口与测试用的假实现               负责人
    pulse-providers/            每个服务商一个文件                     执行者
      src/providers/<id 的蛇形写法>.rs
      src/registry.rs           每个服务商一行，按字母排序
    pulse-engine/               刷新、缓存、账本、预测、提醒            第 2 步
    pulse-spend/                Token 消耗读取器                       第 2 步
    pulse-parity/               对拍运行器
    pulse-cli/                  pulse-core 可执行文件：--json、smoke（macOS）、parity
    pulse-ffi/                  给 Swift（UniFFI）和 C# 的接口          第 2 步搭好，第 3 步接入
  parity/
    scenarios/<provider-id>/*.json
```

### 依赖

| 用途 | crate | 说明 |
|---|---|---|
| 异步 | `tokio` | 多线程运行时 |
| HTTP | `reqwest` | 关闭默认特性，用 `rustls-tls`、`json`、`gzip`、`brotli`；只在 `pulse-platform` 的实现里出现 |
| JSON | `serde`、`serde_json` | 字段名与 Swift 属性名相同（camelCase） |
| 时间 | `chrono`、`chrono-tz` | 统一用 UTC 的 `DateTime<Utc>`；本地日期按注入的 IANA 时区换算 |
| 文本 | `unicode-segmentation` | 会话标题按 Swift 的扩展字素簇边界截断 |
| SQLite | `rusqlite`，`bundled` 特性 | 三个平台用同一份 SQLite |
| 加密 | `aes-gcm`、`sha2`、`hmac`、`pbkdf2`、`base64` | RustCrypto 系列 |
| 错误 | `thiserror` | 只在内部用；服务商的结果永远是值，不是错误 |
| 日志 | `tracing` | 不得记录凭据、Cookie、令牌、请求头的值 |

Rust 版本：stable，edition 2024。CI 用 `RUSTFLAGS=-D warnings`、`cargo clippy -- -D warnings`；`pulse-providers`、`pulse-engine` 和 `pulse-spend` 另外禁止 `unwrap`、`expect`、`panic!`、`todo!`、`unimplemented!`（`clippy::unwrap_used` 等设为 deny，测试代码除外）。

### 核心类型（`pulse-model`）

与 Swift 一一对应，字段名相同，第 0 阶段由负责人写完并冻结：

- `ProviderId`：87 个服务商和 `pulseExtension`，序列化值与 Swift `Provider` 的原始值相同。
- `AccountKey`：服务商加槽位，`id` 的写法与 Swift 相同（`claudeCode`、`claudeCode#work`、`extension#<id>`）。
- `ProviderUsage`、`UsageWindow`（含 `Kind`、`Estimate`、`BalanceDenominator`、`Expiry`、`Amounts`）、`Unavailability`、`UsageRoute`、`UsageSource`、`CreditAmount`、`UnitBalance`、`UsageMetric`、`ConnectionDiagnostic.Attempt`，对应 `Sources/Pulse/Usage/ProviderUsage.swift` 等文件。
- Swift 里的计算属性（`isSpent`、`fullMeansSpent`、`remainingFraction`、显示用的百分比规则等）也在这里实现，因为 `--json` 和两个平台的外壳都依赖它们。返回文字的计算属性（`name`、`percentText`、`lengthText`）不搬，由外壳实现。

### 服务商接口（`pulse-providers`）

```rust
pub struct FetchContext<'a> {
    pub account: AccountKey,
    pub credential: Option<String>,     // 用户在 Pulse 里填写或保存的凭据
    pub server_address: Option<String>, // keyAndAddress 类
    pub site: Option<&'a Site>,
    pub source: UsageSource,
    pub settings: &'a ProviderSettings, // 影响请求内容的设置
    pub env: &'a Env,
}

pub struct Env {
    pub http: Arc<dyn Http>,
    pub clock: Arc<dyn Clock>,
    pub files: Arc<dyn Files>,
    pub paths: Arc<dyn Paths>,
    pub processes: Arc<dyn Processes>,
    pub memo: Arc<dyn LaunchMemo>, // 只在本次运行内记住的东西，例如 Moonshot 的地区
}

#[async_trait]
pub trait UsageProvider: Send + Sync {
    fn meta(&self) -> &'static ProviderMeta;
    /// 永不失败：读不到时返回带原因的不可用结果，与 Swift 相同。
    async fn fetch(&self, ctx: FetchContext<'_>) -> ProviderUsage;
}
```

`ProviderMeta` 对应 Swift 的 `ProviderProfile` 中不含文字的部分：名称（产品名，各语言相同）、计费类型、凭据种类、读取路线、站点、`setupSlug`、`discoveryPaths`、品牌色、图标资源名，以及 `reportsSpendableBalance` 等标志。`accessDescription`、`keySubtitle` 等文案留在外壳。逐个手写的 24 个服务商也按同样的结构写 `ProviderMeta`。

`registry.rs` 每个服务商一行、按字母排序，几个执行者同时新增时冲突只发生在相邻行，容易解决。

### 平台接口（`pulse-platform`）

| 接口 | 作用 | 测试用实现 |
|---|---|---|
| `Http` | 发请求、收响应；代理设置由实现处理 | 回放：按场景里的请求返回预先录好的响应，并记录实际发出的请求 |
| `Clock` | 当前时间、睡眠 | 固定时间，可手动推进 |
| `Files` | 读文件、列目录、文件是否存在、修改时间 | 内存文件系统 |
| `Storage` | Pulse 自己的文件及元数据 | 内存 |
| `Paths` | 家目录、Pulse 数据目录、其他工具的配置目录 | 固定的虚拟路径 |
| `Processes` | 启动子进程、超时结束、找命令 | 预设的输出 |
| `SecretStore` | Pulse 自己保存的密钥与会话（`keys.dat`、`accounts.dat`） | 内存 |
| `Notifier` | 发通知 | 记录发了什么 |
| `LaunchMemo` | 本次运行内的记忆 | 内存 |

`pulse_platform::system` 提供系统时钟、只读文件与路径。独立 CLI 在 macOS 用 `plist` 读取已落盘的偏好，用 Foundation 按面板规则排序。`--json` 只看缓存。[实时验证脚本](smoke.md)单独启动 Rust 读取器和临时 Swift 辅助程序，复用现有代理设置与密钥存储。Mac 应用仍使用 Swift。

## 阶段

第 0 阶段（地基、两个示范服务商）和第 1 阶段（A 类 48 个服务商）已在 2026-12-20 完成，记录见 [packages.md](packages.md#已完成)。剩下两步：

| 步 | 内容 | 方式 |
|---|---|---|
| 2 | 其余全部：B、C 类服务商与 A 类的备用路线、引擎、Token 消耗读取器、`pulse-ffi` 的骨架 | 负责人先做公共部分，然后[全部包](packages.md#第-2-步全部同时开工)同时开工 |
| 3 | 验证与切换：合并、审查、真实凭据冒烟、Mac 整体切到 Rust | 负责人，按顺序一次做完 |

**验证集中在第 3 步。** 中途不审查 PR，不逐阶段做冒烟测试，引擎也不要求先翻译测试、审查后再写实现。每个包交回时只需 `cargo test`（含自己的对拍）通过——这是机器检查，不占额外的步骤。代价是问题发现得晚，修起来可能牵连几个包。

### 第 2 步：负责人先做的公共部分

执行者依赖的东西必须先存在，否则并行只会返工。负责人一次做完，再分发全部包：

1. **新 crate 的骨架。** `pulse-engine`、`pulse-spend`、`pulse-ffi`，以及它们共用的类型。
2. **平台接口补齐。** `Processes`、`SecretStore`、`Notifier` 的接口和测试用实现，C 类服务商和引擎要用。
3. **期望结果的来源。** 服务商场景照旧由 Swift 导出器生成。引擎和读取器的期望值照抄 Swift 测试里 `#expect` 的原值；需要整段输入输出对拍的（缓存、账本的磁盘格式，读取器的样例记录），由负责人扩展导出器。
4. **被依赖最多的模块。** 引擎的金额、汇率与模型计价（其余引擎模块都用到），读取器的共用路径和解析工具。

第 2 步的公共入口：

- `pulse_platform::replay::offline(home, now)` 生成完全离线的 `Env`。用 `MemoryFiles` 放其他工具的合成文件，`storage` 存 Pulse 自己的数据，`secrets` 和 `notifier` 分别注入凭据存储和通知替身。离线环境默认没有进程或 HTTP 回答，按需换成脚本。禁止绕过这些接口。
- Pulse 自己管理的登录通过 `env.secrets.login(&account)` 区分不存在、无法读取和已登录。平台负责为旧记录补上与 Swift 一致的登录标识。续期沿用原登录标识，`renew` 在同一个锁内检查当前登录、账号和到期时间后才写入，避免恢复已退出的登录。JetBrains AI 对拍在每一步用 `MemoryStore` 注入与 Swift 导出器一致的合成登录。Cursor 编辑器登录由平台提供，核心只处理传入的令牌。
- `env.runtime.shared::<T>()` 在同一个环境中持有进程会话、并发控制和登录代次等运行状态。每个服务商使用独立类型，按账号隔离。不要在其中持有 `Env` 本身或保存原始凭据。可对拍的业务值仍写入 `memo`，每个场景有独立的环境。`Processes::may_prompt` 标识可能触发系统授权弹窗的进程实现。`Clock::start_of_day` 将本地日期转换为当日开始的时间，离线默认使用 UTC。
- 读大日志时可用 `Files::length`、`identity` 与 `read_range` 检查大小、替换和追加。`Storage::metadata` 可返回 Pulse 文件的大小和修改时间。`ProviderUsage.cached_balance_text` 保留余额文字，供缓存写回和 JSON 输出使用。Codex 的 `codex_credits` 在进程内另传未舍入的数值，由 Mac 版按界面语言格式化，不改变缓存文件。两个字段都不加入离线服务商对拍结果，真机核对会比较余额。
- `pulse_engine` 导出 `Money`、`DisplayCurrency`、`ExchangeRates`、`ExchangeRateKeeper`、`ModelPrices`、`CustomModelPrices`、`PriceTable`、`ModelPriceLookup`、`TokenTally`、`TokenCost` 和 `AgentUsageRecord`。`swift_date` 处理 Foundation 默认的 2001 年时间原点。价格表、汇率通过注入的 `Http` 和 `Storage` 读写；对拍只用回放。`pulse-ffi` 通过 UniFFI 提供 `MacCore` 和 `MacHost`，详见 [Mac 接入](mac.md)。
- `pulse_spend::{inputs, read}` 负责分派。每个主读取器文件定义 `pub const READER: crate::Reader`，在 `src/readers/mod.rs` 的 `readers!` 中加一行 `模块名,`；纯辅助文件在宏外加 `pub mod 模块名;`。`clients` 填 Swift 标识，两个 Cline 读取器都注册 `cline`，VS Code 排在 CLI 前；MiniMax 原生日志注册 `mcode-native`，捕获文件注册 `mcode`。`inputs` 对会话、结构化日志和捕获组填 `None`（公共 `paths` 已处理），其余填 `Some(fn(&Env, &str, &Environment) -> Vec<PathBuf>)`。`read` 为 `fn(&Env, &str, &[PathBuf]) -> Read`，返回记录和稳定的提示标记。`support` 提供文件遍历、内存 SQLite、JSONL、CSV、日期、计数、去重和编辑器用量合并。每个新读取器文件也单独运行 `rustfmt --edition 2024`，宏内声明的文件不会由 `cargo fmt` 自动发现。
- 引擎和读取器的整段对拍见 [样例格式](parity.md#引擎和读取器的样例)。各包用各自工作目录的 `.build` 和 `core/target`，同机执行时 Swift 用 `swift test -j 2`，Rust 用 `CARGO_BUILD_JOBS=2`。只把对应包的场景或样例加入提交。
- `pulse_spend::pi::{parse, usage}` 解析 Pi、Prime、MiniMax Code 共用的日志结构，`paths::cwd_values` 读取项目目录。`pulse_engine::compression::decode` 为账本、DSH 和 Zed 解压 zstd，结果的 `complete` 区分完整帧与截断帧。账本只接受完整帧。
- `pulse_spend::read_for_ledger` 在合并 Devin 桌面端和 CLI 时抑制重复记录。`BudgetEstimator` 直接使用 `UsageLedger` 的时间段。`UsageStore` 通过 `UsageCache` 的存储恢复余额基准，重置账号时调用 `UsageServices::forget_observations`；Codex 卡片和提醒共用 `codex_account` 的重置额度，提醒通过 `observe_reset_credits` 接收结果。Mac 版由 Swift 驱动调度并接入系统通知。

### 第 3 步：验证与切换

按顺序做，前一项不通过不做下一项：

1. **合并全部分支。** `core/` 下 `cargo fmt --check`、`cargo clippy --all-targets -- -D warnings`、`cargo test` 通过；`PULSE_PARITY=check swift test --filter ParityExport` 与仓库一致；`swift build` 没有警告，`swift test` 全部通过。
2. **审查。** 负责人按 [lead-brief.md](lead-brief.md#审查) 的清单逐包检查，把各包的“发现的问题”汇总交给用户。
3. **真实凭据冒烟。** 用户本人在 Mac 上运行[独立验证脚本](smoke.md)，每类服务商抽查几个，本机进程类（Claude Code、Codex、Antigravity、Kiro）全部看一遍。
4. **Mac 接入。** `pulse-ffi` 用 UniFFI 生成 Swift 绑定；一个总开关决定读取走 Swift 还是 Rust。`SecretStore` 的 macOS 实现必须能打开现有的 `keys.dat`（密钥由 `IOPlatformUUID` 派生），否则用户要重新填写全部密钥。在真机上打开 Rust 读取，与 Swift 的读数逐个对照，并检查缓存、账本和历史在切换后仍在。
5. **后续发版计划（未执行）。** 是否更换默认核心、发版及移除 Swift 读取代码均需另行确认。当前版本默认走 Swift。

第 3 项的验证边界：按 [JSON 输出约定](../json-output.md)，`--json` 只能验证账号列表、读数和缓存年龄。即使输出正确，也可能完全来自 Swift 版留下的缓存。实时读取的结果由用户在本机核对。

Windows 外壳（C# 通过 `pulse-ffi` 的 C 接口调用，`SecretStore` 用 DPAPI）另行规划，见 [../windows-shell.md](../windows-shell.md)。

## 迁移期间的同步规则

迁移期间 Swift 版照常开发（过去 90 天 `Providers` 有 174 个提交）。

1. **Mac 切换之前，Swift 是事实来源。**
2. **改动已移植服务商的 Swift 代码时，同一个 PR 里重新生成它的期望结果。** Rust 实现跟不上时在 PR 里注明，第 3 步合并时由负责人补上。
3. **CI 检查两边是否一致。** `parity` 任务在 macOS 上重新运行 Swift 导出器，结果与仓库不同就失败，然后运行 Rust 对拍。
4. **不允许只在 Rust 里修 bug。** 修复先进 Swift，再按第 2 条同步。

## 风险

- **`reqwest` 与 `URLSession` 的差异。** 重定向、Cookie、压缩、HTTP/2、代理的行为不同。对拍只比较“发出了什么请求”，比较不到线上的实际表现。例如 #142：发往 `127.0.0.1` 的明文 HTTP 在 `URLSession` 里会被显式设置的代理接走，HTTPS 不会。这类差异只能在第 3 步的冒烟和真机对照里发现。
- **显示文字的边界。** Swift 的 `creditBalance` 等字段是格式化后的文字。核心输出数值和币种，`--json` 里仍需要的文字按 Swift 的规则格式化，由 `engine-04` 在 `UsageReport` 里实现。
- **对拍覆盖不到的行为。** 场景只覆盖 Swift 测试覆盖到的行为。执行者翻译时发现的未覆盖分支要补场景。
- **验证推后。** 跨包的接口问题和真实环境的差异要到第 3 步才暴露，返工可能比逐步验证时多。
