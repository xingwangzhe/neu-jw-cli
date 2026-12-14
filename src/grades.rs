use super::{Format, class_list, live, plain};
use clap::{Args, ValueEnum};
use serde_json::{Map, Value, json};
use std::{cmp::Ordering, collections::BTreeSet, error::Error, io::Write, path::PathBuf};

type Result<T> = std::result::Result<T, Box<dyn Error>>;
type Form = Vec<(&'static str, String)>;

#[derive(Clone, Copy, ValueEnum)]
enum Sort {
    Term,
    Name,
    Code,
    Credits,
    GradePoint,
}
#[derive(Clone, Copy, ValueEnum)]
enum YesNo {
    Yes,
    No,
}

#[derive(Args)]
pub(super) struct Options {
    /// Grade-acquisition term (YYYY-YYYY-N); comma-separated. Defaults to NEU's current term.
    #[arg(long, value_delimiter=',',value_parser=term,conflicts_with_all=["all_terms","recognized","list_terms","summary_only"])]
    term: Vec<String>,
    /// Read grades from all available terms instead of the current term.
    #[arg(long, conflicts_with_all=["recognized","list_terms","summary_only"])]
    all_terms: bool,
    /// List accessible grade terms and mark the current term.
    #[arg(long, conflicts_with_all=["recognized","summary_only","details","name_contains","code_contains","course_code","credits","category","nature","exam_type","general_elective_type","retake","recognition_method","replacement_name","replacement_code","recognized_course","passed","valid","sort","page","page_size","all_rows","indicators"])]
    list_terms: bool,
    /// Print the school-reported overall GPA and major rank only.
    #[arg(long, conflicts_with_all=["recognized","details","name_contains","code_contains","course_code","credits","category","nature","exam_type","general_elective_type","retake","recognition_method","replacement_name","replacement_code","recognized_course","passed","valid","sort","page","page_size","all_rows","indicators"])]
    summary_only: bool,
    /// Query My Recognized Grades instead of My Grades (no term or detail drawer).
    #[arg(long, conflicts_with_all=["details","indicators","passed","valid","exam_type","general_elective_type","replacement_name","replacement_code","recognized_course"])]
    recognized: bool,
    /// Include the grade-page indicators for the selected terms, when provided.
    #[arg(long)]
    indicators: bool,
    /// Match part of a course name.
    #[arg(long,value_parser=class_list::nonempty)]
    name_contains: Option<String>,
    /// Match part of a course code, case-insensitive, as on the portal.
    #[arg(long,value_parser=class_list::nonempty)]
    code_contains: Option<String>,
    /// Match one exact course code, case-insensitive.
    #[arg(long,value_parser=class_list::code)]
    course_code: Option<String>,
    /// Match credits: N, N-M, N- for a minimum, or -M for a maximum.
    #[arg(long,allow_hyphen_values=true,value_parser=credit_range)]
    credits: Option<(Option<f64>, Option<f64>)>,
    /// Match a course category by its code or display label.
    #[arg(long,value_parser=class_list::nonempty)]
    category: Option<String>,
    /// Match a course nature by its code or display label.
    #[arg(long,value_parser=class_list::nonempty)]
    nature: Option<String>,
    /// Match an exam type by its code or display label.
    #[arg(long,value_parser=class_list::nonempty)]
    exam_type: Option<String>,
    /// Match the general-education elective category by code or label.
    #[arg(long,value_parser=class_list::nonempty)]
    general_elective_type: Option<String>,
    /// Match the retake status by its code or display label.
    #[arg(long,value_parser=class_list::nonempty)]
    retake: Option<String>,
    /// Match the recognition method by its code or display label.
    #[arg(long,value_parser=class_list::nonempty)]
    recognition_method: Option<String>,
    /// Match part of the replacement course name.
    #[arg(long,value_parser=class_list::nonempty)]
    replacement_name: Option<String>,
    /// Match part of the replacement course code.
    #[arg(long,value_parser=class_list::nonempty)]
    replacement_code: Option<String>,
    /// Match part of the recognized source course.
    #[arg(long,value_parser=class_list::nonempty)]
    recognized_course: Option<String>,
    /// Filter using the school's pass flag, not an inferred score cutoff.
    #[arg(long, value_enum)]
    passed: Option<YesNo>,
    /// Filter using the school's record validity flag.
    #[arg(long, value_enum)]
    valid: Option<YesNo>,
    /// Sort the filtered records. By default preserve the school's order.
    #[arg(long, value_enum)]
    sort: Option<Sort>,
    /// Reverse the chosen sort order.
    #[arg(long, requires = "sort")]
    descending: bool,
    /// Output page, after filtering and sorting; starts at 1.
    #[arg(long,default_value_t=1,value_parser=clap::value_parser!(u32).range(1..))]
    page: u32,
    /// Output records per page (1-100).
    #[arg(long,default_value_t=20,value_parser=clap::value_parser!(u32).range(1..=100))]
    page_size: u32,
    /// Return all matching rows instead of limiting the output to one page.
    #[arg(long,conflicts_with_all=["page","page_size"])]
    all_rows: bool,
    /// Load visible per-course detail drawers and component scores for the returned rows (max 30).
    #[arg(long)]
    details: bool,
    /// Output format: text or structured JSON.
    #[arg(long, value_enum, default_value = "text")]
    format: Format,
    /// Linux only: use a private mode-0600 file instead of the saved session.
    #[arg(long,value_hint=clap::ValueHint::FilePath)]
    session_file: Option<PathBuf>,
}

fn term(s: &str) -> std::result::Result<String, String> {
    live::checked_term(Some(s))
}

fn credit_range(s: &str) -> std::result::Result<(Option<f64>, Option<f64>), &'static str> {
    let (a, b) = s.split_once('-').unwrap_or((s, s));
    let value = |s: &str| {
        if s.is_empty() {
            Ok(None)
        } else {
            s.parse::<f64>()
                .ok()
                .filter(|x| x.is_finite() && *x >= 0.0)
                .map(Some)
                .ok_or("Expected nonnegative credits")
        }
    };
    let (a, b) = (value(a)?, value(b)?);
    if a.zip(b).is_some_and(|(a, b)| a > b) || (a.is_none() && b.is_none()) {
        Err("Invalid credit range")
    } else {
        Ok((a, b))
    }
}

