# neu-jw 东北大学本科教务查询

## 功能列表

- [x] 全校课表查询（班级、教室、教师）
  - [x] 班级课表：可按需筛选班级列表，选中班级后查看指定周的课表。
  - [x] 教室课表：支持分页筛选教室和按周查看排课。
  - [x] 教师课表：支持分页筛选教师和按周查看排课。
- [x] 校历查询：查教学周，也可直接识别东北大学官网公开图片校历。
- [x] 我的课表：查询当前账号的个人课表。
- [x] 我的成绩：按学期查询个人成绩。
- [x] 培养方案：查看方案列表、课组要求和课程。

## 下载安装

GitHub Release 提供六种归档：Linux 和 Windows 的 x64、ARM64，及 macOS Intel、Apple Silicon。下载对应归档，保留解压目录中的 `models/`、`runtime/` 和 `neu-jw.bundle`。可以把整个目录放进包含中文或空格的路径；CLI 按自身位置找资源，不从当前工作目录找。归档包含中文 OCR 模型、Node.js 和 Playwright；不要求安装 Rust、Node.js、FFmpeg 或 Tesseract。

```bash
./neu-jw calendar --official
./neu-jw login
./neu-jw status
```

Windows PowerShell 用 `.\neu-jw.exe`。仅 `login` 或重新登录需要已安装的 Google Chrome 和图形桌面；官网图片模式不需要登录或浏览器。Linux 发行包以 Ubuntu 24.04 为构建环境。

### 命令行补全

发布包的 `completions/` 已包含 Bash、Zsh、Fish 和 PowerShell 脚本，也可用 `neu-jw completions <shell>` 单独生成。生成只写标准输出，不修改 Shell 配置。PowerShell 脚本同时支持 `neu-jw` 和 `neu-jw.exe`。

把带空格的输入文件路径作为一个参数传入，例如 PowerShell 下的 `.\neu-jw.exe timetable --input "C:\教务 数据\周表.json" --week 3 --format json`。错误写到标准错误；参数错误返回 2，查询或文件处理错误返回 1。

### CI 与发版

- PR 和推送到 `main`：六个平台运行 `cargo fmt --check`、Clippy 和 Rust 测试；不打包、不发版。
- 推送与 `Cargo.toml` 版本一致的 `vX.Y.Z` 标签：六个平台先通过相同测试，再构建、打包并运行发行包冒烟测试。发布任务校验六个归档的 SHA-256 后统一发布到 GitHub Releases。带后缀的版本标签发布为预发行版。
- `neu-jw --help` 及各命令的 `--help` 默认使用英文；`neu-jw catalog --format json` 可供自动化查询接口与参数名。教务返回的课程名和地点保留原文。

从源码开发（Python 3.11+ 用于下载校验模型、组装发行包）：

```bash
npm ci --ignore-scripts
python3 scripts/dist.py models
cargo test --locked
cargo build --release --locked
./target/release/neu-jw calendar --official
```

用 `python3 scripts/dist.py package --platform linux-x64` 组装本机对应的包。输出在 `dist/`，带 SHA-256 文件；打包前会校验模型，打包时从独立目录测试本地中文 OCR 和无会话的登录助手。

1. 在 login 创建的独立窗口中手动登录学校，等待终端返回。普通 Chrome 标签页的现有登录态不会自动传入。CLI 不接收密码，不需要扩展或调试端口。
2. 登录时先检查门户，再用独立 HTTPS 客户端验证培养方案列表。通过后仅保留教务主机的会话，关闭专用窗口。status 也会查询该列表，不打印内容。若账号没有该模块权限，验证可能失败。
3. 默认查询复用本地状态，过期后重新运行 login。Linux 默认使用 `~/.local/state/neu-jw/login.json`，macOS 默认使用 `~/Library/Application Support/neu-jw/login.json`（已有的旧目录会继续使用）。两者的目录权限为 0700、文件为 0600。Windows 默认使用 `%LOCALAPPDATA%\neu-jw\login.dpapi`，通过系统 DPAPI 按用户加密。三者都可用绝对路径 `XDG_STATE_HOME` 指定状态根目录。不要分享登录状态；`logout` 只移除本地状态。
4. Linux 上的显式 `--session-file` 仍接受用户指定的私有文件，格式见下文。离线查询不依赖登录。

```bash
jw=./target/release/neu-jw
term=2026-2027-1
"$jw" request personal-campuses --term "$term"
read -rp '校区代码 XQDM > ' campus
"$jw" request personal-timetable --term "$term" --campus "$campus" --table
"$jw" request grades --term "$term" --table
"$jw" request plans --page 1 --table
read -rp '方案代码 PYFADM > ' plan
for query in plan plan-groups plan-courses; do
  "$jw" request "$query" --plan-code "$plan" --table
done
```

