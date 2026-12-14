# 桌面浏览器兼容性

核对 2026 年 10 月全球桌面端[前十统计项](https://xmarketshare.com/worldwide/browsers-desktop/)（底层数据来自 [Statcounter](https://gs.statcounter.com/browser-market-share/desktop)）。统计里的 Mozilla 是独立流量标签，不等于又有一款可安装、可验证的 Mozilla 浏览器。

| 统计项 | Windows | macOS | Linux |
| --- | --- | --- | --- |
| Chrome | CDP | CDP | CDP，已实测 |
| Edge | CDP | CDP | CDP |
| Safari | 无现代版 | 随包原生 WebKit | 无 |
| Firefox | BiDi | BiDi | BiDi，已实测 |
| Opera | CDP 候选 | CDP 候选 | CDP 候选 |
| Brave | CDP 候选 | CDP 候选 | CDP 候选 |
| Mozilla | 统计项，不单独适配 | 同左 | 同左 |
| Yandex Browser | CDP 候选 | CDP 候选 | CDP 候选 |
| 360 安全浏览器 | 未验证 | 同品牌有其他版本，未验证 | 信创版未验证 |
| Samsung Internet | 有桌面版，未验证 | 未见官方桌面版 | 未见官方桌面版 |

CDP 是 Chromium 浏览器的私有子进程管道；BiDi 是 Firefox 自带的标准浏览器协议。已实测表示从真实浏览器的临时窗口取得本地测试页的 HttpOnly Cookie，不代表三平台都已真人登录学校。其余标为候选的浏览器已支持识别，需确认具体版本保留临时配置和管道能力。不能确认的浏览器不尝试读取其日常 Cookie 数据库，也不安装所谓解密工具。遇到不兼容情况，用 `--browser-path` 明确选择已安装的 Chrome、Edge 或 Firefox。

在 macOS 上，默认 Safari 的分支使用系统 WebKit 和非持久数据存储，由 CI 构建同架构组件并随包发布。它不是用 WebDriver 接管日常 Safari，也不要求为 Safari 安装扩展。代码签名为构建自检用途，未做 Developer ID 公证。

平台发行依据：[Opera](https://www.opera.com/download)、[Brave](https://brave.com/download/)、[Yandex](https://yandex.com/support/browser/en/about/install)、[360 Linux 版](https://browser.360.cn/se/linux/)、[Samsung Windows 版](https://browser.samsung.com/)。
