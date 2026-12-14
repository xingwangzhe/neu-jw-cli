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
struct Filters {
    /// 是否存在排课：yes 或 no（逗号分隔）
    #[arg(long, value_enum, value_delimiter = ',')]
    scheduled: Vec<Scheduled>,
    /// 教室代码包含指定文字
    #[arg(long, value_parser=nonempty)]
    code_contains: Option<String>,
    /// 教室名称包含指定文字
    #[arg(long, value_parser=nonempty)]
    name_contains: Option<String>,
    /// 所属校区代码（逗号分隔）
    #[arg(long, value_delimiter=',', value_parser=code)]
    campus: Vec<String>,
    /// 所属教学楼代码（逗号分隔）
    #[arg(long, value_delimiter=',', value_parser=code)]
    building: Vec<String>,
    /// 上课周次（逗号分隔）
    #[arg(long="teaching-week", value_delimiter=',', value_parser=clap::value_parser!(u16).range(1..))]
    weeks: Vec<u16>,
    /// 上课星期（周一=1，周日=7，逗号分隔）
    #[arg(long="meeting-weekday", value_delimiter=',', value_parser=clap::value_parser!(u8).range(1..=7))]
    weekdays: Vec<u8>,
    /// 节次：N、N-M、N-（仅下限）、-M（仅上限）
    #[arg(long, allow_hyphen_values=true, value_parser=parse_range)]
    meeting_period: Option<PeriodRange>,
    /// 使用范围代码（逗号分隔）
    #[arg(long, value_delimiter=',', value_parser=code)]
    usage: Vec<String>,
    /// 所属实验中心代码（逗号分隔）
    #[arg(long, value_delimiter=',', value_parser=code)]
    lab_center: Vec<String>,
    /// 容量：N、N-M、N-（仅下限）、-M（仅上限）
    #[arg(long, allow_hyphen_values=true, value_parser=capacity_range)]
    capacity: Option<CapacityRange>,
    /// 楼层（高级筛选）
    #[arg(long, allow_negative_numbers = true)]
    floor: Option<i16>,
    /// 教室类型代码（高级筛选，逗号分隔）
    #[arg(long, value_delimiter=',', value_parser=code)]
    room_type: Vec<String>,
    /// 管理单位代码（高级筛选，逗号分隔）
    #[arg(long, value_delimiter=',', value_parser=code)]
    managing_unit: Vec<String>,
    /// 关键字：教室代码或名称包含指定文字
    #[arg(long, value_parser=nonempty)]
    keyword: Option<String>,
}

#[derive(Args)]
pub(super) struct ListOptions {
    /// 教室代码（精确匹配）
    #[arg(long, value_parser=code)]
    code: Option<String>,
    #[command(flatten)]
    filters: Filters,
    /// 学年学期代码，默认教务当前学期
    #[arg(long, value_parser=code)]
    term: Option<String>,
    /// 列表页码（从 1 开始）
    #[arg(long, default_value_t=1, value_parser=clap::value_parser!(u32).range(1..))]
    page: u32,
    /// 每页条数
    #[arg(long, default_value_t=10, value_parser=clap::value_parser!(u32).range(1..=100))]
    page_size: u32,
    #[arg(long, value_enum, default_value = "text")]
    format: Format,
    #[arg(long, value_hint=clap::ValueHint::FilePath)]
    session_file: Option<PathBuf>,
}

#[derive(Args)]
pub(super) struct WeekArgs {
    /// 教室名称（精确匹配）
    #[arg(value_name="教室名称", required_unless_present="code", conflicts_with="code", value_parser=nonempty)]
    name: Option<String>,
    /// 从 room-list 取得的教室代码
    #[arg(long, value_parser=code)]
    code: Option<String>,
    /// 学年学期代码，默认教务当前学期
    #[arg(long, value_parser=code)]
    term: Option<String>,
    #[command(flatten)]
    week: WeekOptions,
    #[command(flatten)]
    filters: Filters,
    #[arg(long, value_hint=clap::ValueHint::FilePath)]
    session_file: Option<PathBuf>,
}

#[derive(Clone)]
struct CapacityRange {
    min: Option<u32>,
    max: Option<u32>,
}

fn capacity_range(s: &str) -> Result<CapacityRange, &'static str> {
    let (a, b) = s.split_once('-').unwrap_or((s, s));
    let parse = |s: &str| {
        if s.is_empty() {
            Ok(None)
        } else {
            s.parse::<u32>().map(Some).map_err(|_| "容量必须为非负整数")
        }
    };
    let (min, max) = (parse(a)?, parse(b)?);
    if (min.is_none() && max.is_none()) || matches!((min,max),(Some(a),Some(b)) if a>b) {
        return Err("容量范围为空或倒序");
    }
    Ok(CapacityRange { min, max })
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Listing {
    total_size: usize,
    page_number: u32,
    page_size: u32,
    rows: Vec<Room>,
}

