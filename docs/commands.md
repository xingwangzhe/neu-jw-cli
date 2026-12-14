# 命令参考

命令从项目根目录运行；若已下载发布包，将示例里的执行文件路径换成解压后的 `./neu-jw`（Windows：`.\neu-jw.exe`）。完整参数用 `neu-jw <command> --help` 查看。

## 作息时间

```bash
neu-jw bell-times
neu-jw bell-times --campus 浑南 --period 3-4 --format json
neu-jw request bell-times
```

`bell-times` 对应教务首页「作息时间」表，默认返回响应中的所有校区，不需要学期参数。校区可填原名（如 `浑南校区`）或省略 `校区` 后缀（如 `浑南`），不能传校区代码。节次从 1 起，可传 `3` 或闭区间 `3-4`。接口给的是课间通用起止时间，不是某门课在某天的临时调整。

默认读本机基础 JSON。首次可用 `neu-jw --init-cache` 释放全部预置 JSON；没有初始化时按需复制。用 `bell-times --refresh` 请求最新作息并原子替换本机文件，`--live-only` 是兼容别名，`--offline` 禁止联网。网络失败、会话过期或数据结构无效时不覆盖旧文件。JSON 中 `reference.source`、`updated`、`origin` 标明来源和日期。

用 `request bell-times` 可获取服务端原始 JSON；它仍需登录，不回退到快照。

## 基础数据刷新

`neu-jw --refresh` 刷新作息、校历、教学周、教室目录及校区、教学楼、教室类型、节次字典。有些接口需要先登录。每份 JSON 单独校验替换，部分失败时退出码非零，成功项照常更新。

`room-directory --contains 教室名 --format json` 只查基础名录，支持 `--campus`、`--building`、`--refresh`、`--offline`。它不返回教学周排课或空闲情况。原 `room-list`、`room-week` 和 `free-rooms` 的占用查询仍实时。只查校区等字典用 `free-rooms --list-values buildings --refresh`（或 `campuses`、`room-types`、`periods`）。

`calendar --official --refresh` 从学校官网重新读取并识别学年校历；`calendar --refresh` 更新教务教学周。校历输出标识覆盖范围，不以旧学年回答新日期。

## 空闲教室（学生）

```bash
neu-jw free-rooms --campus 浑南 --period 5-6
neu-jw free-rooms --campus 01 --building 0105 --date 2026-12-14 --start-period 5 --end-period 6 --page 2 --page-size 10 --format json
neu-jw free-rooms --name-contains B118
neu-jw free-rooms --list-values buildings
```

支持页面上的 7 个筛选项：校区、教学楼、教室类型、名称、日期、开始节次和结束节次。校区、楼栋、教室类型可填教务代码或显示名称；校区名也可省略「校区」。用 `--list-values campuses|buildings|room-types|periods` 查代码。日期默认北京时间当天，节次默认第 1–12 节，教室类型默认与网页相同的理论课教室；`--room-type all` 不限制类型。

结果保留教务标出的实际空闲节次和时间。同一教室可能有多个空闲时段。分页按记录而非按房间计数，默认每页 10 条。上课、考试座位数在 JSON 中分别显示，不能用考试座位数代替活动容量。此命令只查排课上的空闲，不预约教室，也不替代活动审批。

## 资源消息中心

```bash
neu-jw messages --format json
neu-jw messages --kind manual,system --list-only
neu-jw messages --kind announcement --title 操作手册 --no-download
neu-jw messages --since 2026-12-01 --page 1 --page-size 20 --format json
```

默认查询账号可见的公告、人工收件、系统审核消息和系统提醒，读完教务分页再筛选。`--kind system` 包含两个系统分区。可按标题、正文、消息编号、发送人、应用、日期、读状态和回复状态过滤。CLI 不标记已读、不发送或回复消息；站外跳转链接只输出，不自动访问。人工发送箱不在普通学生账号可用的读取范围内。

