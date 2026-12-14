# 安装 neu-jw

正式发布覆盖 Linux x64/ARM64、Windows x64/ARM64、macOS ARM64。不再提供 Intel Mac 的 CI 归档；有开发环境的 Intel Mac 用户仍可尝试源码构建。

从 [GitHub Releases](https://github.com/xingwangzhe/neu-jw-cli/releases) 下载与系统、架构相符的归档和 SHA-256 校验文件。Linux 归档在 Ubuntu 24.04 上构建；较旧的发行版如果缺少运行库，从源码构建。

- Linux：用 `sha256sum <归档文件>` 获取哈希。
- macOS：用 `shasum -a 256 <归档文件>` 获取哈希。
- Windows PowerShell：用 `Get-FileHash <归档文件> -Algorithm SHA256` 获取哈希。

如果 Releases 还没有对应归档，只有开发环境才能按下文从源码构建；普通用户应等待对应发布包。

确认与发布的 SHA-256 一致，再解压。保留整个目录，尤其是 `models/`、`runtime/` 和 `neu-jw.bundle`。归档自带 Node.js 和 OCR 模型。Windows PowerShell 把示例中的 `./neu-jw` 换成 `.\neu-jw.exe`。

```sh
./neu-jw --help
./neu-jw bell-times --offline
./neu-jw login --browser-info
./neu-jw login
./neu-jw status
```

个人教务数据需要学校账号和已安装的兼容浏览器。公开校历和内置作息不要求登录。AI Agent 也需要本机终端与文件权限；网页聊天不能代替本机运行。

未签名或未公证的测试包可能出现 [Windows SmartScreen](https://learn.microsoft.com/windows/apps/package-and-deploy/smartscreen-reputation) 或 [macOS Gatekeeper](https://support.apple.com/en-us/102445) 提示。不要关闭系统保护；普通用户优先使用签名版。

## 通过 Python 安装

对应版本上线后，已有 Python 和 pipx 的用户可以使用 `pipx install xingwangzhe-neu-jw`，再运行 `neu-jw --version`。pip 会自动选择与系统、架构兼容的原生 wheel，不用挑平台子包，也不需要 Rust 或 Bun。没有 Python 的用户直接下载 GitHub Release 归档即可。各平台最低要求见[发布矩阵](registry-publishing.md)。

## 默认浏览器与登录

执行 `neu-jw login`。CLI 按系统 HTTPS 应用打开临时专用窗口；在窗口里登录学校即可，不用装插件、Playwright 或浏览器驱动。为保护隐私，CLI 默认不读取日常浏览器的 Cookie 数据库，也不会复用其登录态。登录完成后运行 `neu-jw status` 检查。

| 平台 | 默认浏览器来源 | 登录支持 |
| --- | --- | --- |
| Linux | 桌面 HTTPS 处理程序，找不到时查默认 Web 浏览器 | Chrome、Edge、Chromium 和 Firefox。Snap、Flatpak 的某些包装器不开放临时配置目录，遇到报错可用另一种已安装浏览器。 |
| macOS | 系统 HTTPS 应用 | Chrome、Edge、Chromium 和 Firefox。Safari 默认时，用随包的原生 WebKit 专用窗口，无需另装浏览器。 |
| Windows | 当前用户的 HTTPS 应用关联或系统注册的 HTTPS 处理程序 | Edge、Chrome、Chromium 和 Firefox。不需要另装 PowerShell；程序使用 Windows 系统组件保存会话。 |

`neu-jw login --browser-info` 只诊断，不打开窗口。用 `neu-jw login --browser-path "<浏览器可执行文件绝对路径>"` 可以改用另一款已安装的浏览器，不影响系统默认设置。

Chromium 系使用浏览器子进程的私有管道。Firefox 用浏览器自带的 WebDriver BiDi，仅在此次独立进程中打开临时本机回环连接。程序不会连接已经运行的日常浏览器。

## 从源码构建

需 Rust、Node.js 24+、Bun 1.4.5+。在仓库目录运行：

```sh
bun scripts/dist.ts models
cargo test --locked
cargo build --release --locked
```

如果在 macOS 上从源码使用 Safari 分支，先运行 `bun scripts/dist.ts macos-helper` 构建原生组件。发布包已带该组件。

可执行文件位于 `target/release`。需要独立归档时，在目标平台运行 `bun scripts/dist.ts package --platform <平台>`，如 `linux-x64`。支持的平台见 [CI 配置](https://github.com/xingwangzhe/neu-jw-cli/blob/main/.github/workflows/portable-binaries.yml)。运行 `cargo test --locked help_gate` 可单独检查帮助门禁。

对准备 npm 或 PyPI 发布的维护者，见[注册表发布与可信验证](registry-publishing.md)。