#[derive(Deserialize, Serialize)]
struct Room {
    #[serde(rename(deserialize = "JASMC"))]
    name: String,
    #[serde(rename(deserialize = "CODE"))]
    code: String,
    #[serde(rename(deserialize = "XXXQDM"))]
    campus: String,
    #[serde(rename(deserialize = "XXXQDM_DISPLAY"))]
    campus_name: Option<String>,
    #[serde(rename(deserialize = "JXLDM"))]
    building: Option<String>,
    #[serde(rename(deserialize = "JXLDM_DISPLAY"))]
    building_name: Option<String>,
    #[serde(rename(deserialize = "LC"))]
    floor: Option<Value>,
    #[serde(rename(deserialize = "JASLXDM"))]
    room_type: Option<String>,
    #[serde(rename(deserialize = "JASLXDM_DISPLAY"))]
    room_type_name: Option<String>,
    #[serde(rename(deserialize = "DWDM"))]
    managing_unit: Option<String>,
    #[serde(rename(deserialize = "DWDM_DISPLAY"))]
    managing_unit_name: Option<String>,
    #[serde(rename(deserialize = "NEUSYFWDM"))]
    usage: Option<String>,
    #[serde(rename(deserialize = "NEUSYFWDM_DISPLAY"))]
    usage_name: Option<String>,
    #[serde(rename(deserialize = "SYZCDM"))]
    lab_center: Option<String>,
    #[serde(rename(deserialize = "SYZCDM_DISPLAY"))]
    lab_center_name: Option<String>,
    #[serde(rename(deserialize = "RNNEU"))]
    capacity: Option<Value>,
    #[serde(rename(deserialize = "SFPK_DISPLAY"))]
    scheduled: Option<String>,
}

fn bounds<T: ToString>(
    out: &mut Vec<Value>,
    key: &str,
    caption: &str,
    min: Option<T>,
    max: Option<T>,
) {
    if let Some(n) = max {
        out.push(setting(
            key,
            caption,
            "cbl_Other",
            "lessEqual",
            &n.to_string(),
        ));
    }
    if let Some(n) = min {
        out.push(setting(
            key,
            caption,
            "cbl_String",
            "moreEqual",
            &n.to_string(),
        ));
    }
}

impl Filters {
    fn clauses(&self, name: Option<&str>, code: Option<&str>) -> Vec<Value> {
        let mut out = Vec::new();
        for (key, label, builder, v) in [
            ("CODE", "教室代码", "equal", code),
            ("CODE", "教室代码", "include", self.code_contains.as_deref()),
            ("JASMC", "教室名称", "equal", name),
            (
                "JASMC",
                "教室名称",
                "include",
                self.name_contains.as_deref(),
            ),
        ] {
            if let Some(s) = v {
                out.push(setting(key, label, "cbl_String", builder, s));
            }
        }
        let scheduled: Vec<_> = self
            .scheduled
            .iter()
            .map(|s| match s {
                Scheduled::Yes => "1",
                Scheduled::No => "0",
            })
            .collect();
        for (key, label, v) in [
            ("SFPK", "是否存在排课", scheduled.join(",")),
            ("XXXQDM", "所属校区", join(&self.campus)),
            ("JXLDM", "所属教学楼", join(&self.building)),
            ("SKZC", "上课周次", join(&self.weeks)),
            ("SKXQ", "上课星期", join(&self.weekdays)),
            ("NEUSYFWDM", "使用范围", join(&self.usage)),
            ("SYZCDM", "所属实验中心", join(&self.lab_center)),
            ("JASLXDM", "教室类型", join(&self.room_type)),
            ("DWDM", "管理单位", join(&self.managing_unit)),
        ] {
            if !v.is_empty() {
                out.push(setting(key, label, "cbl_m_List", "m_value_equal", &v));
            }
        }
        if let Some(n) = self.floor {
            out.push(setting("LC", "楼层", "cbl_Other", "equal", &n.to_string()));
        }
        if let Some(r) = &self.meeting_period {
            bounds(&mut out, "JC", "节次", r.min, r.max);
        }
        if let Some(r) = &self.capacity {
            bounds(&mut out, "RNNEU", "容量", r.min, r.max);
        }
        if let Some(s) = self.keyword.as_deref() {
            out.push(json!([
                {"name":"CODE","caption":"教室代码","builder":"include","linkOpt":"AND","value":s},
                {"name":"JASMC","caption":"教室名称","builder":"include","linkOpt":"OR","value":s}
            ]));
        }
        out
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
        let mut clauses = self.clauses(name, code);
        let mut form = vec![
            ("XNXQDM", term.to_owned()),
            ("pageNumber", page.to_string()),
            ("pageSize", size.to_string()),
        ];
        if !clauses.is_empty() {
            clauses.push(json!({"name":"XNXQDM","value":term,"linkOpt":"AND","builder":"equal"}));
            form.push(("querySetting", serde_json::to_string(&clauses)?));
        }
        let mut data = live::class_read(Action::RoomLookup, form, session)?;
        let list: Listing = serde_json::from_value(data["datas"]["jslb"].take())?;
        if list.page_number != page
            || list.page_size != size
            || list.rows.len() > size as usize
            || list.rows.len() > list.total_size
        {
            return Err("校方返回的教室分页数据不一致".into());
        }
        Ok(list)
    }
}

