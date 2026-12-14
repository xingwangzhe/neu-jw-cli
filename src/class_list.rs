use super::{Format, class_week::Action, live, plain};
use clap::{Args, ValueEnum};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    error::Error,
    io::Write,
    path::{Path, PathBuf},
};

#[derive(Clone, Copy, ValueEnum)]
enum Scheduled {
    Yes,
    No,
}

#[derive(Args, Default)]
pub(super) struct Filters {
    /// Match classes whose code or name contains this keyword.
    #[arg(long, value_parser = nonempty)]
    keyword: Option<String>,
    /// Filter by whether NEU reports any scheduled courses.
    #[arg(long, value_enum)]
    scheduled: Option<Scheduled>,
    /// Match class names containing this text.
    #[arg(long, value_parser = nonempty)]
    name_contains: Option<String>,
    /// Enrollment year (e.g. 2023).
    #[arg(long, value_parser = code)]
    grade: Option<String>,
    /// Academic college code, not its display name.
    #[arg(long, value_parser = code)]
    college: Option<String>,
    /// Major code.
    #[arg(long, value_parser = code)]
    major: Option<String>,
    /// Specialization or study-track code.
    #[arg(long, value_parser = code)]
    direction: Option<String>,
    /// Campus code from the NEU advanced filters.
    #[arg(long, value_delimiter = ',', value_parser = code)]
    campus: Vec<String>,
    /// Filter records by NEU teaching week; use commas for multiple weeks.
    #[arg(long = "teaching-week", value_delimiter = ',', value_parser = clap::value_parser!(u16).range(1..))]
    weeks: Vec<u16>,
    /// Filter records by weekday (Monday=1, Sunday=7); use commas for multiple days.
    #[arg(long = "meeting-weekday", value_delimiter = ',', value_parser = clap::value_parser!(u8).range(1..=7))]
    weekdays: Vec<u8>,
    /// Filter class records by period. Use N, N-M, N- (minimum), or -M (maximum).
    #[arg(long = "meeting-period", allow_hyphen_values = true, value_parser = parse_range)]
    meeting_period: Option<PeriodRange>,
}

#[derive(Args)]
pub(super) struct ListOptions {
    /// Match one official class code exactly.
    #[arg(long, value_parser = code)]
    code: Option<String>,
    #[command(flatten)]
    filters: Filters,
    /// Academic term code (e.g. 2026-2027-1); defaults to the current term.
    #[arg(long, value_parser = code)]
    term: Option<String>,
    /// Page number, starting at 1.
    #[arg(long, default_value_t = 1, value_parser = clap::value_parser!(u32).range(1..))]
    page: u32,
    /// Number of records per page (1-100).
    #[arg(long, default_value_t = 10, value_parser = clap::value_parser!(u32).range(1..=100))]
    page_size: u32,
    /// Output format: text for reading, JSON for automation.
    #[arg(long, value_enum, default_value = "text")]
    format: Format,
    /// Linux only: use a private mode-0600 file instead of the saved session.
    #[arg(long, value_hint=clap::ValueHint::FilePath)]
    session_file: Option<PathBuf>,
}

#[derive(Clone)]
pub(super) struct PeriodRange {
    pub(super) min: Option<u8>,
    pub(super) max: Option<u8>,
}

pub(super) fn parse_range(s: &str) -> Result<PeriodRange, &'static str> {
    let (a, b) = s.split_once('-').unwrap_or((s, s));
    let endpoint = |s: &str| {
        if s.is_empty() {
            Ok(None)
        } else {
            s.parse::<u8>()
                .ok()
                .filter(|n| (1..=24).contains(n))
                .map(Some)
                .ok_or("节次只接受 1–24")
        }
    };
    let (min, max) = (endpoint(a)?, endpoint(b)?);
    if (min.is_none() && max.is_none()) || matches!((min,max),(Some(a),Some(b)) if a>b) {
        return Err("节次范围为空或倒序");
    }
    Ok(PeriodRange { min, max })
}

pub(super) fn nonempty(s: &str) -> Result<String, &'static str> {
    let s = s.trim();
    if s.is_empty() || s.chars().count() > 200 || s.chars().any(char::is_control) {
        return Err("请输入 1–200 个有效字符");
    }
    Ok(s.to_owned())
}

pub(super) fn code(s: &str) -> Result<String, &'static str> {
    super::class_week::official_code(s)
        .then(|| s.to_owned())
        .ok_or("请填写教务系统显示的代码")
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Listing {
    pub(super) total_size: usize,
    page_number: u32,
    page_size: u32,
    pub(super) rows: Vec<ClassRow>,
}

