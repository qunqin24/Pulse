# 在 Pulse 中配置 Ollama Cloud

Pulse 显示已登录的 Ollama 账号页面上的两个用量窗口：会话用量（5 小时窗口）和每周用量（7 天窗口），各为百分比。

## 需要准备

Ollama 账号，并在浏览器中登录（Safari、Firefox、Chrome、Edge、Brave、Arc、Vivaldi 或 ego lite）。Ollama 没有用于此目的的 API key，读数来自你登录后的账号页面。

## 步骤

1. 在浏览器中登录 https://ollama.com。
2. 在 Pulse 中打开「设置 → Ollama Cloud」，开启 **在面板中显示**。在 **从浏览器读取** 处选择浏览器（也可保留 **默认浏览器**，它只读取 Mac 的默认浏览器），点击 **读取**。
   - Chrome、Edge、Brave、Arc、Vivaldi 和 ego lite 把 Cookie 存在登录钥匙串中，macOS 会请求一次授权。
   - Safari 需要在「系统设置 → 隐私与安全性」中给 Pulse 开启完全磁盘访问权限，否则无法读取它的 Cookie 文件。
   - Firefox 无需额外操作。
3. 面板上出现 Ollama Cloud 的圆环并显示会话和每周用量，即表示成功。

## 如果无法使用

| Pulse 显示 | 处理方法 |
|---|---|
| 请在设置中添加 Ollama 的登录信息。 | 在浏览器中登录 ollama.com，然后再点击 **读取**。 |
| Ollama 的登录信息已过期，请重新登录后再添加。 | 重新登录 ollama.com，再点击 **读取**。Pulse 无法自行续期浏览器登录。 |
| Ollama 的页面结构已变化，无法再读取。 | Ollama 修改了设置页面，请检查 Pulse 是否有更新。 |

## Pulse 读取的内容

Pulse 从浏览器读取会话 Cookie，加密保存在本机（`keys.dat`），用它加载你的 Ollama 设置页面并解析其中的两项用量。Ollama 没有可替代的用量 API。
