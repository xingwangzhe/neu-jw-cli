mod academic_report;
mod bell_times;
mod calendar;
mod calendar_image;
mod class_list;
mod class_week;
mod exams;
mod free_rooms;
mod grades;
mod home;
mod live;
mod messages;
mod paths;
mod reference;
mod room;
mod study_plans;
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
#[command(
    name = "neu-jw",
    about = "Read-only Northeastern University timetable, exam and calendar queries.",
    after_long_help = "Run neu-jw <command> --help for arguments and examples.
Use --format json where available for automation.",
    version,
    arg_required_else_help = true
)]
struct Args {
    /// Install all shipped reference JSON files into the user configuration directory without network access.
    #[arg(long, conflicts_with = "refresh")]
    init_cache: bool,
    /// Refresh every stable reference dataset. Does not fetch or cache private records.
    #[arg(long)]
    refresh: bool,
    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Subcommand)]
enum Command {
    /// Write a shell-completion script to standard output.
    Completions {
        #[arg(value_enum)]
        shell: Shell,
    },
    /// Sign in to NEU in a dedicated window of the default browser.
    Login {
        /// Print the chosen browser as JSON without opening a window or accessing login state.
        #[arg(long)]
        browser_info: bool,
        /// Override with an absolute path to an installed browser executable.
        #[arg(long, value_hint=clap::ValueHint::FilePath)]
        browser_path: Option<PathBuf>,
    },
    /// Check whether the saved session can access NEU.
    Status,
    /// Remove only the local NEU session saved by this CLI.
    Logout,
    /// Run an allow-listed read-only NEU query using the saved session.
    #[command(
        after_long_help = "Examples:\n  neu-jw request term\n  neu-jw request term-weeks --term 2026-2027-1\n  neu-jw request plans --page 1 --table\nUse neu-jw request <QUERY> --help for query-specific options, or neu-jw catalog --format json to discover each query and its allowed fields."
    )]
    Request(live::RequestArgs),
    /// Show the official Monday-to-Sunday timetable for a selected class.
    #[command(
        after_long_help = "Select one class by exact name or --code (see class-list).\nExample: neu-jw class-week --code DEMO_CLASS --weekday 1 --format json\n--meeting-* filters class selection; --weekday and --period filter the schedule output."
    )]
    ClassWeek(class_week::Options),
    /// Filter and page through classes to find their timetable codes.
    #[command(
        after_long_help = "All filters are optional and run before pagination.\nExample: neu-jw class-list --grade 2023 --page 1 --format json\nPass the returned code to neu-jw class-week --code."
    )]
    ClassList(class_list::ListOptions),
    /// Show NEU teaching weeks or read the public calendar image.
    #[command(
        after_long_help = "Examples:\n  neu-jw calendar --today --format json\n  neu-jw calendar --term 2026-2027-2 --week 1\n  neu-jw calendar --official --date 2027-01-01\nUse --official --image FILE to run OCR offline. Red weekdays are not confirmed leave."
    )]
    Calendar(calendar::Options),
    /// Read announcements, received manual messages, and system messages with cached attachments.
    #[command(
        after_long_help = "Examples:\n  neu-jw messages --format json\n  neu-jw messages --kind system --list-only\n  neu-jw messages --kind announcement --title KEYWORD --no-download\nReads the account's message lists without marking messages read. Off-site links are reported, not fetched."
    )]
    Messages(messages::Options),
    /// Show personal grades, GPA, rank, recognized grades and available component scores.
    #[command(
        after_long_help = "Examples:\n  neu-jw grades --list-terms\n  neu-jw grades --term 2023-2024-1 --course-code COURSE_CODE --details --format json\n  neu-jw grades --all-terms --all-rows --sort term\n  neu-jw grades --recognized --format json\nReads existing grades only. It does not evaluate courses or submit a grade review."
    )]
    Grades(grades::Options),
    /// Read the signed-in student's academic monitoring report and individual courses.
    #[command(
        after_long_help = "Examples:\n  neu-jw academic-report --list-plans\n  neu-jw academic-report --section summary,groups,courses --format json\n  neu-jw academic-report --section courses --term 2026-2027-1 --course COURSE_CODE\nReads the last report calculated by NEU; does not recalculate or change the student account."
    )]
    AcademicReport(academic_report::Options),
    /// Read all accessible study plans, including requirements, course groups and courses.
    #[command(
        after_long_help = "Examples:\n  neu-jw study-plans --format json\n  neu-jw study-plans --plan-code CODE --format json\nJSON is always an array. Only plans listed for the signed-in account can be selected."
    )]
    StudyPlans(study_plans::Options),
    /// Show scheduled and unscheduled exams for the signed-in student.
    #[command(
        after_long_help = "Uses the full My Exams page, not the homepage summary. With no --term, NEU determines the current term.\nExample: neu-jw exams --term 2025-2026-2 --format json"
    )]
    Exams(exams::Options),
    /// Show class start and end times by campus and numbered period.
    #[command(
        after_long_help = "Uses the NEU homepage with a 3-second online budget; falls back to the bundled snapshot. No term is required.\nExamples:\n  neu-jw bell-times\n  neu-jw bell-times --campus CAMPUS_NAME --period 3-4 --format json"
    )]
    BellTimes(bell_times::Options),
    /// Search the school's student free-room listings by date and period.
    #[command(
        after_long_help = "Examples:\n  neu-jw free-rooms --list-values buildings\n  neu-jw free-rooms --campus 01 --building 0105 --period 5-6 --format json\nThis is a read-only search, not a room reservation."
    )]
    FreeRooms(free_rooms::Options),
    /// Filter and page through classrooms.
    #[command(
        after_long_help = "All filters are optional and run before pagination.\nExample: neu-jw room-list --campus 00 --capacity 30-60 --format json\nPass the returned code to neu-jw room-week --code."
    )]
    RoomList(room::ListOptions),
    /// Search the cached classroom inventory (without schedules or availability).
    RoomDirectory(room::DirectoryOptions),
    /// Show the Monday-to-Sunday schedule for a selected classroom.
    #[command(
        after_long_help = "Choose one classroom by its exact name or --code (see room-list).\nExample: neu-jw room-week --code 000081A05 --date 2026-12-14 --format json"
    )]
    RoomWeek(room::WeekArgs),
    /// Filter and page through teachers.
    #[command(
        after_long_help = "All filters are optional and run before pagination.\nExample: neu-jw teacher-list --unit 37 --scheduled yes --format json\nPass the returned staff code to neu-jw teacher-week --code."
    )]
    TeacherList(teacher::ListOptions),
    /// Show the Monday-to-Sunday timetable for a selected teacher.
    #[command(
        after_long_help = "Choose one teacher by exact name or --code (see teacher-list).\nExample: neu-jw teacher-week --code STAFF_CODE --campus 01 --format json\nOmit --campus to include every campus where NEU lists that teacher."
    )]
    TeacherWeek(teacher::WeekArgs),
    /// Read a saved request JSON response and emit a TSV table offline.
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
        /// Output format. Use json for machine-readable records.
        #[arg(long, value_enum, default_value = "text")]
        format: Format,
    },
    /// Inspect an explicitly supplied local export from a known home endpoint.
    Inspect {
        #[arg(value_enum)]
        kind: home::Dataset,
        /// Read a UTF-8 JSON file; use - for standard input.
        #[arg(long, value_name = "FILE", default_value = "-", value_hint=clap::ValueHint::FilePath)]
        input: PathBuf,
        /// Output format. Use json for machine-readable records.
        #[arg(long, value_enum, default_value = "text")]
        format: Format,
    },
    /// Convert an explicitly supplied NEU personal timetable API export to local schema v1.
    Normalize {
        /// Read a UTF-8 JSON file; use - for standard input.
        #[arg(long, value_name = "FILE", default_value = "-", value_hint=clap::ValueHint::FilePath)]
        input: PathBuf,
        /// Academic term identifier to record in the normalized file.
        #[arg(long, value_name = "ID")]
        term: String,
        /// Monday of teaching week 1, verified against the source calendar.
        #[arg(long, value_name = "YYYY-MM-DD")]
        first_monday: NaiveDate,
    },
    /// Query a local, structured timetable. Use '-' to read stdin.
    Timetable {
        /// Read a UTF-8 JSON file; use - for standard input.
        #[arg(long, value_name = "FILE", default_value = "-", value_hint=clap::ValueHint::FilePath)]
        input: PathBuf,
        /// Show entries on one calendar date; mutually exclusive with --week.
        #[arg(long, value_name = "YYYY-MM-DD", conflicts_with = "week")]
        date: Option<NaiveDate>,
        /// Show the numbered week in the offline file; required unless --date is set.
        #[arg(long, value_name = "N", required_unless_present = "date")]
        week: Option<u16>,
        /// Require an exact administrative class match; reject personal exports.
        #[arg(long, value_name = "CLASS")]
        class: Option<String>,
        /// Output format. Use json for machine-readable records.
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
    let args = std::env::args_os().collect::<Vec<_>>();
    if live::query_help(&args, io::stdout().lock())? {
        return Ok(());
    }
    let args = Args::parse_from(args);
    if args.init_cache {
        if args.command.is_some() {
            return Err("--init-cache is a root option".into());
        }
        return reference::init(io::stdout().lock());
    }
    if args.refresh {
        if args.command.is_some() {
            return Err("Use --refresh after a subcommand for a targeted refresh".into());
        }
        return reference::refresh_all(io::stdout().lock());
    }
    let command = args.command.ok_or("Provide a command or --refresh")?;
    let mut stdout = io::BufWriter::with_capacity(32 * 1024, io::stdout().lock());
    let out = &mut stdout;
    match command {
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
                out.write_all(script.as_bytes())?;
            } else {
                shell.try_generate(&cmd, out)?;
            }
            Ok(())
        }
        Command::Login {
            browser_info,
            browser_path,
        } => live::login(browser_info, browser_path.as_deref()),
        Command::Status => live::auth("status"),
        Command::Logout => live::auth("logout"),
        Command::Request(args) => live::run(args, out),
        Command::FreeRooms(args) => free_rooms::run(args, out),
        Command::RoomList(args) => room::list(args, out),
        Command::RoomDirectory(args) => room::directory(args, out),
        Command::TeacherList(args) => teacher::list(args, out),
        Command::TeacherWeek(args) => teacher::week(args, out),
        Command::RoomWeek(args) => room::week(args, out),
        Command::Calendar(args) => calendar::run(args, out),
        Command::Messages(args) => messages::run(args, out),
        Command::Grades(args) => grades::run(args, out),
        Command::AcademicReport(args) => academic_report::run(args, out),
        Command::StudyPlans(args) => study_plans::run(args, out),
        Command::Exams(args) => exams::run(args, out),
        Command::BellTimes(args) => bell_times::run(args, out),
        Command::ClassList(args) => class_list::run(args, out),
        Command::ClassWeek(args) => class_week::run(args, out),
        Command::Show { query, input } => {
            live::show(query, &serde_json::from_slice(&read_bytes(&input)?)?, out)
        }
        Command::Portal => {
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
        Command::Catalog { format } => home::catalog(format, out),
        Command::Inspect {
            kind,
            input,
            format,
        } => home::inspect(kind, &read_bytes(&input)?, format, out),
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
            serde_json::to_writer_pretty(&mut *out, &table)?;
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
            write_output(&result, format, out)
        }
    }?;
    stdout.flush()?;
    Ok(())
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

