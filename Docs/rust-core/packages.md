# 任务分包

总规划见 [README.md](README.md)，任务书见 [worker-brief.md](worker-brief.md)。括号里是服务商的标识（Swift `Provider` 的原始值，也是场景目录名；Rust 文件名是它的蛇形写法，如 `liteLLM` → `lite_llm.rs`）。行数是 Swift 读取代码的行数（2026-12-20），只用来平衡工作量。

分类依据：**A 类**只需要 HTTP 加用户在 Pulse 里填写的凭据；**B 类**读浏览器会话；**C 类**依赖本机其他工具的登录或进程。

## 已完成

第 0、1 阶段（2026-12-20）。A 类 50 个服务商的用户填写凭据路线全部通过对拍。

示范服务商（照着写的范例）：

| 服务商 | Swift 文件 | 为什么选它做示范 |
|---|---|---|
| Moonshot（`moonshot`） | `Providers/Profiled/MoonshotUsageService.swift`（125 行） | 只需 API 密钥；有“本次运行内记住地区”的状态，覆盖多步场景 |
| LiteLLM（`liteLLM`） | `Providers/Profiled/LiteLLMUsageService.swift`（238 行） | 密钥加服务器地址，覆盖 `keyAndAddress` |

Moonshot 的 8 个 Swift 测试对应 12 个场景、29 次读取、34 个请求。LiteLLM 的 9 个专属测试加 2 个共用读取测试对应 21 个场景、57 次读取、91 个请求。参考 `china-key-falls-back.json` 检查跨次记忆，参考 `user-and-team.json` 和 `scope-on-failure.json` 检查网关返回的身份、多个额度的顺序以及失败时的来源。测试与场景允许多对多。

第 1 阶段的分包，供查找某个服务商由谁移植：

| 包 | 服务商 | 约行数 |
|---|---|---|
| `pkg-01` | Devin（`devin`，只做粘贴 `token org` 的路线）、Atlas Cloud（`atlasCloud`）、Hyper（`hyper`）、Meshy（`meshy`）、Poe（`poe`） | 1,100 |
| `pkg-02` | Command Code（`commandCode`，含 `CommandCodePlans`）、ClawRouter（`clawRouter`）、ClinePass（`clinePass`）、Tripo（`tripo`）、Vercel AI Gateway（`vercelAIGateway`）、xKiro（`xKiro`） | 1,110 |
| `pkg-03` | Volcengine（`volcengine`，含 `VolcengineSigner`，只做 `AK:SK` 路线）、DeepInfra（`deepInfra`）、ElevenLabs（`elevenLabs`）、xAI API（`xaiAPI`）、v0（`v0`） | 1,100 |
| `pkg-04` | OpenCode Go（`openCodeGo`，只做密钥路线；控制台会话放到第 2 阶段）、OpenAI API（`openAIPlatform`）、Venice（`venice`） | 550 加控制台以外的部分 |
| `pkg-05` | z.ai（`zai`）与 GLM Coding（`glmCoding`，共用 `ZaiUsageService`）、MiniMax（`minimax`）、SiliconFlow（`siliconFlow`）、Hugging Face（`huggingFace`，只做密钥路线） | 1,090 |
| `pkg-06` | DeepSeek（`deepSeek`，含 `DeepSeekBalanceBasis`；`DeepSeekConsole` 放到第 2 阶段）、Kimi Code（`kimiCode`）、DevPass（`devPass`） | 640 |
| `pkg-07` | sub2api（`sub2api`）、New API（`newAPI`）、Bifrost（`bifrost`）、LLM API Key Proxy（`llmProxy`）、Codebuff（`codebuff`，只做密钥路线） | 1,150 |
| `pkg-08` | Alibaba Coding Plan（`alibabaCodingPlan`）、Factory（`factory`）、Aixy（`aixy`）、ZenMux（`zenMux`） | 1,060 |
| `pkg-09` | GitHub Copilot（`copilot`）、Grok Bot（`grokBot`，用 Pulse 自己保存的登录）、V2EX（`v2ex`）、Amp（`amp`）、Chutes（`chutes`）、GitKraken AI（`gitKraken`） | 1,200 |
| `pkg-10` | IBM Bob（`ibmBob`）、Neuralwatt（`neuralwatt`）、Synthetic（`synthetic`）、TrustedRouter（`trustedRouter`）、Warp（`warp`）、Kilo Code（`kiloCode`，只做密钥路线） | 1,120 |

