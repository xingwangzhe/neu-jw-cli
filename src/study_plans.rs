use super::{Format, class_list, live, live::Query, plain};
use clap::Args;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::{collections::BTreeSet, error::Error, io::Write, path::PathBuf};

type Record = Map<String, Value>;

#[derive(Args)]
pub(super) struct Options {
    /// Select one or more accessible plan codes, separated by commas; default: all.
    #[arg(long, value_delimiter=',', value_parser=class_list::code)]
    plan_code: Vec<String>,
    /// Filter the current account's plan names by substring.
    #[arg(long, value_parser=class_list::nonempty)]
    name_contains: Option<String>,
    /// Output format: detailed text or a JSON array (including for one plan).
    #[arg(long, value_enum, default_value = "text")]
    format: Format,
    /// Linux only: use a private mode-0600 file instead of the saved session.
    #[arg(long, value_hint=clap::ValueHint::FilePath)]
    session_file: Option<PathBuf>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Page {
    total_size: usize,
    rows: Vec<Record>,
}

#[derive(Serialize)]
struct StudyPlan {
    code: String,
    name: String,
    program: Option<String>,
    cohort: Option<String>,
    college: Option<String>,
    minimum_credits: Option<Value>,
    sections: Sections,
    list_entry: Record,
    details: Record,
    course_groups: Vec<Record>,
    courses: Vec<Record>,
}

#[derive(Serialize)]
struct Sections {
    program_overview: String,
    training_objectives: String,
    graduation_requirements: String,
    graduation_standard: String,
    supplementary_notes: String,
}

const PAGE_SIZE: usize = 100;
const MAX_ROWS: usize = 10_000;

fn key(query: Query) -> &'static str {
    match query {
        Query::Plans => "pyfacdxxcx",
        Query::Plan => "pyfacx",
        Query::PlanGroups => "pyfakzcx",
        Query::PlanCourses => "pyfakzkccx",
        _ => unreachable!("only study plan requests use this parser"),
    }
}

fn get_all(
    mut fetch: impl FnMut(u32) -> Result<Page, Box<dyn Error>>,
    identity: impl Fn(&Record) -> Option<&str>,
) -> Result<Vec<Record>, Box<dyn Error>> {
    let mut records = Vec::new();
    let mut seen = BTreeSet::new();
    let mut expected_total = None;
    for n in 1..=MAX_ROWS as u32 {
        let page = fetch(n)?;
        let expected = *expected_total.get_or_insert(page.total_size);
        if expected != page.total_size
            || expected > MAX_ROWS
            || records.len() + page.rows.len() > expected
        {
            return Err(
                "NEU returned inconsistent study plan pagination or exceeded the record limit"
                    .into(),
            );
        }
        if page.rows.is_empty() && records.len() < expected {
            return Err("NEU returned an incomplete study plan list".into());
        }
        for row in page.rows {
            let id = identity(&row)
                .filter(|s| !s.is_empty())
                .ok_or("A study plan record is missing its identifier")?;
            if !seen.insert(id.to_owned()) {
                return Err("NEU returned a duplicate study plan record across pages".into());
            }
            records.push(row);
        }
        if records.len() == expected {
            return Ok(records);
        }
    }
    Err("NEU study plan pagination did not finish".into())
}

fn text<'a>(r: &'a Record, key: &str) -> Option<&'a str> {
    r.get(key)
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
}

fn display(r: &Record, key: &str) -> String {
    match r.get(key) {
        Some(Value::String(s)) => plain(s),
        Some(v) if !v.is_null() => v.to_string(),
        _ => String::new(),
    }
}

fn academic_text(raw: &str) -> Result<String, Box<dyn Error>> {
    // Text conversion never executes markup. Preserve paragraphs for terminal
    // output and keep the original source independently in the details object.
    let lower = raw.to_ascii_lowercase();
    let converted = if ["<p", "<div", "<span", "<br", "<table", "<ul", "<ol"]
        .iter()
        .any(|marker| lower.contains(marker))
    {
        html2text::from_read(raw.as_bytes(), 100)?
    } else {
        raw.to_owned()
    };
    Ok(converted
        .lines()
        .map(plain)
        .collect::<Vec<_>>()
        .join("\n")
        .trim()
        .to_owned())
}

