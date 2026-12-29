# 在 Pulse 中配置 omp pass

Pulse 显示 omp pass（Core、Pro 或 Max）的两项限额：5 小时窗口和每周窗口，各自给出服务报告的百分比。

## 需要准备

stencil.so 账号上的 omp pass 订阅，以及一个个人 API key。

## 步骤

1. 登录 [cloud.stencil.so](https://cloud.stencil.so/keys)，打开 **Keys** 页面并创建密钥。密钥以 `sk-omp-` 开头。
2. 在 Pulse 中打开「设置 → omp pass」，开启 **在面板中显示**。在 **连接** 下把密钥粘贴到 **API key** 栏，点击 **保存**。
3. 几秒后出现圆环，账号页面列出两项限额和重置时间。

只在终端里登录 `omp` 还不够：Pulse 不读取该登录信息。

## 如果无法使用

| Pulse 显示 | 处理方法 |
|---|---|
| 在设置里填入 API key。 | 粘贴 cloud.stencil.so 的密钥。 |
| 这个 key 被拒绝，请在设置中检查。 | 新建密钥后重新粘贴。 |
| 服务没有响应。 / 查询过于频繁，正在降低刷新频率。 / 服务返回了错误。 | 网络或服务器的临时问题，稍后重试。 |
| 这个账号没有带用量额度的套餐。 | 账号没有 omp pass 订阅，或订阅已取消。 |
| 无法解析返回的数据。 / 未返回任何限额。 | 服务返回了 Pulse 无法识别的内容，或账号不计量。 |

## Pulse 读取的内容

密钥加密保存在本机，Pulse 查询用量时只发送给 Stencil Cloud（`cloud.stencil.so`）。开启「Token 消耗」后，账号的历史记录还会计入 `omp` 在本机记录的、通过该订阅产生的用量。
