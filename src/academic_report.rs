use super::{Format, class_list, live, plain};
use clap::{Args, ValueEnum};
use serde_json::{Map, Value, json};
use std::{error::Error, io::Write, path::PathBuf};

#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
enum Section {
    Profile,
    Summary,
    Groups,
    Courses,
    OutsideDirection,
    OutsidePlan,
    ExtraIndicators,
    Recognitions,
    Graduation,
    Trend,
}

const ALL: &[Section] = &[
    Section::Profile,
    Section::Summary,
    Section::Groups,
    Section::Courses,
    Section::OutsideDirection,
    Section::OutsidePlan,
    Section::ExtraIndicators,
    Section::Recognitions,
    Section::Graduation,
    Section::Trend,
];

#[derive(Clone, Copy, ValueEnum)]
enum Status {
    Passed,
    NotPassed,
    Incomplete,
    Selected,
    NotTaken,
    Unknown,
}

#[derive(Args)]
pub(super) struct Options {
    /// Report plan code listed for the signed-in account. Defaults to the first plan shown by NEU.
    #[arg(long, value_parser=class_list::code)]
    plan_code: Option<String>,
    /// List accessible report plans instead of reading a report.
    #[arg(long, conflicts_with_all=["plan_code","section","group","course","course_code","term","selection_term","planned_term","status","include_identity"])]
    list_plans: bool,
    /// Sections to include, comma-separated. Defaults to all sections.
    #[arg(long, value_enum, value_delimiter = ',')]
    section: Vec<Section>,
    /// Match a group by exact ID or part of its name; include descendant courses.
    #[arg(long, value_parser=class_list::nonempty)]
    group: Option<String>,
    /// Match part of a course name or course code in the course sections.
    #[arg(long, value_parser=class_list::nonempty)]
    course: Option<String>,
    /// Match one exact course code (case-insensitive).
    #[arg(long, value_parser=class_list::code)]
    course_code: Option<String>,
    /// Filter the credit trend and course grade term (YYYY-YYYY-N).
    #[arg(long, value_name = "YYYY-YYYY-N", value_parser=term_value)]
    term: Option<String>,
    /// Filter courses by their selection term (YYYY-YYYY-N), independently of grade term.
    #[arg(long, value_name = "YYYY-YYYY-N", value_parser=term_value)]
    selection_term: Option<String>,
    /// Filter courses by their planned term (YYYY-YYYY-N).
    #[arg(long, value_name = "YYYY-YYYY-N", value_parser=term_value)]
    planned_term: Option<String>,
    /// Filter by the school display status; incomplete includes the two unfinished states.
    #[arg(long, value_enum)]
    status: Option<Status>,
    /// Include name and student number in the profile. Omitted by default.
    #[arg(long)]
    include_identity: bool,
    /// Output format: detailed text or structured JSON.
    #[arg(long, value_enum, default_value = "text")]
    format: Format,
    /// Linux only: use a private mode-0600 file instead of the saved session.
    #[arg(long, value_hint=clap::ValueHint::FilePath)]
    session_file: Option<PathBuf>,
}

fn term_value(value: &str) -> Result<String, String> {
    live::checked_term(Some(value))
}

fn str_at<'a>(v: &'a Value, key: &str) -> Option<&'a str> {
    v.get(key)
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
}

fn required(v: &Value, key: &str) -> Result<String, Box<dyn Error>> {
    str_at(v, key)
        .map(str::to_owned)
        .ok_or_else(|| format!("NEU report is missing {key}").into())
}

fn select(v: &Value, fields: &[&str]) -> Value {
    Value::Object(
        fields
            .iter()
            .filter_map(|&key| v.get(key).map(|val| (key.to_owned(), val.clone())))
            .collect(),
    )
}

fn shown(v: &Value) -> String {
    match v {
        Value::String(s) => plain(s),
        Value::Null => "—".into(),
        Value::Bool(b) => if *b { "是" } else { "否" }.into(),
        x => plain(&x.to_string()),
    }
}

fn list(value: &Value) -> Result<&[Value], Box<dyn Error>> {
    match value {
        Value::Null => Ok(&[]),
        Value::Array(v) => Ok(v),
        _ => Err("Unexpected NEU report list; not an empty result".into()),
    }
}

