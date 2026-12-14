# 安装 neu-jw

从 [GitHub Releases](https://github.com/xingwangzhe/neu-jw-cli/releases) 下载与系统、架构相符的归档和 SHA-256 校验文件。Linux 归档在 Ubuntu 24.04 上构建；较旧的发行版如果缺少运行库，从源码构建。

- Linux：用 `sha256sum <归档文件>` 获取哈希。
- macOS：用 `shasum -a 256 <归档文件>` 获取哈希。
- Windows PowerShell：用 `Get-FileHash <归档文件> -Algorithm SHA256` 获取哈希。

确认与发布的 SHA-256 一致，再解压。保留整个目录，尤其是 `models/`、`runtime/` 和 `neu-jw.bundle`。归档自带 Node.js、Playwright 和 OCR 模型。Windows PowerShell 把示例中的 `./neu-jw` 换成 `.\neu-jw.exe`。

```sh
./neu-jw --help
./neu-jw bell-times --offline
./neu-jw login --browser-info
./neu-jw login
./neu-jw status
```

个人教务数据需要本人手动登录。公开校历和内置作息不要求登录。

## 默认浏览器和平台

| 平台 | 默认浏览器来源 | 登录条件 |
| --- | --- | --- |
| Linux | 桌面 HTTPS 处理程序，找不到时查默认 Web 浏览器 | 支持可直接启动的 Chromium 浏览器，或 Firefox 加 `geckodriver`。某些 Snap、Flatpak 包装器需要与宿主驱动匹配。 |
| macOS | 系统 HTTPS 应用 | Safari 自带 `safaridriver`，需手动启用「允许远程自动化」；也可使用 Chromium 浏览器或 Firefox 加 `geckodriver`。 |
| Windows | 当前用户的 HTTPS 应用关联或系统注册的 HTTPS 处理程序 | Edge、Chrome 等 Chromium 浏览器，或 Firefox 加 `geckodriver.exe`。 |

浏览器和驱动不包含在归档中。需要改用另一款已安装的浏览器时，可执行 `neu-jw login --browser-path "<浏览器可执行文件绝对路径>"`。这不会修改系统默认浏览器。仅诊断选择时添加 `--browser-info`。

## 从源码构建

需 Rust、Node.js、Python 3.11+。在仓库目录运行：

```sh
npm ci --ignore-scripts
python3 scripts/dist.py models
cargo test --locked
cargo build --release --locked
```

可执行文件位于 `target/release`。需要独立归档时，在目标平台运行 `python3 scripts/dist.py package --platform <平台>`，如 `linux-x64`。支持的平台见 [CI 配置](https://github.com/xingwangzhe/neu-jw-cli/blob/main/.github/workflows/portable-binaries.yml)。运行 `cargo test --locked help_gate` 可单独检查帮助门禁。