fn string<'a>(v: &'a Value, k: &str) -> Option<&'a str> {
    v.get(k)
        .and_then(Value::as_str)
        .filter(|x| !x.trim().is_empty())
}
fn text(v: &Value) -> String {
    match v {
        Value::Null => "—".into(),
        Value::String(s) => plain(s),
        x => plain(&x.to_string()),
    }
}
fn number(v: &Value) -> Option<f64> {
    v.as_f64()
        .or_else(|| v.as_str()?.parse::<f64>().ok())
        .filter(|x| x.is_finite())
}
fn flag(v: &Value) -> Option<bool> {
    match v {
        Value::Bool(b) => Some(*b),
        Value::Number(n) if n.as_u64() == Some(1) => Some(true),
        Value::Number(n) if n.as_u64() == Some(0) => Some(false),
        Value::String(s) if matches!(s.as_str(), "1" | "是" | "true") => Some(true),
        Value::String(s) if matches!(s.as_str(), "0" | "否" | "false") => Some(false),
        _ => None,
    }
}

fn all_pages(mut fetch: impl FnMut(u32) -> Result<Value>, unique: bool) -> Result<Vec<Value>> {
    let mut result = Vec::new();
    let mut seen = BTreeSet::new();
    let mut expected = None;
    for page in 1..=100 {
        let data = fetch(page)?;
        let count = data["totalSize"]
            .as_u64()
            .and_then(|n| usize::try_from(n).ok())
            .ok_or("NEU grade table omitted totalSize")?;
        let rows = data["rows"]
            .as_array()
            .ok_or("NEU grade table omitted rows")?;
        if count > 10_000
            || *expected.get_or_insert(count) != count
            || result.len() + rows.len() > count
            || rows.iter().any(|r| !r.is_object())
        {
            return Err("NEU grade table totals or rows changed while paginating".into());
        }
        if count > result.len() && rows.is_empty() {
            return Err("NEU grade pagination returned an incomplete list".into());
        }
        if unique {
            for row in rows {
                let id = string(row, "WID").ok_or("Missing grade record identifier")?;
                if !seen.insert(id.to_owned()) {
                    return Err("NEU repeated a grade record across pages".into());
                }
            }
        }
        result.extend(rows.iter().cloned());
        if result.len() == count {
            return Ok(result);
        }
    }
    Err("NEU grade pagination exceeded the page limit".into())
}