fn course_matches(v: &Value, args: &Options) -> bool {
    if args.course_code.as_deref().is_some_and(|code| {
        !str_at(v, "KCH")
            .or_else(|| str_at(v, "courseId"))
            .is_some_and(|s| s.eq_ignore_ascii_case(code))
    }) {
        return false;
    }
    if let Some(q) = &args.course {
        let q = q.to_lowercase();
        if !["courseName", "courseId", "KCM", "KCH"]
            .iter()
            .any(|k| str_at(v, k).is_some_and(|s| s.to_lowercase().contains(&q)))
        {
            return false;
        }
    }
    if args.term.as_deref().is_some_and(|t| {
        str_at(v, "pointSchoolYearTermCode").or_else(|| str_at(v, "CJXNXQDM")) != Some(t)
    }) || args.selection_term.as_deref().is_some_and(|t| {
        str_at(v, "courseSelectionSchoolYearTermCode").or_else(|| str_at(v, "XKXNXQDM")) != Some(t)
    }) || args
        .planned_term
        .as_deref()
        .is_some_and(|t| str_at(v, "JHXNXQDM") != Some(t))
    {
        return false;
    }
    let state = str_at(v, "ZT").or_else(|| str_at(v, "status"));
    let passed = v.get("passed").and_then(Value::as_bool);
    match args.status {
        Some(Status::Passed) => state == Some("01") || state.is_none() && passed == Some(true),
        Some(Status::NotPassed) => state == Some("02") || state.is_none() && passed == Some(false),
        Some(Status::Incomplete) => matches!(state, Some("03" | "04")),
        Some(Status::Selected) => state == Some("03"),
        Some(Status::NotTaken) => state == Some("04"),
        Some(Status::Unknown) => {
            !matches!(state, Some("01" | "02" | "03" | "04")) && passed.is_none()
        }
        None => true,
    }
}

fn course_record(v: &Value) -> Value {
    let mut safe = v.as_object().cloned().unwrap_or_default();
    for k in [
        "studentId",
        "studentName",
        "XH",
        "XM",
        "XSBH",
        "point",
        "XSZCJ",
        "DJCJ",
        "DJCJ_DISPLAY",
    ] {
        safe.remove(k);
    }
    // Use the displayed grade, not its underlying raw value.
    if str_at(v, "scoreView").is_none() {
        safe.remove("gradePoint");
    }
    Value::Object(safe)
}

fn node_courses(node: &Value) -> Result<Vec<Value>, Box<dyn Error>> {
    let visible = list(&node["data"])?;
    let metadata = list(&node["checkCourseVOS"])?;
    if visible.iter().chain(metadata).any(|v| !v.is_object()) {
        return Err("Invalid NEU course record".into());
    }
    if visible.is_empty() {
        return Ok(metadata.iter().map(course_record).collect());
    }
    // Take every row the page actually displays. Enrich from the parallel
    // API list only when codes and term markers match in order.
    let equivalent = visible.len() == metadata.len()
        && visible.iter().zip(metadata).all(|(row, m)| {
            str_at(row, "KCH").is_some_and(|code| str_at(m, "courseId") == Some(code))
                && str_at(row, "CJXNXQDM") == str_at(m, "pointSchoolYearTermCode")
                && str_at(row, "XKXNXQDM") == str_at(m, "courseSelectionSchoolYearTermCode")
                && row.get("CJ") == m.get("scoreView")
        });
    Ok(visible
        .iter()
        .enumerate()
        .map(|(i, row)| {
            let mut item = if equivalent {
                metadata[i].as_object().cloned().unwrap_or_default()
            } else {
                Map::new()
            };
            item.extend(row.as_object().expect("checked course row").clone());
            course_record(&Value::Object(item))
        })
        .collect())
}

#[derive(Default)]
struct Curriculum {
    groups: Vec<Value>,
    courses: Vec<Value>,
}