#[cfg(test)]
mod help_gate_tests {
    use super::*;

    fn check_help_tree(command: &clap::Command) -> Result<(), String> {
        fn layers(node: &clap::Command, parents: &[String], paths: &mut Vec<Vec<String>>) {
            paths.push(parents.to_vec());
            for child in node
                .get_subcommands()
                .filter(|cmd| cmd.get_name() != "help")
            {
                let mut path = parents.to_vec();
                path.push(child.get_name().to_owned());
                layers(child, &path, paths);
            }
            // These positional enums select a documented query or dataset;
            // their help must be readable without the usual required inputs.
            if matches!(node.get_name(), "request" | "show" | "inspect") {
                for arg in node.get_positionals() {
                    for choice in arg
                        .get_possible_values()
                        .iter()
                        .filter(|v| !v.is_hide_set())
                    {
                        let mut path = parents.to_vec();
                        path.push(choice.get_name().to_owned());
                        paths.push(path);
                    }
                }
            }
        }

        let mut paths = Vec::new();
        layers(command, &[command.get_name().to_owned()], &mut paths);
        for path in paths {
            let display = path.join(" ");
            let args = path.into_iter().chain(["--help".to_owned()]);
            match command.clone().try_get_matches_from(args) {
                Err(err) if err.kind() == clap::error::ErrorKind::DisplayHelp => {
                    let output = err.to_string();
                    if !(output.contains("Usage:") && output.contains("--help")) {
                        return Err(format!("{display}: missing usage or --help option"));
                    }
                }
                _ => {
                    return Err(format!(
                        "{display}: --help must print help and exit successfully"
                    ));
                }
            }
        }
        Ok(())
    }

    #[test]
    fn help_gate_covers_all_clap_layers() {
        check_help_tree(&Args::command()).unwrap();
    }

    #[test]
    fn help_gate_rejects_a_missing_nested_help_option() {
        let command = clap::Command::new("demo").subcommand(
            clap::Command::new("outer")
                .subcommand(clap::Command::new("inner").disable_help_flag(true)),
        );
        let failure = check_help_tree(&command).unwrap_err();
        assert!(failure.contains("demo outer inner"), "{failure}");
    }
}
