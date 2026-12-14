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
    kind: Dataset,
    path: &'static str,
    params: &'static [&'static str],
    evidence: &'static str,
    adapter: &'static str,
}

const ENDPOINTS: &[Endpoint] = &[
    Endpoint {
        kind: Dataset::Courses,
        path: "/jwapp/sys/homeapp/api/home/student/courses.do",
        params: &["termCode"],
        evidence: "frontend-static",
        adapter: "inspect-array",
    },
    Endpoint {
        kind: Dataset::Exams,
        path: "/jwapp/sys/homeapp/api/home/student/exams.do",
        params: &["termCode"],
        evidence: "frontend-static",
        adapter: "inspect-array",
    },
    Endpoint {
        kind: Dataset::Scores,
        path: "/jwapp/sys/homeapp/api/home/student/scores.do",
        params: &["termCode"],
        evidence: "frontend-static",
        adapter: "inspect-array",
    },
    Endpoint {
        kind: Dataset::CalendarWeek,
        path: "/jwapp/sys/homeapp/api/home/teachingSchedule/classWeek.do",
        params: &["rq"],
        evidence: "frontend-static",
        adapter: "inspect-week",
    },
    Endpoint {
        kind: Dataset::CalendarMonth,
        path: "/jwapp/sys/homeapp/api/home/teachingSchedule/list.do",
        params: &["rq", "lxdm"],
        evidence: "frontend-static",
        adapter: "inspect-array",
    },
    Endpoint {
        kind: Dataset::CalendarDay,
        path: "/jwapp/sys/homeapp/api/home/teachingSchedule/detail.do",
        params: &["rq", "lxdm"],
        evidence: "frontend-static",
        adapter: "inspect-array",
    },
    Endpoint {
        kind: Dataset::Menus,
        path: "/jwapp/sys/homeapp/api/home/menus.do",
        params: &["userType"],
        evidence: "frontend-static",
        adapter: "catalog-only",
    },
    Endpoint {
        kind: Dataset::Apps,
        path: "/jwapp/sys/homeapp/api/home/myApps.do",
        params: &[],
        evidence: "frontend-static",
        adapter: "catalog-only",
    },
    Endpoint {
        kind: Dataset::PersonalTimetable,
        path: "/jwapp/sys/kbapp/api/wdkbcx/getMyScheduleDetail.do",
        params: &["XNXQDM", "XQDM", "ZC (weekly)"],
        evidence: "frontend-static; browser personal timetable verified separately",
        adapter: "normalize",
    },
    Endpoint {
        kind: Dataset::ClassTimetable,
        path: "/jwapp/sys/kbapp/api/qxkbcx/getScheduleDetail.do",
        params: &[
            "CODE (from authorized class lookup)",
            "KBLX",
            "XNXQDM",
            "XQDM",
            "ZC (weekly)",
        ],
        evidence: "frontend-static; class response not verified",
        adapter: "timetable --class (normalized export only)",
    },
];

pub fn catalog(format: Format, mut out: impl Write) -> Result<(), Box<dyn Error>> {
    match format {
        Format::Json => {
            serde_json::to_writer_pretty(
                &mut out,
                &json!({"origin":"https://jwxt.neu.edu.cn","network_enabled":false,"endpoints":ENDPOINTS}),
            )?;
            writeln!(out)?;
        }
        Format::Text => {
            writeln!(out, "东北大学教务接口清单（前端证据，不发送网络请求）")?;
            for row in ENDPOINTS {
                let label = row.kind.to_possible_value().expect("known dataset");
                writeln!(
                    out,
                    "{}  {}\n  参数：{}｜{}｜{}",
                    label.get_name(),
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
    let endpoint = ENDPOINTS
        .iter()
        .find(|row| row.kind == kind)
        .expect("known dataset");
    if !endpoint.adapter.starts_with("inspect-") {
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