fn visit(
    nodes: &[Value],
    args: &Options,
    ancestry: &mut Vec<Value>,
    inherited: bool,
    collected: &mut Vec<Value>,
    depth: usize,
) -> Result<Vec<Value>, Box<dyn Error>> {
    if depth > 64 {
        return Err("NEU report group tree is too deep".into());
    }
    let mut result = Vec::new();
    for node in nodes {
        let name = required(node, "name")?;
        let selected = inherited
            || args.group.as_deref().is_none_or(|q| {
                name.contains(q)
                    || str_at(node, "id") == Some(q)
                    || str_at(node, "courseGroupId") == Some(q)
            });
        ancestry.push(select(node, &["id", "name", "courseGroupId"]));
        let courses = node_courses(node)?;
        let mut count = 0;
        if selected {
            for row in &courses {
                if course_matches(row, args) {
                    collected.push(json!({"group_path":ancestry,"course":row}));
                    count += 1;
                }
            }
        }
        let children = visit(
            list(&node["children"])?,
            args,
            ancestry,
            selected,
            collected,
            depth + 1,
        )?;
        ancestry.pop();
        if selected || !children.is_empty() {
            let mut group = select(
                node,
                &[
                    "id",
                    "name",
                    "courseCategoryName",
                    "courseCategory",
                    "courseGroupId",
                    "passRequired",
                    "passed",
                    "creditsRequired",
                    "creditsTaken",
                    "creditsEarned",
                    "creditsSelection",
                    "groupCountRequired",
                    "courseCountRequired",
                    "creditsCourseGroupJudgement",
                    "groupCountTaken",
                    "courseCountTaken",
                    "courseGroupSort",
                ],
            );
            group["direct_course_count"] = json!(courses.len());
            group["matching_direct_course_count"] = json!(count);
            group["children"] = json!(children);
            result.push(group);
        }
    }
    Ok(result)
}

fn curriculum(root: &Value, args: &Options) -> Result<Curriculum, Box<dyn Error>> {
    let mut c = Curriculum::default();
    c.groups = visit(
        list(&root["children"])?,
        args,
        &mut Vec::new(),
        false,
        &mut c.courses,
        0,
    )?;
    if args.group.is_none() {
        let mut direct = node_courses(root)?
            .into_iter()
            .filter(|row| course_matches(row, args))
            .map(|row| json!({"group_path":[],"course":row}))
            .collect::<Vec<_>>();
        direct.append(&mut c.courses);
        c.courses = direct;
    }
    Ok(c)
}

fn auxiliary(v: &Value, args: &Options) -> Option<Value> {
    match v {
        Value::Null => Some(json!([])),
        Value::Array(a) => Some(Value::Array(
            a.iter().filter_map(|i| auxiliary(i, args)).collect(),
        )),
        Value::Object(obj)
            if ["courseName", "courseId", "KCM", "KCH"]
                .iter()
                .any(|key| obj.contains_key(*key)) =>
        {
            course_matches(v, args).then(|| course_record(v))
        }
        Value::Object(obj) => Some(Value::Object(
            obj.iter()
                .filter(|(k, _)| {
                    !matches!(
                        k.as_str(),
                        "studentId" | "studentName" | "XH" | "XM" | "XSBH"
                    )
                })
                .filter_map(|(k, v)| auxiliary(v, args).map(|v| (k.clone(), v)))
                .collect(),
        )),
        v => Some(v.clone()),
    }
}

fn envelope(mut v: Value, key: &str) -> Result<Value, Box<dyn Error>> {
    v.get_mut("datas")
        .and_then(|d| d.get_mut(key))
        .map(Value::take)
        .filter(|v| !v.is_null())
        .ok_or_else(|| format!("NEU did not return {key}").into())
}

fn table(v: Value) -> Result<Vec<Value>, Box<dyn Error>> {
    let rows = list(v.get("rows").ok_or("Missing rows in NEU report table")?)?;
    let total = v["totalSize"]
        .as_u64()
        .ok_or("Missing totalSize in NEU report table")?;
    if total != rows.len() as u64 || rows.iter().any(|r| !r.is_object()) {
        return Err("NEU report table is incomplete or has invalid rows".into());
    }
    Ok(rows.to_vec())
}

fn released(v: &Value) -> bool {
    matches!(v, Value::Bool(true))
        || v.as_u64() == Some(1)
        || matches!(v.as_str(), Some("1" | "是" | "已发布"))
}

fn graduation(rows: &[Value], year: &str) -> Value {
    let conclusions = rows
        .iter()
        .map(|r| {
            let grad = released(&r["BYJLSFFB"]);
            let degree = released(&r["XWJLSFFB"]);
            json!({
                "graduation_published":grad,"degree_published":degree,
                "department_graduation":r["BYJLYX_DISPLAY"],
                "department_degree":r["XWJLYX_DISPLAY"],
                "final_graduation":r["BYJLZS_DISPLAY"],
                "final_degree":r["XWJLZS_DISPLAY"],
                "graduation_certificate":r["BYZSH"],
                "degree_certificate":r["XWZSH"],
            })
        })
        .collect::<Vec<_>>();
    json!({"graduation_year":year,"conclusions":conclusions})
}