fn assemble(
    list_entry: Record,
    mut details: Record,
    course_groups: Vec<Record>,
    courses: Vec<Record>,
) -> Result<StudyPlan, Box<dyn Error>> {
    let code = text(&list_entry, "PYFADM")
        .ok_or("Missing plan code")?
        .to_owned();
    if text(&details, "PYFADM") != Some(&code)
        || course_groups
            .iter()
            .chain(&courses)
            .any(|row| text(row, "PYFADM").is_some_and(|id| id != code))
    {
        return Err("NEU returned records belonging to a different study plan".into());
    }

    // Exclude internal operator identities and network/audit metadata. Keep
    // all academic fields, including unknown fields and nulls, as supplied.
    for key in ["CZR", "CZRXM", "CZIP", "SHR", "SHRXM", "SHIP"] {
        details.remove(key);
    }
    let section = |key| academic_text(text(&details, key).unwrap_or(""));
    let sections = Sections {
        program_overview: section("KZZD5")?,
        training_objectives: section("PYMB")?,
        graduation_requirements: section("XDYQ")?,
        graduation_standard: section("FATS")?,
        supplementary_notes: academic_text(
            text(&details, "BZ")
                .or_else(|| text(&details, "XGSM"))
                .unwrap_or(""),
        )?,
    };
    let field = |key| {
        text(&details, key)
            .or_else(|| text(&list_entry, key))
            .map(str::to_owned)
    };
    Ok(StudyPlan {
        code,
        name: field("PYFAMC").ok_or("Missing study plan name")?,
        program: field("ZYDM_DISPLAY"),
        cohort: field("NJDM_DISPLAY"),
        college: field("DWDM_DISPLAY"),
        minimum_credits: details
            .get("ZSYQXF")
            .filter(|v| !v.is_null())
            .or_else(|| list_entry.get("ZSYQXF").filter(|v| !v.is_null()))
            .cloned(),
        sections,
        list_entry,
        details,
        course_groups,
        courses,
    })
}

fn fetch_plans(
    args: &Options,
    mut fetch: impl FnMut(Query, Option<&str>, u32) -> Result<Page, Box<dyn Error>>,
) -> Result<Vec<StudyPlan>, Box<dyn Error>> {
    let listed = get_all(
        |page| fetch(Query::Plans, None, page),
        |r| text(r, "PYFADM"),
    )?;
    if args
        .plan_code
        .iter()
        .any(|id| !listed.iter().any(|r| text(r, "PYFADM") == Some(id)))
    {
        return Err("A requested plan code is not listed for the signed-in account".into());
    }
    let mut result = Vec::new();
    for header in listed {
        let id = text(&header, "PYFADM").ok_or("Missing plan code")?;
        if (!args.plan_code.is_empty() && !args.plan_code.iter().any(|s| s == id))
            || args
                .name_contains
                .as_ref()
                .is_some_and(|f| !text(&header, "PYFAMC").is_some_and(|s| s.contains(f)))
        {
            continue;
        }
        let mut detail = fetch(Query::Plan, Some(id), 1)?;
        if detail.total_size != 1 || detail.rows.len() != 1 {
            return Err("NEU did not return exactly one detail record for this plan".into());
        }
        let groups = get_all(
            |p| fetch(Query::PlanGroups, Some(id), p),
            |r| text(r, "KZH"),
        )?;
        let courses = get_all(
            |p| fetch(Query::PlanCourses, Some(id), p),
            |r| text(r, "WID"),
        )?;
        result.push(assemble(
            header,
            detail.rows.pop().expect("one detail row"),
            groups,
            courses,
        )?);
    }
    Ok(result)
}

pub(super) fn run(args: Options, mut out: impl Write) -> Result<(), Box<dyn Error>> {
    let plans = fetch_plans(&args, |query, id, page| {
        let mut response =
            live::study_plan_page(query, id, page, PAGE_SIZE, args.session_file.as_deref())?;
        Ok(serde_json::from_value(
            response["datas"][key(query)].take(),
        )?)
    })?;
    match args.format {
        Format::Text => render(&plans, &mut out)?,
        Format::Json => {
            serde_json::to_writer_pretty(&mut out, &plans)?;
            writeln!(out)?;
        }
    }
    Ok(())
}

