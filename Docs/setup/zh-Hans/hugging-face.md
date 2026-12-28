# 在 Pulse 中配置 Hugging Face

Pulse 显示 Hugging Face 账号的 ZeroGPU 配额：ZeroGPU Spaces 附带的 GPU 时长已用多少，何时重置。

## 需要准备

Hugging Face 访问令牌。可以粘贴令牌，或在本机用 Hugging Face 命令行工具登录（`hf auth login`），Pulse 使用它保存的令牌。只读令牌即可。

## 步骤

1. 在终端运行 `hf auth login`，或在 [huggingface.co/settings/tokens](https://huggingface.co/settings/tokens) 创建令牌。
2. 在 Pulse 中打开「设置 → Hugging Face」，开启 **在面板中显示**。如果创建了令牌，请在 **连接** 下粘贴到 **API key** 栏并点击 **保存**。粘贴的令牌优先于已保存的令牌。
3. 几秒后出现圆环，账号页面显示配额和重置时间。

## 如果无法使用

| Pulse 显示 | 处理方法 |
|---|---|
| 在设置里填入 API key。 | 粘贴令牌，或运行 `hf auth login`。 |
| 这个 key 被拒绝，请在设置中检查。 | 粘贴的令牌被拒绝，新建后重新粘贴。 |
| 已保存的登录信息已过期，请用该服务商的应用或工具重新登录。 | `hf auth login` 保存的令牌被拒绝，请重新运行该命令。 |
| 服务没有响应。 / 查询过于频繁，正在降低刷新频率。 / 服务返回了错误。 | 网络或服务器的临时问题，稍后重试。 |
| 无法解析返回的数据。 | Hugging Face 返回了 Pulse 无法识别的内容。 |
| 未返回任何限额。 | 账号没有 ZeroGPU 配额。 |

## Pulse 读取的内容

粘贴的令牌加密保存在本机。否则 Pulse 每次查询时读取 `~/.cache/huggingface/token` 中的令牌，不做修改。两种情况下令牌都只发送给 Hugging Face（`huggingface.co`）。

Pulse 目前不显示 Inference Providers 费用和预付费积分余额。