pub(super) fn run(args: Options, mut out: impl Write) -> Result<(), Box<dyn Error>> {
    use live::AcademicAction as Api;
    let read = |action: Api, params| {
        envelope(
            live::academic_report(action, params, args.session_file.as_deref())?,
            action.key(),
        )
    };
    let profile = read(Api::Profile, vec![])?;
    let plans = list(
        profile
            .get("faArr")
            .ok_or("NEU response has no report plans")?,
    )?;
    let normalized_plan = |p: &Value| {
        select(
            p,
            &[
                "value",
                "label",
                "PYFADM",
                "PYFAMC",
                "XDLXDM",
                "XDLXDM_DISPLAY",
                "FAZTDM",
            ],
        )
    };
    if args.list_plans {
        let p = plans.iter().map(normalized_plan).collect::<Vec<_>>();
        return emit(&json!({"plans":p}), args.format, &mut out);
    }
    let plan = match args.plan_code.as_deref() {
        Some(id) => plans.iter().find(|p| str_at(p, "value") == Some(id)),
        None => plans.first(),
    }
    .ok_or("No matching report plan for the signed-in account; use --list-plans")?;
    let plan_code = class_list::code(&required(plan, "value")?)?;
    let study_type = class_list::code(&required(plan, "XDLXDM")?)?;
    let requested = if args.section.is_empty() {
        ALL
    } else {
        &args.section
    };
    let has = |s| requested.contains(&s);
    let mut report = json!({"source":"neu-personal-academic-report","plan":normalized_plan(plan)});
    let mut sections = Map::new();
    if has(Section::Profile) {
        let mut profile_fields = vec![
            "XZNJ",
            "XZNJ_DISPLAY",
            "YXDM",
            "YXDM_DISPLAY",
            "ZYDM",
            "ZYDM_DISPLAY",
            "BJDM",
            "BJDM_DISPLAY",
            "YJBYRQ",
        ];
        if args.include_identity {
            profile_fields.extend(["XM", "XH"]);
        }
        sections.insert("profile".into(), select(&profile["jbxx"], &profile_fields));
    }
    if requested
        .iter()
        .any(|s| !matches!(s, Section::Profile | Section::Trend | Section::Graduation))
    {
        let data = read(
            Api::Performance,
            vec![
                ("fromPage", "grxyjcbg".into()),
                ("PYFADM", plan_code.clone()),
                ("SCLX", "04".into()),
                ("XDLX", study_type.clone()),
            ],
        )?;
        report["calculated_time"] = data["calculatedTime"].clone();
        let root = &data["fanbx"];
        if (has(Section::Summary) || has(Section::Groups) || has(Section::Courses))
            && !root.is_object()
        {
            return Err("NEU has not returned a calculated plan report".into());
        }
        if str_at(root, "educationalProgramCode").is_some_and(|id| id != plan_code) {
            return Err("NEU returned a report for a different plan".into());
        }
        if has(Section::Summary) {
            sections.insert(
                "summary".into(),
                select(
                    root,
                    &[
                        "creditsRequired",
                        "creditsTaken",
                        "creditsEarned",
                        "creditsSelection",
                        "creditsOutOfProgram",
                        "passed",
                    ],
                ),
            );
        }
        if has(Section::Groups) || has(Section::Courses) {
            let c = curriculum(root, &args)?;
            if has(Section::Groups) {
                sections.insert("groups".into(), json!(c.groups));
            }
            if has(Section::Courses) {
                sections.insert("courses".into(), json!(c.courses));
            }
        }
        for (section, label, preferred, fallback) in [
            (
                Section::OutsideDirection,
                "outside_direction",
                "fanwNfxkcjMap",
                "fanwNfxkcj",
            ),
            (Section::OutsidePlan, "outside_plan", "fawbxMap", "fawbx"),
        ] {
            if has(section) {
                let value = data
                    .get(preferred)
                    .filter(|v| !v.is_null())
                    .unwrap_or(&data[fallback]);
                sections.insert(
                    label.into(),
                    auxiliary(value, &args).unwrap_or_else(|| json!([])),
                );
            }
        }
        if has(Section::ExtraIndicators) {
            sections.insert(
                "extra_indicators".into(),
                auxiliary(&data["fjzbbx"], &args).unwrap_or_else(|| json!([])),
            );
        }
        if has(Section::Recognitions) {
            sections.insert(
                "recognitions".into(),
                auxiliary(&data["xsKcrdMap"], &args).unwrap_or_else(|| json!({})),
            );
        }
    }
    if has(Section::Trend) {
        let rows = table(read(Api::Trend, vec![("PYFADM", plan_code.clone())])?)?;
        let rows = rows
            .into_iter()
            .filter(|v| {
                args.term
                    .as_deref()
                    .is_none_or(|t| str_at(v, "XNXQDM") == Some(t))
            })
            .map(|v| {
                select(
                    &v,
                    &[
                        "XNXQDM",
                        "XNXQDM_DISPLAY",
                        "YXXF",
                        "YHXF",
                        "BJGXF",
                        "ZYJF",
                        "WLCJXF",
                        "XQGPA",
                        "LJGPA",
                    ],
                )
            })
            .collect::<Vec<_>>();
        sections.insert("trend".into(), json!(rows));
    }
    if has(Section::Graduation) {
        let config = read(Api::GraduationYear, vec![("XDLXDM", study_type.clone())])?;
        let year = class_list::code(&required(&config, "graduationYear")?)?;
        let rows = table(read(
            Api::Graduation,
            vec![
                ("PYFADM", plan_code),
                ("BYNF", year.clone()),
                ("XDLXDM", study_type),
            ],
        )?)?;
        sections.insert("graduation".into(), graduation(&rows, &year));
    }
    report["sections"] = Value::Object(sections);
    emit(&report, args.format, &mut out)
}