合计 48 个服务商；加上第 0 阶段的 2 个，A 类 50 个全部覆盖。

## 第 2 步：全部同时开工

负责人做完 [README.md](README.md#第-2-步负责人先做的公共部分) 里的公共部分后，下面三组的包一次全部分发，互不等待。每个包只改自己的文件，交回时 `cargo test`（含自己的对拍）通过即可，审查和冒烟测试都在第 3 步。需要别的包或公共代码提供的东西时，写进交回报告，先做本包其他部分，不停下来等。

### 服务商：B 类、C 类、备用路线

B 类先只做“用户粘贴 Cookie 或令牌”的路线；从浏览器自动导入 Cookie 依赖平台，另行处理。C 类在 Windows 上的路径和命令名写进 `Docs/providers/` 下对应的文档，标明“需实测”。

| 包 | 内容 | 难度 |
|---|---|---|
| `pkg-11` | Claude Code（`claudeCode`，含 `ClaudeAccountIdentity`；`ClaudeDesktopSession` 只在 macOS） | 高，单独一人 |
| `pkg-12` | Codex（`codex`，含 `CodexAppServer`、`CodexAccountUsage`、`BoundedProcess`） | 高，单独一人 |
| `pkg-13` | Antigravity（`antigravity`，含 `AntigravityCLIUsage`）、Kiro（`kiro`，含 `KiroACPClient`） | 高 |
| `pkg-14` | Cursor（`cursor`）、Grok（`grok`）、Gemini（`gemini`）、JetBrains AI（`jetBrainsAI`） | 中 |
| `pkg-15` | Alibaba Token Plan（`alibabaTokenPlan`）、DimAgent（`dimAgent`）、Nous Portal（`nousPortal`），以及 A 类的备用路线：Command Code、Volcengine、Devin、Codebuff、Hugging Face、Kilo Code、GLM Coding | 中 |
| `pkg-16` | Qoder（`qoder`）、Ollama Cloud（`ollamaCloud`，解析 HTML 页面） | 中 |
| `pkg-17` | Xiaomi MiMo（`xiaomiMiMo`）、StepFun（`stepFun`）、OpenCode Go 控制台、DeepSeek 控制台 | 中 |
| `pkg-18` | WorkBuddy（`workBuddy`，`WorkBuddyDesktop` 只在 macOS）、Abacus AI（`abacus`）、Augment Code（`augment`）、Zed（`zed`） | 中 |
| `pkg-19` | Helmcode（`helmcode`）、LongCat（`longCat`）、Manus（`manus`）、Mistral（`mistral`）、Notion AI（`notionAI`） | 中 |
| `pkg-20` | Open Design（`openDesign`）、Perplexity（`perplexity`）、Qwen Cloud（`qwenCloud`）、Raycast AI（`raycastAI`）、Replicate（`replicate`） | 中 |
| `pkg-21` | Sakana AI（`sakana`）、SiliconFlow (China)（`siliconFlowChina`）、T3 Chat（`t3Chat`）、TypeSafe（`typeSafe`）、ZoomMate（`zoomMate`）、Windsurf（`windsurf`） | 中 |

Muse（`muse`）在分包之后加入 Mac 版，单独移植。

### 引擎（`pulse-engine`）

负责人已先做完金额、汇率与模型计价（`Money`、`ExchangeRates`、`ModelPrices`、`ModelPriceLookup`、`CustomModelPrices`）。包内按表中顺序做。涉及磁盘的模块要能读入 Swift 用合成数据写出的文件，Rust 写出的文件也要能被 Swift 读取，覆盖旧版本、缺字段和损坏文件。禁止打开本机实际的缓存、账本或登录记录。

| 包 | 模块 | Swift 文件 | 验收重点 |
|---|---|---|---|
| `engine-01` | 1. 缓存合并 | `UsageCache`、`OutageMemory`、`ConnectionDiagnostic`、`ResponseLog` | 切换账号、站点或网关后旧数据的失效规则 |
| `engine-01` | 2. 刷新调度 | `AdaptiveRefresh`、`UsageStore` 的调度部分、`UsageStore+Pacing` | 用虚拟时钟验证单次定时、取消、禁用和退避 |
| `engine-02` | 1. 历史与预测 | `QuotaHistory`、`BurnRate`、`BudgetEstimate`、`BalanceRing`、`ResetWatch` | 复用 DeepSeek 基准，区分真实数据与估算 |
| `engine-02` | 2. 提醒与窗口启动器 | `UsageAlerts`、`ResetReminders`、`RecapNotice`、`WindowPrimer` 的判断部分 | 用测试替身检查触发次数，不发送通知，不调用真实程序 |
| `engine-03` | 账本 | `UsageLedger`（约 2,800 行） | 跨天、重复读取、缺口和重置，按账号检查历史兼容 |
| `engine-04` | 扩展与输出 | `PulseExtension` 的离线回放、`UsageReport`（`--json`） | 按 [JSON 输出约定](../json-output.md) 核对字段、缺值与错误 |

### Token 消耗读取器（`pulse-spend`）

下表按 `Sources/Pulse/Usage/Readers/` 的文件名划分，省略 `.swift`。负责人已先做完各组入口、路径和通用解析工具。执行者只读合成样例，校验时间、模型、会话、输入输出、缓存命中、去重及增量读取。每个读取器要覆盖空文件、截断记录和重复读取，不能把缺失的用量当成零。

| 包 | 文件 |
|---|---|
| 负责人 | `SessionLogPaths`、`SessionLogReaders`、`StructuredLogReaders`、`StructuredLogSupport`、`DatabaseLogReaders`、`DatabaseReaderSupport`、`EditorLogReaders`、`EditorLogSupport`、`CapturedUsageReaders`、`CapturedSupport`、`CapturedCSV` |
| `spend-01` | `CopilotLogReader`、`CopilotLogReaderDesktop`、`CopilotLogReaderOTEL`、`CopilotLogReaderVSCode` |
| `spend-02` | `AntigravityCLIReader`、`AntigravityFolders`、`CapturedAntigravityReader`、`GeminiSessionReader` |
| `spend-03` | `CapturedCursorReader`、`CapturedHindsightReader`、`CapturedMcodeReader`、`CapturedTraeReader`、`CapturedWarpReader`、`DevinDesktopReader` |
| `spend-04` | `PiFamilySessionReader`、`OpenClawSessionReader`、`DroidSessionReader`、`AmpSessionReader` |
| `spend-05` | `DSHUsageReader`、`DSHZstdDecoder`、`GJCUsageReader`、`JcodeUsageReader`、`FxUsageReader`、`ReasonixUsageReader` |
| `spend-06` | `ZedReader`、`VSCodeTaskLogReader`、`KiroReader`、`JunieUsageReader`、`AugmentUsageReader`、`ClineCLIReader` |
| `spend-07` | `CodebuffUsageReader`、`FreebuffUsageReader`、`CommandCodeReader`、`OpenCodeReviewReader`、`MuxUsageReader`、`CrushReader`、`GooseReader` |
| `spend-08` | `TencentBuddyReader`、`ZCodeReader`、`QwenSessionReader`、`MiniMaxCodeSessionReader`、`MicodeReader`、`PrimeAgentSessionReader` |
| `spend-09` | `CherryStudioReader`、`LMStudioUsageReader`、`UnslothReader`、`HermesReader` |