#[derive(Deserialize, Serialize)]
pub(super) struct ClassRow {
    #[serde(rename(deserialize = "BJMC"))]
    pub(super) name: String,
    #[serde(rename(deserialize = "CODE"))]
    pub(super) code: String,
    #[serde(rename(deserialize = "XQDM"))]
    pub(super) campus: String,
    #[serde(rename(deserialize = "XQDM_DISPLAY"))]
    campus_name: Option<String>,
    #[serde(rename(deserialize = "XZNJ"))]
    grade: Option<String>,
    #[serde(rename(deserialize = "YXDM"))]
    college: Option<String>,
    #[serde(rename(deserialize = "YXDM_DISPLAY"))]
    college_name: Option<String>,
    #[serde(rename(deserialize = "ZYDM"))]
    major: Option<String>,
    #[serde(rename(deserialize = "ZYDM_DISPLAY"))]
    major_name: Option<String>,
    #[serde(rename(deserialize = "ZYFXDM"))]
    direction: Option<String>,
    #[serde(rename(deserialize = "ZYFXDM_DISPLAY"))]
    direction_name: Option<String>,
    #[serde(rename(deserialize = "SFPK_DISPLAY"))]
    scheduled: Option<String>,
}

pub(super) fn term(
    value: Option<String>,
    session: Option<&Path>,
) -> Result<String, Box<dyn Error>> {
    let value = match value {
        Some(t) => t,
        None => live::class_read(
            Action::Term,
            vec![
                ("CSDM", "SYS".into()),
                ("ZCSDM", "DQXNXQDM".into()),
                ("SFSY", "1".into()),
            ],
            session,
        )?
        .pointer("/datas/cxmrxnxq/rows/0/XNXQDM")
        .and_then(Value::as_str)
        .ok_or("校方响应未提供当前学期")?
        .to_owned(),
    };
    Ok(code(&value)?)
}

pub(super) fn setting(
    name: &str,
    caption: &str,
    builders: &str,
    builder: &str,
    value: &str,
) -> Value {
    json!({"name":name,"caption":caption,"builderList":builders,"builder":builder,"value":value,"linkOpt":"AND"})
}

pub(super) fn join<T: ToString>(values: &[T]) -> String {
    values
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join(",")
}

impl Filters {
    fn clauses(&self, name: Option<&str>, code: Option<&str>) -> Vec<Value> {
        let mut out = Vec::new();
        let mut add = |field: &str, label: &str, list: &str, builder: &str, value: &str| {
            out.push(setting(field, label, list, builder, value));
        };
        if let Some(s) = self.scheduled {
            add(
                "SFPK",
                "是否存在排课",
                "cbl_m_List",
                "m_value_equal",
                match s {
                    Scheduled::Yes => "1",
                    Scheduled::No => "0",
                },
            );
        }
        if let Some(s) = code {
            add("CODE", "班级代码", "cbl_String", "equal", s);
        }
        if let Some(s) = name {
            add("BJMC", "班级名称", "cbl_String", "equal", s);
        }
        if let Some(s) = self.name_contains.as_deref() {
            add("BJMC", "班级名称", "cbl_String", "include", s);
        }
        for (field, label, value) in [
            ("XZNJ", "年级", &self.grade),
            ("YXDM", "学院", &self.college),
            ("ZYDM", "专业", &self.major),
            ("ZYFXDM", "专业方向", &self.direction),
        ] {
            if let Some(s) = value.as_deref() {
                add(field, label, "cbl_List", "equal", s);
            }
        }
        for (field, label, value) in [
            ("XQDM", "校区", join(&self.campus)),
            ("SKZC", "上课周次", join(&self.weeks)),
            ("SKXQ", "上课星期", join(&self.weekdays)),
        ] {
            if !value.is_empty() {
                add(field, label, "cbl_m_List", "m_value_equal", &value);
            }
        }
        if let Some(r) = &self.meeting_period {
            if let Some(n) = r.max {
                add("JC", "节次", "cbl_Other", "lessEqual", &n.to_string());
            }
            if let Some(n) = r.min {
                add("JC", "节次", "cbl_String", "moreEqual", &n.to_string());
            }
        }
        if let Some(s) = self.keyword.as_deref() {
            out.push(json!([
                {"name":"CODE","caption":"班级代码","builder":"include","linkOpt":"AND","value":s},
                {"name":"BJMC","caption":"班级名称","builder":"include","linkOpt":"OR","value":s}
            ]));
        }
        out
    }