fn normalize(v: &Value, recognized: bool) -> Value {
    let mut row = Map::new();
    for (label, key, recognized_key) in [
        ("term", "XNXQDM", ""),
        ("term_name", "XNXQDM_DISPLAY", ""),
        ("course_code", "KCH", "KCH"),
        ("course_name", "KCM", "KCM"),
        ("credits", "XF", "XF"),
        ("score", "XSZCJ", "ZCJ"),
        ("grade_point", "JD", ""),
        ("retake_code", "CXCKDM", "CXCK"),
        ("retake", "CXCKDM_DISPLAY", "CXCK_DISPLAY"),
        ("category_code", "KCLBDM", "KCLB"),
        ("category", "KCLBDM_DISPLAY", "KCLB_DISPLAY"),
        ("nature_code", "KCXZDM", "KCXZ"),
        ("nature", "KCXZDM_DISPLAY", "KCXZ_DISPLAY"),
        ("exam_type_code", "KSLXDM", ""),
        ("exam_type", "KSLXDM_DISPLAY", ""),
        ("general_elective_type_code", "XGXKLBDM", ""),
        ("general_elective_type", "XGXKLBDM_DISPLAY", ""),
        ("recognition_method_code", "CJRDFSDM", "CJRDFS"),
        ("recognition_method", "CJRDFSDM_DISPLAY", "CJRDFS_DISPLAY"),
        ("replacement_course_name", "TDKCM", ""),
        ("replacement_course_code", "TDKCH", ""),
        ("recognized_course", "CJRDKC", ""),
        ("unavailable_reason", "WKFMS", ""),
        ("review_status", "FCZ", ""),
        ("review_result", "FCJG", ""),
    ] {
        let key = if recognized { recognized_key } else { key };
        if let Some(val) = v
            .get(key)
            .filter(|x| !x.is_null() && x.as_str() != Some(""))
        {
            row.insert(label.into(), val.clone());
        }
    }
    if !recognized {
        row.insert("passed".into(), json!(flag(&v["SFJG"])));
        row.insert("valid".into(), json!(flag(&v["SFYX"])));
        row.insert("detail_availability".into(), json!(detail_state(v)));
    }
    Value::Object(row)
}

fn detail_state(row: &Value) -> &'static str {
    if flag(&row["WPJ"]) == Some(true) {
        "evaluation-required"
    } else if flag(&row["KCKXQ"]) == Some(true) {
        "available"
    } else {
        "not-available"
    }
}

fn matches(v: &Value, a: &Options) -> bool {
    for (query, field, exact) in [
        (&a.name_contains, "course_name", false),
        (&a.code_contains, "course_code", false),
        (&a.course_code, "course_code", true),
        (&a.replacement_name, "replacement_course_name", false),
        (&a.replacement_code, "replacement_course_code", false),
        (&a.recognized_course, "recognized_course", false),
    ] {
        if let Some(q) = query {
            if !string(v, field).is_some_and(|val| {
                if exact {
                    val.eq_ignore_ascii_case(q)
                } else {
                    val.to_lowercase().contains(&q.to_lowercase())
                }
            }) {
                return false;
            }
        }
    }
    for (query, f) in [
        (&a.category, "category"),
        (&a.nature, "nature"),
        (&a.exam_type, "exam_type"),
        (&a.general_elective_type, "general_elective_type"),
        (&a.retake, "retake"),
        (&a.recognition_method, "recognition_method"),
    ] {
        if query
            .as_deref()
            .is_some_and(|q| string(v, f) != Some(q) && string(v, &format!("{f}_code")) != Some(q))
        {
            return false;
        }
    }
    for (query, key) in [(a.passed, "passed"), (a.valid, "valid")] {
        if query.is_some_and(|q| v[key].as_bool() != Some(matches!(q, YesNo::Yes))) {
            return false;
        }
    }
    a.credits.is_none_or(|(lo, hi)| {
        number(&v["credits"])
            .is_some_and(|n| lo.is_none_or(|m| n >= m) && hi.is_none_or(|m| n <= m))
    })
}

fn read_only(value: &Value) -> Value {
    match value {
        Value::Array(rows) => Value::Array(rows.iter().map(read_only).collect()),
        Value::Object(fields) => Value::Object(
            fields
                .iter()
                .filter(|(k, _)| {
                    !matches!(
                        k.as_str(),
                        "XH" | "XM" | "XSBH" | "studentId" | "studentName" | "WID" | "FCWID"
                    )
                })
                .map(|(k, v)| (k.clone(), read_only(v)))
                .collect(),
        ),
        _ => value.clone(),
    }
}

