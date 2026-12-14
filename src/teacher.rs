use super::{
    Format,
    class_list::{PeriodRange, code, join, nonempty, parse_range, setting, term},
    class_week::{Action, Scope, Target, WeekOptions, render_week},
    live, plain,
};
use clap::{Args, ValueEnum};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::BTreeSet,
    error::Error,
    io::Write,
    path::{Path, PathBuf},
};

#[derive(Clone, Copy, ValueEnum)]
enum YesNo {
    Yes,
    No,
}

fn flags(values: &[YesNo]) -> String {
    values
        .iter()
        .map(|b| match b {
            YesNo::Yes => "1",
            YesNo::No => "0",
        })
        .collect::<Vec<_>>()
        .join(",")
}

#[derive(Args, Default)]
struct Filters {
    /// Filter by scheduled status; use yes, no, or a comma-separated list.
    #[arg(long, value_enum, value_delimiter = ',')]
    scheduled: Vec<YesNo>,
    /// Match staff codes containing this text.
    #[arg(long, value_parser=nonempty)]
    code_contains: Option<String>,
    /// Match teacher names containing this text.
    #[arg(long, value_parser=nonempty)]
    name_contains: Option<String>,
    /// Filter by department code; use commas for multiple codes.
    #[arg(long, value_delimiter=',', value_parser=code)]
    unit: Vec<String>,
    /// Filter by professional title code; use commas for multiple codes.
    #[arg(long, value_delimiter=',', value_parser=code)]
    title: Vec<String>,
    /// Filter records by teaching week; use commas for multiple weeks.
    #[arg(long="teaching-week", value_delimiter=',', value_parser=clap::value_parser!(u16).range(1..))]
    weeks: Vec<u16>,
    /// Filter records by weekday (Monday=1, Sunday=7); use commas for multiple days.
    #[arg(long="meeting-weekday", value_delimiter=',', value_parser=clap::value_parser!(u8).range(1..=7))]
    weekdays: Vec<u8>,
    /// Filter records by period. Use N, N-M, N- for a minimum, or -M for a maximum.
    #[arg(long, allow_hyphen_values=true, value_parser=parse_range)]
    meeting_period: Option<PeriodRange>,
    /// Filter by NEU gender code; use commas for multiple codes.
    #[arg(long, value_delimiter=',', value_parser=code)]
    gender: Vec<String>,
    /// Filter by external appointment status; use yes, no, or comma-separated values.
    #[arg(long, value_enum, value_delimiter = ',')]
    external: Vec<YesNo>,
    /// Match a staff code or teacher name containing this keyword.
    #[arg(long, value_parser=nonempty)]
    keyword: Option<String>,
}

#[derive(Args)]
pub(super) struct ListOptions {
    /// Match one official staff code exactly.
    #[arg(long, value_parser=code)]
    code: Option<String>,
    #[command(flatten)]
    filters: Filters,
    /// Academic term code (e.g. 2026-2027-1); defaults to the current term.
    #[arg(long, value_parser=code)]
    term: Option<String>,
    /// Page number, starting at 1.
    #[arg(long, default_value_t=1, value_parser=clap::value_parser!(u32).range(1..))]
    page: u32,
    /// Number of records per page (1-100).
    #[arg(long, default_value_t=10, value_parser=clap::value_parser!(u32).range(1..=100))]
    page_size: u32,
    /// Output format: text for reading, JSON for automation.
    #[arg(long, value_enum, default_value = "text")]
    format: Format,
    /// Linux only: use a private mode-0600 file instead of the saved session.
    #[arg(long, value_hint=clap::ValueHint::FilePath)]
    session_file: Option<PathBuf>,
}

