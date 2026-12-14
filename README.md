# neu-jw：东北大学本科教务 CLI

[![GitHub Release](https://img.shields.io/github/v/release/xingwangzhe/neu-jw-cli?display_name=tag)](https://github.com/xingwangzhe/neu-jw-cli/releases/latest)

在终端查东北大学本科教务。提供 Linux 和 Windows 的 x64、ARM64 发布包，以及 macOS 的 Apple Silicon（ARM64）发布包。可供个人使用，也可接入 AI Agent。

## 复制给 AI Agent

```text
请阅读 https://github.com/xingwangzhe/neu-jw-cli 的 README 和安全说明，并审查仓库。
从 https://github.com/xingwangzhe/neu-jw-cli/releases 选择对应系统和架构的归档，核对 SHA-256 后完整解压。如果没有合适的 Release，按文档从源码构建。
如果你的客户端支持 Skills，请按客户端约定安装 https://github.com/xingwangzhe/neu-jw-cli/tree/main/skills/neu-jw-skill 中的技能。
用 neu-jw --help、neu-jw login --browser-info、neu-jw bell-times --offline 验证。需要在线查询时，请运行 neu-jw login，由我在默认浏览器的专用窗口登录学校。不要读取或传递我的密码、Cookie、成绩和会话文件。
```

## 架构

```mermaid
flowchart TD
    U["用户或 AI Agent"] --> CLI["Rust CLI"]
    CLI -->|按系统设置选择| A["系统默认浏览器"]
    A -->|Chrome、Edge、Chromium 或 Firefox| B["默认浏览器的临时登录窗口"]
    A -->|macOS 默认 Safari| W["随包附带的原生 WebKit 窗口"]
    W -->|仅保存经验证的教务 Cookie| S
    CLI -.->|为保护隐私，默认不读取| D["日常浏览器的 Cookie 数据库"]
    B -->|仅保存经验证的教务 Cookie| S["本机私有状态"]
    CLI -->|已登录查询| H["HTTPS 只读教务接口"]
    S --> H
    H -->|公告附件| C["本机 SHA-256 缓存"]
    H --> O["文本、表格或 JSON"]
    CLI -->|无需登录| P["本机配置目录中的基础 JSON 与离线导出"]
    P --> O
```

## 功能

| 功能 | 命令 |
| --- | --- |
| 班级、教室、教师课表 | `class-list` / `class-week`、`room-list` / `room-week`、`teacher-list` / `teacher-week` |
| 个人课表和空闲教室 | `request personal-timetable`、`free-rooms` |
| 教室基础名录（不含排课） | `room-directory` |
| 教学周、官网校历、作息 | `calendar`、`calendar --official`、`bell-times` |
| 考试、成绩和认定成绩 | `exams`、`grades`、`grades --recognized` |
| 培养方案、逐门课程与学业进度 | `study-plans`、`academic-report` |
| 公告、人工收件、系统审核与提醒 | `messages`，支持附件哈希缓存 |
| 读取已有导出 | `show`、`inspect`、`normalize`、`timetable` |

`neu-jw <命令> --help` 查看筛选项。命令参数和示例见[命令参考](https://github.com/xingwangzhe/neu-jw-cli/blob/main/docs/commands.md)，下载、校验和构建见[安装说明](https://github.com/xingwangzhe/neu-jw-cli/blob/main/docs/install.md)。另见[浏览器兼容矩阵](https://github.com/xingwangzhe/neu-jw-cli/blob/main/docs/browsers.md)。

## 基础数据缓存

发布包的 `reference/` 是独立 JSON，不编入二进制。解压后运行 `neu-jw --init-cache`，把九份预置数据复制到当前用户的配置目录；已有文件不覆盖。首次查询也可以按需初始化。

- 默认优先读本机。子命令的 `--refresh` 重新查询并验证该项；`neu-jw --refresh` 刷新全部基础数据。任一项失败时保留该项原缓存，成功项仍更新。
- 基础数据包括作息、官方学年校历、教学周、校区、教学楼、教室类型、节次、教室名录。教室名录不含排课状态。校历超出覆盖日期不当作现行校历；可用 `--offline` 禁止联网。
- 个人成绩、考试、培养方案、学业报告、消息正文和实时排课、空闲教室不进基础缓存。公告附件仍走独立的私有哈希缓存。

## 安全检查

- `neu-jw login` 按系统 HTTPS 设置选择浏览器，打开独立的临时窗口。请在学校页面自行登录。无需浏览器插件或 Playwright；为保护隐私，CLI 默认不读取日常浏览器的 Cookie 数据库，也不读取密码库或日常配置。用 `neu-jw login --browser-info` 仅查看选择结果。
- 支持安装好的 Chrome、Edge、Chromium 和 Firefox。macOS 默认 Safari 时改用随包附带的原生 WebKit 窗口；不打开 Safari 的日常配置，也不用另装浏览器。
- 登录成功后，CLI 仅保存 `jwxt.neu.edu.cn` 的会话 Cookie，不保存统一认证站的 Cookie、浏览器本地存储或口令。Linux、macOS 用私有文件权限，Windows 用 DPAPI 绑定当前系统用户。`logout` 只清除 CLI 会话，不注销日常浏览器，也不删除附件缓存。
- 不选退课、不报名、不发消息、不自动标记已读。附件只从允许的教务路由下载到本机，按 SHA-256 校验与缓存，不执行附件，也不自动打开外链。不要提交个人导出或登录状态。
- CI 检查每级 `--help`。PR 和普通 `main` 推送只测试；与版本一致的 `vX.Y.Z` 标签才触发测试、打包和发布。