fn group_lines(v: &[Value], depth: usize, out: &mut impl Write) -> std::io::Result<()> {
    for group in v {
        writeln!(
            out,
            "{}{}｜要求 {}｜已修 {}｜匹配课程 {}",
            "  ".repeat(depth),
            shown(&group["name"]),
            shown(&group["creditsRequired"]),
            shown(&group["creditsTaken"]),
            shown(&group["matching_direct_course_count"])
        )?;
        if let Some(children) = group["children"].as_array() {
            group_lines(children, depth + 1, out)?;
        }
    }
    Ok(())
}

fn grade_rows(v: &Value, out: &mut impl Write) -> std::io::Result<()> {
    if let Some(items) = v.as_array() {
        for row in items {
            grade_rows(row, out)?;
        }
    } else if let Some(obj) = v.as_object() {
        if obj.contains_key("courseName")
            || obj.contains_key("courseId")
            || obj.contains_key("KCM")
            || obj.contains_key("KCH")
        {
            let get = |a, b| {
                shown(
                    obj.get(a)
                        .filter(|v| !v.is_null())
                        .or_else(|| obj.get(b))
                        .unwrap_or(&Value::Null),
                )
            };
            writeln!(
                out,
                "{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
                get("courseName", "KCM"),
                get("courseId", "KCH"),
                get("CJ", "scoreView"),
                get("credit", "XF"),
                get("SFJG_DISPLAY", "passed"),
                get("XKXNXQDM_DISPLAY", "courseSelectionSchoolYearTermCode"),
                get("CJXNXQDM_DISPLAY", "pointSchoolYearTermCode"),
                get("KCXZDM_DISPLAY", "courseNature"),
                get("KKDWDM_DISPLAY", "courseDept"),
                get("KSLXDM_DISPLAY", "examType"),
                get("CXCKDM_DISPLAY", "retakeType"),
                get("ZT_DISPLAY", "status")
            )?;
            let details = [
                ("计划学期", "JHXNXQDM_DISPLAY"),
                ("课程类别", "KCLBDM_DISPLAY"),
                ("通识选修类别", "XGXKLBDM_DISPLAY"),
                ("获取方式", "HQFS_DISPLAY"),
                ("替代课程", "TDKCM"),
                ("替代课号", "TDKCH"),
                ("替代学分", "TDKCXF"),
            ]
            .into_iter()
            .filter_map(|(label, key)| {
                v.get(key)
                    .filter(|x| !x.is_null() && x.as_str() != Some(""))
                    .map(|x| format!("{label}：{}", shown(x)))
            })
            .collect::<Vec<_>>();
            if !details.is_empty() {
                writeln!(out, "  {}", details.join("｜"))?;
            }
        } else {
            for child in obj.values() {
                grade_rows(child, out)?;
            }
        }
    }
    Ok(())
}

