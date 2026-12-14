use super::{Format, class_list, live, plain};
use chrono::NaiveDate;
use clap::{Args, ValueEnum};
use serde_json::{Map, Value, json};
use std::{collections::BTreeSet, error::Error, io::Write};

type Result<T> = std::result::Result<T, Box<dyn Error>>;

#[derive(Clone, Copy, PartialEq, Eq, ValueEnum)]
enum Kind {
    Announcement,
    Manual,
    System,
    SystemAudit,
    SystemReminder,
}

const ALL: &[Kind] = &[
    Kind::Announcement,
    Kind::Manual,
    Kind::SystemAudit,
    Kind::SystemReminder,
];

#[derive(Args)]
pub(super) struct Options {
    /// Categories, comma-separated; default: announcements, received manual, audit and reminder messages.
    #[arg(long, value_enum, value_delimiter = ',')]
    kind: Vec<Kind>,
    /// Match part of the title.
    #[arg(long,value_parser=class_list::nonempty)]
    title: Option<String>,
    /// Match part of the readable message body.
    #[arg(long,value_parser=class_list::nonempty,conflicts_with="list_only")]
    body_contains: Option<String>,
    /// Match one message ID from the signed-in account's lists.
    #[arg(long,value_parser=class_list::code)]
    id: Option<String>,
    /// Match part of the sender name or publishing unit.
    #[arg(long,value_parser=class_list::nonempty)]
    sender: Option<String>,
    /// Match part of the application name in system messages.
    #[arg(long,value_parser=class_list::nonempty)]
    app: Option<String>,
    /// Match the portal's displayed read status or its code in message lists.
    #[arg(long,value_parser=class_list::nonempty)]
    read_status: Option<String>,
    /// Match the portal's displayed reply status or its code in manual messages.
    #[arg(long,value_parser=class_list::nonempty)]
    reply_status: Option<String>,
    /// Earliest publication or sending date, inclusive (YYYY-MM-DD).
    #[arg(long, value_name = "YYYY-MM-DD")]
    since: Option<NaiveDate>,
    /// Latest publication or sending date, inclusive (YYYY-MM-DD).
    #[arg(long, value_name = "YYYY-MM-DD")]
    until: Option<NaiveDate>,
    /// Select one output page after filtering. Omit to return all matches.
    #[arg(long,value_parser=clap::value_parser!(u32).range(1..))]
    page: Option<u32>,
    /// Output records per page (1-100). Only applies with --page.
    #[arg(long,requires="page",default_value_t=20,value_parser=clap::value_parser!(u32).range(1..=100))]
    page_size: u32,
    /// Only list message metadata without reading announcement bodies or locating attachments.
    #[arg(long)]
    list_only: bool,
    /// Read messages and attachment metadata, without downloading files.
    #[arg(long)]
    no_download: bool,
    /// Output format: readable text or structured JSON.
    #[arg(long, value_enum, default_value = "text")]
    format: Format,
}

fn value(v: &Value, key: &str) -> Option<String> {
    match v.get(key)? {
        Value::String(s) if !s.trim().is_empty() => Some(s.to_owned()),
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    }
}

fn get(v: &Value, key: &str) -> String {
    v[key].as_str().map(plain).unwrap_or_default()
}

fn kind_name(k: Kind) -> &'static str {
    match k {
        Kind::Announcement => "announcement",
        Kind::Manual => "manual",
        Kind::System => "system",
        Kind::SystemAudit => "system-audit",
        Kind::SystemReminder => "system-reminder",
    }
}

fn categories(kinds: &[Kind]) -> Vec<Kind> {
    if kinds.is_empty() {
        return ALL.to_vec();
    }
    ALL.iter()
        .copied()
        .filter(|k| {
            kinds.contains(k)
                || (kinds.contains(&Kind::System)
                    && matches!(k, Kind::SystemAudit | Kind::SystemReminder))
        })
        .collect()
}

fn body_text(raw: &str) -> Result<String> {
    let raw = raw.replace("[[YYLJ]]", "");
    let body = if raw.contains('<') || raw.contains("&nbsp;") {
        html2text::from_read(raw.as_bytes(), 110)?
    } else {
        raw
    };
    Ok(body
        .lines()
        .map(plain)
        .collect::<Vec<_>>()
        .join("\n")
        .trim()
        .to_owned())
}

fn link(raw: Option<String>) -> Option<String> {
    raw.filter(|s| {
        !s.chars().any(char::is_control)
            && (s.starts_with("https://")
                || s.starts_with("http://")
                || s.starts_with("/jwapp/")
                || s.starts_with("/sys/"))
    })
}

