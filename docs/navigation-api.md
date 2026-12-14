# 东北大学新教务：从菜单到请求

2026 年 12 月 14 日核查。界面来自已登录学生主页；接口来自教务站点实际加载的 [主页 JS 分包](https://jwxt.neu.edu.cn/jwapp/sys/homeapp/home/umi.c0e3fcc9.js)，使用本机 REA 7.1.0 做静态分析，再核对请求定义与调用位置。没有执行学校前端脚本的副本、重放登录态请求或提取会话。

## 顶栏、应用入口与页面卡片

以下路径均以 `https://jwxt.neu.edu.cn/jwapp/sys/homeapp/` 为前缀。这里的“对应”是前端调用证据，不表示已经成功用独立客户端请求。

| 页面可见栏目 | 前端对应请求 | 用途 |
| --- | --- | --- |
| 顶栏导航、切换页面 | `api/home/menus.do` | 加载当前角色菜单；客户端按 `menuPath` 查找菜单和已打开页面 |
| 我的应用 | `api/home/myApps.do` | 返回应用入口；不是各应用的数据接口 |
| 我的课表 | `api/home/student/getMyScheduleDetail.do` | 学生主页的个人排课，另有校区与节次查询 |
| 我的课程 | `api/home/student/courses.do` | 当前学生的课程 |
| 我的考试安排 | `api/home/student/exams.do` | 当前学生考试安排 |
| 我的成绩 | `api/home/student/scores.do` | 主页成绩卡，不能当作综合查询模块的完整数据 |
| 学业生涯导航 | `api/home/student/academic-career-navigation.do`、`academic-career-term.do`、`academic-career-matter.do` | 导航、学期和事项；后三者均在 `api/home/student/` 下 |
| 作息时间 | `api/dzhome/querySectionInfo.do` | 首页预加载的各校区节次时间 |
| 学习日程 | `api/home/teachingSchedule/classWeek.do`、`list.do`、`detail.do` | 教学周、月事件列表、日详情 |
| 公告／消息 | `api/home/announcement.do`、`api/home/messages_pc.do` | 首页展示所用的公告和消息 |

主页确实亮出了“网上选课管理”“学业监测统计”“成绩综合查询”“我的考试”“课程替代及认定”“消息中心”“实验选课”。这一步只确认了入口可见；各独立模块按下文已核实的范围实现。不要把上表的主页卡片接口直接当作独立模块的接口。

## 班级课表是另一条查询链

[全校课表查询](https://jwxt.neu.edu.cn/jwapp/sys/kbapp/*default/index.do#/qxkbcx) 属于 `kbapp`，不是上表的 `homeapp`。它先按当前角色展示可用课表类型，选择班级后从列表取得标识，再读取该班级课表。班级列表为 `POST /jwapp/sys/kbapp/modules/qxkbcx/bjlb.do`：`XNXQDM`、`pageSize`、`pageNumber` 及可选的 `querySetting`。同一路径传 `*searchMeta=1` 可核对搜索模型（接口的筛选字段见 [命令参考](commands.md#班级列表先筛选再选班级)）。由选中的班级列表记录取得 CODE、XQDM，课表类型取自 getScheduleTypeList，最后读 getScheduleDetail；不以个人课表代替班级课表。

## 后续 CLI 边界

优先验证课表、课程、考试、成绩、学习日程这五类读操作。每接一项先证实请求方法、作用范围、响应字段和错误／空值语义；设置写入、切换身份、退出、标记已读、选退课不纳入只读 CLI。后续已接入的成绩和培养方案等模块见 [联网实测](live-verification.md)。

主页分包 SHA-256：`f210585c8e2366f911fb8db90cc72038b5a5506f4fbea0d72c8ab5f00389fc6a`。

教室课表使用同一模块。学校类型列表返回 `01` / `qxkbcx-jaskb` / `jslb`。列表是 `POST /jwapp/sys/kbapp/modules/qxkbcx/jslb.do`，学期、分页及 `querySetting` 的提交方式与班级列表一致；`*searchMeta=1` 返回教室筛选字段。教室分页结果的校区是 `XXXQDM`，读取明细时作为 `XQDM`，与所选 `CODE`、学期、教学周、课表类型一起提交。教室明细的名称可能附带 `[教室代码]`，校验时允许该后缀。

教师课表类型由权限列表确认是 `02` / `qxkbcx-jskb` / `lslb`。`POST /jwapp/sys/kbapp/modules/qxkbcx/lslb.do` 提交学期、分页及可选 `querySetting`；在相同路径用 `*searchMeta=1` 查看筛选模型。从教师列表取得 `CODE` 后，以该代码、`KBLX=02` 和学期查询 `/jwapp/sys/kbapp/api/qxkbcx/getMyScheduledCampus.do`，再按返回的校区和教学周读取 `getScheduleDetail`。教师列表明确标记未排课、校区列表也为空时，CLI 才返回空周课表。

`calendar` 用 `cxmrxnxq.do` 解析默认学期，再从 `POST /jwapp/sys/kbbpapp/api/schoolCalendar/getTermWeeks.do` 按 `XNXQDM` 读取教学周起止日期及 `curWeek`。公开模式 `calendar --official` 独立访问学校官网 `xl.htm`，动态定位校历正文图片，提取图下注释；两种模式不会相互覆盖日期数据。


首页「作息时间」使用 `GET /jwapp/sys/homeapp/api/dzhome/querySectionInfo.do`，无请求参数。校方首页预加载响应，点击按钮后将其渲染为各校区表格。`datas` 每条记录含 `campusName`、`sectionName`、`startTime` 和 `endTime`。`id` 是记录标识，并不是节次编号；`bell-times` 从节次显示名读出编号，按校区独立排序。这个接口不是个人课表的 `getMySectionList.do`，后者用于界面节次布局。


### 我的考试

独立页面通过 `POST /jwapp/sys/wdkwapp/api/wdks/queryMyExamArrangeMent.do` 提交表单 `XNXQDM`。成功数据位于 `datas.queryMyExamArrangeMent`，包含 `arranged`、`notArranged`、`showkeys` 和 `stuInfo`。CLI 从两类安排中提取课程、考试类型、时间、考场和备注等字段，未公开的字段不填；`stuInfo` 只用于读取完成场数。它不是首页摘要 `exams.do`，也不调用补考报名接口。


### 空闲教室查询（学生）

`POST /jwapp/sys/kxjas/modules/kxjscxxs/cxkxjs.do` 使用 `XXXQDM`、`JXLDM`、`JASLXDM`、`JASMC`、`KXRQ`、`KSJC`、`JSJC`，并提交网页对应的 `querySetting`。可选字段未设置时不发送。网页的「更多条件」只控制这 7 个字段是否显示。接口返回 `datas.cxkxjs.rows` 的完整匹配列表，分页在客户端进行。CLI 不把隐藏的模型字段当成可用筛选项。


### 培养方案详情

`study-plans` 先请求 `pyfagl/modules/pyfacxcd/pyfacdxxcx.do`，取当前登录账号的方案列表；再按方案代码 `PYFADM` 分别请求 `pyfagl/modules/pyfaglepg/` 下的 `pyfacx.do`、`pyfakzcx.do`、`pyfakzkccx.do`。列表、课组与课程使用 `pageSize`、`pageNumber` 翻页，并与 `totalSize` 对齐。正文源字段为 `KZZD5`（专业简介）、`PYMB`（培养目标）、`XDYQ`（毕业要求）、`FATS`（毕业合格标准）、`BZ` 或 `XGSM`（补充说明）。


### 个人学业监测报告

入口是「培养 → 毕业审核 → 个人学业监测报告」。页面来自 `xyjctjapp`，实际读取 `byshapp` 的五个只读接口：

| 路径（`/jwapp/sys/byshapp/` 下） | 表单字段 | 用途 |
| --- | --- | --- |
| `api/grbg/queryXsjbxx.do` | 无 | 本人基本信息与可查看的培养方案 |
| `api/grbg/queryXyzhbx.do` | `fromPage=grxyjcbg`、`PYFADM`、`SCLX=04`、`XDLX` | 学分、课组树、逐门课程、方向外与方案外成绩、附加指标、课程认定 |
| `modules/grbg/cxxsxqxf.do` | `PYFADM` | 学期学分及 GPA 趋势 |
| `api/grbg/queryByj.do` | `XDLXDM` | 取当前修读类型对应的毕业年份 |
| `modules/grbg/cxbysxxb.do` | `PYFADM`、`BYNF`、`XDLXDM` | 已在报告返回的学院和终审毕业/学位结论 |

课程列表沿 `fanbx.children` 逐层读取。优先保留网页表格使用的 `data` 行；课程号、学期、显示成绩能逐项对齐时才合并 `checkCourseVOS` 的辅助字段。不调用 `refresh.do` 或导出接口，不传学号。


### 我的成绩与认定成绩

「我的成绩」从 `cjzhcxapp/modules/wdcj/cxwdcjxnxq.do` 取得可用学期与当前学期标志，`api/wdcj/queryPjxfjd.do` 提供教务总平均绩点与本专业排名；成绩表走 `modules/wdcj/cxwdcj.do`。单学期使用 `querySetting` 的 `XNXQDM` 等值条件，无学期限制时提交空数组。成绩表通过 `pageSize`、`pageNumber` 逐页读完，再应用 CLI 筛选。附加指标走 `api/wdcj/myTarget.do`。

详情走同模块的 `api/wdcj/details.do`，只传当前成绩列表中网页允许展开的 `WID`，不调用评教或复查接口。「我的认定成绩」独立查询 `modules/wdcjrd/cxwdcjrd.do`。以上路径相对 `/jwapp/sys/`。


### 资源消息中心

`POST /jwapp/sys/xxzxapp/modules/` 下的 `gg/qtcxgglb.do`、`rgxx/cxwsddxx.do`、`xtxx/cxshxxlb.do`、`xtxx/cxtxxxlb.do` 分别返回公告、人工收件、审核消息、提醒消息。公告正文读 `/jwapp/sys/xxzxapp/api/gggl/detail.do`，表单字段是 `wid`，不调用网页附带的 `recordRead.do`。邮件式消息直接使用列表中的正文，不调用会同时标为已读的详情接口。

用公告 `FJ` 字段向 `/jwapp/sys/emapcomponent/file/getUploadedAttachment.do` 查询清单；只接受清单提供的同站正式附件路径；清单 ID 用来定位缓存，下载凭据不出现在输出中。下载不跟随重定向，不发送到外部站点，也不解析附件内容。