fn emit(report: &Value, format: Format, out: &mut impl Write) -> Result<(), Box<dyn Error>> {
    if matches!(format, Format::Json) {
        serde_json::to_writer_pretty(&mut *out, report)?;
        writeln!(out)?;
        return Ok(());
    }
    if let Some(plans) = report["plans"].as_array() {
        writeln!(out, "方案代码\t培养方案\t修读类型")?;
        for p in plans {
            writeln!(
                out,
                "{}\t{}\t{}",
                shown(&p["value"]),
                shown(&p["label"]),
                shown(&p["XDLXDM_DISPLAY"])
            )?;
        }
        return Ok(());
    }
    writeln!(
        out,
        "个人学业监测报告｜{}｜{}",
        shown(&report["plan"]["label"]),
        shown(&report["plan"]["value"])
    )?;
    if !report["calculated_time"].is_null() {
        writeln!(
            out,
            "教务最新计算时间：{}",
            shown(&report["calculated_time"])
        )?;
    }
    let s = &report["sections"];
    if let Some(p) = s.get("profile") {
        writeln!(out, "\n基本信息")?;
        for (key, label) in [
            ("XM", "姓名"),
            ("XH", "学号"),
            ("XZNJ_DISPLAY", "年级"),
            ("YXDM_DISPLAY", "学院"),
            ("ZYDM_DISPLAY", "专业"),
            ("BJDM_DISPLAY", "班级"),
            ("YJBYRQ", "预计毕业日期"),
        ] {
            if p.get(key).is_some() {
                writeln!(out, "{label}：{}", shown(&p[key]))?;
            }
        }
    }
    if let Some(x) = s.get("summary") {
        writeln!(
            out,
            "\n方案内表现｜要求 {}｜已修 {}｜已获 {}｜已选 {}｜通过 {}",
            shown(&x["creditsRequired"]),
            shown(&x["creditsTaken"]),
            shown(&x["creditsEarned"]),
            shown(&x["creditsSelection"]),
            shown(&x["passed"])
        )?;
    }
    if let Some(groups) = s["groups"].as_array() {
        writeln!(out, "\n课组")?;
        group_lines(groups, 0, out)?;
    }
    const HEADER: &str =
        "课程\t课号\t成绩\t学分\t通过\t选课学期\t成绩学期\t性质\t开课单位\t考核\t重修重考\t状态";
    if let Some(courses) = s["courses"].as_array() {
        writeln!(out, "\n方案内课程（{} 条）", courses.len())?;
        let mut prev = String::new();
        for row in courses {
            let path = row["group_path"]
                .as_array()
                .map(|p| {
                    p.iter()
                        .map(|n| shown(&n["name"]))
                        .collect::<Vec<_>>()
                        .join(" / ")
                })
                .unwrap_or_default();
            if path != prev || prev.is_empty() {
                writeln!(
                    out,
                    "\n{}\n{HEADER}",
                    if path.is_empty() { "未分组" } else { &path }
                )?;
                prev = path;
            }
            grade_rows(&row["course"], out)?;
        }
    }
    for (key, label) in [
        ("outside_direction", "方案内方向外课程成绩"),
        ("outside_plan", "方案外课程成绩"),
    ] {
        if let Some(data) = s.get(key) {
            writeln!(out, "\n{label}")?;
            if data.as_array().is_some_and(Vec::is_empty)
                || data.as_object().is_some_and(Map::is_empty)
            {
                writeln!(out, "暂无数据")?;
            } else {
                writeln!(out, "{HEADER}")?;
                grade_rows(data, out)?;
            }
        }
    }
    if let Some(x) = s.get("extra_indicators") {
        writeln!(out, "\n附加指标\n{}", shown(x))?;
    }
    if let Some(x) = s.get("recognitions") {
        writeln!(out, "\n课程认定\n{}", shown(x))?;
    }
    if let Some(x) = s.get("graduation") {
        writeln!(out, "\n毕业结论｜毕业年份 {}", shown(&x["graduation_year"]))?;
        for row in x["conclusions"].as_array().into_iter().flatten() {
            writeln!(
                out,
                "学院毕业结论：{}｜学院学位结论：{}",
                shown(&row["department_graduation"]),
                shown(&row["department_degree"])
            )?;
            writeln!(
                out,
                "终审毕业结论：{}｜终审学位结论：{}",
                shown(&row["final_graduation"]),
                shown(&row["final_degree"])
            )?;
            writeln!(
                out,
                "毕业证书号：{}｜学位证书号：{}",
                shown(&row["graduation_certificate"]),
                shown(&row["degree_certificate"])
            )?;
        }
    }
    if let Some(rows) = s["trend"].as_array() {
        writeln!(
            out,
            "\n学期学分趋势（{} 条）\n学期\t已选学分\t已获学分\t不及格学分\t未录成绩学分\t专业积分\t学期 GPA\t累计 GPA",
            rows.len()
        )?;
        for row in rows {
            writeln!(
                out,
                "{}",
                [
                    "XNXQDM_DISPLAY",
                    "YXXF",
                    "YHXF",
                    "BJGXF",
                    "WLCJXF",
                    "ZYJF",
                    "XQGPA",
                    "LJGPA"
                ]
                .map(|k| shown(&row[k]))
                .join("\t")
            )?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args() -> Options {
        Options {
            plan_code: None,
            list_plans: false,
            section: vec![],
            group: None,
            course: None,
            course_code: None,
            term: None,
            selection_term: None,
            planned_term: None,
            status: None,
            include_identity: false,
            format: Format::Json,
            session_file: None,
        }
    }

    #[test]
    fn keeps_every_visible_course_attempt_and_matches_visible_status() {
        let root = json!({"children":[{"name":"Parent","id":"P","children":[{"name":"Child","id":"G",
            "data":[
                {"KCH":"DEMO1","KCM":"Example","CJ":"85","XSZCJ":"HIDDEN","XH":"TEST-PRIVATE","ZT":"01","CJXNXQDM":"2099-2100-2","XKXNXQDM":"2099-2100-1","TDKCM":"Replacement"},
                {"KCH":"DEMO1","KCM":"Example","CJ":null,"ZT":"03","XKXNXQDM":"2099-2100-2"}
            ],
            "checkCourseVOS":[
                {"courseId":"DEMO1","scoreView":"85","point":"HIDDEN","studentId":"TEST-PRIVATE","courseSelectionSchoolYearTermCode":"2099-2100-1","pointSchoolYearTermCode":"2099-2100-2","gradePoint":"3.5","passed":true},
                {"courseId":"DEMO1","scoreView":null,"courseSelectionSchoolYearTermCode":"2099-2100-2","passed":false}
            ]
        }]}]});
        let mut opts = args();
        let all = curriculum(&root, &opts).unwrap();
        assert_eq!(all.courses.len(), 2);
        assert_eq!(all.courses[0]["course"]["TDKCM"], "Replacement");
        assert_eq!(all.courses[0]["course"]["gradePoint"], "3.5");
        assert!(!json!(all.courses).to_string().contains("PRIVATE"));
        assert!(!json!(all.courses).to_string().contains("HIDDEN"));
        opts.group = Some("G".into());
        opts.course_code = Some("demo1".into());
        opts.term = Some("2099-2100-2".into());
        let filtered = curriculum(&root, &opts).unwrap();
        assert_eq!(filtered.courses.len(), 1);
        assert_eq!(filtered.courses[0]["group_path"][0]["id"], "P");
        assert_eq!(
            filtered.groups[0]["children"][0]["matching_direct_course_count"],
            1
        );
        opts.term = None;
        opts.status = Some(Status::Incomplete);
        assert_eq!(curriculum(&root, &opts).unwrap().courses.len(), 1);
        opts.status = Some(Status::NotPassed);
        assert!(curriculum(&root, &opts).unwrap().courses.is_empty());
    }

    #[test]
    fn does_not_apply_course_metadata_to_a_different_visible_row() {
        let node = json!({"data":[{"KCH":"REAL","KCM":"Visible","CJ":"88"}],
            "checkCourseVOS":[{"courseId":"OTHER","scoreView":"88","gradePoint":"3.7"}]});
        let rows = node_courses(&node).unwrap();
        assert_eq!(rows[0]["KCH"], "REAL");
        assert!(rows[0].get("gradePoint").is_none());
    }

    #[test]
    fn distinguishes_empty_report_tables_and_hidden_fields() {
        assert!(table(json!({"totalSize":0,"rows":[]})).unwrap().is_empty());
        assert!(table(json!({"totalSize":1,"rows":[]})).is_err());
        assert_eq!(
            course_record(
                &json!({"courseName":"X","point":"hidden","scoreView":null,"gradePoint":"hidden"})
            ),
            json!({"courseName":"X","scoreView":null})
        );
    }
}
