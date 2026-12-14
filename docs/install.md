# 安装 neu-jw

从 [GitHub Releases](https://github.com/xingwangzhe/neu-jw-cli/releases) 下载与系统、架构相符的归档和 SHA-256 校验文件。Linux 归档在 Ubuntu 24.04 上构建；较旧的发行版如果缺少运行库，从源码构建。

- Linux：用 `sha256sum <归档文件>` 获取哈希。
- macOS：用 `shasum -a 256 <归档文件>` 获取哈希。
- Windows PowerShell：用 `Get-FileHash <归档文件> -Algorithm SHA256` 获取哈希。

如果 Releases 还没有对应归档，只有开发环境才能按下文从源码构建；普通用户应等待对应发布包。

确认与发布的 SHA-256 一致，再解压。保留整个目录，尤其是 `models/`、`runtime/` 和 `neu-jw.bundle`。归档自带 Node.js、同步扩展和 OCR 模型。Windows PowerShell 把示例中的 `./neu-jw` 换成 `.\neu-jw.exe`。

```sh
./neu-jw --help
./neu-jw bell-times --offline
./neu-jw login --browser-info
./neu-jw login
./neu-jw status
```

个人教务数据需要学校账号和配套同步扩展。公开校历和内置作息不要求登录。AI Agent 也需要本机终端与文件权限；网页聊天不能代替本机运行。

未签名或未公证的测试包可能出现 [Windows SmartScreen](https://learn.microsoft.com/windows/apps/package-and-deploy/smartscreen-reputation) 或 [macOS Gatekeeper](https://support.apple.com/en-us/102445) 提示。不要关闭系统保护；普通用户优先使用签名版。

## 同步已有教务会话

1. 在已经登录教务的日常浏览器中安装归档里的 `browser-extension/`。Chrome、Edge 等打开浏览器的扩展管理页，启用开发者模式，再选择「加载已解压的扩展」。Firefox 用 `about:debugging` →「此 Firefox」→「临时载入附加组件」，选择 `manifest.json`；重启 Firefox 后需重新加载。
2. 执行 `neu-jw login`。CLI 按系统 HTTPS 默认应用打开本机同步页。点击扩展图标，选择「同步当前教务会话」。使用 Firefox 容器时，确保同步页与教务登录页在同一容器中。
3. 终端提示已验证并保存后，用 `neu-jw status` 检查。退出 CLI 会话用 `neu-jw logout`。

| 平台 | 默认浏览器来源 | 同步条件 |
| --- | --- | --- |
| Linux | 桌面 HTTPS 处理程序，找不到时查默认 Web 浏览器 | 支持 Chrome、Edge 等 Chromium 浏览器与 Firefox；包装成启动器的浏览器可能需显式给出可执行文件。 |
| macOS | 系统 HTTPS 应用 | 支持 Chromium 浏览器与 Firefox；没有 Safari 扩展，暂不支持 Safari 同步。 |
| Windows | 当前用户的 HTTPS 应用关联或系统注册的 HTTPS 处理程序 | 支持 Chrome、Edge 等 Chromium 浏览器和 Firefox。 |

可用 `neu-jw login --browser-path "<浏览器可执行文件绝对路径>"` 选已安装相同扩展的浏览器，不改变系统默认设置。加 `--browser-info` 只诊断选择，不打开浏览器，不加载浏览器自动化库。

## 从源码构建

需 Rust、Node.js 24+、Python 3.11+。在仓库目录运行：

```sh
python3 scripts/dist.py models
cargo test --locked
cargo build --release --locked
```

可执行文件位于 `target/release`。需要独立归档时，在目标平台运行 `python3 scripts/dist.py package --platform <平台>`，如 `linux-x64`。支持的平台见 [CI 配置](https://github.com/xingwangzhe/neu-jw-cli/blob/main/.github/workflows/portable-binaries.yml)。运行 `cargo test --locked help_gate` 可单独检查帮助门禁。
