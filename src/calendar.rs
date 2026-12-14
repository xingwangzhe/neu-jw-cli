use super::{Format, class_list, class_week::Action, live, plain, reference};
use chrono::{DateTime, NaiveDate, NaiveDateTime};
use clap::Args;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::{error::Error, io::Write, path::PathBuf, time::SystemTime};

#[derive(Args)]
pub(super) struct Options {
    /// Read the public NEU calendar image using OCR; no sign-in required.
    #[arg(long, conflicts_with_all=["term","week","session_file"])]
    official: bool,
    /// Read a saved JPEG or PNG without network access. Requires --official.
    #[arg(long, requires = "official", conflicts_with_all=["refresh","offline"], value_name = "FILE", value_hint=clap::ValueHint::FilePath)]
    image: Option<PathBuf>,
    /// Academic term code (e.g. 2026-2027-1); defaults to the current term.
    #[arg(long, value_parser=class_list::code)]
    term: Option<String>,
    /// Show the week containing this YYYY-MM-DD date, or classify the day with --official.
    #[arg(long, conflicts_with_all=["week","today"])]
    date: Option<NaiveDate>,
    /// Show one numbered teaching week (authenticated calendar only).
    #[arg(long, conflicts_with="today", value_parser=clap::value_parser!(u16).range(1..))]
    week: Option<u16>,
    /// Select today in China Standard Time (UTC+08:00).
    #[arg(long)]
    today: bool,
    #[command(flatten)]
    cache: reference::Flags,
    /// Output format: text for reading, JSON for automation.
    #[arg(long, value_enum, default_value = "text")]
    format: Format,
    /// Linux only: use a private mode-0600 file instead of the saved session.
    #[arg(long, value_hint=clap::ValueHint::FilePath)]
    session_file: Option<PathBuf>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SchoolWeek {
    serial_number: u16,
    name: String,
    start_date: String,
    end_date: String,
    cur_week: bool,
    term: String,
}

#[derive(Serialize, Deserialize)]
struct Week {
    number: u16,
    name: String,
    start_date: NaiveDate,
    end_date: NaiveDate,
    is_current: bool,
}

fn school_date(value: &str) -> Result<NaiveDate, Box<dyn Error>> {
    if let Ok(date) = NaiveDate::parse_from_str(value, "%Y-%m-%d") {
        return Ok(date);
    }
    Ok(NaiveDateTime::parse_from_str(value, "%Y-%m-%d %H:%M:%S")?.date())
}

fn checked_weeks(raw: Vec<SchoolWeek>, term: &str) -> Result<Vec<Week>, Box<dyn Error>> {
    if raw.is_empty() {
        return Err(format!("教务未返回 {term} 的教学周").into());
    }
    let mut weeks = Vec::with_capacity(raw.len());
    for row in raw {
        let start_date = school_date(&row.start_date)?;
        let end_date = school_date(&row.end_date)?;
        if row.term != term
            || row.serial_number == 0
            || row.name.trim().is_empty()
            || end_date < start_date
        {
            return Err("学校返回的学期或教学周数据无效".into());
        }
        weeks.push(Week {
            number: row.serial_number,
            name: row.name,
            start_date,
            end_date,
            is_current: row.cur_week,
        });
    }
    weeks.sort_by_key(|w| w.number);
    if weeks
        .windows(2)
        .any(|pair| pair[0].number == pair[1].number || pair[0].end_date >= pair[1].start_date)
        || weeks.iter().filter(|w| w.is_current).count() > 1
    {
        return Err("学校返回了重复或日期重叠的教学周".into());
    }
    Ok(weeks)
}

pub(super) fn beijing_date(ts: SystemTime) -> Result<NaiveDate, Box<dyn Error>> {
    let utc = DateTime::<chrono::Utc>::from(ts);
    let beijing = chrono::FixedOffset::east_opt(8 * 3600).ok_or("无效的北京时间偏移")?;
    Ok(utc.with_timezone(&beijing).date_naive())
}

fn selected(weeks: &[Week], date: Option<NaiveDate>, number: Option<u16>) -> Vec<&Week> {
    weeks
        .iter()
        .filter(|w| {
            date.is_none_or(|d| w.start_date <= d && d <= w.end_date)
                && number.is_none_or(|n| w.number == n)
        })
        .collect()
}

#[derive(Serialize, Deserialize)]
struct TermCalendar {
    term: String,
    weeks: Vec<Week>,
}

fn current(today: NaiveDate, v: &TermCalendar) -> bool {
    valid_weeks(&v.weeks)
        && v.weeks.first().is_some_and(|w| w.start_date <= today)
        && v.weeks.last().is_some_and(|w| today <= w.end_date)
}

fn valid_weeks(weeks: &[Week]) -> bool {
    !weeks.is_empty()
        && weeks
            .iter()
            .all(|w| w.number > 0 && !w.name.trim().is_empty() && w.start_date <= w.end_date)
        && weeks
            .windows(2)
            .all(|w| w[0].number < w[1].number && w[0].end_date < w[1].start_date)
}

fn fetch_weeks(term: &str, session: Option<&std::path::Path>) -> Result<Vec<Week>, Box<dyn Error>> {
    let mut response = live::class_read(Action::Weeks, vec![("XNXQDM", term.to_owned())], session)?;
    checked_weeks(
        serde_json::from_value(response["datas"]["getTermWeeks"].take())?,
        term,
    )
}

fn term_data(
    term: Option<String>,
    flags: reference::Flags,
    session: Option<&std::path::Path>,
    today: NaiveDate,
) -> Result<(TermCalendar, reference::Metadata), Box<dyn Error>> {
    if let Some(term) = term {
        let key = format!("term-{term}");
        let (weeks, meta) = reference::get(
            &key,
            flags,
            "NEU teaching weeks",
            |v: &Vec<Week>| valid_weeks(v),
            || fetch_weeks(&term, session),
        )?;
        return Ok((TermCalendar { term, weeks }, meta));
    }
    reference::get(
        "current-term",
        flags,
        "NEU current teaching calendar",
        |v| current(today, v),
        || {
            let term = class_list::term(None, session)?;
            let (result, _) = term_data(Some(term), flags, session, today)?;
            Ok(result)
        },
    )
}

pub(super) fn refresh_terms() -> reference::RefreshResults {
    let flags = reference::Flags {
        refresh: true,
        offline: false,
    };
    let today = match beijing_date(SystemTime::now()) {
        Ok(x) => x,
        Err(e) => return vec![("teaching-weeks".into(), Err(e))],
    };
    let active = term_data(None, flags, None, today);
    let key = active.as_ref().ok().map(|(c, _)| c.term.clone());
    let mut result = vec![("teaching-weeks".into(), active.map(|_| ()))];
    if let Ok(files) = reference::root().and_then(|dir| Ok(std::fs::read_dir(dir)?)) {
        let mut terms = files
            .filter_map(Result::ok)
            .filter_map(|file| {
                let name = file.file_name().into_string().ok()?;
                let term = name.strip_prefix("term-")?.strip_suffix(".json")?;
                let parts = term.split('-').collect::<Vec<_>>();
                (parts.len() == 3
                    && parts[0].len() == 4
                    && parts[1].len() == 4
                    && parts[2].len() == 1
                    && parts.iter().all(|p| p.bytes().all(|b| b.is_ascii_digit())))
                .then(|| term.to_owned())
            })
            .collect::<Vec<_>>();
        terms.sort();
        for term in terms {
            if key.as_deref() != Some(term.as_str()) {
                result.push((
                    format!("teaching-weeks-{term}"),
                    term_data(Some(term), flags, None, today).map(|_| ()),
                ));
            }
        }
    }
    result
}

pub(super) fn run(args: Options, mut out: impl Write) -> Result<(), Box<dyn Error>> {
    let date = if args.today {
        Some(beijing_date(SystemTime::now())?)
    } else {
        args.date
    };
    if args.official {
        if let Some(path) = args.image.as_deref() {
            return super::calendar_image::run(Some(path), date, args.format, out);
        }
        return super::calendar_image::cached(date, args.format, args.cache, out);
    }
    let today = beijing_date(SystemTime::now())?;
    let (TermCalendar { term, mut weeks }, meta) =
        term_data(args.term, args.cache, args.session_file.as_deref(), today)?;
    for row in &mut weeks {
        row.is_current = row.start_date <= today && today <= row.end_date;
    }
    let current_week = weeks.iter().find(|w| w.is_current).map(|w| w.number);
    let result = selected(&weeks, date, args.week);
    if result.is_empty() {
        let selector = date
            .map(|d| d.to_string())
            .or_else(|| args.week.map(|w| format!("第 {w} 周")))
            .unwrap_or_default();
        return Err(format!("{selector} 不在 {term} 的校历内；可用 --term 指定其他学期").into());
    }
    match args.format {
        Format::Text => {
            writeln!(out, "东北大学校历｜{term}｜共 {} 个教学周", weeks.len())?;
            writeln!(out, "来源：{} ({})", meta.source, meta.updated)?;
            writeln!(out, "教学周\t开始日期\t结束日期\t状态")?;
            for week in result {
                writeln!(
                    out,
                    "{}\t{}\t{}\t{}",
                    plain(&week.name),
                    week.start_date,
                    week.end_date,
                    if week.is_current {
                        "当前教学周"
                    } else {
                        ""
                    }
                )?;
            }
        }
        Format::Json => {
            serde_json::to_writer_pretty(
                &mut out,
                &json!({"source":"neu-school-calendar","term":term,
                "reference":meta,"total_weeks":weeks.len(),"current_week":current_week,"date":date,"weeks":result}),
            )?;
            writeln!(out)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(number: u16, start: &str, end: &str, current: bool) -> SchoolWeek {
        SchoolWeek {
            serial_number: number,
            name: format!("第{number}周"),
            start_date: start.into(),
            end_date: end.into(),
            cur_week: current,
            term: "2099-2100-1".into(),
        }
    }

    #[test]
    fn keeps_school_boundaries_and_can_select_by_number_or_date() {
        let weeks = checked_weeks(
            vec![
                row(17, "2099-12-20 00:00:00", "2099-12-26 23:59:59", false),
                row(16, "2099-12-13", "2099-12-19", true),
            ],
            "2099-2100-1",
        )
        .unwrap();
        let date = |s| NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap();
        assert_eq!(
            selected(&weeks, Some(date("2099-12-19")), None)[0].number,
            16
        );
        assert_eq!(
            selected(&weeks, Some(date("2099-12-20")), None)[0].number,
            17
        );
        assert!(selected(&weeks, Some(date("2099-12-12")), None).is_empty());
        assert!(selected(&weeks, None, Some(16))[0].is_current);
        assert!(selected(&weeks, None, Some(18)).is_empty());
    }

    #[test]
    fn rejects_empty_wrong_term_invalid_date_and_overlapping_weeks() {
        assert!(checked_weeks(vec![], "2099-2100-1").is_err());
        assert!(
            checked_weeks(
                vec![row(1, "2099-09-02", "2099-09-08", false)],
                "2099-2100-2"
            )
            .is_err()
        );
        assert!(
            checked_weeks(
                vec![row(1, "2099-09-31", "2099-10-08", false)],
                "2099-2100-1"
            )
            .is_err()
        );
        assert!(
            checked_weeks(
                vec![
                    row(1, "2099-09-02", "2099-09-08", false),
                    row(2, "2099-09-08", "2099-09-15", false)
                ],
                "2099-2100-1"
            )
            .is_err()
        );
    }

    #[test]
    fn today_uses_beijing_midnight() {
        let before = SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(16 * 3600 - 1);
        let after = before + std::time::Duration::from_secs(1);
        assert_eq!(beijing_date(before).unwrap().to_string(), "1970-01-01");
        assert_eq!(beijing_date(after).unwrap().to_string(), "1970-01-02");
    }
}