fn listing(kind: Kind, mut fetch: impl FnMut(u32) -> Result<Value>) -> Result<Vec<Value>> {
    let mut rows = Vec::new();
    let mut expected = None;
    let mut seen = BTreeSet::new();
    for p in 1..=100 {
        let page = fetch(p)?;
        let total = page["totalSize"]
            .as_u64()
            .and_then(|n| usize::try_from(n).ok())
            .ok_or("NEU messages omitted the total")?;
        let chunk = page["rows"].as_array().ok_or("NEU messages omitted rows")?;
        if total > 10_000
            || *expected.get_or_insert(total) != total
            || rows.len() + chunk.len() > total
            || (rows.len() < total && chunk.is_empty())
        {
            return Err(format!(
                "NEU {} returned an incomplete or changing list",
                kind_name(kind)
            )
            .into());
        }
        for v in chunk {
            let id = value(v, "WID").ok_or("NEU message is missing its ID")?;
            if !seen.insert(id) {
                return Err("NEU repeated an inbox row across pages".into());
            }
            rows.push(v.clone());
        }
        if rows.len() == total {
            return Ok(rows);
        }
    }
    Err("NEU exceeded the message paging limit".into())
}

fn normalized(raw: &Value, kind: Kind) -> Result<Value> {
    let announce = kind == Kind::Announcement;
    Ok(json!({
        "id":value(raw,"WID"),"kind":kind_name(kind),
        "title":value(raw,if announce{"TITLE"}else{"XXBT"}),
        "time":value(raw,if announce{"PUBLISH_TIME"}else{"FSSJ"}),
        "sender":value(raw,if announce{"CREATED_BY_NAME"}else{"FSRXM"}),
        "publisher":value(raw,"PUBLISHING_UNIT"),"app":value(raw,"APPNAME"),
        "read_status":value(raw,"YDZTDM_DISPLAY"),"read_status_code":value(raw,"YDZTDM"),
        "reply_status":value(raw,"HFZTDM_DISPLAY"),"reply_status_code":value(raw,"HFZTDM"),
        "reply_body":value(raw,"HFXXNR").map(|s|body_text(&s)).transpose()?,"reply_time":value(raw,"HFSJ"),
        "message_type":value(raw,"ANNOUNCEMENT_TYPE_DISPLAY").or_else(||value(raw,"SHXXLX_DISPLAY")).or_else(||value(raw,"XXLXDM_DISPLAY")),
        "message_type_code":value(raw,"ANNOUNCEMENT_TYPE").or_else(||value(raw,"SHXXLX")).or_else(||value(raw,"XXLXDM")),
        "link":link(value(raw,if announce{"JUMP_URL"}else{"PCURL"})),
        "mobile_link":link(value(raw,"YDURL")),
        "body":value(raw,"XXNR").map(|s|body_text(&s)).transpose()?,
        "attachments":[]
    }))
}

fn initial_match(v: &Value, args: &Options) -> bool {
    for (input, fields) in [
        (&args.title, &["title"][..]),
        (&args.sender, &["sender", "publisher"]),
        (&args.app, &["app"]),
    ] {
        if input.as_ref().is_some_and(|q| {
            !fields.iter().any(|key| {
                value(v, key).is_some_and(|s| s.to_lowercase().contains(&q.to_lowercase()))
            })
        }) {
            return false;
        }
    }
    for (input, keys) in [
        (&args.id, &["id"][..]),
        (&args.read_status, &["read_status", "read_status_code"]),
        (&args.reply_status, &["reply_status", "reply_status_code"]),
    ] {
        if input.as_ref().is_some_and(|q| {
            !keys
                .iter()
                .any(|k| value(v, k).is_some_and(|s| s.eq_ignore_ascii_case(q)))
        }) {
            return false;
        }
    }
    let time = value(v, "time").and_then(|t| t.get(..10).and_then(|d| d.parse::<NaiveDate>().ok()));
    !args
        .since
        .is_some_and(|start| time.is_none_or(|date| date < start))
        && !args
            .until
            .is_some_and(|end| time.is_none_or(|date| date > end))
}

