# neu-jw：东北大学本科课表查询 CLI

Rust edition 2024。Release 使用 `opt-level = 3`、Thin LTO 和单个 codegen unit。运行时不联网，不读取浏览器配置、Cookie、口令或会话数据。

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

服务端变动、调停课和分校区数据覆盖以教务系统为准。暂无自动登录、实时查询、成绩、选课、考试等功能。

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

- `catalog` 列出一方前端确认的路径、参数和适配状态，不发请求。详见 [导航映射](docs/navigation-api.md)。
- `inspect` 接受用户已取得的对应主页响应 JSON。课程、考试、成绩和日／月学习日程读取 `datas` 对象数组；周次读取 `datas.classWeek`。这些适配已通过合成样例测试，尚未对每个实网响应联调。命令不从文件内容猜数据集，由用户指定来源。
- `--class` 要求规范化文件的 `scope.kind=class` 且名称完全一致。它拒绝个人课表和其他班级，不能证实文件由学校生成。输出空天仅表示输入数据未列出安排。
- 仍没有登录或联网子命令；班级课表须从学校班级查询取得并规范化。不要把私人数据文件发给不该看的人。

## 0.3：联网只读

`neu-jw request --help` 列出 15 个固定查询，包括学期、周次、个人课表、门户课程、考试、成绩、学习日程，以及班级课表类型和班级明细。命令只连学校的 HTTPS 主机，不接受任意 URL，不跟随跳转、不使用 HTTP 代理或 curl 配置。系统的 TUN 不由 CLI 修改。

联网请求使用用户主动提供且仍有效的学校会话。受权的本地集成可以提供用户自有、权限为 0600 的文件，内容为一行学校的 Cookie 头值，不包含头名。不要把会话发到聊天或提交到 Git，CLI 不会读取浏览器数据库，也不会自动登录。程序不会打印会话；如果服务器跳到身份认证，命令报错并且 stdout 为空。

```sh
neu-jw request term --session-file /安全目录/neu.session
neu-jw request courses --term 2026-2027-1 --session-file /安全目录/neu.session
neu-jw request class-types --session-file /安全目录/neu.session
neu-jw request class-detail --class-code OFFICIAL_CODE --kind-code OFFICIAL_TYPE \
  --term 2026-2027-1 --campus OFFICIAL_CAMPUS --week 16 \
  --session-file /安全目录/neu.session
```

班级明细只接受从有权访问的校方班级列表得到的真实记录 CODE；不能填写显示名“演示班”来猜编号。尚未实现按班名自动解析该列表，也没有实测登录态班级响应。网络层可返回原始的成功 JSON；`timetable --class` 接收规范化之后的班级文件。两者不把班级与个人混用。未列入 `request --help` 的报名、选课、退课、权限或设置动作不受支持。