公告正文通过独立详情接口读取，附件从教务的正式清单获取。可下载附件限制为每份 32 MiB；默认保存到 CLI 登录状态目录下的 `message-attachments/objects/`，输出绝对路径、大小、SHA-256 和下载状态。下次会校验本地文件并复用，已改动或丢失的文件重新下载。`--list-only` 不读公告详情也不查附件清单；`--no-download` 看正文和附件清单，但不下载文件。不执行、不解析文件内容；可按输出路径交给自己的 AI 阅读。

## 我的成绩与认定成绩

```bash
neu-jw grades --list-terms
neu-jw grades --summary-only
neu-jw grades --term 2023-2024-1 --course-code COURSE_CODE --details --format json
neu-jw grades --all-terms --all-rows --sort term --format json
neu-jw grades --recognized --format json
```

默认使用教务成绩页标记的当前学期，跨学期用逗号分隔，或用 `--all-terms`。总平均学分绩点和本专业排名来自教务，不会随本地筛选结果重算。逐门记录保留总成绩原样（包括「优」「合格」等非数字结果）、绩点、学分、课程类别和性质、通识选修类别、考试类型、重修重考、替代课程、认定方式及认定课程。用 `--name-contains`、`--course-code`、`--credits` 等组合筛选，分类参数接受学校代码或显示名。分页在过滤和排序后进行。

`--details` 读取所选页中教务开放的成绩详情，显示分项成绩、教学班和全校统计（接口有返回时）。一次最多 30 条，需要更多时分页面查询。需先评教或未开放的记录不调用详情；不会自动评教、发起复查或修改成绩。`--recognized` 读取独立的「我的认定成绩」，不接收学期或分项详情参数。`--indicators` 查询成绩页的附加指标。

## 个人学业监测报告

```bash
neu-jw academic-report --list-plans
neu-jw academic-report --plan-code CODE --format json
neu-jw academic-report --section summary,groups,courses --group 专业方向类
neu-jw academic-report --section courses --course 编译原理 --format json
neu-jw academic-report --section courses --course-code COURSE_CODE --term 2025-2026-2
neu-jw academic-report --section courses,trend --term 2025-2026-2 --selection-term 2025-2026-2
neu-jw academic-report --section courses --status incomplete
```

- 默认按网页选择首套方案；用 `--list-plans` 查当前账号可看的方案，再用 `--plan-code` 切换。报告只读，保留教务上次计算时间，不触发手动更新。
- `--section` 默认全选。可选基本信息（`profile`）、学分汇总（`summary`）、课组树（`groups`）、逐门课程（`courses`）、方向外和方案外成绩（`outside-direction`、`outside-plan`）、附加指标（`extra-indicators`）、课程认定（`recognitions`）、毕业结论（`graduation`）和学期学分趋势（`trend`）。
- `--group` 按名称或组号筛课组树及其后代课程。课程可按名称、课号、成绩学期、选课学期、计划学期和教务状态筛选。`--term` 同时限制学期学分趋势和课程的**成绩学期**；`--selection-term` 只限制选课学期，`--planned-term` 只限制计划学期。筛选结果不会重新计算教务总学分或判定毕业。
- 每条课程保留所属课组路径、课名课号、公开显示的成绩、学分、教务状态、计划/选课/成绩学期、课程性质、替代课程和获取方式等返回字段。重修记录按报告原样保留，不按课程号合并。`--status not-passed` 只认教务的未通过状态；用 `selected` 查已选课，`not-taken` 查未修读，`incomplete` 同时查这两类。
- 默认不输出姓名、学号；确需在基本信息中显示时加 `--include-identity`。输出包含个人成绩，请勿提交到公开仓库。

## 培养方案

```bash
neu-jw study-plans
neu-jw study-plans --format json
neu-jw study-plans --name-contains 计算机 --format json
neu-jw study-plans --plan-code CODE --format json
```