fn token_valid(s: &str) -> bool {
    (1..=160).contains(&s.len())
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

fn read_announcement(row: &mut Value) -> Result<Option<String>> {
    // Hyperlink announcements are destinations, not binary attachments.
    if row["message_type"].as_str() == Some("超链接") {
        return Ok(None);
    }
    let id = value(row, "id")
        .filter(|s| token_valid(s))
        .ok_or("Invalid announcement ID")?;
    let detail = live::messages(live::MessageAction::AnnouncementDetail, vec![("wid", id)])?;
    if !detail.is_object() {
        return Err("Invalid announcement body".into());
    }
    if let Some(s) = value(&detail, "CONTENT") {
        row["body"] = json!(body_text(&s)?);
    }
    Ok(value(&detail, "FJ"))
}

pub(super) fn run(args: Options, mut out: impl Write) -> Result<()> {
    use live::MessageAction as Api;
    if args.since.zip(args.until).is_some_and(|(a, b)| a > b) {
        return Err("--since must be no later than --until".into());
    }
    let mut records = Vec::new();
    let mut counts = Map::new();
    for kind in categories(&args.kind) {
        let api = match kind {
            Kind::Announcement => Api::Announcements,
            Kind::Manual => Api::Manual,
            Kind::SystemAudit => Api::SystemAudit,
            Kind::SystemReminder => Api::SystemReminder,
            Kind::System => unreachable!(),
        };
        let list = listing(kind, |page| {
            live::messages(
                api,
                vec![("pageSize", "100".into()), ("pageNumber", page.to_string())],
            )
        })?;
        counts.insert(kind_name(kind).into(), json!(list.len()));
        for row in list {
            let mut normalized = normalized(&row, kind)?;
            if !initial_match(&normalized, &args) {
                continue;
            }
            let needs_body = args.body_contains.is_some() && kind == Kind::Announcement;
            let token = if needs_body {
                read_announcement(&mut normalized)?
            } else {
                value(&row, "FJ").or_else(|| value(&row, "fileToken"))
            };
            if args.body_contains.as_ref().is_some_and(|q| {
                !value(&normalized, "body")
                    .is_some_and(|s| s.to_lowercase().contains(&q.to_lowercase()))
            }) {
                continue;
            }
            if args.list_only {
                normalized["body"] = Value::Null;
                normalized["reply_body"] = Value::Null;
            }
            records.push((normalized, kind, token, needs_body));
        }
    }
    records.sort_by(|(a, ..), (b, ..)| b["time"].as_str().cmp(&a["time"].as_str()));
    let total = records.len();
    if let Some(page) = args.page {
        let offset = u64::from(page - 1) * u64::from(args.page_size);
        records = records
            .into_iter()
            .skip(usize::try_from(offset).unwrap_or(usize::MAX))
            .take(args.page_size as usize)
            .collect();
    }
    let mut rows = Vec::with_capacity(records.len());
    for (mut row, kind, mut token, already_read) in records {
        if !args.list_only {
            if kind == Kind::Announcement && !already_read {
                token = read_announcement(&mut row)?;
            }
            if let Some(s) = token.filter(|s| token_valid(s)) {
                row["attachments"] = live::message_attachments(&s, !args.no_download)?;
            }
        }
        rows.push(row);
    }
    let data = json!({"source":"neu-resource-message-center","source_counts":counts,
        "total_records":total,"returned_records":rows.len(),"page":args.page,"messages":rows});
    if matches!(args.format, Format::Json) {
        serde_json::to_writer_pretty(&mut out, &data)?;
        writeln!(out)?;
    } else {
        writeln!(out, "消息中心｜显示 {} 条 / 匹配 {} 条", rows.len(), total)?;
        for row in rows {
            writeln!(
                out,
                "\n[{}] {}｜{}｜{}",
                get(&row, "kind"),
                get(&row, "title"),
                get(&row, "time"),
                get(&row, "id")
            )?;
            for (k, label) in [
                ("sender", "发送人"),
                ("publisher", "发布单位"),
                ("app", "应用"),
                ("read_status", "阅读状态"),
                ("reply_status", "回复状态"),
                ("link", "链接"),
            ] {
                if let Some(value) = value(&row, k) {
                    writeln!(out, "{label}：{}", plain(&value))?;
                }
            }
            for (k, label) in [("body", "正文"), ("reply_body", "回复")] {
                if let Some(v) = value(&row, k) {
                    writeln!(out, "{label}：\n{v}")?;
                }
            }
            if let Some(attachments) = row["attachments"].as_array() {
                for a in attachments {
                    writeln!(out, "附件：{}｜{}", get(a, "name"), get(a, "status"))?;
                    if let Some(path) = value(a, "path") {
                        writeln!(out, "  {}", plain(&path))?;
                    }
                    if let Some(hash) = value(a, "sha256") {
                        writeln!(out, "  SHA-256: {}", plain(&hash))?;
                    }
                    if let Some(err) = value(a, "error") {
                        writeln!(out, "  {}", plain(&err))?;
                    }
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
    fn system_alias_expands_to_both_system_lists() {
        assert_eq!(
            categories(&[Kind::System])
                .iter()
                .map(|&k| kind_name(k))
                .collect::<Vec<_>>(),
            ["system-audit", "system-reminder"]
        );
        assert_eq!(categories(&[]).len(), 4);
    }

    #[test]
    fn reads_text_and_safe_links_without_recipient_identity() {
        let item=normalized(&json!({"WID":"abc123","XXBT":"Reminder","XXNR":"<p>Text &amp; notes</p>","JSRXM":"hidden recipient",
            "PCURL":"javascript:alert(1)","YDURL":"/jwapp/route","YDZTDM":"02"}),Kind::SystemReminder).unwrap();
        assert_eq!(item["body"], "Text & notes");
        assert!(item["link"].is_null());
        assert_eq!(item["mobile_link"], "/jwapp/route");
        assert!(!item.to_string().contains("hidden recipient"));
        assert!(token_valid("abcd1234-ABCD"));
        assert!(!token_valid("../../outside"));
    }

    #[test]
    fn fetches_all_message_pages_and_rejects_duplicates() {
        let pages = listing(Kind::Manual, |p| {
            Ok(json!({"totalSize":2,"rows":[{"WID":p.to_string()}]}))
        })
        .unwrap();
        assert_eq!(pages.len(), 2);
        assert!(
            listing(Kind::Manual, |_| Ok(
                json!({"totalSize":2,"rows":[{"WID":"same"}]})
            ))
            .is_err()
        );
        assert!(listing(Kind::Manual, |_| Ok(json!({"totalSize":2,"rows":[]}))).is_err());
    }
}
