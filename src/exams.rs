use super::{Format, class_list, live, plain};
use chrono::NaiveTime;
use clap::Args;
use serde_json::{Map, Value, json};
use std::{error::Error, io::Write, path::PathBuf};

#[derive(Args)]
pub(super) struct Options {
    /// Academic term code (YYYY-YYYY-N), defaults to NEU's current term.
    #[arg(long, value_name = "CODE", value_parser = class_list::code)]
    term: Option<String>,
    /// Output format: detailed text or structured JSON.
    #[arg(long, value_enum, default_value = "text")]
    format: Format,
    /// Linux only: use a private mode-0600 file instead of the saved session.
    #[arg(long, value_hint = clap::ValueHint::FilePath)]
    session_file: Option<PathBuf>,
}

type Row = Map<String, Value>;

// Keep useful fields explicitly. Student identity, internal task IDs, and
// unrelated server metadata do not belong in the normalized output.
const FIELDS: &[(&str, &str, &str)] = &[
    ("course_name", "KCM", "课程"),
    ("course_code", "KCH", "课程号"),
    ("section_number", "KXH", "课序号"),
    ("exam_sequence", "KSXH", "考试序号"),
    ("exam_category", "KSLXDM_DISPLAY", "考试类别"),
    ("exam_name", "KSDM_DISPLAY", "考试名称"),
    ("teacher", "SKJS", "任课教师"),
    ("offering_unit", "KKDWDM_DISPLAY", "开课单位"),
    ("week", "ZC", "教学周"),
    ("date", "KSRQ", "考试日期"),
    ("start_time", "KSSJ", "开始时间"),
    ("end_time", "JSSJ", "结束时间"),
    ("time_description", "KSSJMS", "考试时间说明"),
    ("duration_minutes", "KSSJFZ", "考试时长（分钟）"),
    ("campus", "XQDM_DISPLAY", "校区"),
    ("location", "KSDD", "考试地点"),
    ("classroom", "JASMC", "考场"),
    ("classroom_code", "JASDM", "考场代码"),
    ("seat_number", "ZWH", "座位号"),
    ("instructions", "KSSM", "考试说明"),
    ("scheduling_note", "PKSM", "排考说明"),
];

fn available(value: &Value) -> bool {
    value.is_number() || value.is_boolean() || value.as_str().is_some_and(|s| !s.trim().is_empty())
}

fn rows(exams: &Value, key: &str, term: &str) -> Result<Vec<Row>, Box<dyn Error>> {
    let records = exams
        .get(key)
        .and_then(Value::as_array)
        .ok_or_else(|| format!("NEU exam response is missing {key} records"))?;
    records
        .iter()
        .map(|item| {
            let obj = item.as_object().ok_or("Invalid exam record")?;
            if obj
                .get("XNXQDM")
                .and_then(Value::as_str)
                .is_some_and(|t| !t.is_empty() && t != term)
            {
                return Err("NEU returned an exam for a different term".into());
            }
            let mut record = FIELDS
                .iter()
                .filter_map(|&(name, key, _)| {
                    obj.get(key)
                        .filter(|v| available(v))
                        .map(|v| (name.to_owned(), v.clone()))
                })
                .collect::<Row>();
            if !(record.contains_key("course_name") || record.contains_key("course_code")) {
                return Err("Exam record has no course name or code".into());
            }
            if let Some(minutes) =
                duration_minutes(&record).filter(|_| !record.contains_key("duration_minutes"))
            {
                record.insert("duration_minutes".into(), minutes.into());
            }
            Ok(record)
        })
        .collect()
}

fn duration_minutes(record: &Row) -> Option<i64> {
    let time = |key| {
        let value = record.get(key)?.as_str()?;
        NaiveTime::parse_from_str(value, "%H:%M")
            .or_else(|_| NaiveTime::parse_from_str(value, "%H:%M:%S"))
            .ok()
    };
    let seconds = (time("end_time")? - time("start_time")?).num_seconds();
    (seconds > 0 && seconds % 60 == 0).then_some(seconds / 60)
}

pub(super) fn run(args: Options, mut out: impl Write) -> Result<(), Box<dyn Error>> {
    let session = args.session_file.as_deref();
    let term = class_list::term(args.term, session)?;
    let response = live::my_exams(&term, session)?;
    write_result(&response, &term, args.format, &mut out)
}

