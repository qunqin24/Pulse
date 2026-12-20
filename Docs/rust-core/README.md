# Rust 核心迁移规划

状态：**第 0、1 阶段共 50 个服务商已通过本地离线对拍**（2026-12-20）。共 786 个场景、1,004 次读取、1,195 个请求。第 1 阶段只覆盖用户提供凭据的路线，浏览器和本机登录等备用路线见[后续分包](packages.md)。独立的 `core/` 只用于离线验证，Mac 版仍使用 Swift。Pulse 现在如何工作，以各主题文档和 Swift 代码为准。规划中的文件名和行数取自 `main` 的 `9f71b5b3`。

| 文档 | 内容 |
|---|---|
| 本文 | 目标、决定、架构、阶段、迁移期间的同步规则 |
| [parity.md](parity.md) | 对拍：怎么证明 Rust 与 Swift 的结果一致 |
| [packages.md](packages.md) | 任务分包：每个执行者负责哪些服务商 |
| [lead-brief.md](lead-brief.md) | 负责人任务书：原样交给带领执行者的模型 |
| [worker-brief.md](worker-brief.md) | 执行者任务书：原样交给每个执行者 |

为什么这样决定：[../decisions/rust-core.md](../decisions/rust-core.md)。

## 已定的方向

用户 2026-12-20 决定：

- **核心用 Rust 写，两个平台共用。** 85 个服务商的读取、刷新调度、缓存、账本、预测和提醒判断都放进核心。
- **Mac 保留 SwiftUI 和 AppKit 外壳。** 最后一个阶段通过 UniFFI 接入 Rust 核心，按服务商逐个切换。
- **Windows 外壳用 C#**：Win32 负责窗口和输入，Composition 与 Direct2D 负责面板绘制，WinUI 3 负责设置窗口。先做原型验证，另行规划，不在本目录范围内；只属于 Windows 的工作和待决定的问题记在 [windows-shell.md](../windows-shell.md)。
- **逐步替换，不推倒重写。** 任何时候 Mac 版都能照常发布。
- **多个执行者并行移植，用对拍判断对错。** 期望结果由 Swift 生成，不由人或模型手写。

## 目标与非目标

**目标：** Rust 核心对同一输入给出与 Swift 版完全一致的结果，包括请求了什么、得出什么读数、缓存怎么合并、什么时候提醒，以及 `--json` 的输出。

**非目标：**

