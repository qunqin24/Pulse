# 任务分包

总规划见 [README.md](README.md)，任务书见 [worker-brief.md](worker-brief.md)。括号里是服务商的标识（Swift `Provider` 的原始值，也是场景目录名；Rust 文件名是它的蛇形写法，如 `liteLLM` → `lite_llm.rs`）。行数是 Swift 读取代码的行数（2026-12-20），只用来平衡工作量。

分类依据：**A 类**只需要 HTTP 加用户在 Pulse 里填写的凭据；**B 类**读浏览器会话；**C 类**依赖本机其他工具的登录或进程。

## 第 0 阶段：负责人

| 服务商 | Swift 文件 | 为什么选它做示范 |
|---|---|---|
| Moonshot（`moonshot`） | `Providers/Profiled/MoonshotUsageService.swift`（125 行） | 只需 API 密钥；有“本次运行内记住地区”的状态，覆盖多步场景 |
| LiteLLM（`liteLLM`） | `Providers/Profiled/LiteLLMUsageService.swift`（238 行） | 密钥加服务器地址，覆盖 `keyAndAddress` |

Moonshot 的 8 个 Swift 测试对应 12 个场景、29 次读取、34 个请求。LiteLLM 的 9 个专属测试加 2 个共用读取测试对应 21 个场景、57 次读取、91 个请求。参考 `china-key-falls-back.json` 检查跨次记忆，参考 `user-and-team.json` 和 `scope-on-failure.json` 检查网关返回的身份、多个额度的顺序以及失败时的来源。测试与场景允许多对多。

## 第 1 阶段：A 类，10 个包

每个包约 900–1,300 行 Swift，大多是一个逐个手写的服务商加几个 Profile 服务商。第 1 阶段只移植**用户填写凭据的路线**；读取本机文件、命令行或浏览器的备用路线放到第 2 阶段，场景里也先不写。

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

### 第一轮顺序与路线

先做下表的首个服务商，再完成同包其余服务商。`source` 默认 `automatic`，下表明确的路线按表设置。任务按服务商验收，某个服务商需要公共改造时继续同包其他工作。

| 包 | 先做 | 本包注意事项 |
|---|---|---|
| `pkg-01` | Atlas Cloud | Devin 用 `endpoint`，禁止查浏览器；复合凭据请负责人补占位符。Hyper、Meshy、Poe 保留单位余额。 |
| `pkg-02` | ClinePass | Command Code 用 `apiKey`。先校验身份，再读各项数据。遇到并发顺序不稳定先报告。 |
| `pkg-03` | DeepInfra | Volcengine 只用 `endpoint`，固定时间；签名依赖和合成密钥由负责人提供，禁止启动 arkcli。 |
| `pkg-04` | Venice | OpenCode Go 用 `apiKey`，虚拟家目录为空；不读控制台。 |
| `pkg-05` | SiliconFlow | GLM Coding 和 Hugging Face 用 `apiKey`，MiniMax 的 `site` 分 `international`、`china`。z.ai 和 GLM 共享本包内实现，注册两行。 |
| `pkg-06` | Kimi Code | DeepSeek 用 `apiKey`，币种填在 `settings.currency`，不要在读取阶段生成余额环。 |
| `pkg-07` | Bifrost | 复用 LiteLLM 的地址校验和来源逻辑，不照搬其业务状态。New API 留意并发请求。Codebuff 用 `apiKey`。 |
| `pkg-08` | Aixy | Alibaba Coding Plan 按 Swift 的条件换站，只有 Swift 会记住的状态才放入 memo。 |
| `pkg-09` | Chutes | Copilot 逐项核对自定义请求头。Grok Bot 只用合成的登录输入，不打开本机账号；令牌格式需要负责人支持时先做其他项。 |
| `pkg-10` | Synthetic | Kilo Code 用 `apiKey`。IBM Bob 校验地区域名；TrustedRouter 同时查 `ExhaustionVerdictTests`。 |

**共用代码的归属。** `pulse-providers` 已有 `profile_http` 与 `gateway`。其他跨包辅助函数和依赖只由负责人提供。核心接口、检查方式和交付格式见 [worker-brief.md](worker-brief.md)。

## 第 2 阶段：B 类、C 类、备用路线（草案）

第 1 阶段结束后定稿。B 类先只做“用户粘贴 Cookie 或令牌”的路线；从浏览器自动导入 Cookie 依赖平台，另行处理。C 类要逐个确认 Windows 上的路径和命令名，写进 `Docs/providers/` 下对应的文档，标明“需实测”。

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

扩展（`extension`，`PulseExtension`）运行用户自己添加的程序，放到第 3 阶段和引擎一起做。

## 第 3 阶段：引擎（待确认，未分发）

建议由负责人和三名执行者按[引擎依赖顺序](README.md#第-3-阶段引擎)推进。每一项先提交与 Swift 对应的测试，负责人核对后才写实现。涉及磁盘的模块要读入 Swift 用合成数据写出的文件，再把 Rust 写出的文件交给 Swift 读取，验证旧版本、缺字段和损坏文件的处理。禁止打开本机实际缓存、账本或登录记录。

| 顺序 | 负责人或包 | 范围与验收重点 |
|---|---|---|
| 1 | 负责人 | 金额、汇率、模型计价、自定义价格。固定报价样例，核对币种和舍入。 |
| 2 | `engine-01` | 缓存、故障记忆、连接诊断、响应日志。覆盖切换账号、站点或网关后旧数据的失效规则。 |
| 3 | `engine-01` | 刷新调度和间隔。用虚拟时钟验证单次定时、取消、禁用和退避。 |
| 4 | `engine-02` | 历史、消耗速度、预算预测、余额环、重置。复用 DeepSeek 基准，区分真实数据与估算。 |
| 5 | `engine-03` | 账本单独一包。核对跨天、重复读取、缺口和重置，按账号检查历史兼容。 |
| 6–7 | `engine-02` | 提醒、回顾通知、窗口启动器只移植判断；用测试替身检查触发次数，不发送通知或调用真实程序。 |
| 8 | 负责人 | 扩展程序的离线回放和 `UsageReport`；按 [JSON 输出约定](../json-output.md) 核对字段、缺值与错误。 |

## 第 4 阶段：Token 消耗读取器（待确认，未分发）

下表按 `Sources/Pulse/Usage/Readers/` 的文件名划分，省略 `.swift`。负责人维护各组入口、路径和通用解析工具。执行者只读合成样例，校验时间、模型、会话、输入输出、缓存命中、去重及增量读取。每个读取器要覆盖空文件、截断记录和重复读取，不能把缺失的用量当成零。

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
