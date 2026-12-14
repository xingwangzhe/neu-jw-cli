use super::{Format, class_list, class_week, live, plain, reference};
use chrono::NaiveDate;
use clap::{Args, ValueEnum};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    error::Error,
    io::Write,
    path::{Path, PathBuf},
};

#[derive(Clone, Copy, ValueEnum)]
enum Dictionary {
    Campuses,
    Buildings,
    RoomTypes,
    Periods,
}

#[derive(Args)]
pub(super) struct Options {
    /// Campus code, exact display name, or name without the campus suffix.
    #[arg(long, value_parser=class_list::nonempty)]
    campus: Option<String>,
    /// Building code or exact display name.
    #[arg(long, value_parser=class_list::nonempty)]
    building: Option<String>,
    /// Room type code or exact display name. Defaults to 04; use "all" for any type.
    #[arg(long, value_parser=class_list::nonempty)]
    room_type: Option<String>,
    /// Filter classroom names by substring, as in the NEU form.
    #[arg(long, value_parser=class_list::nonempty)]
    name_contains: Option<String>,
    /// Date (YYYY-MM-DD); defaults to today in Beijing.
    #[arg(long, value_name = "YYYY-MM-DD")]
    date: Option<NaiveDate>,
    /// First period to search (1-12); defaults to 1.
    #[arg(long, value_parser=clap::value_parser!(u8).range(1..=12), conflicts_with="period")]
    start_period: Option<u8>,
    /// Last period to search (1-12); defaults to 12.
    #[arg(long, value_parser=clap::value_parser!(u8).range(1..=12), conflicts_with="period")]
    end_period: Option<u8>,
    /// Shortcut for the inclusive period selection: N or N-M.
    #[arg(long, value_parser=class_week::parse_period)]
    period: Option<(u8, u8)>,
    /// Page number, starting at 1.
    #[arg(long, default_value_t=1, value_parser=clap::value_parser!(u32).range(1..))]
    page: u32,
    /// Number of records per page (1-100).
    #[arg(long, default_value_t=10, value_parser=clap::value_parser!(u32).range(1..=100))]
    page_size: u32,
    /// List the school's valid values instead of searching rooms.
    #[arg(long, value_enum, conflicts_with_all=["campus","building","room_type","name_contains","date","start_period","end_period","period","page","page_size"])]
    list_values: Option<Dictionary>,
    /// Only available with --list-values; refresh that lookup table, not room availability.
    #[arg(long, requires = "list_values", conflicts_with = "offline")]
    refresh: bool,
    /// Only available with --list-values; never query the network.
    #[arg(long, requires = "list_values")]
    offline: bool,
    /// Output format: text or JSON.
    #[arg(long, value_enum, default_value = "text")]
    format: Format,
    /// Linux only: use a private mode-0600 file instead of the saved session.
    #[arg(long, value_hint=clap::ValueHint::FilePath)]
    session_file: Option<PathBuf>,
}

#[derive(Deserialize, Serialize)]
struct Choice {
    #[serde(
        rename(deserialize = "id", serialize = "code"),
        alias = "DM",
        alias = "code"
    )]
    code: String,
    #[serde(alias = "MC")]
    name: String,
}

fn choices(
    kind: Dictionary,
    session: Option<&Path>,
    flags: reference::Flags,
) -> Result<(Vec<Choice>, reference::Metadata), Box<dyn Error>> {
    use live::FreeRoomAction::*;
    let (action, key, file) = match kind {
        Dictionary::Campuses => (Campuses, "code", "campuses"),
        Dictionary::Buildings => (Buildings, "code", "buildings"),
        Dictionary::RoomTypes => (Types, "code", "room-types"),
        Dictionary::Periods => (Periods, "jc", "periods"),
    };
    reference::get(
        file,
        flags,
        "NEU room filter dictionary",
        |values: &Vec<Choice>| {
            let mut codes = std::collections::BTreeSet::new();
            !values.is_empty()
                && values.iter().all(|v| {
                    class_list::code(&v.code).is_ok()
                        && !v.name.trim().is_empty()
                        && !v.name.chars().any(char::is_control)
                        && codes.insert(&v.code)
                })
        },
        || {
            let mut response = live::free_rooms(action, Vec::new(), session)?;
            Ok(serde_json::from_value(
                response["datas"][key]["rows"].take(),
            )?)
        },
    )
}

