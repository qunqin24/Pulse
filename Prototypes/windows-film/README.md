# Windows 宣传片

给 Windows 用户看的产品宣传片，132 秒，只有中文。结尾预告 Windows 版即将推出，不写日期。

```bash
python3 Prototypes/windows-film/sound.py --download
python3 Prototypes/windows-film/build.py
```

生成 `build.noindex/windows-film/pulse-windows-zh.html`，是一个独立文件，双击就能在浏览器里播放，不联网，也不需要服务器。空格暂停，左右方向键跳 5 秒，R 重播，M 静音，F 全屏。

| 文件 | 内容 |
|---|---|
| `words.json` | 全部文案 |
| `film.js` | 分镜和播放控制 |
| `sound.py` | 配乐和音效的混音，每个声音的时间、来源和音量都在开头的表里 |
| `posters.json` | Mac 版弹窗中海报的文案，六种语言 |
| `film.css`、`film.html` | 样式和页面结构 |
| `build.py` | 合成一个文件 |
| `render.mjs` | 截图拼图，导出 MP4 或 4:3、16:9、3:4 封面 |

## 声音

配乐和音效都是 [Mixkit](https://mixkit.co/) 的现成素材，不自己合成。`sound.py` 需要 ffmpeg，会生成 `sound.m4a`。配乐是 Diego Nava 的 What About Action?，121 BPM。

- **素材不进仓库。** Mixkit 的[授权](https://mixkit.co/license/)允许在网络视频和广告里免费使用，不允许单独分发原始文件；配乐不能用于电视、广播和电子游戏。文件放在 `build.noindex/windows-film/audio/`，缺少时用 `--download` 下载。
- **先定事件，再选音效。** 指针移动、圆环和逐行文字没有声音；额度用完之后留出安静。依据：[OpenDesign](https://open-design.ai/blog/sound-design-product-videos/)、[Sonilo](https://sonilo.com/ai-music/whoosh-sound-effect-guide)、[XO3D](https://xo3d.co.uk/guides/sound-design-product-films/)。
- **对准听得见的那一下。** 音效文件开头常有空白，所以表里同时写了画面的时间和声音在文件里的时间。
- 画面按 120 BPM 剪，一小节 2 秒；配乐放慢不到 2%，与画面对齐。整体响度约 −14 LUFS。

## 导出视频

需要 Node 22 以上、ffmpeg，以及 Playwright 的 Chromium 或 Chrome。浏览器是隐藏并静音的。

```bash
Prototypes/year-recap/tools/browser.sh
node Prototypes/windows-film/render.mjs video zh
node Prototypes/windows-film/render.mjs cover zh
node Prototypes/windows-film/render.mjs cover zh wide
node Prototypes/windows-film/render.mjs cover zh tall
node Prototypes/windows-film/render.mjs sheet zh 7 24 63
Prototypes/year-recap/tools/browser.sh stop
```

`node Prototypes/windows-film/render.mjs posters` 用 16:9 封面的画面生成 Mac 版弹窗中的海报（六种语言），直接写入 `Sources/Pulse/Resources/windows-poster-<语言>.webp`，需要 `cwebp`。文案过长时会自动缩小字号。

## 约定

- **画面只由时间决定**（`draw(t)`），所以可以跳转、暂停和逐帧导出。新画面也要这样写。
- **插入场景不改动已有场景的时间。** `film.js` 的 `INSERTS` 写明每个新场景插在哪里、多长；长度是整小节，后面的画面才仍与配乐对齐。`sound.py` 里的时间是成片时间，要相应后移。
- **面板和机器人取自官网和应用的源码**，服务数量、客户端数量取自文档，由 `build.py` 读取；找不到时构建会停止。
- **画面里的面板是 macOS 版，数据为示例**，片中有小字说明。Windows 版发布前不要去掉。结尾的任务栏是示意，图标仿照 Windows 11 绘制，其中的开始、Edge 和 Microsoft Store 是 Microsoft 的标志，片尾小字写明了归属。
- 「700+」由正好 700 颗星组成。数字变了，要同时改 `film.js` 里的 `STARS` 和 `letters("700+", …)`。
- 文案遵守 [development.md](../../Docs/development.md#writing-users-can-read)，配色遵守 [brand-colors.md](../../Docs/brand-colors.md)。
