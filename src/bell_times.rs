use super::{Format, class_list, class_week, live, plain, reference};
use chrono::NaiveTime;
use clap::Args;
use serde::{Deserialize, Serialize};
use serde_json::json;

use std::{collections::BTreeMap, error::Error, io::Write, path::PathBuf};

#[derive(Args)]
pub(super) struct Options {
    /// Campus display name, with or without its campus suffix. Omit to include all campuses.
    #[arg(long, value_name="NAME", value_parser=class_list::nonempty)]
    campus: Option<String>,
    /// Show a numbered period or inclusive range (for example, 3 or 3-4).
    #[arg(long, value_name="N|N-M", value_parser=class_week::parse_period)]
    period: Option<(u8, u8)>,
    /// Output format: text for reading, JSON for automation.
    #[arg(long, value_enum, default_value = "text")]
    format: Format,
    #[command(flatten)]
    cache: reference::Flags,
    /// Linux only: use a private mode-0600 file instead of the saved session.
    #[arg(long, value_hint=clap::ValueHint::FilePath)]
    session_file: Option<PathBuf>,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct Entry {
    campus_name: String,
    section_name: String,
    start_time: String,
    end_time: String,
}

#[derive(Serialize)]
struct Campus {
    name: String,
    periods: Vec<Period>,
}

#[derive(Serialize)]
struct Period {
    number: u8,
    name: String,
    start_time: String,
    end_time: String,
}

fn period_number(label: &str) -> Option<u8> {
    let s = label.trim().strip_prefix('第')?.strip_suffix('节')?;
    fn digit(c: char) -> Option<u8> {
        "一二三四五六七八九"
            .chars()
            .position(|d| d == c)
            .map(|i| i as u8 + 1)
    }
    let ordinal =
        s.parse::<u8>()
            .ok()
            .or_else(|| match s.chars().collect::<Vec<_>>().as_slice() {
                [d] => {
                    if *d == '十' {
                        Some(10)
                    } else {
                        digit(*d)
                    }
                }
                ['十', d] => Some(10 + digit(*d)?),
                [d, '十'] => Some(10 * digit(*d)?),
                [a, '十', b] => Some(10 * digit(*a)? + digit(*b)?),
                _ => None,
            })?;
    (1..=24).contains(&ordinal).then_some(ordinal)
}

fn normalize(raw: Vec<Entry>) -> Result<Vec<Campus>, Box<dyn Error>> {
    if raw.is_empty() {
        return Err("The NEU homepage returned no class-period times".into());
    }
    let mut by_campus = BTreeMap::<String, Vec<(NaiveTime, NaiveTime, Period)>>::new();
    for e in raw {
        if e.campus_name.trim().is_empty() || e.campus_name.chars().any(char::is_control) {
            return Err("The NEU homepage returned an invalid campus name".into());
        }
        let number = period_number(&e.section_name)
            .ok_or("The NEU homepage returned an unrecognized period label")?;
        let start = NaiveTime::parse_from_str(&e.start_time, "%H:%M")?;
        let end = NaiveTime::parse_from_str(&e.end_time, "%H:%M")?;
        if start >= end {
            return Err("The NEU homepage returned an invalid period time range".into());
        }
        by_campus
            .entry(e.campus_name.trim().to_owned())
            .or_default()
            .push((
                start,
                end,
                Period {
                    number,
                    name: e.section_name,
                    start_time: start.format("%H:%M").to_string(),
                    end_time: end.format("%H:%M").to_string(),
                },
            ));
    }
    by_campus
        .into_iter()
        .map(|(name, mut items)| {
            items.sort_by_key(|(_, _, p)| p.number);
            if items
                .windows(2)
                .any(|pair| pair[0].2.number == pair[1].2.number || pair[0].1 > pair[1].0)
            {
                return Err("The NEU homepage returned duplicate or overlapping periods".into());
            }
            Ok(Campus {
                name,
                periods: items.into_iter().map(|(_, _, p)| p).collect(),
            })
        })
        .collect()
}

fn campus_short(name: &str) -> &str {
    name.strip_suffix("校区").unwrap_or(name)
}

fn load(
    flags: reference::Flags,
    session: Option<&std::path::Path>,
) -> Result<(Vec<Campus>, reference::Metadata), Box<dyn Error>> {
    let (entries, meta) = reference::get(
        "bell-times",
        flags,
        "NEU homepage",
        |rows: &Vec<Entry>| normalize(rows.clone()).is_ok(),
        || {
            let mut res = live::bell_times(session)?;
            Ok(serde_json::from_value(res["datas"].take())?)
        },
    )?;
    Ok((normalize(entries)?, meta))
}

pub(super) fn refresh() -> Result<(), Box<dyn Error>> {
    load(
        reference::Flags {
            refresh: true,
            offline: false,
        },
        None,
    )
    .map(|_| ())
}

pub(super) fn run(args: Options, mut out: impl Write) -> Result<(), Box<dyn Error>> {
    let (mut campuses, meta) = load(args.cache, args.session_file.as_deref())?;
    let from_snapshot = meta.source != "live";
    let source = if from_snapshot {
        meta.source
    } else {
        "neu-homepage-bell-times"
    };
    if let Some(name) = args.campus.as_deref() {
        let available = campuses
            .iter()
            .map(|c| c.name.as_str())
            .collect::<Vec<_>>()
            .join(", ");
        campuses.retain(|c| c.name == name || campus_short(&c.name) == name);
        if campuses.len() != 1 {
            return Err(format!(
                "Campus did not match exactly one result. Available campuses: {available}"
            )
            .into());
        }
    }
    if let Some((first, last)) = args.period {
        for campus in &mut campuses {
            campus
                .periods
                .retain(|p| (first..=last).contains(&p.number));
        }
        campuses.retain(|c| !c.periods.is_empty());
        if campuses.is_empty() {
            return Err("No class period matches the requested range".into());
        }
    }
    match args.format {
        Format::Json => {
            serde_json::to_writer_pretty(
                &mut out,
                &json!({
                    "source": source,
                    "snapshot_date": from_snapshot.then_some(&meta.updated),
                    "timezone": "Asia/Shanghai",
                    "reference": meta,
                    "campuses": campuses
                }),
            )?;
            writeln!(out)?;
        }
        Format::Text => {
            writeln!(out, "NEU class-period times (Asia/Shanghai)")?;
            if from_snapshot {
                writeln!(out, "Source: {} ({})", meta.source, meta.updated)?;
            } else {
                writeln!(out, "Source: live NEU homepage")?;
            }
            writeln!(out, "Campus\tPeriod\tStart\tEnd")?;
            for campus in campuses {
                for p in campus.periods {
                    writeln!(
                        out,
                        "{}\t{}\t{}\t{}",
                        plain(&campus.name),
                        p.number,
                        p.start_time,
                        p.end_time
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

    fn entry(campus: &str, name: &str, start: &str, end: &str) -> Entry {
        Entry {
            campus_name: campus.into(),
            section_name: name.into(),
            start_time: start.into(),
            end_time: end.into(),
        }
    }

    #[test]
    fn groups_by_campus_before_numbering_and_keeps_distinct_bell_times() {
        let campuses = normalize(vec![
            entry("南湖校区", "第二节", "08:55", "09:40"),
            entry("浑南校区", "第一节", "08:30", "09:15"),
            entry("南湖校区", "第一节", "08:00", "08:45"),
        ])
        .unwrap();
        assert_eq!(campuses[0].periods[0].start_time, "08:00");
        assert_eq!(campuses[1].periods[0].start_time, "08:30");
        assert_eq!(campus_short(&campuses[1].name), "浑南");
        assert_eq!(period_number("第十二节"), Some(12));
        assert_eq!(period_number("第十节"), Some(10));
    }

    #[test]
    fn rejects_empty_invalid_duplicate_and_overlapping_data() {
        assert!(normalize(Vec::new()).is_err());
        assert!(normalize(vec![entry("校区", "第一节", "25:00", "08:45")]).is_err());
        assert!(normalize(vec![entry("校区", "测试", "08:00", "08:45")]).is_err());
        assert!(
            normalize(vec![
                entry("校区", "第一节", "08:00", "08:45"),
                entry("校区", "第一节", "08:55", "09:40"),
            ])
            .is_err()
        );
        assert!(
            normalize(vec![
                entry("校区", "第一节", "08:00", "08:45"),
                entry("校区", "第二节", "08:30", "09:15"),
            ])
            .is_err()
        );
    }
}