fn label(code: Option<&str>, name: Option<&str>) -> String {
    match (code, name.filter(|x| !x.is_empty())) {
        (Some(c), Some(n)) => format!("{} ({})", plain(n), plain(c)),
        (Some(c), _) => plain(c),
        (_, Some(n)) => plain(n),
        _ => "-".into(),
    }
}

fn scalar(v: Option<&Value>) -> String {
    match v {
        Some(Value::String(s)) => plain(s),
        Some(Value::Number(n)) => n.to_string(),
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
                &json!({"term":term,"page":list.page_number,"page_size":list.page_size,"total":list.total_size,"rooms":list.rows}),
            )?;
            writeln!(out)?;
        }
        Format::Text => {
            writeln!(
                out,
                "{term}｜第 {} 页｜每页 {} 条｜共 {} 间教室",
                list.page_number, list.page_size, list.total_size
            )?;
            writeln!(
                out,
                "代码\t教室\t校区\t教学楼\t楼层\t容量\t教室类型\t管理单位\t使用范围\t实验中心\t排课"
            )?;
            for r in list.rows {
                writeln!(
                    out,
                    "{}",
                    [
                        plain(&r.code),
                        plain(&r.name),
                        label(Some(&r.campus), r.campus_name.as_deref()),
                        label(r.building.as_deref(), r.building_name.as_deref()),
                        scalar(r.floor.as_ref()),
                        scalar(r.capacity.as_ref()),
                        label(r.room_type.as_deref(), r.room_type_name.as_deref()),
                        label(r.managing_unit.as_deref(), r.managing_unit_name.as_deref()),
                        label(r.usage.as_deref(), r.usage_name.as_deref()),
                        label(r.lab_center.as_deref(), r.lab_center_name.as_deref()),
                        plain(r.scheduled.as_deref().unwrap_or("-")),
                    ]
                    .join("\t")
                )?;
            }
        }
    }
    Ok(())
}

pub(super) fn week(args: WeekArgs, out: impl Write) -> Result<(), Box<dyn Error>> {
    let session = args.session_file.as_deref();
    let term = term(args.term, session)?;
    let name = args.name.as_deref();
    let code_arg = args.code.as_deref();
    let list = args.filters.fetch(&term, name, code_arg, 1, 2, session)?;
    let [r] = list.rows.as_slice() else {
        return Err(format!(
            "教室列表匹配 {} 条。请用 room-list 查看并按 --code 选定教室",
            list.total_size
        )
        .into());
    };
    if list.total_size != 1
        || code_arg.is_some_and(|s| s != r.code)
        || name.is_some_and(|s| s != r.name)
        || code(&r.code).is_err()
        || code(&r.campus).is_err()
    {
        return Err("教室列表不唯一或与指定身份不符".into());
    }
    render_week(
        Target {
            scope: Scope::Room,
            code: &r.code,
            name: &r.name,
            campuses: &[&r.campus],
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
    fn builds_query_for_quick_and_advanced_school_filters() {
        let parsed = Input::try_parse_from([
            "room-list",
            "--scheduled",
            "yes,no",
            "--code-contains",
            "R",
            "--name-contains",
            "示例",
            "--campus",
            "01,02",
            "--building",
            "B",
            "--teaching-week",
            "1,2",
            "--meeting-weekday",
            "1,3",
            "--meeting-period",
            "3-4",
            "--usage",
            "U",
            "--lab-center",
            "L",
            "--capacity",
            "30-60",
            "--floor",
            "-1",
            "--room-type",
            "T",
            "--managing-unit",
            "D",
            "--keyword",
            "关键词",
        ])
        .unwrap();
        let settings = parsed.filters.clauses(None, None);
        let fields: Vec<_> = settings
            .iter()
            .filter_map(|item| item["name"].as_str())
            .collect();
        assert_eq!(
            fields,
            [
                "CODE",
                "JASMC",
                "SFPK",
                "XXXQDM",
                "JXLDM",
                "SKZC",
                "SKXQ",
                "NEUSYFWDM",
                "SYZCDM",
                "JASLXDM",
                "DWDM",
                "LC",
                "JC",
                "JC",
                "RNNEU",
                "RNNEU"
            ]
        );
        assert_eq!(settings[2]["value"], "1,0");
        assert_eq!(settings[13]["builder"], "moreEqual");
        assert_eq!(settings[14]["value"], "60");
        assert_eq!(settings[15]["value"], "30");
        assert_eq!(settings[16][1]["linkOpt"], "OR");
    }

    #[test]
    fn validates_capacity_without_tying_it_to_period_limits() {
        assert_eq!(capacity_range("50-300").unwrap().max, Some(300));
        assert_eq!(capacity_range("-50").unwrap().min, None);
        assert_eq!(capacity_range("50-").unwrap().max, None);
        for s in ["-", "50-20", "-3-4", "x"] {
            assert!(capacity_range(s).is_err());
        }
    }
}