fn grade_detail(row: &Value, fetch: impl FnOnce(&str) -> Result<Value>) -> Result<Value> {
    if detail_state(row) != "available" {
        return Ok(Value::Null);
    }
    let id = string(row, "WID").ok_or("Missing grade detail record identifier")?;
    if !(1..=64).contains(&id.len())
        || !id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    {
        return Err("Invalid grade detail record identifier".into());
    }
    let detail = fetch(id)?;
    let attrs = &detail["otherAttributes"];
    for k in ["WID", "KCH", "XNXQDM"] {
        if string(attrs, k).is_some_and(|v| string(row, k) != Some(v)) {
            return Err("NEU returned a detail drawer for a different grade".into());
        }
    }
    if !detail.is_object() || !detail["itemScores"].is_null() && !detail["itemScores"].is_array() {
        return Err("Invalid NEU grade detail response".into());
    }
    let mut record = normalize(attrs, false);
    if let Some(record) = record.as_object_mut() {
        record.remove("detail_availability");
    }
    Ok(read_only(&json!({
        "score":detail["score"],"passed":detail["pass"],"grade_point":detail["gradePoint"],
        "components":detail["itemScores"],"school_statistics":detail["scoreStatisticsSchool"],
        "teaching_class_statistics":detail["scoreStatisticsTeachingClass"],
        "record":record
    })))
}

fn query_setting(term: Option<&str>) -> String {
    term.map_or_else(
        || "[]".into(),
        |term| {
            json!([{"name":"XNXQDM","value":term,"builder":"m_value_equal","linkOpt":"AND"}])
                .to_string()
        },
    )
}

fn pagination(page: u32) -> Form {
    vec![("pageSize", "100".into()), ("pageNumber", page.to_string())]
}

