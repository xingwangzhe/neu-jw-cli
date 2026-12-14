mod calendar;
mod calendar_image;
mod class_list;
mod class_week;
mod home;
mod live;
mod paths;
mod room;
mod teacher;

use chrono::{Datelike, Days, NaiveDate, Weekday};
use clap::{CommandFactory, Parser, Subcommand, ValueEnum};
use clap_complete::{Generator, Shell};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeSet,
    fs::File,
    io::{self, Read, Write},
    path::{Path, PathBuf},
    process::ExitCode,
};

const INPUT_LIMIT: u64 = 32 * 1024 * 1024;

#[derive(Parser)]
#[command(name = "neu-jw", about, version)]
struct Args {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// 生成 Shell 自动补全脚本（输出到标准输出）
    Completions {
        #[arg(value_enum)]
        shell: Shell,
    },
    /// 打开专用窗口，手动登录学校后保存教务登录态
    Login,
    /// 使用培养方案列表验证本地登录态
    Status,
    /// 清除本地教务登录态
    Logout,
    /// 复用预先登录的教务会话，直接发起只读 HTTPS 查询
    Request(live::RequestArgs),
    /// 按班名查询包含指定日期的周一到周日的官方班级课表
    ClassWeek(class_week::Options),
    /// 按教务网页筛选并分页列出班级，取得代码后再查课表
    ClassList(class_list::ListOptions),
    /// 查询学校校历、教学周起止日期和当前周
    Calendar(calendar::Options),
    /// 按教务网页条件筛选并分页列出教室
    RoomList(room::ListOptions),
    /// 查询指定教室周一至周日的排课
    RoomWeek(room::WeekArgs),
    /// 按教务网页条件筛选并分页列出教师
    TeacherList(teacher::ListOptions),
    /// 查询指定教师周一至周日的排课
    TeacherWeek(teacher::WeekArgs),
    /// 离线读取 request 保存的原始 JSON，输出制表符分隔的表格
    Show {
        #[arg(value_enum)]
        query: live::Query,
        #[arg(long, default_value = "-", value_hint=clap::ValueHint::FilePath)]
        input: PathBuf,
    },
    /// Print verified official browser entry points without making any requests.
    Portal,
    /// List frontend-backed reference endpoints and their verification status (no network).
    Catalog {
        #[arg(long, value_enum, default_value = "text")]
        format: Format,
    },
    /// Inspect an explicitly supplied local export from a known home endpoint.
    Inspect {
        #[arg(value_enum)]
        kind: home::Dataset,
        #[arg(long, value_name = "FILE", default_value = "-", value_hint=clap::ValueHint::FilePath)]
        input: PathBuf,
        #[arg(long, value_enum, default_value = "text")]
        format: Format,
    },
    /// Convert an explicitly supplied NEU personal timetable API export to local schema v1.
    Normalize {
        #[arg(long, value_name = "FILE", default_value = "-", value_hint=clap::ValueHint::FilePath)]
        input: PathBuf,
        #[arg(long, value_name = "ID")]
        term: String,
        #[arg(long, value_name = "YYYY-MM-DD")]
        first_monday: NaiveDate,
    },
    /// Query a local, structured timetable. Use '-' to read stdin.
    Timetable {
        #[arg(long, value_name = "FILE", default_value = "-", value_hint=clap::ValueHint::FilePath)]
        input: PathBuf,
        #[arg(long, value_name = "YYYY-MM-DD", conflicts_with = "week")]
        date: Option<NaiveDate>,
        #[arg(long, value_name = "N", required_unless_present = "date")]
        week: Option<u16>,
        /// Require an exact administrative class match; reject personal exports.
        #[arg(long, value_name = "班级")]
        class: Option<String>,
        #[arg(long, value_enum, default_value = "text")]
        format: Format,
    },
}