默认查询教务为当前账号列出的全部培养方案，逐页读取方案列表、课组和课程。可按名称关键字筛选，或用 `--plan-code A,B` 选择列表中的多套方案。JSON 顶层始终是数组：没有结果是 `[]`，只有一套是 `[{...}]`。未出现在当前账号列表里的方案代码不查。

每套方案含基本信息、最少要求学分和五段可读正文。`details` 保留教务的原字段（含富文本），`course_groups` 和 `courses` 保留各自所有学业字段。用课程的 `KZH` 关联课组，课组的 `FKZH` 表示父课组。不要将父、子课组的学分重复相加，也不要把所有方向的备选课程都当成毕业必修。

## 我的考试

```bash
neu-jw exams
neu-jw exams --term 2025-2026-2
neu-jw exams --term 2025-2026-2 --format json
```

默认向教务查询当前学期。用 `--term YYYY-YYYY-N` 指定学期，通常 `1` 为秋季、`2` 为春季。结果分为已安排和未安排，显示课程、考试类别、日期、起止时间、考场、座位、任课教师、开课单位及教务发布的说明。时长以接口数据为准；未提供时，只在起止时间能直接换算为整分钟时计算。未排定的地点或座位不补写。需要完整响应时可用 `neu-jw request my-exams --term 2025-2026-2`，原始响应可能含姓名、学号等个人信息，请勿提交到仓库。

本命令需登录，只读取本人考试安排，不进入补考报名或缓考申请流程。首页摘要仍可通过 `request exams` 获取。

## 登录与状态文件

1. 执行 `neu-jw login`，在系统默认浏览器的专用窗口手动登录学校。浏览器不会复用日常配置或登录态，CLI 不接收密码。`--browser-info` 查看所选浏览器，`--browser-path` 可指定另一款浏览器。
2. 页面回到教务系统后，程序仅取得教务域 Cookie，通过只读查询验证，再保存到本机。`status` 也会发起这次查询，但不打印结果。若账号没有该模块权限，验证可能失败。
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

## 主页数据与离线班级核验

```sh
neu-jw catalog --format json
neu-jw inspect courses --input courses.private.json --format json
neu-jw inspect exams --input exams.private.json
neu-jw inspect scores --input scores.private.json --format json
neu-jw inspect calendar-week --input week.private.json
neu-jw inspect calendar-day --input day.private.json --format json
neu-jw timetable --input class.private.json --class 演示班 --week 16
```

- `catalog` 从 request 的查询定义列出命令、方法、路径、参数和验证范围。JSON 的 query 是命令名，kind 保留原有数据集名称，不发请求。详见 [导航映射](navigation-api.md)。
- `inspect` 接受用户已取得的对应主页响应 JSON。课程、考试、成绩和日／月学习日程读取 `datas` 对象数组；周次读取 `datas.classWeek`。这些适配已通过合成样例测试，尚未对每个实网响应联调。命令不从文件内容猜数据集，由用户指定来源。
- `--class` 要求规范化文件的 `scope.kind=class` 且名称完全一致。它拒绝个人课表和其他班级，不能证实文件由学校生成。输出空天仅表示输入数据未列出安排。

## 联网只读接口

`neu-jw request --help` 列出允许调用的固定查询，包括学期、周次、个人课表、成绩综合查询、培养方案与课程、门户课程、考试、成绩、学习日程，以及班级课表类型和班级明细。命令只连学校的 HTTPS 主机，不接受任意 URL，不跟随跳转。默认查询通过 Node.js 内置 HTTPS 客户端（同一命令复用连接）发送，显式会话文件模式禁用 HTTP 代理和 curl 配置。系统的 TUN 不由 CLI 修改。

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

将示例中的 `TEACHER_NAME` 换成要查询的教师姓名。`teacher-list` 的筛选项都可省略。默认查当前学期第 1 页、每页 10 条，支持 `--term`、`--page`、`--page-size` 和 `--format json`。列表显示教工号、教师名、所在单位、职称等信息。姓名重名时先查看列表，再用 `teacher-week --code CODE` 选定教师，不自动取首条。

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