pub(super) fn run(args: Options, mut out: impl Write) -> Result<()> {
    use live::GradeAction as Api;
    let read = |op: Api, form: Form| -> Result<Value> {
        let mut response = live::student_grades(op, form, args.session_file.as_deref())?;
        let data = response["datas"][op.key()].take();
        if data.is_null() {
            Err(format!("NEU did not return {}", op.key()).into())
        } else {
            Ok(data)
        }
    };
    let summary = || -> Result<Value> {
        let g = read(Api::Summary, vec![])?;
        if !g.is_object() {
            return Err("Invalid NEU GPA summary".into());
        }
        Ok(
            json!({"overall_gpa":g["ZPJXFJDNEW"],"major_rank":g["ZPJXFJDPM"],"legacy_overall_gpa":g["ZPJXFJD"]}),
        )
    };
    if args.summary_only {
        return emit(
            &json!({"source":"neu-my-grades","summary":summary()?}),
            args.format,
            &mut out,
        );
    }
    let terms = if args.recognized {
        vec![]
    } else {
        let t = read(Api::Terms, vec![])?;
        t["rows"]
            .as_array()
            .ok_or("NEU did not return grade term options")?
            .clone()
    };
    if args.list_terms {
        return emit(
            &json!({"source":"neu-my-grades","terms":terms.iter().map(|r|json!({"code":r["XNXQDM"],"name":r["XNXQMC"],"current":flag(&r["SFDQXNXQ"])==Some(true)})).collect::<Vec<_>>()}),
            args.format,
            &mut out,
        );
    }
    let selected = if args.recognized || args.all_terms {
        vec![]
    } else if args.term.is_empty() {
        terms
            .iter()
            .filter(|r| flag(&r["SFDQXNXQ"]) == Some(true))
            .filter_map(|r| string(r, "XNXQDM").map(str::to_owned))
            .take(1)
            .collect::<Vec<_>>()
    } else {
        if args
            .term
            .iter()
            .any(|t| !terms.iter().any(|r| string(r, "XNXQDM") == Some(t)))
        {
            return Err("A requested term is not in NEU's grade list; use --list-terms".into());
        }
        let mut seen = BTreeSet::new();
        args.term
            .iter()
            .filter(|t| seen.insert(t.as_str()))
            .cloned()
            .collect()
    };
    let batches = if selected.is_empty() {
        vec![None]
    } else {
        selected.iter().map(|s| Some(s.as_str())).collect()
    };
    let mut records = Vec::new();
    let mut indicators = Vec::new();
    for selected_term in batches {
        let setting = query_setting(selected_term);
        let entries = all_pages(
            |p| {
                let mut body = pagination(p);
                if !args.recognized {
                    body.push(("querySetting", setting.clone()));
                }
                read(
                    if args.recognized {
                        Api::Recognized
                    } else {
                        Api::List
                    },
                    body,
                )
            },
            !args.recognized,
        )?;
        for raw in entries {
            if selected_term.is_some_and(|t| string(&raw, "XNXQDM") != Some(t)) {
                return Err("NEU returned a grade from a different term".into());
            }
            let normalized = normalize(&raw, args.recognized);
            if matches(&normalized, &args) {
                records.push((raw, normalized));
            }
        }
        if args.indicators {
            indicators.push(json!({"term":selected_term,"data":read_only(&read(Api::Indicators,vec![("querySetting",setting)])?)}));
        }
    }
    if let Some(sort) = args.sort {
        records.sort_by(|(_, a), (_, b)| {
            let key = match sort {
                Sort::Term => "term",
                Sort::Name => "course_name",
                Sort::Code => "course_code",
                Sort::Credits => "credits",
                Sort::GradePoint => "grade_point",
            };
            let order = if matches!(sort, Sort::Credits | Sort::GradePoint) {
                match (number(&a[key]), number(&b[key])) {
                    (Some(a), Some(b)) => a.total_cmp(&b),
                    (Some(_), None) => Ordering::Less,
                    (None, Some(_)) => Ordering::Greater,
                    _ => Ordering::Equal,
                }
            } else {
                string(a, key)
                    .unwrap_or("")
                    .cmp(string(b, key).unwrap_or(""))
            };
            if args.descending {
                order.reverse()
            } else {
                order
            }
        });
    }
    let total = records.len();
    if !args.all_rows {
        let skip = usize::try_from(u64::from(args.page - 1) * u64::from(args.page_size))
            .unwrap_or(usize::MAX);
        records = records
            .into_iter()
            .skip(skip)
            .take(args.page_size as usize)
            .collect();
    }
    if args.details && records.len() > 30 {
        return Err(
            "Select at most 30 records per detailed query; narrow filters or --page-size".into(),
        );
    }
    let mut rows = Vec::with_capacity(records.len());
    for (raw, mut row) in records {
        if args.details {
            row["details"] =
                grade_detail(&raw, |id| read(Api::Details, vec![("WID", id.to_owned())]))?;
        }
        rows.push(row);
    }
    let mut outdata = json!({
        "source":if args.recognized{"neu-recognized-grades"}else{"neu-my-grades"},
        "terms":selected,
        "page":(!args.all_rows).then_some(args.page),
        "page_size":(!args.all_rows).then_some(args.page_size),
        "total_records":total,"returned_records":rows.len(),"rows":rows
    });
    if !args.recognized {
        outdata["summary"] = summary()?;
    }
    if args.indicators {
        outdata["indicators"] = json!(indicators);
    }
    emit(&outdata, args.format, &mut out)
}