`grades` 对应我的成绩，`scores` 对应门户摘要。方案列表每页 10 条。课组要求和课程通过 KZH 关联。方案课程包含可选课程，不能直接累加为毕业要求。`--table` 输出选定列，课表只显示已排课记录，按周和多地点拆分用下方 normalize。

离线查看上述六种表格可用 `show` 加查询名，输入为未加 `--table` 的成功 JSON。真实导出请保存到私有目录，执行重定向前先设置 `umask 077`。

```bash
./target/release/neu-jw show personal-timetable --input fixtures/personal-api-demo.json
```

## 使用

```sh
cargo build --release --locked
cargo run --release --locked -- portal
cargo run --release --locked -- timetable --input fixtures/demo.json --week 3
cargo run --release --locked -- timetable --input fixtures/demo.json --date 2099-09-22 --format json
```

`portal` 列出已验证的官方网页入口。“我的课表”是账号本人课表；“全校课表查询”下另有“班级课表”。不要把前者当作行政班的完整课表。

### 转换个人 API 导出

如果你已在学校授权的会话中通过正常流程取得完整学期（非单周）的个人课表响应文件：

```sh
neu-jw normalize --input personal.private.json \
  --term 2099-2100-1 --first-monday 2099-09-07 > personal-normalized.private.json
neu-jw timetable --input personal-normalized.private.json --week 3 --format json
```

上面的学期和起始日是演示值；请从学校校历确认第 1 周周一。不要拿一周快照、单校区不完整导出、登录页或错误响应当作完整课表。空天显示「输入数据无安排」，不证明教务没有其他安排。班级数据可在核实来源后按 `fixtures/demo.json` 的格式整理；`normalize` 只认个人课表响应，固定标注 `personal`。

## 输入与输出

- `timetable` 接收 schema v1；星期一为 1，星期日为 7，教学周数明确列在 `weeks` 数组中。输出默认为中文，`--format json` 为机器可读结果。
- `normalize` 支持 `datas.getMyScheduleDetail.arrangedList`，按每条周次文字及教室明细展开。支持常规周次、区间、逗号或顿号连接和末尾 `(单)/(双)`，遇到不能确定周次的输入会报错，不静默跳过。缺少校区分隔时不会猜任课老师。
- 两个子命令都支持 `--input -` 或省略 `--input` 从标准输入读。输入上限 32 MiB；JSON 与错误分属 stdout、stderr。
- 仓库示例完全虚构。不要把真实课表、响应、登录信息或浏览器导出文件提交到仓库。

服务端变动、调停课和分校区数据覆盖以教务系统为准。

## 验证

```sh
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
```

## 0.2：主页数据与班级核验

```sh
neu-jw catalog --format json
neu-jw inspect courses --input courses.private.json --format json
neu-jw inspect exams --input exams.private.json
neu-jw inspect scores --input scores.private.json --format json
neu-jw inspect calendar-week --input week.private.json
neu-jw inspect calendar-day --input day.private.json --format json
neu-jw timetable --input class.private.json --class 演示班 --week 16
```

- `catalog` 从 request 的查询定义列出命令、方法、路径、参数和验证范围。JSON 的 query 是命令名，kind 保留原有数据集名称，不发请求。详见 [导航映射](docs/navigation-api.md)。
- `inspect` 接受用户已取得的对应主页响应 JSON。课程、考试、成绩和日／月学习日程读取 `datas` 对象数组；周次读取 `datas.classWeek`。这些适配已通过合成样例测试，尚未对每个实网响应联调。命令不从文件内容猜数据集，由用户指定来源。
- `--class` 要求规范化文件的 `scope.kind=class` 且名称完全一致。它拒绝个人课表和其他班级，不能证实文件由学校生成。输出空天仅表示输入数据未列出安排。

## 0.3：联网只读

`neu-jw request --help` 列出 20 个固定查询，包括学期、周次、个人课表、成绩综合查询、培养方案与课程、门户课程、考试、成绩、学习日程，以及班级课表类型和班级明细。命令只连学校的 HTTPS 主机，不接受任意 URL，不跟随跳转。默认查询通过 Bun 和 Playwright 的独立 HTTP 客户端发送，显式会话文件模式禁用 HTTP 代理和 curl 配置。系统的 TUN 不由 CLI 修改。