fn write_result(
    response: &Value,
    term: &str,
    format: Format,
    out: &mut impl Write,
) -> Result<(), Box<dyn Error>> {
    let exams = response
        .pointer("/datas/queryMyExamArrangeMent")
        .ok_or("NEU did not return the My Exams dataset")?;
    let scheduled = rows(exams, "arranged", term)?;
    let unscheduled = rows(exams, "notArranged", term)?;
    let completed = exams.pointer("/stuInfo/YWCS").and_then(Value::as_u64);

    match format {
        Format::Json => {
            serde_json::to_writer_pretty(
                &mut *out,
                &json!({
                    "source":"neu-my-exams",
                    "term":term,
                    "timezone":"Asia/Shanghai",
                    "counts":{"scheduled":scheduled.len(),"unscheduled":unscheduled.len(),"completed":completed},
                    "scheduled":scheduled,
                    "unscheduled":unscheduled
                }),
            )?;
            writeln!(out)?;
        }
        Format::Text => {
            writeln!(out, "我的考试｜{term}｜北京时间")?;
            if let Some(n) = completed {
                writeln!(out, "教务记录已完成 {n} 场")?;
            }
            for (header, records) in [("已安排", scheduled), ("未安排", unscheduled)] {
                writeln!(out, "\n{header}：{} 场", records.len())?;
                for (index, row) in records.iter().enumerate() {
                    writeln!(
                        out,
                        "\n{}. {}",
                        index + 1,
                        row.get("course_name")
                            .or_else(|| row.get("course_code"))
                            .map_or_else(String::new, print_value)
                    )?;
                    for &(name, _, label) in &FIELDS[1..] {
                        if let Some(value) = row.get(name) {
                            writeln!(out, "   {label}：{}", print_value(value))?;
                        }
                    }
                }
            }
        }
    }
    Ok(())
}

fn print_value(value: &Value) -> String {
    value.as_str().map_or_else(|| value.to_string(), plain)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preserves_exam_details_without_emitting_student_identity() {
        let response = json!({"datas":{"queryMyExamArrangeMent":{
            "stuInfo":{"YWCS":1,"XH":"NEVER_EMIT","XM":"NEVER_EMIT"},
            "arranged":[{"XNXQDM":"2099-2100-1","KCM":"示例课程","KCH":"DEMO01","XH":"NEVER_EMIT",
                "KSRQ":"2099-12-30","KSSJ":"09:00","JSSJ":"11:00","JASMC":"示例楼101",
                "ZWH":21,"KSSM":"带证件","SKJS":"示例教师"}],
            "notArranged":[{"KCH":"DEMO02","KCM":"待定课程","ZWH":null}]
        }}});
        let mut output = Vec::new();
        write_result(&response, "2099-2100-1", Format::Json, &mut output).unwrap();
        assert!(!String::from_utf8_lossy(&output).contains("NEVER_EMIT"));
        let result: Value = serde_json::from_slice(&output).unwrap();
        assert_eq!(
            result["counts"],
            json!({"scheduled":1,"unscheduled":1,"completed":1})
        );
        assert_eq!(result["scheduled"][0]["duration_minutes"], 120);
        assert_eq!(result["scheduled"][0]["seat_number"], 21);
        assert_eq!(result["scheduled"][0]["instructions"], "带证件");
        assert!(result["unscheduled"][0].get("seat_number").is_none());
        assert!(write_result(&response, "2099-2100-2", Format::Json, &mut Vec::new()).is_err());
    }

    #[test]
    fn distinguishes_empty_schedules_from_malformed_envelopes() {
        let empty = json!({"datas":{"queryMyExamArrangeMent":{"arranged":[],"notArranged":[]}}});
        let mut out = Vec::new();
        write_result(&empty, "2099-2100-1", Format::Text, &mut out).unwrap();
        assert!(String::from_utf8(out).unwrap().contains("未安排：0 场"));
        assert!(
            write_result(
                &json!({"datas":{}}),
                "2099-2100-1",
                Format::Json,
                &mut Vec::new()
            )
            .is_err()
        );
    }
}