fn emit(value: &Value, format: Format, out: &mut impl Write) -> Result<()> {
    if matches!(format, Format::Json) {
        serde_json::to_writer_pretty(&mut *out, value)?;
        writeln!(out)?;
        return Ok(());
    }
    if let Some(terms) = value["terms"]
        .as_array()
        .filter(|_| value.get("rows").is_none())
    {
        writeln!(out, "学期代码\t学期\t当前学期")?;
        for t in terms {
            writeln!(
                out,
                "{}\t{}\t{}",
                text(&t["code"]),
                text(&t["name"]),
                if t["current"] == true { "是" } else { "否" }
            )?;
        }
        return Ok(());
    }
    if let Some(s) = value.get("summary") {
        writeln!(
            out,
            "总平均学分绩点：{}｜本专业绩点排名：{}",
            text(&s["overall_gpa"]),
            text(&s["major_rank"])
        )?;
    }
    if let Some(rows) = value["rows"].as_array() {
        let title = if value["source"] == "neu-recognized-grades" {
            "我的认定成绩"
        } else {
            "我的成绩"
        };
        writeln!(
            out,
            "{title}｜本次显示 {} 条 / 共 {} 条",
            rows.len(),
            text(&value["total_records"])
        )?;
        writeln!(
            out,
            "课程名\t课程号\t学期\t总成绩\t学分\t绩点\t类别\t性质\t考试类型\t重修重考"
        )?;
        for row in rows {
            writeln!(
                out,
                "{}",
                [
                    "course_name",
                    "course_code",
                    "term_name",
                    "score",
                    "credits",
                    "grade_point",
                    "category",
                    "nature",
                    "exam_type",
                    "retake"
                ]
                .map(|k| text(&row[k]))
                .join("\t")
            )?;
            let notes = [
                ("通识选修类别", "general_elective_type"),
                ("替代课程", "replacement_course_name"),
                ("替代课号", "replacement_course_code"),
                ("认定方式", "recognition_method"),
                ("认定课程", "recognized_course"),
                ("不可查看说明", "unavailable_reason"),
                ("复查状态", "review_status"),
                ("复查结果", "review_result"),
            ]
            .into_iter()
            .filter_map(|(label, k)| row.get(k).map(|v| format!("{label}：{}", text(v))))
            .collect::<Vec<_>>();
            if !notes.is_empty() {
                writeln!(out, "  {}", notes.join("｜"))?;
            }
            if let Some(detail) = row.get("details") {
                if detail.is_null() {
                    let reason = if row["detail_availability"] == "evaluation-required" {
                        "需先评教"
                    } else {
                        "教务未开放详情"
                    };
                    writeln!(out, "  成绩详情：{reason}")?;
                } else {
                    for (name, key) in [
                        ("分项成绩", "components"),
                        ("全校统计", "school_statistics"),
                        ("教学班统计", "teaching_class_statistics"),
                    ] {
                        if !detail[key].is_null()
                            && !detail[key].as_array().is_some_and(Vec::is_empty)
                        {
                            writeln!(out, "  {name}：{}", text(&detail[key]))?;
                        }
                    }
                    if detail["components"].as_array().is_some_and(Vec::is_empty) {
                        writeln!(out, "  分项成绩：教务未列出分项")?;
                    }
                }
            }
        }
    }
    if let Some(v) = value.get("indicators") {
        writeln!(out, "页面指标：{}", text(v))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fetches_all_pages_and_rejects_repeats() {
        let rows = all_pages(
            |p| Ok(json!({"totalSize":2,"rows":[{"WID":p.to_string()}]})),
            true,
        )
        .unwrap();
        assert_eq!(rows.len(), 2);
        assert!(all_pages(|_| Ok(json!({"totalSize":2,"rows":[{"WID":"same"}]})), true).is_err());
        assert!(all_pages(|_| Ok(json!({"totalSize":2,"rows":[]})), true).is_err());
    }

    #[test]
    fn respects_detail_access_and_never_searches_an_unlisted_record() {
        let blocked = json!({"WID":"DEMO","KCKXQ":true,"WPJ":true});
        assert!(
            grade_detail(&blocked, |_| panic!("opened detail requiring evaluation"))
                .unwrap()
                .is_null()
        );
        let allowed =
            json!({"WID":"DEMO","KCH":"COURSE","XNXQDM":"2099-2100-1","KCKXQ":true,"WPJ":false});
        let result = grade_detail(&allowed, |id| {
            assert_eq!(id, "DEMO");
            Ok(
                json!({"otherAttributes":{"WID":"DEMO","KCH":"COURSE","XNXQDM":"2099-2100-1"},
                "itemScores":[{"name":"Midterm","score":"85","studentId":"PRIVATE"}]}),
            )
        })
        .unwrap();
        assert_eq!(result["components"][0]["name"], "Midterm");
        assert!(result["components"][0].get("studentId").is_none());
        assert!(
            grade_detail(&allowed, |_| Ok(json!({"otherAttributes":{"WID":"OTHER"}}))).is_err()
        );
    }

    #[test]
    fn keeps_non_numeric_score_labels_and_recognition_metadata() {
        let grades = normalize(
            &json!({"XSZCJ":"优","XF":2.5,"SFJG":"1","SFYX":"0","XH":"PRIVATE"}),
            false,
        );
        assert_eq!(grades["score"], "优");
        assert_eq!(grades["passed"], true);
        assert_eq!(grades["valid"], false);
        assert!(grades.get("XH").is_none());
        assert_eq!(
            normalize(&json!({"ZCJ":"合格","CJRDFS_DISPLAY":"认定来源"}), true)["recognition_method"],
            "认定来源"
        );
        assert_eq!(credit_range("-3"), Ok((None, Some(3.0))));
        assert!(credit_range("3-2").is_err() && credit_range("NaN").is_err());
    }
}