联网请求使用用户主动提供且仍有效的学校会话。受权的本地集成可以提供用户自有、权限为 0600 的文件，内容为一行学校的 Cookie 头值，不包含头名。不要把会话发到聊天或提交到 Git，CLI 不会读取浏览器数据库，也不会自动登录。程序不会打印会话；如果服务器跳到身份认证，命令报错并且 stdout 为空。

```sh
neu-jw request term --session-file /安全目录/neu.session
neu-jw request courses --term 2026-2027-1 --session-file /安全目录/neu.session
neu-jw request class-types --session-file /安全目录/neu.session
neu-jw request class-detail --class-code OFFICIAL_CODE --kind-code OFFICIAL_TYPE \
  --term 2026-2027-1 --campus OFFICIAL_CAMPUS --week 16 \
  --session-file /安全目录/neu.session
```

班级明细只接受从校方班级列表取得的真实记录 CODE；不能填显示名来代替代码。常规查班级用下面的 `class-list` 和 `class-week`。低层 `request class-detail` 则输出校方原始 JSON。未列入 `request --help` 的报名、选课、退课、权限或设置动作不受支持。

## 按班名查完整自然周

已有本地教务登录态时，不用手查班级代码：

```sh
./bin/neu-jw class-week --class 演示班
./bin/neu-jw class-week --class 演示班 --date 2026-12-14 --format json
```

默认日期按北京时间。命令从学校取学期、教学周和班级查询类型，在 `bjlb.do` 用 `BJMC` 精确筛班，再用学校返回的班级代码和校区查排课。输出周一至周日。若学校校历以周日开周，一次自然周查询会跨两个教学周，周日查下一教学周的记录，避免漏掉周日。查询非当前学期时可用 `--term`。没有唯一基于学校响应的班级、校历缺失或登录失效时命令报错，不输出看似成功的空课表。

### 班级列表：先筛选，再选班级

```bash
./bin/neu-jw class-list --grade 2023 --college 37 --major X080901 --name-contains 计算机
./bin/neu-jw class-week --code DEMO_CLASS --date 2026-12-14
```

`class-list` 不要求填写任何筛选条件，默认查当前学期第 1 页，每页 10 条。通过 `--term`、`--page` 和 `--page-size` 修改查询范围，用 `--format json` 可取得分页总数和结构化班级记录。文本列依次为班级代码、名称、年级、学院、专业、专业方向、校区、是否排课；学校返回的名称与代码并列显示，方便用于下一次筛选。

| 网页筛选项 | CLI | 校方过滤字段 |
|---|---|---|
| 是否存在排课 | `--scheduled yes\|no` | `SFPK` |
| 班级代码 | `--code DEMO_CLASS` | `CODE`（精确） |
| 班级名称 | `--name-contains 计算机` | `BJMC`（包含） |
| 年级 | `--grade 2023` | `XZNJ` |
| 学院 | `--college 37` | `YXDM` |
| 专业 | `--major X080901` | `ZYDM` |
| 专业方向 | `--direction CODE` | `ZYFXDM` |
| 上课周次 | `--teaching-week 16,17` | `SKZC` |
| 上课星期 | `--meeting-weekday 1,3`（周一为 1） | `SKXQ` |
| 节次 | `--meeting-period 3-4`（也可仅设下限 `3-` 或上限 `-4`） | `JC` |
| 校区（高级筛选） | `--campus 01` | `XQDM` |
| 关键字（简易搜索） | `--keyword DEMO` | 班级代码或名称包含 |

这些条件随 `querySetting` 发给班级列表接口，筛选发生在分页之前。班级代码和名称之外的下拉项使用校方代码，不使用中文显示名。

`class-week 演示班` 是快捷写法：先在班级列表精确匹配，再取课表，不会选第一条近似匹配。多条结果先用 `class-list` 核对，再传 `--code`。这条命令也接受描述列表的筛选项。`--teaching-week`、`--meeting-weekday`、`--meeting-period` 过滤候选班级；`--date`、`--weekday`、`--period` 控制已选班级实际输出的自然周、星期和节次，两者互不替代。

### 教室课表：先筛教室，再查排课

```bash
./bin/neu-jw room-list
./bin/neu-jw room-list --name-contains 双馨苑 --campus 00 --capacity 1-50
./bin/neu-jw room-week --code 000081A05
```

`room-list` 的筛选项全部可省略，默认查当前学期第 1 页、每页 10 条。可用 `--term`、`--page`、`--page-size` 调整查询范围。文本显示名称及教务代码，`--format json` 输出结构化列表和分页总数。筛选在校方接口分页前执行。