pub(super) fn refresh_all() -> reference::RefreshResults {
    [
        (Dictionary::Campuses, "campuses"),
        (Dictionary::Buildings, "buildings"),
        (Dictionary::RoomTypes, "room-types"),
        (Dictionary::Periods, "periods"),
    ]
    .into_iter()
    .map(|(kind, name)| {
        (
            name.to_owned(),
            choices(
                kind,
                None,
                reference::Flags {
                    refresh: true,
                    offline: false,
                },
            )
            .map(|_| ()),
        )
    })
    .collect()
}

fn resolve(
    value: &str,
    kind: Dictionary,
    session: Option<&Path>,
) -> Result<Choice, Box<dyn Error>> {
    if value.bytes().all(|b| b.is_ascii_digit()) {
        return Ok(Choice {
            code: class_list::code(value)?,
            name: value.to_owned(),
        });
    }
    let mut matched = choices(kind, session, reference::Flags::default())?
        .0
        .into_iter()
        .filter(|c| {
            c.name == value
                || matches!(kind, Dictionary::Campuses)
                    && c.name.strip_suffix("校区") == Some(value)
        });
    match (matched.next(), matched.next()) {
        (Some(one), None) => Ok(one),
        _ => Err(
            "Value did not match exactly one NEU option; use --list-values to find its code".into(),
        ),
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Page {
    total_size: usize,
    rows: Vec<Room>,
}

impl Page {
    fn paginate(self, date: NaiveDate, page: u32, size: u32) -> Result<Vec<Room>, Box<dyn Error>> {
        // The student API returns the complete list even when asked for a
        // specific page. The website paginates that list on the client.
        if self.rows.len() != self.total_size || self.rows.iter().any(|r| r.date != date) {
            return Err("NEU returned an incomplete or inconsistent free-room list".into());
        }
        let offset = u64::from(page - 1) * u64::from(size);
        let offset = usize::try_from(offset).unwrap_or(usize::MAX);
        Ok(self
            .rows
            .into_iter()
            .skip(offset)
            .take(size as usize)
            .collect())
    }
}

#[derive(Deserialize, Serialize)]
struct Room {
    #[serde(rename(deserialize = "XXXQDM"))]
    campus_code: String,
    #[serde(rename(deserialize = "XXXQDM_DISPLAY"))]
    campus: String,
    #[serde(rename(deserialize = "JXLDM"))]
    building_code: Option<String>,
    #[serde(rename(deserialize = "JXLDM_DISPLAY"))]
    building: Option<String>,
    #[serde(rename(deserialize = "JASLXDM"))]
    room_type_code: Option<String>,
    #[serde(rename(deserialize = "JASLXDM_DISPLAY"))]
    room_type: Option<String>,
    #[serde(rename(deserialize = "JASDM"))]
    room_code: String,
    #[serde(rename(deserialize = "JASMC"))]
    room: String,
    #[serde(rename(deserialize = "KXRQ"))]
    date: NaiveDate,
    #[serde(rename(deserialize = "KXJC"))]
    free_periods: String,
    #[serde(rename(deserialize = "KXSJ"))]
    free_time: String,
    #[serde(rename(deserialize = "SKZWS"))]
    classroom_seats: Option<Value>,
    #[serde(rename(deserialize = "KSZWS"))]
    exam_seats: Option<Value>,
}

struct Search {
    campus: Option<Choice>,
    building: Option<Choice>,
    room_type: Option<Choice>,
    name: Option<String>,
    date: NaiveDate,
    from: u8,
    to: u8,
}

impl Search {
    fn form(&self) -> Vec<(&'static str, String)> {
        let mut form = Vec::new();
        let mut clauses = Vec::new();
        for (key, label, value) in [
            ("XXXQDM", "学校校区", &self.campus),
            ("JXLDM", "教学楼", &self.building),
            ("JASLXDM", "教室类型", &self.room_type),
        ] {
            if let Some(value) = value {
                form.push((key, value.code.clone()));
                let mut clause =
                    class_list::setting(key, label, "cbl_m_List", "m_value_equal", &value.code);
                clause["value_display"] = json!(value.name);
                clauses.push(clause);
            }
        }
        if let Some(name) = &self.name {
            form.push(("JASMC", name.clone()));
            clauses.push(class_list::setting(
                "JASMC",
                "教室名称",
                "cbl_String",
                "include",
                name,
            ));
        }
        for (key, label, group, value) in [
            ("KXRQ", "空闲日期", "cbl_Other", self.date.to_string()),
            ("KSJC", "空闲开始节次", "cbl_List", self.from.to_string()),
            ("JSJC", "空闲结束节次", "cbl_List", self.to.to_string()),
        ] {
            clauses.push(class_list::setting(key, label, group, "equal", &value));
            form.push((key, value));
        }
        // The school's page includes both its UI clauses and plain equality
        // clauses for the same request fields. Keep the wire shape consistent.
        clauses.extend(form.iter().map(
            |(name, value)| json!({"name":name,"value":value,"linkOpt":"AND","builder":"equal"}),
        ));
        form.extend([
            ("querySetting", Value::Array(clauses).to_string()),
            ("pageSize", "10".into()),
            ("pageNumber", "1".into()),
        ]);
        form
    }
}

fn period_window(args: &Options) -> Result<(u8, u8), Box<dyn Error>> {
    let (from, to) = args.period.unwrap_or((
        args.start_period.unwrap_or(1),
        args.end_period.unwrap_or(12),
    ));
    if from > to || to > 12 {
        return Err(
            "Expected an inclusive period range within 1-12, with start no later than end".into(),
        );
    }
    Ok((from, to))
}

pub(super) fn run(args: Options, mut out: impl Write) -> Result<(), Box<dyn Error>> {
    let session = args.session_file.as_deref();
    if let Some(kind) = args.list_values {
        let (values, meta) = choices(
            kind,
            session,
            reference::Flags {
                refresh: args.refresh,
                offline: args.offline,
            },
        )?;
        match args.format {
            Format::Json => {
                serde_json::to_writer_pretty(
                    &mut out,
                    &json!({"source":"neu-free-room-options","reference":meta,"values":values}),
                )?;
                writeln!(out)?;
            }
            Format::Text => {
                writeln!(out, "Code\tName")?;
                for value in values {
                    writeln!(out, "{}\t{}", plain(&value.code), plain(&value.name))?;
                }
            }
        }
        return Ok(());
    }
    let (from, to) = period_window(&args)?;
    let date = match args.date {
        Some(date) => date,
        None => super::calendar::beijing_date(std::time::SystemTime::now())?,
    };
    let resolved = |value: Option<&str>, kind| value.map(|v| resolve(v, kind, session)).transpose();
    let room_type = match args.room_type.as_deref() {
        Some("all") => None,
        Some(v) => Some(resolve(v, Dictionary::RoomTypes, session)?),
        None => Some(Choice {
            code: "04".into(),
            name: "理论课教室".into(),
        }),
    };
    let search = Search {
        campus: resolved(args.campus.as_deref(), Dictionary::Campuses)?,
        building: resolved(args.building.as_deref(), Dictionary::Buildings)?,
        room_type,
        name: args.name_contains,
        date,
        from,
        to,
    };
    let mut response = live::free_rooms(live::FreeRoomAction::Search, search.form(), session)?;
    let result: Page = serde_json::from_value(response["datas"]["cxkxjs"].take())?;
    let total = result.total_size;
    let rows = result.paginate(date, args.page, args.page_size)?;
    match args.format {
        Format::Json => {
            serde_json::to_writer_pretty(
                &mut out,
                &json!({
                    "source":"neu-student-free-rooms","date":date,"timezone":"Asia/Shanghai",
                    "start_period":from,"end_period":to,"page":args.page,
                    "page_size":args.page_size,"total_records":total,"total_pages":total.div_ceil(args.page_size as usize),
                    "returned_records":rows.len(),"rows":rows
                }),
            )?;
            writeln!(out)?;
        }
        Format::Text => {
            writeln!(
                out,
                "空闲教室｜{date}｜第 {from}–{to} 节｜第 {} 页，本页 {} 条 / 共 {} 条",
                args.page,
                rows.len(),
                total
            )?;
            writeln!(
                out,
                "校区\t教学楼\t类型\t教室\t空闲节次\t空闲时间\t上课座位数"
            )?;
            for r in rows {
                writeln!(
                    out,
                    "{}\t{}\t{}\t{}\t{}\t{}\t{}",
                    plain(&r.campus),
                    plain(r.building.as_deref().unwrap_or("")),
                    plain(r.room_type.as_deref().unwrap_or("")),
                    plain(&r.room),
                    plain(&r.free_periods),
                    plain(&r.free_time),
                    r.classroom_seats
                        .as_ref()
                        .map_or_else(String::new, |v| plain(&v.to_string()))
                )?;
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn date() -> NaiveDate {
        "2099-12-14".parse().unwrap()
    }

    fn room(n: u8) -> Room {
        Room {
            campus_code: "01".into(),
            campus: "示例校区".into(),
            building_code: Some("0105".into()),
            building: Some("示例楼".into()),
            room_type_code: Some("04".into()),
            room_type: Some("理论课教室".into()),
            room_code: format!("DEMO{n}"),
            room: format!("示例{n}"),
            date: date(),
            free_periods: "第五节-第六节".into(),
            free_time: "14:00-15:40".into(),
            classroom_seats: Some(35.into()),
            exam_seats: None,
        }
    }

    #[test]
    fn matches_all_seven_frontend_fields() {
        let choice = |v: &str| {
            Some(Choice {
                code: v.into(),
                name: v.into(),
            })
        };
        let search = Search {
            campus: choice("01"),
            building: choice("0105"),
            room_type: choice("04"),
            name: Some("B118".into()),
            date: date(),
            from: 5,
            to: 6,
        };
        let form = search.form();
        assert_eq!(
            &form[..7],
            &[
                ("XXXQDM", "01".into()),
                ("JXLDM", "0105".into()),
                ("JASLXDM", "04".into()),
                ("JASMC", "B118".into()),
                ("KXRQ", "2099-12-14".into()),
                ("KSJC", "5".into()),
                ("JSJC", "6".into())
            ]
        );
        let filter: Value = serde_json::from_str(&form[7].1).unwrap();
        assert_eq!(filter.as_array().unwrap().len(), 14);
        assert_eq!(filter[3]["builder"], "include");
        assert_eq!(filter[3]["value"], "B118");
    }

    #[test]
    fn paginates_the_full_school_list_and_rejects_truncation() {
        let sample = || Page {
            total_size: 5,
            rows: (0..5).map(room).collect(),
        };
        let p = sample().paginate(date(), 2, 2).unwrap();
        assert_eq!(
            p.iter().map(|r| r.room_code.as_str()).collect::<Vec<_>>(),
            ["DEMO2", "DEMO3"]
        );
        assert!(sample().paginate(date(), u32::MAX, 100).unwrap().is_empty());
        let incomplete = Page {
            total_size: 2,
            rows: vec![room(0)],
        };
        assert!(incomplete.paginate(date(), 1, 10).is_err());
        let zero = Page {
            total_size: 0,
            rows: vec![],
        };
        assert!(zero.paginate(date(), 1, 10).unwrap().is_empty());
    }
}