fn render(plans: &[StudyPlan], out: &mut impl Write) -> Result<(), Box<dyn Error>> {
    writeln!(out, "培养方案｜共 {} 套", plans.len())?;
    for p in plans {
        writeln!(out, "\n{}｜{}", plain(&p.name), plain(&p.code))?;
        for (label, key) in [
            ("方案类型", "FALXDM_DISPLAY"),
            ("年级", "NJDM_DISPLAY"),
            ("院系", "DWDM_DISPLAY"),
            ("专业", "ZYDM_DISPLAY"),
            ("专业方向", "ZYFXDM_DISPLAY"),
            ("修读类型", "XDLXDM_DISPLAY"),
            ("培养层次", "PYCCDM_DISPLAY"),
            ("学习时间", "XQLXDM_DISPLAY"),
            ("修读年限", "XZNX"),
            ("开始学年", "KSXNDM_DISPLAY"),
            ("开始学期", "KSXQDM_DISPLAY"),
            ("最少要求学分", "ZSYQXF"),
            ("审核状态", "FAZTDM_DISPLAY"),
        ] {
            let val = display(&p.details, key);
            if !val.is_empty() {
                writeln!(out, "{label}：{val}")?;
            }
        }
        for (label, value) in [
            ("专业简介", &p.sections.program_overview),
            ("培养目标", &p.sections.training_objectives),
            ("毕业要求", &p.sections.graduation_requirements),
            ("毕业合格标准", &p.sections.graduation_standard),
            ("补充说明", &p.sections.supplementary_notes),
        ] {
            if !value.is_empty() {
                writeln!(out, "\n{label}\n{value}")?;
            }
        }
        writeln!(
            out,
            "\n课组（{}）\n课组\t组号\t父组\t最少修读学分\t最多修读学分\t修读要求",
            p.course_groups.len()
        )?;
        for row in &p.course_groups {
            writeln!(
                out,
                "{}",
                ["KZM", "KZH", "FKZH", "ZSXDXF", "ZDXDXF", "XDYQ"]
                    .map(|key| display(row, key))
                    .join("\t")
            )?;
        }
        writeln!(
            out,
            "\n课程（{}）\n课程\t课号\t课组\t组号\t学分\t性质\t学期\t学时\t考试类型",
            p.courses.len()
        )?;
        for row in &p.courses {
            writeln!(
                out,
                "{}",
                [
                    "KCM",
                    "KCH",
                    "KZM",
                    "KZH",
                    "XF",
                    "KCXZDM_DISPLAY",
                    "XNXQ_DISPLAY",
                    "XS",
                    "KSLXDM_DISPLAY"
                ]
                .map(|key| display(row, key))
                .join("\t")
            )?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn row(v: Value) -> Record {
        v.as_object().unwrap().clone()
    }
    fn args() -> Options {
        Options {
            plan_code: vec![],
            name_contains: None,
            format: Format::Json,
            session_file: None,
        }
    }

    fn fake(query: Query, id: Option<&str>, page: u32) -> Result<Page, Box<dyn Error>> {
        let records = match query {
            Query::Plans => vec![row(
                json!({"PYFADM":if page==1{"A"}else{"B"},"PYFAMC":if page==1{"Plan A"}else{"Plan B"}}),
            )],
            Query::Plan => vec![row(json!({"PYFADM":id,"PYFAMC":id,"ZSYQXF":170,
                "PYMB":"<p>培养目标 &amp; 说明</p><p>第二段</p>","CZRXM":"internal"}))],
            Query::PlanGroups => vec![row(json!({"PYFADM":id,"KZH":"DEMO-G","FKZH":"-1"}))],
            Query::PlanCourses => vec![row(
                json!({"PYFADM":id,"WID":format!("{}-{}",id.unwrap(),page),"KZH":"DEMO-G","KCH":"DEMO"}),
            )],
            _ => unreachable!(),
        };
        Ok(Page {
            total_size: if matches!(query, Query::Plans | Query::PlanCourses) {
                2
            } else {
                1
            },
            rows: records,
        })
    }

    #[test]
    fn preserves_empty_single_and_multiple_plan_arrays() {
        let all = fetch_plans(&args(), fake).unwrap();
        assert_eq!(all.len(), 2);
        assert_eq!(all[0].courses.len(), 2);
        assert_eq!(all[1].code, "B");
        assert_eq!(all[0].courses[1]["KZH"], all[0].course_groups[0]["KZH"]);
        assert!(
            all[0]
                .sections
                .training_objectives
                .contains("培养目标 & 说明")
        );
        assert!(all[0].sections.training_objectives.contains("第二段"));
        assert!(!all[0].details.contains_key("CZRXM"));
        assert!(all[0].details["PYMB"].as_str().unwrap().starts_with("<p>"));

        let mut selected = args();
        selected.plan_code = vec!["A".into()];
        assert_eq!(
            serde_json::to_value(fetch_plans(&selected, fake).unwrap())
                .unwrap()
                .as_array()
                .unwrap()
                .len(),
            1
        );
        selected.name_contains = Some("no match".into());
        assert_eq!(
            serde_json::to_value(fetch_plans(&selected, fake).unwrap()).unwrap(),
            json!([])
        );
        selected.plan_code = vec!["not-visible".into()];
        assert!(fetch_plans(&selected, fake).is_err());
    }

    #[test]
    fn rejects_duplicate_and_truncated_pages_without_emitting_partial_data() {
        assert!(
            get_all(
                |_| Ok(Page {
                    total_size: 2,
                    rows: vec![row(json!({"WID":"same"}))]
                }),
                |r| text(r, "WID")
            )
            .is_err()
        );
        assert!(
            get_all(
                |_| Ok(Page {
                    total_size: 2,
                    rows: vec![]
                }),
                |r| text(r, "WID")
            )
            .is_err()
        );
        let wrong = row(json!({"PYFADM":"B","PYFAMC":"B"}));
        let list = row(json!({"PYFADM":"A","PYFAMC":"A"}));
        assert!(assemble(list, wrong, vec![], vec![]).is_err());
    }
}
