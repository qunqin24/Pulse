# Local files on Windows

The core was written against Mac locations. This lists what every provider and
token-spend reader in `core/crates/pulse-providers` and `core/crates/pulse-spend`
reads from disk, and where the tool keeps it on Windows. Nothing here has been
checked on a Windows machine. `unknown` means no source confirmed the path.

`~` is the home folder (`%USERPROFILE%` on Windows). "Found" says whether the
code as it stands would look in the Windows place: **yes**, **no**, or **?** when
the Windows place is unknown. A home-relative dot folder is **yes** only when a
source confirms the tool uses it on Windows.

## Providers

| Product | File | Path in the code | Windows path | Found | Source |
|---|---|---|---|---|---|
| Claude Code | sign-in | `~/.claude/.credentials.json` (after the Mac Keychain, through `security`) | `%USERPROFILE%\.claude\.credentials.json`, or under `CLAUDE_CONFIG_DIR` | yes, unless `CLAUDE_CONFIG_DIR` is set | [docs](https://code.claude.com/docs/en/authentication) |
| Claude Code | settings, captured status line | `~/.claude/settings.json`, `~/.claude/pulse-usage.json` | same folder (the second file is Pulse's own) | yes, same condition | same |
| Codex | sign-in | `~/.codex/auth.json` | `%USERPROFILE%\.codex\auth.json`, or under `CODEX_HOME` | yes, unless `CODEX_HOME` is set | [docs](https://learn.chatgpt.com/docs/config-file/environment-variables?surface=cli), [Windows app](https://developers.openai.com/codex/app/windows.md) |
| Gemini | settings, sign-in | `~/.gemini/settings.json`, `oauth_creds.json` | `%USERPROFILE%\.gemini`, or `.gemini` under `GEMINI_CLI_HOME` | yes, unless `GEMINI_CLI_HOME` is set | [docs](https://geminicli.com/docs/reference/configuration.md) |
| Grok | sign-in | `~/.grok/auth.json` | unknown | ? | [docs](https://raw.githubusercontent.com/xai-org/grok-build/master/crates/codegen/xai-grok-pager/docs/user-guide/02-authentication.md) give `~/.grok` only |
| Devin (app cache) | plan, launch logs | `~/Library/Application Support/{Devin,Windsurf}/User/globalStorage/state.vscdb`, `.../logs` | unknown (`%APPDATA%` by analogy with other editors) | no | none |
| JetBrains AI | quota file | `~/Library/Application Support/{JetBrains,Google}/<IDE>/options/AIAssistantQuotaManager2.xml` | `%APPDATA%\JetBrains\<IDE>\options\...`, `%APPDATA%\Google\AndroidStudio<version>\options\...` | no | [JetBrains](https://www.jetbrains.com/help/idea/directories-used-by-the-ide-to-store-settings-caches-plugins-and-logs.html), [Android Studio](https://developer.android.com/studio/troubleshoot) |
| WorkBuddy | enterprise sign-in marker | `~/Library/Application Support/CodeBuddyExtension/Data/Public/auth/workbuddy-desktop.info` | unknown | no | none |
| Nous Portal | Hermes sign-in | `~/.hermes/auth.json`, `~/.hermes/shared/nous_auth.json` | `%LOCALAPPDATA%\hermes` for a native install, `~/.hermes` for older ones | no (new installs) | [third-party pull request](https://github.com/stablyai/orca/pull/33413) quoting `hermes_constants.py`; not read upstream |
| Codebuff | sign-in | `~/.config/manicode/credentials.json` | `%USERPROFILE%\.config\manicode\credentials.json` | yes | [source](https://raw.githubusercontent.com/CodebuffAI/codebuff/main/cli/src/utils/config-dir.ts) |
| Hugging Face | token | `~/.cache/huggingface/token` | `%USERPROFILE%\.cache\huggingface\token`, moved by `HF_HOME`, `HF_TOKEN_PATH` or `XDG_CACHE_HOME` | yes, by default | [docs](https://huggingface.co/docs/huggingface_hub/package_reference/environment_variables) |
| Command Code | key | `~/.commandcode/auth.json` | unknown | ? | none |
| Kilo Code | saved login | `~/.local/share/kilo/auth.json` | unknown | ? | none |
| OpenCode Go | sign-in | `~/.local/share/opencode/auth.json` | `%USERPROFILE%\.local\share\opencode\auth.json` | yes | [docs](https://opencode.ai/en/docs/troubleshooting) |
| Open Design | sign-in | `~/.amr/config.json` | unknown | ? | none |
| GLM Coding | key files | `~/.coding-relay/glm-api-key`, `~/.config/{bigmodel,zhipu}/api_key` | unknown | ? | none |

The other providers read no file in the core: the host gives them a key, a
cookie or a login, or they run a command. `discovery_paths` also names Mac
folders (`Library/Application Support`, `/Applications`) for Claude, Cursor,
Devin, JetBrains AI, Kilo Code, Kiro, Qoder and several apps; nothing in the
core reads that list, so detection on Windows needs its own.

Not a file, but Mac-only all the same: Antigravity finds its language server with
`ps` and `lsof` and looks for `.app` bundles, and Claude's desktop route and the
desktop readings come from the Swift host.

## Token spend

Readers that take an environment map find `%APPDATA%` and `%LOCALAPPDATA%` only
when the host passes them in it.

| Client | Path in the code | Windows path | Found | Source |
|---|---|---|---|---|
| Claude Code | `~/.claude/projects` | `%USERPROFILE%\.claude\projects` | yes, unless `CLAUDE_CONFIG_DIR` is set | [docs](https://code.claude.com/docs/en/authentication) |
| Codex | `~/.codex/{sessions,archived_sessions}` | same under `%USERPROFILE%` | yes, unless `CODEX_HOME` is set | [docs](https://learn.chatgpt.com/docs/config-file/environment-variables?surface=cli) |
| OpenCode (root from the host) | `~/.local/share/opencode/opencode.db` | same under `%USERPROFILE%` | yes | [docs](https://opencode.ai/en/docs/troubleshooting), [xdg-basedir](https://raw.githubusercontent.com/sindresorhus/xdg-basedir/main/index.js) |
| Kilo CLI (root from the host) | `~/.local/share/kilo/kilo.db` | unknown | ? | none |
| Grok (root from the host) | `~/.grok/sessions` | unknown | ? | none |
| Kimi (roots from the host) | `~/.kimi/sessions`, `~/.kimi-code/sessions` | same under `%USERPROFILE%` | yes | [Kimi Code](https://www.kimi.com/code/docs/en/kimi-code-cli/configuration/data-locations.html), [Kimi CLI source](https://raw.githubusercontent.com/MoonshotAI/kimi-cli/main/src/kimi_cli/share.py) |
| Devin CLI (root from the host), Devin Desktop | `~/.local/share/devin/cli/sessions.db`, `%APPDATA%\devin\cli\sessions.db` | `%APPDATA%\devin\cli\sessions.db` | Devin Desktop yes; the host's CLI root no | [third-party guide](https://www.codeagentswarm.com/en/guides/devin-cli-on-windows), [config docs](https://docs.devin.ai/cli/reference/configuration/config-file) |
| Devin Desktop events | `~/Library/Application Support/Devin/User/acp-events`, `~/.config/devin/User/acp-events` | unknown | no | none |
| Gemini CLI | `~/.gemini/tmp`; `GEMINI_CLI_HOME` is taken as the `.gemini` folder itself | `%USERPROFILE%\.gemini\tmp` | yes by default; wrong with the variable, on every system | [docs](https://geminicli.com/docs/reference/configuration.md) |
| Copilot CLI | `~/.copilot/{otel,data.db,session-state}` | same under `%USERPROFILE%`, or `COPILOT_HOME` | yes, by default | [docs](https://docs.github.com/en/copilot/reference/copilot-cli-reference/cli-config-dir-reference) |
| Copilot in VS Code | `Code/User/workspaceStorage` under Application Support, `.config`, `AppData/Roaming` | `%APPDATA%\Code\User\workspaceStorage` | yes | [VS Code user folder](https://code.visualstudio.com/docs/configure/settings) |
| Roo Code, Kilo Code, Cline (editor) | `<editor>/User/globalStorage/<extension>/tasks` under Application Support, `.config` or a remote server folder | `%APPDATA%\<editor>\User\globalStorage\<extension>\tasks` | no | [VS Code user folder](https://code.visualstudio.com/docs/configure/settings); forks assumed alike |
| Cline CLI | `~/.cline/data/sessions` | unknown | ? | [docs](https://docs.cline.bot/cli/configuration) give `~/.cline` only |
| Cherry Studio | `Library/Application Support/CherryStudio`, `~/.config/CherryStudio` | `%APPDATA%\CherryStudio` | no | [docs](https://docs.cherry-ai.com/docs/en-us/pre-basic/personalization-settings/storage) |
| Goose | Application Support, `.local/share`, `GOOSE_PATH_ROOT` | `%APPDATA%\Block\goose\data\sessions\sessions.db` | no (unless `GOOSE_PATH_ROOT`) | [source](https://raw.githubusercontent.com/block/goose/main/crates/goose/src/config/paths.rs) with its `etcetera` strategy |
| Zed | `.local/share/zed`, Application Support, `%LOCALAPPDATA%\Zed\threads\threads.db` | `%LOCALAPPDATA%\Zed\threads\threads.db` | yes, if the host passes `LOCALAPPDATA` | [db.rs](https://raw.githubusercontent.com/zed-industries/zed/main/crates/agent/src/db.rs), [paths.rs](https://raw.githubusercontent.com/zed-industries/zed/main/crates/paths/src/paths.rs) |
| Crush | `projects.json` under XDG data, `%LOCALAPPDATA%\crush`, `~/AppData/Local/crush` | `%LOCALAPPDATA%\crush` (folder confirmed) | yes | [source](https://raw.githubusercontent.com/charmbracelet/crush/main/internal/config/load.go) |
| Hermes | `~/.hermes`, `%LOCALAPPDATA%\hermes`, `~/AppData/Local/hermes` | `%LOCALAPPDATA%\hermes` | yes | as for Nous Portal |
| Factory Droid | `~/.factory/sessions` | `%USERPROFILE%\.factory` for settings; sessions unknown | ? | [docs](https://docs.factory.ai/cli/configuration/settings) |
| Augment | `~/.augment/sessions` | `%USERPROFILE%\.augment` for settings; sessions unknown | ? | [docs](https://docs.augmentcode.com/cli/config) |
| Junie | `~/.junie/sessions` | unknown (`%USERPROFILE%\.junie` confirmed for other files) | ? | [docs](https://junie.jetbrains.com/docs/guidelines-and-memory.html) |
| LM Studio | `~/.lmstudio/server-logs` | unknown | ? | only user reports |
| Qwen Code | `~/.qwen/projects` | `%USERPROFILE%\.qwen` for settings; projects unknown | ? | [docs](https://qwenlm.github.io/qwen-code-docs/en/users/configuration/settings/) |
| Codebuff, Freebuff | `~/.config/manicode{,-dev,-staging}` | same under `%USERPROFILE%` | yes | [source](https://raw.githubusercontent.com/CodebuffAI/codebuff/main/cli/src/utils/config-dir.ts) |
| Amp | `~/.local/share/amp/threads` | unknown | ? | none |
| Pi, OMP, Senpi, Kimchi, Prime | `~/.pi`, `~/.omp`, `~/.senpi`, `~/.config/kimchi`, `~/.prime` | unknown | ? | none |
| OpenClaw | `~/.openclaw/agents`, `~/.clawdbot`, `~/.moltbot`, `~/.moldbot` | `%USERPROFILE%\.openclaw`; older names unknown | yes for the current name | [docs](https://docs.openclaw.ai/help/faq/where-things-live-on-disk) |
| Mux, FX, GJC, jcode, DSH, Reasonix | `~/.mux`, `~/.fx`, `~/.gjc`, `~/.jcode`, `~/.dsh`, `~/.reasonix` | unknown | ? | none |
| Command Code, Kiro, ZCode, CodeBuddy, WorkBuddy, OpenCodeReview, Unsloth | `~/.commandcode`, `~/.kiro/sessions/cli`, `~/.zcode`, `~/.codebuddy`, `~/.workbuddy{,-ai}`, `~/.opencodereview`, `~/.unsloth/studio` | unknown | ? | none confirms the Windows folder |
| MiMoCode | XDG data `mimocode`, orca folder under Application Support | unknown | ? | none |
| MiniMax Code | `~/.minimax/v2/sessions` | unknown | ? | none |
| Antigravity (CLI, IDE, hosts of it) | `~/.gemini/antigravity*`, `~/.openclaw*`, `~/.t3` | unknown | ? | none |
| Antigravity inside Trilium | `~/trilium-data`, `Library/Application Support/trilium-data` | `%APPDATA%\trilium-data` or `%USERPROFILE%\trilium-data` | only the second | [source](https://raw.githubusercontent.com/TriliumNext/Trilium/main/apps/server/src/services/data_dir.ts) |
| Antigravity inside orca | `Library/Application Support/orca/agy-sessions` | unknown | no | none |
| Tokscale captures (Cursor, Antigravity, Trae, Warp, Hindsight, MCode) | `~/.config/tokscale`, `~/.hindsight` | unknown | ? | none |
| Imports into Pulse's folder, `antigravity-folders.json` | `~/Library/Application Support/Pulse/...` | Pulse's own: `%LOCALAPPDATA%\Pulse\...` | no | this repository |

One more fault would show on Windows: `antigravity_folders.rs` accepts a
configured folder, and a stored folder, only when it starts with `/`, so no
Windows path passes.

## Not in the core

The Swift host also reads Cursor's sign-in from
`~/Library/Application Support/Cursor/User/globalStorage/state.vscdb`
(`%APPDATA%\Cursor\User\globalStorage` on Windows, from
[user reports](https://forum.cursor.com/t/cursor-state-vscdb-growing-at-1-gb-in-a-day/151747)),
Claude desktop's data (Windows path unknown) and browser cookies. A Windows host
has to supply these itself.

## Smallest change

Give `Paths` two methods with default bodies, `roaming_data()` and
`local_data()`, both returning `home()/Library/Application Support`, so the Mac
and every test behave as now; `NativePaths` would override them on Windows with
`%APPDATA%` and `%LOCALAPPDATA%`. Callers that now join
`Library/Application Support` use `roaming_data()` (JetBrains, Devin, Cherry
Studio, the editor task logs, trilium, orca) or `local_data()` (Zed), and add
their own Windows subfolder where it differs (`Block/goose/data`). Pulse's own
imports should come from `pulse_data()`, which needs no new method. Hermes only
needs `local_data()/hermes` added to the Nous Portal list. Tool variables such as
`CLAUDE_CONFIG_DIR` and `CODEX_HOME` are already offered by
`Paths::config`, which no provider or reader asks yet.