- 迁移期间不加功能，也不顺手修 bug。Rust 只复刻 Swift 的行为。
- 不做 Windows 外壳，也不改 Mac 界面（第 5 阶段之前）。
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
    pulse-engine/               刷新、缓存、账本、预测、提醒            第 3 阶段
    pulse-spend/                Token 消耗读取器                       第 4 阶段
    pulse-parity/               对拍运行器
    pulse-cli/                  pulse-core 可执行文件：--json、--serve、对拍
    pulse-ffi/                  给 Swift（UniFFI）和 C# 的接口          第 5 阶段
  parity/
    scenarios/<provider-id>/*.json
```

### 依赖

| 用途 | crate | 说明 |
|---|---|---|
| 异步 | `tokio` | 多线程运行时 |
| HTTP | `reqwest` | 关闭默认特性，用 `rustls-tls`、`json`、`gzip`、`brotli`；只在 `pulse-platform` 的实现里出现 |
| JSON | `serde`、`serde_json` | 字段名与 Swift 属性名相同（camelCase） |
| 时间 | `chrono` | 统一用 UTC 的 `DateTime<Utc>` |
| SQLite | `rusqlite`，`bundled` 特性 | 三个平台用同一份 SQLite |
| 加密 | `aes-gcm`、`sha2`、`hmac`、`pbkdf2`、`base64` | RustCrypto 系列 |
| 错误 | `thiserror` | 只在内部用；服务商的结果永远是值，不是错误 |
| 日志 | `tracing` | 不得记录凭据、Cookie、令牌、请求头的值 |

Rust 版本：stable，edition 2024。CI 用 `RUSTFLAGS=-D warnings`、`cargo clippy -- -D warnings`；`pulse-providers` 和 `pulse-engine` 另外禁止 `unwrap`、`expect`、`panic!`、`todo!`、`unimplemented!`（`clippy::unwrap_used` 等设为 deny，测试代码除外）。

### 核心类型（`pulse-model`）

与 Swift 一一对应，字段名相同，第 0 阶段由负责人写完并冻结：

- `ProviderId`：85 个服务商和 `pulseExtension`，序列化值与 Swift `Provider` 的原始值相同。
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
| `Paths` | 家目录、Pulse 数据目录、其他工具的配置目录 | 固定的虚拟路径 |
| `Processes` | 启动子进程、超时结束、找命令 | 预设的输出 |
| `SecretStore` | Pulse 自己保存的密钥与会话（`keys.dat`、`accounts.dat`） | 内存 |
| `Notifier` | 发通知 | 记录发了什么 |
| `LaunchMemo` | 本次运行内的记忆 | 内存 |

macOS 与 Windows 的真实实现在第 5 阶段之前只需要 `Http`、`Clock`、`Files`、`Paths`，足够运行 `pulse-core --json` 和手工冒烟测试。

## 阶段

| 阶段 | 内容 | 谁做 | 完成的标志 |
|---|---|---|---|
| 0 | 地基：workspace、核心类型、平台接口、Swift 导出器、对拍运行器、CI、两个示范服务商 | 负责人一人，串行（负责人由用户指定的模型担任，见 [lead-brief.md](lead-brief.md)） | 见下文清单 |
| 1 | A 类服务商：HTTP 加用户填写的凭据，48 个 | 10 个执行者并行 | 每个服务商的对拍全部通过，场景覆盖它在 Swift 里的全部测试 |
| 2 | B 类（浏览器会话，24 个）、C 类（本机工具的登录或进程，11 个）、A 类的备用路线 | 执行者并行，难的单独分配 | 同上；本机路径在 Windows 上的位置写进各服务商的文档，标明“需实测” |
| 3 | 引擎：缓存合并、刷新调度、账本、预测、余额环、提醒、窗口启动器的判断、`--json` | 负责人加两三个执行者，先移植测试 | Swift 对应模块的测试全部翻译成 Rust 测试并通过；`--json` 对拍一致 |
| 4 | Token 消耗读取器（`Usage/Readers`，58 个文件，约 1 万行） | 执行者并行，按 agent 分 | 每个读取器用样例记录对拍一致 |
| 5 | 接入：Mac 通过 UniFFI 按服务商切换；C# 外壳通过 C 接口调用 | 负责人 | 见第 5 阶段 |

第 1 阶段可以在第 0 阶段完成后立刻开始；第 2、4 阶段与第 3 阶段可以并行，因为它们只依赖 `pulse-model` 和 `pulse-platform`。

### 第 0 阶段清单

由负责人一人按顺序完成。执行者在它完成前不开工：接口还在变，并行只会返工。

1. **workspace 与 CI。** `core/` 的 Cargo workspace；`ci.yml` 新增 `rust` 任务，在 `ubuntu-latest`、`windows-latest`、`macos-latest` 上跑 `cargo build`、`cargo clippy`、`cargo test`。`core/` 有改动时触发。
2. **`pulse-model`。** 全部核心类型与计算属性，以及 Swift 测试里针对这些计算属性的测试的 Rust 版。
3. **`pulse-platform`。** 全部接口和测试用实现，回放 `Http` 的匹配规则见 [parity.md](parity.md#请求的比较)。
4. **Swift 一侧的可注入改造。** 让每个服务商的读取可以注入 `URLSession`、当前时间和家目录。现在约 83 处读取已经接受 `session:` 参数，其余的要补上；当前时间和家目录多数还是直接取，要逐个改成参数。这一步改的是 Swift 产品代码，行为不变，`swift test` 必须全过。
5. **Swift 导出器。** 测试目标里新增 `ParityExport`：读入场景的输入，用回放 `URLProtocol` 运行 Swift 的读取，把实际发出的请求和得到的 `ProviderUsage` 写回场景文件。格式见 [parity.md](parity.md)。
6. **对拍运行器。** `pulse-parity` 读入全部场景，用 Rust 实现运行，逐项比较；`cargo test` 会运行它。
7. **两个示范服务商。** Moonshot（只需 API 密钥，有“本次运行内记住地区”的状态）和 LiteLLM（密钥加服务器地址）。它们是执行者照着写的范例，场景要覆盖各自在 Swift 里的全部测试。
8. **定稿任务书与分包。** 用两个示范服务商的经验修订 [worker-brief.md](worker-brief.md) 和 [packages.md](packages.md)。

完成的标志：三个系统上的 CI 都通过；两个示范服务商的对拍全部通过；一个没参与过的执行者只看任务书，能独立完成一个服务商。

### 第 3 阶段：引擎

引擎的行为大多依赖时间和先后顺序，单靠输入输出对拍不够，所以**先移植测试，再写实现**：执行者把 Swift 模块的测试逐条翻译成 Rust 测试，负责人审查测试是否忠实，通过后才开始写实现。按依赖顺序：

| 顺序 | 模块 | Swift 文件 |
|---|---|---|
| 1 | 金额与汇率 | `Money`、`ExchangeRates`、`ModelPrices`、`ModelPriceLookup`、`CustomModelPrices` |
| 2 | 缓存合并 | `UsageCache`、`OutageMemory`、`ConnectionDiagnostic`、`ResponseLog` |
| 3 | 刷新调度 | `AdaptiveRefresh`、`UsageStore` 的调度部分、`UsageStore+Pacing` |
| 4 | 历史与预测 | `QuotaHistory`、`BurnRate`、`BudgetEstimate`、`BalanceRing`、`ResetWatch` |
| 5 | 账本 | `UsageLedger`（约 2,800 行，单独分给一个执行者） |
| 6 | 提醒 | `UsageAlerts`、`ResetReminders`、`RecapNotice` 的判断部分 |
| 7 | 窗口启动器 | `WindowPrimer` 的判断部分；发送仍由平台接口执行 |
| 8 | 输出 | `UsageReport`（`--json`），按 [../json-output.md](../json-output.md) 对拍 |

**磁盘格式也属于对拍范围。** 缓存、账本、历史文件的格式必须与 Swift 写出的完全兼容，否则 Mac 切换时用户的历史会丢失。每个模块都要有“读入 Swift 写出的真实格式样例”的测试。

### 第 5 阶段：接入

- **Mac。** `pulse-ffi` 用 UniFFI 生成 Swift 绑定。每个服务商有一个开关，决定读取走 Swift 还是 Rust；对拍和真实使用都没有问题后再切换，切换满一个发版周期后删除对应的 Swift 代码。`SecretStore` 的 macOS 实现必须能打开现有的 `keys.dat`（密钥由 `IOPlatformUUID` 派生），否则用户要重新填写全部密钥。
- **Windows。** `pulse-ffi` 导出 C 接口，C# 外壳通过 P/Invoke 调用（绑定用 csbindgen 或 uniffi-bindgen-cs 生成）。`SecretStore` 用 DPAPI。
- 这一阶段改动 Mac 版本身，要在真机上逐项验证，不并行。

## 迁移期间的同步规则

迁移会持续很久，期间 Swift 版还在正常开发（过去 90 天 `Providers` 有 174 个提交）。规则如下：

1. **在某个服务商切换到 Rust 之前，Swift 是它的事实来源。**
2. **改动已移植服务商的 Swift 代码时，同一个 PR 里更新它的场景并重新生成期望结果。** Rust 实现跟不上时，PR 里注明，由负责人另开任务。
3. **CI 检查两边是否一致。** `parity` 任务在 macOS 上重新运行 Swift 导出器，生成的期望结果与仓库里的不同就失败（说明有人改了 Swift 却没更新场景）；然后运行 Rust 对拍。
4. **不允许只在 Rust 里修 bug。** 修复先进 Swift，再按第 2 条同步。

## 风险

- **Swift 一侧的可注入改造可能比预计的大。** 有些读取直接取当前时间、直接读家目录、直接用共享的 `NetworkSession`。第 0 阶段先统计，再决定是否先移植结构简单的服务商。
- **`reqwest` 与 `URLSession` 的差异。** 重定向、Cookie、压缩、HTTP/2 的行为不同。对拍只比较“发出了什么请求”，比较不到线上的实际表现。每个阶段结束后，由用户用自己的真实凭据做一次冒烟测试；执行者永远拿不到真实凭据。
- **显示文字的边界。** Swift 的 `creditBalance` 等字段是格式化后的文字。核心改为输出数值和币种，`--json` 里仍需要的文字由 `pulse-cli` 按 Swift 的规则格式化。具体规则在第 3 阶段确定。
- **执行者改了公共代码。** 靠任务书的规则、PR 清单和负责人审查挡住。必要时在 CI 里加一个脚本，检查 `rust/pkg-*` 分支只改了允许的路径。
- **对拍覆盖不到的行为。** 场景只覆盖 Swift 测试覆盖到的行为。Swift 测试没覆盖的分支，Rust 照抄了也无法证明一致，所以执行者在翻译时发现的未覆盖分支要补场景。

## 待定事项

1. **执行者在哪里运行。** 生成期望结果需要 macOS 和 Xcode（运行 Swift 导出器）。执行者如果在这台 Mac 上运行，可以自己生成；如果在没有 macOS 的环境里，场景输入由执行者写，期望结果由负责人生成后再交还。
2. **协作方式。** 建议每个包一个分支（`rust/pkg-01` 等），向 `main` 开 PR，负责人审查后合并。
3. **何时开始第 3、4 阶段。** 建议第 1 阶段过半后再开始，那时接口已经在实际使用中检验过。
