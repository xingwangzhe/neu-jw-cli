# neu-jw：东北大学本科教务 CLI

在终端查作息、班级课表、教师课表、教室排课和校历。需要登录的查询使用自己授权的教务会话；CLI 不选课、不提交申请，也不读取日常浏览器保存的密码。

## 能查什么

| 功能 | 命令 |
| --- | --- |
| **作息时间**：各校区每一节的上、下课时间 | `bell-times` |
| **全校课表**：先找班级、教室或教师，再看一周排课 | `class-list` / `class-week`、`room-list` / `room-week`、`teacher-list` / `teacher-week` |
| **空闲教室**：按校区、楼栋、日期和节次查空闲时段 | `free-rooms` |
| **校历**：当前教学周、指定日期所在周、官网图上的寒暑假 | `calendar`、`calendar --official` |
| **个人学业监测报告**：学分进度、逐门课程、附加指标和毕业结论 | `academic-report` |
| **我的考试**：分学期看考试时间、考场、座位和说明 | `exams` |
| **培养方案**：简介、培养目标、毕业要求、课组和课程 | `study-plans` |
| **资源消息中心**：公告、人工收件、系统审核和提醒，附件按哈希缓存 | `messages` |
| **我的成绩 / 认定成绩**：学期查询、总绩点和逐门分项 | `grades`、`grades --recognized` |
| **个人课表** | `request personal-timetable` |
| **离线读取和转换**：读取已有 JSON，或生成规范化课表 | `show`、`inspect`、`normalize`、`timetable` |

## 下载与运行

从 [GitHub Releases](https://github.com/xingwangzhe/neu-jw-cli/releases) 下载归档。支持 Linux、Windows 和 macOS 的 x64 与 ARM64。Linux 包在 Ubuntu 24.04 上构建。若暂时没有 Release，可[从源码构建](#从源码构建)。

解压后保留整个目录，尤其是 `models/`、`runtime/` 和 `neu-jw.bundle`。发布包已包含 Node.js、Playwright 和中文 OCR 模型，不用另装 Rust、Node.js、FFmpeg 或 Tesseract。Windows PowerShell 把示例中的 `./neu-jw` 换成 `.\neu-jw.exe`。

## 快速查询

公开校历图片和内置作息表不用登录。需读取教务实时数据时，先执行 `login`，在打开的 Google Chrome 专用窗口完成学校登录；用 `status` 检查状态。之后在终端运行：

```bash
./neu-jw bell-times
./neu-jw bell-times --campus 浑南 --period 3-4 --format json
./neu-jw bell-times --offline

./neu-jw class-week 演示班
./neu-jw room-list --name-contains 双馨苑
./neu-jw free-rooms --campus 浑南 --period 5-6
./neu-jw teacher-list --name-contains TEACHER_NAME

./neu-jw messages --kind system --list-only
./neu-jw grades --list-terms
./neu-jw grades --term 2023-2024-1 --details
./neu-jw exams
./neu-jw exams --term 2025-2026-2 --format json
./neu-jw study-plans --format json
./neu-jw academic-report --section summary,groups,courses --format json

./neu-jw calendar --today
./neu-jw calendar --official
```

- **作息默认在线优先。** 有本地登录态时，最多等 3 秒读取教务首页；没登录（包括校外未登录）、会话过期、接口失败或超时，直接显示 CLI 内置的 2026-12-14 快照。输出会标明来源。用 `--offline` 跳过网络，用 `--live-only` 只接受实时结果。
- **作息和课表是两回事。** `bell-times` 回答某校区某节几点上下课。比如南湖和浑南的第一节分别是 08:00、08:30。查某天实际上什么课、有没有临时调课，用对应的课表命令。
- **列表条件全可省略，结果分页。** 从列表选中记录后，把其 `code` 传给对应的 `*-week --code`，能消除重名歧义。周课表默认从北京时间本周一显示到周日。
- **我的考试默认查当前学期。** 用 `--term 2025-2026-2` 查历史学期。已安排和未安排分别显示，考场、座位和考试说明只在教务返回时出现。
- **两种校历各有用途。** 普通 `calendar` 用教务数据查教学周；`--official` 从[学校官网图片](https://www.neu.edu.cn/xl.htm)识别寒暑假和红字日期。红字工作日是校历标记，具体放假和调休以学校后续通知为准。

筛选字段、日期规则、非默认学期、低层查询和离线示例见 [完整命令参考](docs/commands.md)。

## 给脚本和智能体

- `./neu-jw --help` 和 `./neu-jw <command> --help` 默认英文，列出参数、用途及示例。用 `./neu-jw request <query> --help` 查看某个底层查询的专属参数。教务数据中的课程名、校区名等保留原文。
- `./neu-jw catalog --format json` 离线列出允许调用的接口、方法和参数。读取结果时优先用支持的 `--format json`，不要解析文本表格。
- JSON 输出走 stdout，错误走 stderr。参数错误返回 2，查询或文件错误返回 1。含空格的路径要整体加引号。
- `./neu-jw completions powershell` 可生成 PowerShell 补全；发布包也附带 Bash、Zsh 与 Fish 脚本。生成命令不改 Shell 配置。

## 登录状态和隐私

`logout` 只删除此 CLI 保存的登录态，不退出日常浏览器。不要分享或提交状态文件、Cookie、真实成绩或课表导出。

Linux 默认状态根目录为 `~/.local/state`；macOS 为 `~/Library/Application Support`（已有旧目录可继续使用）；Windows 为 `%LOCALAPPDATA%`。状态文件保存在其中的 `neu-jw` 子目录。Unix 使用私有文件权限，Windows 以 DPAPI 绑定当前用户。可用绝对路径 `XDG_STATE_HOME` 覆盖默认位置。[目录与高级会话用法](docs/commands.md#登录与状态文件)。

## 从源码构建

准备 Rust、Node.js 和 Python 3.11+。Google Chrome 只在登录时需要。

```bash
npm ci --ignore-scripts
python3 scripts/dist.py models
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo build --release --locked
```

`python3 scripts/dist.py package --platform linux-x64` 可组装本机对应的可移植归档，输出在 `dist/`，附 SHA-256。打包脚本会在独立目录验证 OCR、补全和登录组件。

CI 在六个平台逐级检查 `--help`。主命令、子命令和查询层级缺少帮助选项，或执行帮助返回错误，均会阻断测试及发版。新增子命令会自动纳入检查，本地可运行 `cargo test --locked help_gate`。

PR 和普通 `main` 推送在六个平台运行 Rust 检查与测试，不发版。推送与 `Cargo.toml` 版本一致的 `vX.Y.Z` 标签后，CI 才测试、打包、校验并发布 GitHub Release。接口实现见[导航与 API 映射](docs/navigation-api.md)。
