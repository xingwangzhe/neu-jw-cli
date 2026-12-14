# 联网只读接口：验证表

## 学校线上匿名探测

2026-12-14 北京时间，直接访问校园网内的 `https://jwxt.neu.edu.cn`，TLS 正常校验，不带 Cookie，不跟随重定向。以下路径都返回 HTTP 302：

| 归类 | 路径（省略 `/jwapp/sys/`） |
| --- | --- |
| 导航 | `homeapp/api/home/menus.do`、`homeapp/api/home/myApps.do` |
| 学生门户 | `homeapp/api/home/student/courses.do`、`exams.do`、`scores.do` |
| 教学日程 | `homeapp/api/home/teachingSchedule/classWeek.do`、`list.do`、`detail.do` |
| 班级课表 | `kbapp/api/qxkbcx/getScheduleTypeList.do`、`getScheduleDetail.do` |

此探测确认学校端需要认证，不验证登录后的响应字段或访问权限。请求没带会话不等于没有排课。

## 前端证据

- 可读字段、角色、登录边界和导航都应由学校端返回。CLI 只转发明确的检索请求；不改配置、不登出、不选退课、不标记已读、不切换角色。
- 主页分包 `umi.c0e3fcc9.js`：`SMuA` 导出 `a` 默认 GET（查询参数），`b` POST 表单。课程／考试／成绩传 `termCode`；教学周传 `rq`；日、月事件传 `rq`、`lxdm`；菜单 POST 表单 `userType`；我的应用 POST 不传表单。主页按字符串业务码 `"0"` 判成功。
- 班级课表：`getScheduleTypeList.do` 返回可用类型。教务页面从当前可见类型取得 `queryAction`，在对应列表查班级，选中班级取得 `CODE`。班级明细须传 `CODE`、`KBLX`、`XNXQDM`、`XQDM`；按周时附 `ZC`。没有班级列表实网联调，不硬填类型或伪造班级标识。
- 写功能即使名称和查询很像，也不加入运行时白名单。已排除主页保存设置、角色切换、退出、公告已读、学业状态写入。独立报名、退选及申请模块不做写入。

## 交付与待核实

验收报告应分别说明：静态前端映射、匿名可达、离线测试、真实登录后数据。四者不能互相替代。接口未在校方登录态下实测时，不把 CLI 输出或样例当作该班真课表。

## 校园网代理对照

本机连 NEU。两个校园 DNS 均给出 210.30.206.227。测试时，Mihomo 控制器显示此域名匹配 GeoIP CN，实际链路为 DIRECT，未经过远端代理节点。另一组绑定 Wi-Fi 网卡并固定为校园 DNS 返回的地址，不经过本机 HTTP 代理：主页 JS 和班级查询 JS 分别为 546448 和 4683 字节，两条路径返回 200 且逐字节一致。未改动全局代理配置。
