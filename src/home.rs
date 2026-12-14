use super::{Format, plain};
use clap::ValueEnum;
use serde::Serialize;
use serde_json::{Value, json};
use std::{error::Error, io::Write};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, ValueEnum)]
#[serde(rename_all = "kebab-case")]
pub enum Dataset {
    Courses,
    Exams,
    Scores,
    CalendarWeek,
    CalendarMonth,
    CalendarDay,
    Menus,
    Apps,
    PersonalTimetable,
    ClassTimetable,
}

#[derive(Serialize)]
struct Endpoint {
    kind: String,
    query: String,
    path: &'static str,
    method: &'static str,
    params: &'static [&'static str],
    evidence: &'static str,
    adapter: &'static str,
}

fn describe(q: super::live::Query) -> Endpoint {
    use super::live::Query::*;
    let (path, method) = q.endpoint();
    let query = q.to_possible_value().unwrap().get_name().to_owned();
    let kind = if q == ClassDetail {
        "class-timetable".to_owned()
    } else {
        query.clone()
    };
    let params: &[&str] = match q {
        Term => &["CSDM", "ZCSDM", "SFSY"],
        TermWeeks | PersonalCampuses | MyExams => &["XNXQDM"],
        PersonalSections => &["XNXQDM", "XQDM"],
        PersonalTimetable => &["XNXQDM", "XQDM", "ZC (weekly)"],
        Courses | Exams | Scores => &["termCode"],
        Grades => &["querySetting (XNXQDM)"],
        Plans => &["querySetting", "pageSize", "pageNumber"],
        Plan | PlanGroups | PlanCourses => &["PYFADM"],
        CalendarWeek => &["rq"],
        CalendarMonth | CalendarDay => &["rq", "lxdm"],
        Menus => &["userType"],
        Apps | ClassTypes | BellTimes => &[],
        ClassDetail => &[
            "CODE (from authorized class lookup)",
            "KBLX",
            "XNXQDM",
            "XQDM",
            "ZC (weekly)",
        ],
    };
    let evidence = match q {
        PersonalCampuses | PersonalSections | PersonalTimetable | Grades | Plans | Plan
        | PlanGroups | PlanCourses => "browser-observed; independent CLI unverified",
        ClassDetail => "frontend-static; class response not verified",
        BellTimes | MyExams => "browser-observed; live CLI verified",
        _ => "frontend-static",
    };
    let adapter = match q {
        Courses | Exams | Scores | CalendarMonth | CalendarDay => "inspect-array",
        CalendarWeek => "inspect-week",
        PersonalTimetable => "show / normalize",
        Grades | Plans | Plan | PlanGroups | PlanCourses => "show",
        ClassDetail => "timetable --class (normalized export only)",
        BellTimes => "bell-times (normalized listing)",
        MyExams => "exams (normalized listing)",
        _ => "request (JSON)",
    };
    Endpoint {
        kind,
        query,
        path,
        method,
        params,
        evidence,
        adapter,
    }
}

pub fn catalog(format: Format, mut out: impl Write) -> Result<(), Box<dyn Error>> {
    let endpoints = super::live::Query::value_variants()
        .iter()
        .copied()
        .map(describe)
        .collect::<Vec<_>>();
    match format {
        Format::Json => {
            serde_json::to_writer_pretty(
                &mut out,
                &json!({"origin":"https://jwxt.neu.edu.cn","network_enabled":false,"endpoints":endpoints}),
            )?;
            writeln!(out)?;
        }
        Format::Text => {
            writeln!(out, "东北大学教务查询目录（本命令不联网）")?;
            for row in endpoints {
                writeln!(
                    out,
                    "request {}  {} {}\n  参数 {}｜{}｜{}",
                    row.query,
                    row.method,
                    row.path,
                    row.params.join(", "),
                    row.evidence,
                    row.adapter
                )?;
            }
        }
    }
    Ok(())
}

pub fn inspect(
    kind: Dataset,
    bytes: &[u8],
    format: Format,
    mut out: impl Write,
) -> Result<(), Box<dyn Error>> {
    if matches!(
        kind,
        Dataset::Menus | Dataset::Apps | Dataset::PersonalTimetable | Dataset::ClassTimetable
    ) {
        return Err("this endpoint has no inspect adapter; use catalog for status".into());
    }
    let envelope: Value = serde_json::from_slice(bytes)
        .map_err(|_| "expected local NEU JSON export, not an HTML login page")?;
    // The homepage success guard accepts the string "0", not missing or arbitrary numeric codes.
    if envelope.get("code").and_then(Value::as_str) != Some("0") {
        return Err("NEU export does not contain success code \"0\"; no data reported".into());
    }
    let data = envelope.get("datas").ok_or("NEU export is missing datas")?;
    if kind == Dataset::CalendarWeek {
        let value = data
            .get("classWeek")
            .ok_or("NEU calendar export is missing datas.classWeek")?;
        if !(value.is_number() || value.as_str().is_some_and(|s| !s.trim().is_empty())) {
            return Err("unexpected or empty classWeek shape".into());
        }
        match format {
            Format::Text => writeln!(out, "教务导出周次：{}", plain(&display(value)))?,
            Format::Json => {
                serde_json::to_writer_pretty(
                    &mut out,
                    &json!({"dataset":kind,"source":"local-export","class_week":value}),
                )?;
                writeln!(out)?;
            }
        }
        return Ok(());
    }

    let rows = data
        .as_array()
        .ok_or("unexpected datas shape: expected an array; not an empty result")?;
    if !rows.iter().all(Value::is_object) {
        return Err("unexpected item shape: expected objects".into());
    }
    match format {
        Format::Json => {
            serde_json::to_writer_pretty(
                &mut out,
                &json!({"dataset":kind,"source":"local-export","records":rows}),
            )?;
            writeln!(out)?;
        }
        Format::Text => {
            let label = kind.to_possible_value().expect("known dataset");
            writeln!(out, "{}｜本地导出 {} 条记录", label.get_name(), rows.len())?;
            if rows.is_empty() {
                writeln!(out, "本次导出为空，不等于其他日期或学期无安排。")?;
            }
            for row in rows {
                writeln!(out, "{}", plain(&serde_json::to_string(row)?))?;
            }
        }
    }
    Ok(())
}

fn display(value: &Value) -> String {
    value
        .as_str()
        .map(str::to_owned)
        .unwrap_or_else(|| value.to_string())
}
