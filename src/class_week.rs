use super::{Format, class_list, live, plain};
use chrono::{DateTime, Datelike, Days, NaiveDate, NaiveTime};
use clap::Args;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::{
    collections::BTreeMap,
    error::Error,
    io::Write,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

#[derive(Args)]
pub(super) struct Options {
    /// Exact class name as displayed by NEU.
    #[arg(value_name = "CLASS_NAME", conflicts_with_all = ["class", "code"])]
    name: Option<String>,
    /// Exact class name; a compatibility alias for the positional class name.
    #[arg(long, value_name = "CLASS_NAME", conflicts_with = "code")]
    class: Option<String>,
    /// Official class code from class-list; use instead of the class name.
    #[arg(long, value_name = "CODE")]
    code: Option<String>,
    /// Academic term code; defaults to the term reported by NEU.
    #[arg(long)]
    term: Option<String>,
    #[command(flatten)]
    filters: class_list::Filters,
    #[command(flatten)]
    week: WeekOptions,
    /// Linux only: use a private mode-0600 file instead of the saved session.
    #[arg(long, value_hint=clap::ValueHint::FilePath)]
    session_file: Option<PathBuf>,
}

#[derive(Args)]
pub(super) struct WeekOptions {
    /// Any date in the output week (YYYY-MM-DD); defaults to today in UTC+08:00.
    #[arg(long)]
    date: Option<NaiveDate>,
    /// Limit the timetable to one weekday: Monday=1, Sunday=7.
    #[arg(long, value_parser = clap::value_parser!(u8).range(1..=7))]
    weekday: Option<u8>,
    /// Show timetable entries overlapping this period or range (e.g. 3 or 3-4).
    #[arg(long, value_name = "PERIOD")]
    period: Option<String>,
    /// Output format: text for reading, JSON for automation.
    #[arg(long, value_enum, default_value = "text")]
    format: Format,
}

pub(super) enum Action {
    Term,
    Weeks,
    Types,
    Lookup,
    RoomLookup,
    TeacherLookup,
    TeacherCampuses,
    Detail,
}

pub(super) enum Scope {
    Class,
    Room,
    Teacher,
}

pub(super) struct Target<'a> {
    pub scope: Scope,
    pub code: &'a str,
    pub name: &'a str,
    pub campuses: &'a [&'a str],
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SchoolWeek {
    serial_number: u16,
    start_date: String,
    end_date: String,
}

fn school_date(value: &str) -> Option<NaiveDate> {
    NaiveDate::parse_from_str(value.get(..10)?, "%Y-%m-%d").ok()
}