    pub(super) fn fetch(
        &self,
        term: &str,
        name: Option<&str>,
        code: Option<&str>,
        page: u32,
        page_size: u32,
        session: Option<&Path>,
    ) -> Result<Listing, Box<dyn Error>> {
        let mut filters = self.clauses(name, code);
        let mut params = vec![
            ("XNXQDM", term.to_owned()),
            ("pageSize", page_size.to_string()),
            ("pageNumber", page.to_string()),
        ];
        if !filters.is_empty() {
            filters.push(json!({"name":"XNXQDM","value":term,"linkOpt":"AND","builder":"equal"}));
            params.push(("querySetting", serde_json::to_string(&filters)?));
        }
        let result = live::class_read(Action::Lookup, params, session)?;
        let data = result.pointer("/datas/bjlb").ok_or("校方未返回班级列表")?;
        let listing: Listing = serde_json::from_value(data.clone())?;
        if listing.page_number != page
            || listing.page_size != page_size
            || listing.rows.len() > page_size as usize
            || listing.rows.len() > listing.total_size
        {
            return Err("校方返回的班级分页数据不一致".into());
        }
        Ok(listing)
    }
}

pub(super) fn run(options: ListOptions, mut out: impl Write) -> Result<(), Box<dyn Error>> {
    let session = options.session_file.as_deref();
    let term = term(options.term, session)?;
    let list = options.filters.fetch(
        &term,
        None,
        options.code.as_deref(),
        options.page,
        options.page_size,
        session,
    )?;
    match options.format {
        Format::Json => {
            serde_json::to_writer_pretty(
                &mut out,
                &json!({"term":term,"page":list.page_number,"page_size":list.page_size,"total":list.total_size,"classes":list.rows}),
            )?;
            writeln!(out)?;
        }
        Format::Text => {
            writeln!(
                out,
                "{term}｜第 {} 页｜每页 {} 条｜共 {} 个班级",
                list.page_number, list.page_size, list.total_size
            )?;
            for r in list.rows {
                let field = |code: Option<&str>, label: Option<&str>| match (code, label) {
                    (Some(c), Some(n)) if !n.is_empty() => format!("{} ({})", plain(n), plain(c)),
                    (Some(c), _) => plain(c),
                    (_, Some(n)) if !n.is_empty() => plain(n),
                    _ => "-".into(),
                };
                writeln!(
                    out,
                    "{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
                    plain(&r.code),
                    plain(&r.name),
                    plain(r.grade.as_deref().unwrap_or("-")),
                    field(r.college.as_deref(), r.college_name.as_deref()),
                    field(r.major.as_deref(), r.major_name.as_deref()),
                    field(r.direction.as_deref(), r.direction_name.as_deref()),
                    field(Some(&r.campus), r.campus_name.as_deref()),
                    plain(r.scheduled.as_deref().unwrap_or("-"))
                )?;
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::Parser;

    #[derive(Parser)]
    struct Input {
        #[command(flatten)]
        filters: Filters,
    }

    #[test]
    fn maps_all_school_fields_and_preserves_keyword_group() {
        let input = Input::try_parse_from([
            "neu-jw",
            "--scheduled",
            "yes",
            "--name-contains",
            "示例",
            "--grade",
            "2023",
            "--college",
            "01",
            "--major",
            "M01",
            "--direction",
            "D01",
            "--campus",
            "01,02",
            "--teaching-week",
            "16,17",
            "--meeting-weekday",
            "1,3",
            "--meeting-period",
            "3-4",
            "--keyword",
            "词",
        ])
        .unwrap();
        let filters = input.filters.clauses(None, Some("C01"));
        let fields: Vec<_> = filters.iter().filter_map(|x| x["name"].as_str()).collect();
        assert_eq!(
            fields,
            [
                "SFPK", "CODE", "BJMC", "XZNJ", "YXDM", "ZYDM", "ZYFXDM", "XQDM", "SKZC", "SKXQ",
                "JC", "JC"
            ]
        );
        assert_eq!(filters[8]["value"], "16,17");
        assert_eq!(filters[9]["value"], "1,3");
        assert_eq!(filters[10]["builder"], "lessEqual");
        assert_eq!(filters[11]["builder"], "moreEqual");
        assert_eq!(filters[12][1]["linkOpt"], "OR");
    }

    #[test]
    fn accepts_open_period_bounds_and_rejects_bad_options() {
        let parse = |s| Input::try_parse_from(["neu-jw", "--meeting-period", s]);
        assert_eq!(
            parse("-4").unwrap().filters.meeting_period.unwrap().min,
            None
        );
        assert_eq!(
            parse("3-").unwrap().filters.meeting_period.unwrap().max,
            None
        );
        for s in ["-", "5-4", "0", "1-25", "--1"] {
            assert!(parse(s).is_err());
        }
        assert!(Input::try_parse_from(["neu-jw", "--meeting-weekday", "1,8"]).is_err());
        assert!(Input::try_parse_from(["neu-jw", "--major", "A/B"]).is_err());
    }
}