#[derive(Clone, Copy, ValueEnum)]
enum Format {
    Text,
    Json,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Timetable {
    schema_version: u16,
    term: Term,
    scope: Scope,
    entries: Vec<Entry>,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Term {
    id: String,
    first_monday: NaiveDate,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
enum Scope {
    Personal,
    Class { name: String },
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Entry {
    course: String,
    code: Option<String>,
    teacher: Option<String>,
    campus: Option<String>,
    room: Option<String>,
    weekday: u8,
    start_period: u8,
    end_period: u8,
    weeks: Vec<u16>,
}

#[derive(Debug, Serialize)]
struct ResultSet<'a> {
    schema_version: u16,
    term: &'a Term,
    scope: &'a Scope,
    week: u16,
    query_date: Option<NaiveDate>,
    days: Vec<Day<'a>>,
}

#[derive(Debug, Serialize)]
struct Day<'a> {
    date: NaiveDate,
    weekday: u8,
    classes: Vec<Lesson<'a>>,
}

#[derive(Debug, Serialize)]
struct Lesson<'a> {
    course: &'a str,
    code: Option<&'a str>,
    teacher: Option<&'a str>,
    campus: Option<&'a str>,
    room: Option<&'a str>,
    start_period: u8,
    end_period: u8,
}

fn read_bytes(path: &Path) -> Result<Vec<u8>, Box<dyn std::error::Error>> {
    let reader: Box<dyn Read> = if path.as_os_str() == "-" {
        Box::new(io::stdin().lock())
    } else {
        Box::new(File::open(path)?)
    };
    let mut buf = Vec::new();
    reader.take(INPUT_LIMIT + 1).read_to_end(&mut buf)?;
    if buf.len() as u64 > INPUT_LIMIT {
        return Err("input exceeds 32 MiB".into());
    }
    Ok(buf)
}

fn read_input(path: &Path) -> Result<Timetable, Box<dyn std::error::Error>> {
    let table = serde_json::from_slice(&read_bytes(path)?).map_err(|e| {
        format!(
            "expected normalized NEU timetable JSON (schema_version=1), line {}, column {}; native API responses must be converted first",
            e.line(),
            e.column()
        )
    })?;
    Ok(table)
}

#[derive(Debug, Deserialize)]
struct RawSchedule {
    datas: RawDatas,
}

#[derive(Debug, Deserialize)]
struct RawDatas {
    #[serde(rename = "getMyScheduleDetail")]
    detail: RawDetail,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawDetail {
    arranged_list: Vec<RawEntry>,
}

#[derive(Debug, Deserialize)]
#[serde(untagged)]
enum Number {
    Integer(u8),
    String(String),
}

impl Number {
    fn parse(self) -> Option<u8> {
        match self {
            Self::Integer(n) => Some(n),
            Self::String(n) => n.trim().parse().ok(),
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawEntry {
    course_name: String,
    course_code: Option<String>,
    campus_name: Option<String>,
    place_name: Option<String>,
    day_of_week: Number,
    begin_section: Number,
    end_section: Number,
    #[serde(default)]
    title_week_teacher_classroom_detail: Option<Vec<String>>,
    #[serde(default)]
    cell_week_teacher_classroom_detail: Option<Vec<RawText>>,
}

#[derive(Debug, Deserialize)]
struct RawText {
    text: Option<String>,
}

#[derive(Clone, Copy)]
enum Parity {
    Any,
    Odd,
    Even,
}

fn parse_weeks(input: &str) -> Result<Vec<u16>, &'static str> {
    let input = input.trim();
    let (input, parity) = if let Some(s) = input
        .strip_suffix("(单)")
        .or_else(|| input.strip_suffix("（单）"))
    {
        (s, Parity::Odd)
    } else if let Some(s) = input
        .strip_suffix("(双)")
        .or_else(|| input.strip_suffix("（双）"))
    {
        (s, Parity::Even)
    } else {
        (input, Parity::Any)
    };
    let mut weeks = BTreeSet::new();
    for part in input.split([',', '，', '、']) {
        let part = part.trim().trim_end_matches('周').trim();
        let mut range = part.split(['-', '–', '—', '－', '~', '～']);
        let first = range
            .next()
            .and_then(|s| s.trim().parse::<u16>().ok())
            .ok_or("invalid week")?;
        let last = range
            .next()
            .map(|s| s.trim().parse::<u16>())
            .transpose()
            .map_err(|_| "invalid week range")?
            .unwrap_or(first);
        if range.next().is_some() || !(1..=60).contains(&first) || !(first..=60).contains(&last) {
            return Err("invalid week range");
        }
        weeks.extend((first..=last).filter(|w| match parity {
            Parity::Any => true,
            Parity::Odd => w % 2 == 1,
            Parity::Even => w % 2 == 0,
        }));
    }
    if weeks.is_empty() {
        return Err("empty week selection");
    }
    Ok(weeks.into_iter().collect())
}

fn nonblank(input: &str) -> Option<String> {
    let value = input.trim();
    (!value.is_empty()).then(|| value.to_owned())
}

struct Detail {
    weeks: Vec<u16>,
    teacher: Option<String>,
    room: Option<String>,
}

fn parse_detail(
    line: &str,
    campus: Option<&str>,
    room: Option<&str>,
) -> Result<Detail, &'static str> {
    // The date-bearing prefix ends at the final 周 in a run of localized week
    // tokens. Do not parse arbitrary words such as 周… in teacher/room names.
    let line = line.trim();
    let week_end = line
        .char_indices()
        .take_while(|&(_, c)| c.is_ascii_digit() || "周-–—－~～,，、()（）单双".contains(c))
        .filter(|&(_, c)| c == '周')
        .map(|(i, c)| i + c.len_utf8())
        .last()
        .ok_or("unsupported week/teacher/classroom detail")?;
    let rest = line[week_end..].trim_start();
    let (week_end, rest) = ["(单)", "(双)", "（单）", "（双）"]
        .iter()
        .find_map(|&p| {
            rest.strip_prefix(p)
                .map(|suffix| (line.len() - suffix.len(), suffix.trim_start()))
        })
        .unwrap_or((week_end, rest));
    let weeks = parse_weeks(&line[..week_end])?;
    let (teacher, actual_room) = match campus.and_then(|c| rest.split_once(c)) {
        Some((t, r)) => (nonblank(t), nonblank(r).or_else(|| room.and_then(nonblank))),
        None => {
            // Without an unambiguous campus boundary, keep only the separately
            // supplied room. Never mislabel unknown detail text as a teacher.
            (None, room.and_then(nonblank))
        }
    };
    Ok(Detail {
        weeks,
        teacher,
        room: actual_room,
    })
}

fn normalize(raw: RawSchedule, term: Term) -> Result<Timetable, String> {
    let mut entries = Vec::new();
    for (i, raw_entry) in raw.datas.detail.arranged_list.into_iter().enumerate() {
        let error = |reason: &str| format!("API timetable row {}: {reason}", i + 1);
        let weekday = match raw_entry.day_of_week.parse() {
            Some(d @ 1..=7) => d,
            _ => return Err(error("dayOfWeek must be 1..=7")),
        };
        let start_period = raw_entry
            .begin_section
            .parse()
            .ok_or_else(|| error("invalid beginSection"))?;
        let end_period = raw_entry
            .end_section
            .parse()
            .ok_or_else(|| error("invalid endSection"))?;
        let details = raw_entry
            .title_week_teacher_classroom_detail
            .unwrap_or_default();
        let mut details: Vec<String> = details
            .into_iter()
            .filter(|s| !s.trim().is_empty())
            .collect();
        if details.is_empty() {
            details.extend(
                raw_entry
                    .cell_week_teacher_classroom_detail
                    .unwrap_or_default()
                    .into_iter()
                    .filter_map(|s| s.text)
                    .filter(|s| !s.trim().is_empty()),
            );
        }
        if details.is_empty() {
            return Err(error("no week details; cannot assign dates"));
        }
        let campus = raw_entry.campus_name.as_deref().and_then(nonblank);
        for line in details {
            let Detail {
                weeks,
                teacher,
                room,
            } = parse_detail(&line, campus.as_deref(), raw_entry.place_name.as_deref())
                .map_err(error)?;
            entries.push(Entry {
                course: raw_entry.course_name.clone(),
                code: raw_entry.course_code.clone(),
                teacher,
                campus: campus.clone(),
                room,
                weekday,
                start_period,
                end_period,
                weeks,
            });
        }
    }
    let table = Timetable {
        schema_version: 1,
        term,
        scope: Scope::Personal,
        entries,
    };
    query(&table, None, Some(1))?;
    Ok(table)
}

fn query(
    table: &Timetable,
    date: Option<NaiveDate>,
    week: Option<u16>,
) -> Result<ResultSet<'_>, String> {
    if table.schema_version != 1 {
        return Err(format!(
            "unsupported schema_version {}",
            table.schema_version
        ));
    }
    if table.term.first_monday.weekday() != Weekday::Mon {
        return Err("term.first_monday must be Monday".into());
    }
    if table.term.id.trim().is_empty()
        || matches!(&table.scope, Scope::Class { name } if name.trim().is_empty())
    {
        return Err("term id and class scope name must not be empty".into());
    }
    for (i, entry) in table.entries.iter().enumerate() {
        if entry.course.trim().is_empty()
            || !(1..=7).contains(&entry.weekday)
            || !(1..=24).contains(&entry.start_period)
            || !(entry.start_period..=24).contains(&entry.end_period)
            || entry.weeks.is_empty()
            || entry.weeks.iter().any(|&w| !(1..=60).contains(&w))
        {
            return Err(format!("invalid timetable entry at index {i}"));
        }
    }
    let week_number = match (date, week) {
        (Some(d), None) => {
            let delta = d.signed_duration_since(table.term.first_monday).num_days();
            if !(0..420).contains(&delta) {
                return Err("date is outside the supported term week window".into());
            }
            (delta / 7 + 1) as u16
        }
        (None, Some(w @ 1..=60)) => w,
        _ => return Err("specify exactly one date or a week in 1..=60".into()),
    };
    let monday = table
        .term
        .first_monday
        .checked_add_days(Days::new(u64::from(week_number - 1) * 7))
        .ok_or("term date exceeds supported range")?;
    let mut days = Vec::new();
    for day in 1..=7_u8 {
        let day_date = monday
            .checked_add_days(Days::new(u64::from(day - 1)))
            .ok_or("day date exceeds supported range")?;
        if date.is_some_and(|selected| day_date != selected) {
            continue;
        }
        let mut classes: Vec<_> = table
            .entries
            .iter()
            .filter(|e| e.weekday == day && e.weeks.contains(&week_number))
            .map(|e| Lesson {
                course: &e.course,
                code: e.code.as_deref(),
                teacher: e.teacher.as_deref(),
                campus: e.campus.as_deref(),
                room: e.room.as_deref(),
                start_period: e.start_period,
                end_period: e.end_period,
            })
            .collect();
        classes.sort_by(|a, b| {
            (a.start_period, a.end_period, a.course, a.room).cmp(&(
                b.start_period,
                b.end_period,
                b.course,
                b.room,
            ))
        });
        days.push(Day {
            date: day_date,
            weekday: day,
            classes,
        });
    }
    Ok(ResultSet {
        schema_version: 1,
        term: &table.term,
        scope: &table.scope,
        week: week_number,
        query_date: date,
        days,
    })
}

fn plain(s: &str) -> String {
    s.chars()
        .map(|c| {
            if c.is_control() || matches!(c, '\u{2028}' | '\u{2029}') {
                ' '
            } else {
                c
            }
        })
        .collect()
}

fn write_output(
    result: &ResultSet<'_>,
    format: Format,
    mut out: impl Write,
) -> Result<(), Box<dyn std::error::Error>> {
    if let Format::Json = format {
        serde_json::to_writer_pretty(&mut out, result)?;
        writeln!(out)?;
        return Ok(());
    }
    let scope = match result.scope {
        Scope::Personal => "个人课表".into(),
        Scope::Class { name } => format!("班级课表：{}", plain(name)),
    };
    let weekday_labels = ["一", "二", "三", "四", "五", "六", "日"];
    writeln!(
        out,
        "{scope}｜{}｜第 {} 周",
        plain(&result.term.id),
        result.week
    )?;
    for day in &result.days {
        writeln!(
            out,
            "{} 周{}",
            day.date,
            weekday_labels[usize::from(day.weekday - 1)]
        )?;
        if day.classes.is_empty() {
            writeln!(out, "  输入数据无安排")?;
        }
        for lesson in &day.classes {
            let extras = [lesson.code, lesson.teacher, lesson.campus, lesson.room]
                .into_iter()
                .flatten()
                .filter(|s| !s.trim().is_empty())
                .map(plain)
                .collect::<Vec<_>>()
                .join(" · ");
            let period = if lesson.start_period == lesson.end_period {
                lesson.start_period.to_string()
            } else {
                format!("{}–{}", lesson.start_period, lesson.end_period)
            };
            write!(out, "  第 {period} 节  {}", plain(lesson.course))?;
            if !extras.is_empty() {
                write!(out, "｜{extras}")?;
            }
            writeln!(out)?;
        }
    }
    Ok(())
}

fn run() -> Result<(), Box<dyn std::error::Error>> {
    match Args::parse().command {
        Command::Completions { shell } => {
            let mut cmd = Args::command().bin_name("neu-jw");
            cmd.build();
            if shell == Shell::PowerShell {
                let mut script = Vec::new();
                shell.try_generate(&cmd, &mut script)?;
                let script = String::from_utf8(script)?.replacen(
                    "-CommandName 'neu-jw'",
                    "-CommandName 'neu-jw','neu-jw.exe'",
                    1,
                );
                io::stdout().lock().write_all(script.as_bytes())?;
            } else {
                shell.try_generate(&cmd, &mut io::stdout().lock())?;
            }
            Ok(())
        }
        Command::Login => live::auth("login"),
        Command::Status => live::auth("status"),
        Command::Logout => live::auth("logout"),
        Command::Request(args) => live::run(args, io::stdout().lock()),
        Command::RoomList(args) => room::list(args, io::stdout().lock()),
        Command::TeacherList(args) => teacher::list(args, io::stdout().lock()),
        Command::TeacherWeek(args) => teacher::week(args, io::stdout().lock()),
        Command::RoomWeek(args) => room::week(args, io::stdout().lock()),
        Command::Calendar(args) => calendar::run(args, io::stdout().lock()),
        Command::ClassList(args) => class_list::run(args, io::stdout().lock()),
        Command::ClassWeek(args) => class_week::run(args, io::stdout().lock()),
        Command::Show { query, input } => live::show(
            query,
            &serde_json::from_slice(&read_bytes(&input)?)?,
            io::stdout().lock(),
        ),
        Command::Portal => {
            let mut out = io::stdout().lock();
            writeln!(out, "教务首页 https://jwxt.neu.edu.cn/")?;
            writeln!(
                out,
                "我的课表 https://jwxt.neu.edu.cn/jwapp/sys/kbapp/*default/index.do#/wdkb"
            )?;
            writeln!(
                out,
                "全校课表查询 https://jwxt.neu.edu.cn/jwapp/sys/kbapp/*default/index.do#/qxkbcx"
            )?;
            Ok(())
        }
        Command::Catalog { format } => home::catalog(format, io::stdout().lock()),
        Command::Inspect {
            kind,
            input,
            format,
        } => home::inspect(kind, &read_bytes(&input)?, format, io::stdout().lock()),
        Command::Normalize {
            input,
            term,
            first_monday,
        } => {
            let input_bytes = read_bytes(&input)?;
            let raw: RawSchedule = serde_json::from_slice(&input_bytes).map_err(|e| {
                format!("expected NEU personal API export datas.getMyScheduleDetail.arrangedList, line {}, column {}", e.line(), e.column())
            })?;
            let table = normalize(
                raw,
                Term {
                    id: term,
                    first_monday,
                },
            )?;
            let mut out = io::stdout().lock();
            serde_json::to_writer_pretty(&mut out, &table)?;
            writeln!(out)?;
            Ok(())
        }
        Command::Timetable {
            input,
            date,
            week,
            class,
            format,
        } => {
            let table = read_input(&input)?;
            if let Some(expected) = class {
                match &table.scope {
                    Scope::Class { name } if name == &expected && !expected.trim().is_empty() => {}
                    _ => {
                        return Err(
                            "export is not the requested administrative class timetable".into()
                        );
                    }
                }
            }
            let result = query(&table, date, week)?;
            write_output(&result, format, io::stdout().lock())
        }
    }
}

fn main() -> ExitCode {
    if let Err(e) = run() {
        if e.downcast_ref::<io::Error>()
            .is_some_and(|e| e.kind() == io::ErrorKind::BrokenPipe)
            || e.downcast_ref::<serde_json::Error>()
                .and_then(serde_json::Error::io_error_kind)
                == Some(io::ErrorKind::BrokenPipe)
        {
            return ExitCode::SUCCESS;
        }
        eprintln!("neu-jw: {e}");
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}