fn map_week_days(
    date: NaiveDate,
    weeks: &[SchoolWeek],
) -> Result<Vec<(NaiveDate, u16)>, Box<dyn Error>> {
    let monday = date
        .checked_sub_days(Days::new(date.weekday().num_days_from_monday().into()))
        .ok_or("date out of range")?;
    let calendar: Vec<_> = weeks
        .iter()
        .map(|w| {
            let first = school_date(&w.start_date).ok_or("invalid school week start")?;
            let last = school_date(&w.end_date).ok_or("invalid school week end")?;
            if first > last || w.serial_number == 0 {
                return Err("invalid school week range");
            }
            Ok((first, last, w.serial_number))
        })
        .collect::<Result<_, _>>()?;
    (0..7)
        .map(|d| {
            let day = monday
                .checked_add_days(Days::new(d))
                .ok_or("date out of range")?;
            let mut matched = calendar.iter().filter(|(a, b, _)| *a <= day && day <= *b);
            let week = matched
                .next()
                .ok_or("指定自然周有一天不在校方校历内；不把缺失数据当作无课")?
                .2;
            if matched.next().is_some() {
                return Err("校方校历日期重叠".into());
            }
            Ok((day, week))
        })
        .collect()
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ClassDetail {
    code: String,
    name: String,
    arranged_list: Vec<ClassSlot>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ClassSlot {
    course_name: String,
    day_of_week: u8,
    begin_section: u8,
    end_section: u8,
    place_name: Option<String>,
    campus_name: Option<String>,
    begin_time: Option<String>,
    end_time: Option<String>,
}

#[derive(Serialize)]
struct Day {
    date: NaiveDate,
    weekday: u32,
    school_week: u16,
    lessons: Vec<Lesson>,
}
#[derive(Serialize)]
struct Lesson {
    course: String,
    start_period: u8,
    end_period: u8,
    start_time: Option<String>,
    end_time: Option<String>,
    campus: Option<String>,
    room: Option<String>,
}

fn lessons(detail: &ClassDetail, day: NaiveDate) -> Vec<Lesson> {
    let weekday = day.weekday().number_from_monday() as u8;
    let valid_time = |t: &Option<String>| {
        t.as_ref()
            .filter(|s| NaiveTime::parse_from_str(s, "%H:%M").is_ok())
            .cloned()
    };
    let mut selected: Vec<_> = detail
        .arranged_list
        .iter()
        .filter(|s| s.day_of_week == weekday)
        .map(|s| Lesson {
            course: s.course_name.clone(),
            start_period: s.begin_section,
            end_period: s.end_section,
            start_time: valid_time(&s.begin_time),
            end_time: valid_time(&s.end_time),
            campus: s.campus_name.clone(),
            room: s.place_name.clone(),
        })
        .collect();
    selected.sort_by(|a, b| {
        (a.start_period, a.end_period, &a.course).cmp(&(b.start_period, b.end_period, &b.course))
    });
    selected
}

pub(super) fn parse_period(value: &str) -> Result<(u8, u8), &'static str> {
    let (start, end) = value.split_once('-').unwrap_or((value, value));
    match (start.parse::<u8>(), end.parse::<u8>()) {
        (Ok(a), Ok(b)) if (1..=24).contains(&a) && (a..=24).contains(&b) => Ok((a, b)),
        _ => Err("节次用 1–24 范围内的 N 或 N-M，不能倒序"),
    }
}

pub(super) fn official_code(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 64
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

pub(super) fn run(options: Options, output: impl Write) -> Result<(), Box<dyn Error>> {
    let name = options.name.or(options.class);
    let name = name.as_deref().map(str::trim);
    let code = options.code.as_deref();
    if name.is_none() && code.is_none() {
        return Err("先用 class-list 查看候选班级，再提供班名或 --code".into());
    }
    if name
        .is_some_and(|s| s.is_empty() || s.chars().count() > 200 || s.chars().any(char::is_control))
        || code.is_some_and(|s| !official_code(s))
    {
        return Err("班名或代码格式无效".into());
    }
    let session = options.session_file.as_deref();
    let term = class_list::term(options.term, session)?;
    let listing = options.filters.fetch(&term, name, code, 1, 2, session)?;
    let [row] = listing.rows.as_slice() else {
        return Err(format!(
            "班级列表匹配 {} 个班，请用 class-list 查看后按 --code 选择",
            listing.total_size
        )
        .into());
    };
    if listing.total_size != 1
        || name.is_some_and(|s| s != row.name)
        || code.is_some_and(|s| s != row.code)
        || !official_code(&row.code)
        || !official_code(&row.campus)
    {
        return Err("班级列表与指定身份不符，或结果不唯一。请用 class-list 核对".into());
    }
    render_week(
        Target {
            scope: Scope::Class,
            code: &row.code,
            name: &row.name,
            campuses: &[&row.campus],
        },
        &term,
        options.week,
        session,
        output,
    )
}

pub(super) fn render_week(
    target: Target<'_>,
    term: &str,
    options: WeekOptions,
    session: Option<&Path>,
    mut output: impl Write,
) -> Result<(), Box<dyn Error>> {
    let (permission, action, label, source, key) = match target.scope {
        Scope::Class => (
            "qxkbcx-bjkb",
            "bjlb",
            "班级课表",
            "neu-class-timetable",
            "class",
        ),
        Scope::Room => (
            "qxkbcx-jaskb",
            "jslb",
            "教室课表",
            "neu-room-timetable",
            "room",
        ),
        Scope::Teacher => (
            "qxkbcx-jskb",
            "lslb",
            "教师课表",
            "neu-teacher-timetable",
            "teacher",
        ),
    };
    let period = options.period.as_deref().map(parse_period).transpose()?;
    let date = match options.date {
        Some(d) => d,
        None => {
            let now = SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs();
            DateTime::from_timestamp(i64::try_from(now)? + 8 * 3600, 0)
                .ok_or("invalid system date")?
                .date_naive()
        }
    };
    let read = |action, params| live::class_read(action, params, session);
    let weeks = read(Action::Weeks, vec![("XNXQDM", term.to_owned())])?;
    let dates = map_week_days(
        date,
        &serde_json::from_value::<Vec<SchoolWeek>>(weeks["datas"]["getTermWeeks"].clone())?,
    )?;
    let types = read(Action::Types, vec![])?;
    let offer = types["datas"]["getScheduleTypeList"]
        .as_array()
        .and_then(|a| {
            a.iter().find(|r| {
                r["permission"] == permission && r["queryAction"] == action && r["name"] == label
            })
        })
        .ok_or("校方响应未提供指定的课表类型")?;
    let kind = offer["code"]
        .as_str()
        .filter(|s| official_code(s))
        .ok_or("课表类型无效")?;
    let mut details = BTreeMap::new();
    let mut days = Vec::with_capacity(7);
    for (day, week) in dates {
        if options
            .weekday
            .is_some_and(|w| u32::from(w) != day.weekday().number_from_monday())
        {
            continue;
        }
        let detail = match details.entry(week) {
            std::collections::btree_map::Entry::Occupied(e) => e.into_mut(),
            std::collections::btree_map::Entry::Vacant(e) => {
                let mut entries = Vec::with_capacity(target.campuses.len());
                for campus in target.campuses {
                    let response = read(
                        Action::Detail,
                        vec![
                            ("CODE", target.code.to_owned()),
                            ("KBLX", kind.to_owned()),
                            ("XNXQDM", term.to_owned()),
                            ("XQDM", (*campus).to_owned()),
                            ("ZC", week.to_string()),
                        ],
                    )?;
                    let d: ClassDetail =
                        serde_json::from_value(response["datas"]["getScheduleDetail"].clone())?;
                    if (d.name != target.name
                        && !(matches!(target.scope, Scope::Room | Scope::Teacher)
                            && d.name == format!("{}[{}]", target.name, target.code)))
                        || d.code != target.code
                    {
                        return Err("课表明细与列表身份不符，拒绝输出".into());
                    }
                    if d.arranged_list.iter().any(|s| {
                        !(1..=7).contains(&s.day_of_week)
                            || s.begin_section == 0
                            || s.end_section < s.begin_section
                            || s.course_name.trim().is_empty()
                    }) {
                        return Err("学校返回了无效的排课记录".into());
                    }
                    entries.push(d);
                }
                e.insert(entries)
            }
        };
        let mut selected: Vec<_> = detail
            .iter()
            .flat_map(|d| lessons(d, day))
            .filter(|s| period.is_none_or(|(a, b)| s.start_period <= b && s.end_period >= a))
            .collect();
        selected.sort_by(|a, b| {
            (a.start_period, a.end_period, &a.course, &a.campus, &a.room).cmp(&(
                b.start_period,
                b.end_period,
                &b.course,
                &b.campus,
                &b.room,
            ))
        });
        days.push(Day {
            date: day,
            weekday: day.weekday().number_from_monday(),
            school_week: week,
            lessons: selected,
        });
    }
    match options.format {
        Format::Json => {
            serde_json::to_writer_pretty(
                &mut output,
                &json!({"source":source,(key):target.name,"term":term,"days":days}),
            )?;
            writeln!(output)?;
        }
        Format::Text => {
            writeln!(output, "{}｜{}｜官方{}", plain(target.name), term, label)?;
            for day in days {
                let names = ["一", "二", "三", "四", "五", "六", "日"];
                writeln!(
                    output,
                    "{} 周{}（教学周 {}）",
                    day.date,
                    names[day.weekday as usize - 1],
                    day.school_week
                )?;
                if day.lessons.is_empty() {
                    writeln!(
                        output,
                        "  {}",
                        if period.is_some() {
                            "该节次无匹配排课"
                        } else {
                            "教务课表无已排课记录"
                        }
                    )?;
                }
                for s in day.lessons {
                    let time = s
                        .start_time
                        .zip(s.end_time)
                        .map(|(a, b)| format!(" {a}–{b}"))
                        .unwrap_or_default();
                    writeln!(
                        output,
                        "  第 {}–{} 节{}｜{}｜{} {}",
                        s.start_period,
                        s.end_period,
                        time,
                        plain(&s.course),
                        plain(s.campus.as_deref().unwrap_or("")),
                        plain(s.room.as_deref().unwrap_or(""))
                    )?;
                }
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn monday_to_sunday_can_span_two_official_weeks() {
        let weeks = [
            SchoolWeek {
                serial_number: 16,
                start_date: "2026-12-13 00:00:00".into(),
                end_date: "2026-12-19 23:59:59".into(),
            },
            SchoolWeek {
                serial_number: 17,
                start_date: "2026-12-20 00:00:00".into(),
                end_date: "2026-12-26 23:59:59".into(),
            },
        ];
        let date = NaiveDate::from_ymd_opt(2026, 12, 17).unwrap();
        let days = map_week_days(date, &weeks).unwrap();
        assert_eq!(days.len(), 7);
        assert_eq!(days[0].0.to_string(), "2026-12-14");
        assert!(days[..6].iter().all(|d| d.1 == 16));
        assert_eq!(days[6].1, 17);
        assert!(map_week_days(date, &weeks[..1]).is_err());
    }

    #[test]
    fn accepts_only_valid_period_filters() {
        assert_eq!(parse_period("3").unwrap(), (3, 3));
        assert_eq!(parse_period("5-8").unwrap(), (5, 8));
        for invalid in ["0", "24-25", "8-5", "1-2-3", ""] {
            assert!(parse_period(invalid).is_err());
        }
    }

    #[test]
    fn schools_weekday_encoding_is_monday_one_sunday_seven() {
        let detail: ClassDetail = serde_json::from_value(json!({"code":"fake","name":"示例",
        "arrangedList":[{"courseName":"周日演示","dayOfWeek":7,"beginSection":3,"endSection":4}]}))
        .unwrap();
        let monday = NaiveDate::from_ymd_opt(2026, 12, 14).unwrap();
        assert!(lessons(&detail, monday).is_empty());
        assert_eq!(
            lessons(&detail, monday + Days::new(6))[0].course,
            "周日演示"
        );
    }
}