#[derive(Args)]
pub(super) struct WeekArgs {
    /// Exact teacher name; use --code if the name is ambiguous.
    #[arg(value_name="TEACHER_NAME", required_unless_present="code", conflicts_with="code", value_parser=nonempty)]
    name: Option<String>,
    /// Official staff code returned by teacher-list.
    #[arg(long, value_parser=code)]
    code: Option<String>,
    /// Academic term code (e.g. 2026-2027-1); defaults to the current term.
    #[arg(long, value_parser=code)]
    term: Option<String>,
    /// Limit output to this campus code; otherwise include all scheduled campuses.
    #[arg(long, value_parser=code)]
    campus: Option<String>,
    #[command(flatten)]
    week: WeekOptions,
    #[command(flatten)]
    filters: Filters,
    /// Linux only: use a private mode-0600 file instead of the saved session.
    #[arg(long, value_hint=clap::ValueHint::FilePath)]
    session_file: Option<PathBuf>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Listing {
    total_size: usize,
    page_number: u32,
    page_size: u32,
    rows: Vec<Teacher>,
}

#[derive(Deserialize, Serialize)]
struct Teacher {
    #[serde(rename(deserialize = "XM"))]
    name: String,
    #[serde(rename(deserialize = "CODE"))]
    code: String,
    #[serde(rename(deserialize = "SZDWDM"))]
    unit: Option<String>,
    #[serde(rename(deserialize = "SZDWDM_DISPLAY"))]
    unit_name: Option<String>,
    #[serde(rename(deserialize = "ZYJSZWDM"))]
    title: Option<String>,
    #[serde(rename(deserialize = "ZYJSZWDM_DISPLAY"))]
    title_name: Option<String>,
    #[serde(rename(deserialize = "XBDM"))]
    gender: Option<String>,
    #[serde(rename(deserialize = "XBDM_DISPLAY"))]
    gender_name: Option<String>,
    #[serde(rename(deserialize = "SFWP_DISPLAY"))]
    external: Option<String>,
    #[serde(rename(deserialize = "SFPK_DISPLAY"))]
    scheduled: Option<String>,
    #[serde(rename(deserialize = "SFPK"), skip_serializing)]
    scheduled_code: Option<String>,
}

impl Filters {
    fn clauses(&self, name: Option<&str>, code: Option<&str>) -> Vec<Value> {
        let mut filters = Vec::new();
        for (field, label, op, v) in [
            ("CODE", "教工号", "equal", code),
            ("CODE", "教工号", "include", self.code_contains.as_deref()),
            ("XM", "教师名", "equal", name),
            ("XM", "教师名", "include", self.name_contains.as_deref()),
        ] {
            if let Some(s) = v {
                filters.push(setting(field, label, "cbl_String", op, s));
            }
        }
        for (field, label, v) in [
            ("SFPK", "是否存在排课", flags(&self.scheduled)),
            ("SZDWDM", "所在单位", join(&self.unit)),
            ("ZYJSZWDM", "职称", join(&self.title)),
            ("SKZC", "上课周次", join(&self.weeks)),
            ("SKXQ", "上课星期", join(&self.weekdays)),
            ("XBDM", "性别", join(&self.gender)),
            ("SFWP", "是否外聘", flags(&self.external)),
        ] {
            if !v.is_empty() {
                filters.push(setting(field, label, "cbl_m_List", "m_value_equal", &v));
            }
        }
        if let Some(r) = &self.meeting_period {
            if let Some(n) = r.max {
                filters.push(setting(
                    "JC",
                    "节次",
                    "cbl_Other",
                    "lessEqual",
                    &n.to_string(),
                ));
            }
            if let Some(n) = r.min {
                filters.push(setting(
                    "JC",
                    "节次",
                    "cbl_String",
                    "moreEqual",
                    &n.to_string(),
                ));
            }
        }
        if let Some(s) = self.keyword.as_deref() {
            filters.push(json!([
                {"name":"CODE","caption":"教工号","builder":"include","linkOpt":"AND","value":s},
                {"name":"XM","caption":"教师名","builder":"include","linkOpt":"OR","value":s}
            ]));
        }
        filters
    }

    fn fetch(
        &self,
        term: &str,
        name: Option<&str>,
        code: Option<&str>,
        page: u32,
        size: u32,
        session: Option<&Path>,
    ) -> Result<Listing, Box<dyn Error>> {
        let mut filters = self.clauses(name, code);
        let mut form = vec![
            ("XNXQDM", term.to_owned()),
            ("pageNumber", page.to_string()),
            ("pageSize", size.to_string()),
        ];
        if !filters.is_empty() {
            filters.push(json!({"name":"XNXQDM","value":term,"linkOpt":"AND","builder":"equal"}));
            form.push(("querySetting", serde_json::to_string(&filters)?));
        }
        let mut data = live::class_read(Action::TeacherLookup, form, session)?;
        let result: Listing = serde_json::from_value(data["datas"]["lslb"].take())?;
        if result.page_number != page
            || result.page_size != size
            || result.rows.len() > size as usize
            || result.rows.len() > result.total_size
        {
            return Err("校方返回的教师分页数据不一致".into());
        }
        Ok(result)
    }
}

fn field(code: Option<&str>, name: Option<&str>) -> String {
    match (
        code.filter(|x| !x.is_empty()),
        name.filter(|x| !x.is_empty()),
    ) {
        (Some(c), Some(n)) => format!("{} ({})", plain(n), plain(c)),
        (Some(c), None) => plain(c),
        (None, Some(n)) => plain(n),
        _ => "-".into(),
    }
}

pub(super) fn list(args: ListOptions, mut out: impl Write) -> Result<(), Box<dyn Error>> {
    let session = args.session_file.as_deref();
    let term = term(args.term, session)?;
    let list = args.filters.fetch(
        &term,
        None,
        args.code.as_deref(),
        args.page,
        args.page_size,
        session,
    )?;
    match args.format {
        Format::Json => {
            serde_json::to_writer_pretty(
                &mut out,
                &json!({"term":term,"page":list.page_number,"page_size":list.page_size,"total":list.total_size,"teachers":list.rows}),
            )?;
            writeln!(out)?;
        }
        Format::Text => {
            writeln!(
                out,
                "{term}｜第 {} 页｜每页 {} 条｜共 {} 位教师",
                list.page_number, list.page_size, list.total_size
            )?;
            writeln!(out, "教工号\t教师名\t所在单位\t职称\t性别\t是否外聘\t排课")?;
            for t in list.rows {
                writeln!(
                    out,
                    "{}",
                    [
                        plain(&t.code),
                        plain(&t.name),
                        field(t.unit.as_deref(), t.unit_name.as_deref()),
                        field(t.title.as_deref(), t.title_name.as_deref()),
                        field(t.gender.as_deref(), t.gender_name.as_deref()),
                        field(None, t.external.as_deref()),
                        field(None, t.scheduled.as_deref())
                    ]
                    .join("\t")
                )?;
            }
        }
    }
    Ok(())
}

#[derive(Deserialize)]
struct Campus {
    id: String,
}

fn select_campuses<'a>(
    available: &'a [Campus],
    specified: Option<&str>,
    has_schedule: Option<&str>,
) -> Result<Vec<&'a str>, Box<dyn Error>> {
    let campuses = available
        .iter()
        .map(|r| r.id.as_str())
        .collect::<BTreeSet<_>>();
    if campuses.iter().any(|s| code(s).is_err()) {
        return Err("校方返回了无效的排课校区代码".into());
    }
    if let Some(id) = specified {
        return campuses
            .get(id)
            .copied()
            .map(|s| vec![s])
            .ok_or_else(|| "指定校区不在该教师的官方排课校区列表中".into());
    }
    if campuses.is_empty() && has_schedule != Some("0") {
        return Err("未获取到排课校区，无法确认空课表".into());
    }
    Ok(campuses.into_iter().collect())
}

