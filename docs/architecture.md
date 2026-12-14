# 东北大学新教务系统：查询结构

依据学校本科教务官方前端和启用通知，记录于 2026 年 12 月。以下接口属于学校网页的内部实现，不是承诺稳定的公开 API。正常访问须走学校统一身份认证；非校园网按学校说明使用 WebVPN 或 OpenVPN。

## 已验证的界面

- 新教务系统入口：<https://jwxt.neu.edu.cn/>。
- [我的课表](https://jwxt.neu.edu.cn/jwapp/sys/kbapp/*default/index.do#/wdkb)：在登录状态下实地打开并读到课表。它是个人视角。
- [全校课表查询](https://jwxt.neu.edu.cn/jwapp/sys/kbapp/*default/index.do#/qxkbcx)：在登录状态下实地看到教室、教师和班级课表入口。未成功读到班级筛选结果。联合教学对象的标签不等于班级专用课表。

## 公开的一方代码证据

| 层 | 资源 | 职责 |
| --- | --- | --- |
| 查询导航 | [wdkb.js](https://jwxt.neu.edu.cn/jwapp/sys/kbapp/*default/modules/wdkb/wdkb.js) | 学期和可展示教学周 |
| 课表渲染 | [课表组件](https://jwxt.neu.edu.cn/jwapp/sys/kbbpapp/public/components/kb/index.js) | 根据学期和校区取排课数据，周视图额外带周次 |
| 班级、教室等入口 | [qxkbcx.js](https://jwxt.neu.edu.cn/jwapp/sys/kbapp/*default/modules/qxkbcx/qxkbcx.js) | 根据服务端类型配置和权限显示入口 |
| 列表式查询 | [kblb.js](https://jwxt.neu.edu.cn/jwapp/sys/kbapp/*default/modules/qxkbcx/kblb/kblb.js) | 通过对应用户角色的 EMAP 查询查找对象，再查看选中实体的课表 |
| 查询配置 | [qxkbcxBS.js](https://jwxt.neu.edu.cn/jwapp/sys/kbapp/*default/modules/qxkbcx/qxkbcxBS.js) | 查询类型、发布状态、教学周 |

学校通知：[关于正式启用新版本科教务管理系统的通知](https://aao.neu.edu.cn/2026/0227/c9405a450413/page.htm)。

## 当前交付边界

CLI 处理用户明确提供的本地导出数据，不读取 Chrome 的凭证、Cookie 或配置。查成绩、考试、教室和其他系统数据不是本版 CLI 的已验证能力。扩展前应在对应官方页面验证角色、参数、响应、空结果条件，再用不含个人信息的样例增加测试。未经授权时，不尝试枚举学生、教学班或内部标识。

## REA 静态结构交叉检查

使用 REA 7.1.0 离线解析已下载的一方 JavaScript，仅分析结构，不运行页面脚本，不读取浏览器会话。静态证据显示：

1. 学期由教务公共模块 `cxmrxnxq.do` 查询，教学周由 `kbbpapp/api/schoolCalendar/getTermWeeks.do` 按学期查询；返回周序号、起止日期等信息。学期起点不能从自然周号猜出。
2. 个人课表先按学期查校区，课表组件按学期和校区读取排课；周模式追加周次。页面与课表回显已通过，未直接调用受登录保护的查询请求。
3. 班级课表先查该角色可用的课表类型，再按该类型给出的查询动作筛班级；从正常查询结果选中班级后，使用返回的内部标识、课表类型及学期／校区查明细，周模式追加周次。未拿到演示班 的筛选结果或其内部标识，不猜编号，也没有把这条流程标成端到端通过。
