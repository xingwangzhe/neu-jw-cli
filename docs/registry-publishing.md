# npm 与 PyPI 发布

GitHub CI 每个平台只构建一次原生 CLI；npm 平台包和 PyPI wheel 都从对应的校验归档打包，再安装验证。手动运行 CI 可以下载产物，不触发发布。稳定版本在五个平台全部通过测试和产物校验后，并行发布到 GitHub Release、npm 和 PyPI。npm 先发布五个平台子包，再发布主包。预发布 tag 仍只发 GitHub 归档。

| 平台 | npm 原生包 | PyPI wheel 平台 |
| --- | --- | --- |
| Linux x64 | `@xingwangzhe/neu-jw-linux-x64` | `manylinux_2_39_x86_64` |
| Linux ARM64 | `@xingwangzhe/neu-jw-linux-arm64` | `manylinux_2_39_aarch64` |
| macOS Apple Silicon | `@xingwangzhe/neu-jw-macos-arm64` | `macosx_15_0_arm64` |
| Windows x64 | `@xingwangzhe/neu-jw-windows-x64` | `win_amd64` |
| Windows ARM64 | `@xingwangzhe/neu-jw-windows-arm64` | `win_arm64` |

npm 主包 `@xingwangzhe/neu-jw` 在平台子包之后发布。PyPI 项目是 `xingwangzhe-neu-jw`，同一版本包含五个 wheel。Linux wheel 以 glibc 2.39 为基线，必须通过 auditwheel；不把未审核的通用 Linux wheel 上传到 PyPI。两种包都含原生 CLI、OCR 模型和运行组件，不会用安装脚本联网下载可执行文件。实际安装前先确认相应的版本已在注册表公开。

## 为什么 PyPI 不拆平台子包

PyPI 只用一个项目名：`xingwangzhe-neu-jw`。同一版本上传五个 wheel，pip 根据文件名里的平台标签选择匹配的归档。例如 Apple Silicon 选 `macosx_15_0_arm64`，Windows x64 选 `win_amd64`。没有匹配的 wheel 时，安装会失败，不会临时编译或下载另一个平台的程序。

这里分发的是 **Rust CLI 可执行文件**，不是 Python 原生扩展。wheel 内的启动器负责调用随包附带的 `neu-jw`；`py3-none-<platform>` 中的 `none` 表示不绑定 CPython ABI，平台标签仍然有限制。npm 主包同样是启动器，这个仓库并未使用 NAPI-RS。如果以后要让 Python 直接 `import` 并调用 Rust 函数，再考虑用 [PyO3](https://pyo3.rs/) 写绑定，用 [maturin](https://www.maturin.rs/bindings) 构建发布。

## 设置 OIDC

| 字段 | npm | PyPI |
| --- | --- | --- |
| GitHub owner | `xingwangzhe` | `xingwangzhe` |
| Repository | `neu-jw-cli` | `neu-jw-cli` |
| Workflow filename | `portable-binaries.yml` | `portable-binaries.yml` |
| GitHub Environment | `npm` | `pypi` |

- **npm**：给主包和五个子包分别添加 GitHub Trusted Publisher。新包可用已登录的 npm CLI 对真实 tarball 执行 `npm stage publish <file.tgz> --access public`，由维护者确认 2FA。不要提交空壳包或把登录令牌存入仓库。配置完成后，将 GitHub 仓库变量 `NPM_TRUSTED_PUBLISH_ENABLED` 置为 `true` 并打新的版本 tag。
- **PyPI**：在 [账号的自动发布页面](https://pypi.org/manage/account/publishing/)登记 Pending Publisher，项目名填 `xingwangzhe-neu-jw`。首次真实上传会创建项目，不用先上传一个占位包。成功登记后，将 GitHub 仓库变量 `PYPI_TRUSTED_PUBLISH_ENABLED` 置为 `true` 并打新的版本 tag。
- 建议在 GitHub 的两个发布 Environment 中限可信 tag。未启用变量时只生成产物，不上传到对应注册表；CI 不配置长期令牌。
- 上游文档：[npm Trusted Publishing](https://docs.npmjs.com/trusted-publishers/)、[npm Staged Publishing](https://docs.npmjs.com/staged-publishing/)、[PyPI Pending Publisher](https://docs.pypi.org/trusted-publishers/creating-a-project-through-oidc/)。

发布成功后再验证：

```sh
npm install -g @xingwangzhe/neu-jw
# 或用独立环境安装 PyPI 版本：
pipx install xingwangzhe-neu-jw
neu-jw --version
neu-jw bell-times --offline
```