pub(super) fn week(args: WeekArgs, out: impl Write) -> Result<(), Box<dyn Error>> {
    let session = args.session_file.as_deref();
    let term = term(args.term, session)?;
    let name = args.name.as_deref();
    let id = args.code.as_deref();
    let list = args.filters.fetch(&term, name, id, 1, 2, session)?;
    let [teacher] = list.rows.as_slice() else {
        return Err(format!(
            "教师列表匹配 {} 条，请用 teacher-list 核对并按 --code 选择",
            list.total_size
        )
        .into());
    };
    if list.total_size != 1
        || id.is_some_and(|s| s != teacher.code)
        || name.is_some_and(|s| s != teacher.name)
        || code(&teacher.code).is_err()
    {
        return Err("教师列表不唯一或与指定身份不符".into());
    }
    let mut response = live::class_read(
        Action::TeacherCampuses,
        vec![
            ("XNXQDM", term.clone()),
            ("CODE", teacher.code.clone()),
            ("KBLX", "02".into()),
        ],
        session,
    )?;
    let available: Vec<Campus> =
        serde_json::from_value(response["datas"]["getMyScheduledCampus"].take())?;
    let campus = select_campuses(
        &available,
        args.campus.as_deref(),
        teacher.scheduled_code.as_deref(),
    )?;
    render_week(
        Target {
            scope: Scope::Teacher,
            code: &teacher.code,
            name: &teacher.name,
            campuses: &campus,
        },
        &term,
        args.week,
        session,
        out,
    )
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
    fn maps_teacher_filters_and_keyword_group() {
        let parsed = Input::try_parse_from([
            "teacher-list",
            "--scheduled",
            "yes",
            "--code-contains",
            "T0",
            "--name-contains",
            "示例",
            "--unit",
            "U1,U2",
            "--title",
            "T1",
            "--teaching-week",
            "16,17",
            "--meeting-weekday",
            "1,2",
            "--meeting-period",
            "3-4",
            "--gender",
            "1",
            "--external",
            "no",
            "--keyword",
            "关键词",
        ])
        .unwrap();
        let filters = parsed.filters.clauses(None, None);
        let fields: Vec<_> = filters.iter().filter_map(|x| x["name"].as_str()).collect();
        assert_eq!(
            fields,
            [
                "CODE", "XM", "SFPK", "SZDWDM", "ZYJSZWDM", "SKZC", "SKXQ", "XBDM", "SFWP", "JC",
                "JC"
            ]
        );
        assert_eq!(filters[3]["value"], "U1,U2");
        assert_eq!(filters[8]["value"], "0");
        assert_eq!(filters[9]["builder"], "lessEqual");
        assert_eq!(filters[10]["builder"], "moreEqual");
        assert_eq!(filters[11][1]["linkOpt"], "OR");
        assert!(
            Input::try_parse_from(["teacher-list"])
                .unwrap()
                .filters
                .clauses(None, None)
                .is_empty()
        );
    }

    #[test]
    fn uses_all_reported_campuses_and_never_guesses_one() {
        let options = ["01", "00", "01"].map(|s| Campus { id: s.into() });
        assert_eq!(
            select_campuses(&options, None, Some("1")).unwrap(),
            ["00", "01"]
        );
        assert_eq!(
            select_campuses(&options, Some("01"), Some("1")).unwrap(),
            ["01"]
        );
        assert!(select_campuses(&options, Some("99"), Some("1")).is_err());
        assert!(select_campuses(&[], None, Some("1")).is_err());
        assert!(select_campuses(&[], None, None).is_err());
        assert!(select_campuses(&[], None, Some("0")).unwrap().is_empty());
    }
}