| 教务页面筛选项 | CLI 参数 | 接口字段 |
|---|---|---|
| 是否存在排课 | `--scheduled yes` / `no` | `SFPK` |
| 教室代码 | `--code-contains 000081`（包含）；`--code 000081A05`（精确） | `CODE` |
| 教室名称 | `--name-contains 双馨苑` | `JASMC` |
| 所属校区 | `--campus 00` | `XXXQDM` |
| 所属教学楼 | `--building 00008` | `JXLDM` |
| 上课周次 | `--teaching-week 16,17` | `SKZC` |
| 上课星期 | `--meeting-weekday 1,3`（周一为 1） | `SKXQ` |
| 节次 | `--meeting-period 3-4` | `JC` |
| 使用范围 | `--usage 1` | `NEUSYFWDM` |
| 所属实验中心 | `--lab-center CODE` | `SYZCDM` |
| 容量 | `--capacity 30-60` | `RNNEU` |
| 楼层（更多条件） | `--floor 1` | `LC` |
| 教室类型（更多条件） | `--room-type 06` | `JASLXDM` |
| 管理单位（更多条件） | `--managing-unit 09` | `DWDM` |
| 关键字 | `--keyword 双馨苑` | 教室代码或名称包含 |

下拉项用校方代码，多选值用逗号分隔。节次和容量均可只设下限（如 `3-`）或上限（如 `-4`）。`room-week` 也可只填准确的教室名称；如果重名，先用 `room-list` 核对再按 `--code` 选择。课表默认输出北京时间本周周一至周日，用 `--date` 选周，用 `--weekday` 或 `--period` 缩小课表输出范围；这些参数与教室列表筛选分开。

### 教师课表：筛选教师，再按周查看排课

```bash
./bin/neu-jw teacher-list
./bin/neu-jw teacher-list --name-contains TEACHER_NAME --unit 37
./bin/neu-jw teacher-week TEACHER_NAME
```

`teacher-list` 的筛选项都可省略。默认查当前学期第 1 页、每页 10 条，支持 `--term`、`--page`、`--page-size` 和 `--format json`。列表显示教工号、教师名、所在单位、职称等信息。姓名重名时先查看列表，再用 `teacher-week --code CODE` 选定教师，不自动取首条。

| 教务页面筛选项 | CLI 参数 | 接口字段 |
|---|---|---|
| 是否存在排课 | `--scheduled yes` / `no` | `SFPK` |
| 教工号 | `--code-contains TEXT`（包含）；`--code CODE`（精确） | `CODE` |
| 教师名 | `--name-contains TEACHER_NAME` | `XM` |
| 所在单位 | `--unit 37` | `SZDWDM` |
| 职称 | `--title CODE` | `ZYJSZWDM` |
| 上课周次 | `--teaching-week 16,17` | `SKZC` |
| 上课星期 | `--meeting-weekday 1,3`（周一为 1） | `SKXQ` |
| 节次 | `--meeting-period 3-4` | `JC` |
| 性别（更多条件） | `--gender CODE` | `XBDM` |
| 是否外聘（更多条件） | `--external yes` / `no` | `SFWP` |
| 关键字 | `--keyword TEACHER_NAME` | 教工号或教师名包含 |

下拉项使用教务代码，多值用逗号分隔。列表先由校方筛选再分页。`teacher-week` 默认合并该教师所有官方排课校区，可用 `--campus` 只看一个校区。默认输出北京时间本周周一至周日，可用 `--date` 选周、`--weekday` 或 `--period` 缩小输出范围。

### 校历：教学周与官网图片

```bash
./bin/neu-jw calendar
./bin/neu-jw calendar --today
./bin/neu-jw calendar --date 2026-12-20
./bin/neu-jw calendar --term 2026-2027-2 --week 1 --format json
./bin/neu-jw calendar --official --format json
```

- 默认通过教务系统查询当前学期校历，返回教学周起止日期，并标出校方确认的当前教学周。日期和周次可以任选其一，用其他学期的日期时请加 `--term`。起止日均含当天，按学校周界显示，不换算成周一开周的自然周。
- `--official` 直接从[东北大学官网校历](https://www.neu.edu.cn/xl.htm)定位当年图片，不需要登录。Rust 内部裁出图下注释，再运行随包分发的 PP-OCRv6 中文识别模型。输出图中可解析的学期和寒暑假起止日期、OCR 原文和原图链接。图下注释用于提取寒暑假区间，日期格颜色另行读取。只把寒暑假标为校历安排；普通周末、普通工作日和图上红字工作日分开，红字不等于已确认放假或调休。试用 `calendar --official --date 2026-10-01` 查看单日分类。网格布局校验失败时不猜测日期颜色；逐日农历不提取。
- 已保存的图片可用 `calendar --official --image FILE` 离线识别。输出会标记为本地图片，不会把它当作最新官网校历。
