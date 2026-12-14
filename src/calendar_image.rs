use super::Format;
use chrono::{Datelike, Days, NaiveDate, Weekday};
use image::RgbImage;
use rusto::{DetectTextBuilder, DetectTextResult, InitializeConfig, RustO};
use serde::Serialize;
use serde_json::json;
use std::{
    error::Error,
    io::{Cursor, Read, Write},
    path::Path,
    time::Duration,
};

const ORIGIN: &str = "https://www.neu.edu.cn";
const PAGE: &str = "https://www.neu.edu.cn/xl.htm";
const MAX_IMAGE: usize = 12 * 1024 * 1024;

fn fetch(url: &str, max: usize) -> Result<Vec<u8>, Box<dyn Error>> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .max_redirects(0)
        .timeout_global(Some(Duration::from_secs(25)))
        .build()
        .into();
    let mut response = agent.get(url).call()?;
    if response.status().as_u16() != 200 {
        return Err(format!("官网资源返回 HTTP {}", response.status()).into());
    }
    Ok(response
        .body_mut()
        .with_config()
        .limit(max as u64)
        .read_to_vec()?)
}

fn attribute<'a>(mut tag: &'a str, key: &str) -> Option<&'a str> {
    while !tag.trim_start().is_empty() {
        tag = tag.trim_start();
        let end = tag
            .find(|c: char| c.is_ascii_whitespace() || c == '=')
            .unwrap_or(tag.len());
        if end == 0 {
            return None;
        }
        let name = &tag[..end];
        tag = tag[end..].trim_start();
        let Some(value) = tag.strip_prefix('=') else {
            continue;
        };
        tag = value.trim_start();
        let (value, rest) = match tag.as_bytes().first()? {
            b'"' | b'\'' => {
                let quote = tag.as_bytes()[0] as char;
                let next = tag[1..].find(quote)? + 1;
                (&tag[1..next], &tag[next + 1..])
            }
            _ => {
                let end = tag.find(char::is_whitespace).unwrap_or(tag.len());
                (&tag[..end], &tag[end..])
            }
        };
        if name.eq_ignore_ascii_case(key) {
            return Some(value);
        }
        tag = rest;
    }
    None
}

fn image_url(html: &str) -> Result<String, Box<dyn Error>> {
    let mut assets = html
        .split('<')
        .filter_map(|p| {
            let (tag, _) = p.split_once('>')?;
            let name = tag.get(..3)?;
            if !name.eq_ignore_ascii_case("img") || !tag.as_bytes().get(3)?.is_ascii_whitespace() {
                return None;
            }
            if !attribute(&tag[3..], "class")?
                .split_whitespace()
                .any(|s| s == "img_vsb_content")
            {
                return None;
            }
            attribute(&tag[3..], "src")
        })
        .collect::<Vec<_>>();
    assets.sort_unstable();
    assets.dedup();
    let [source] = assets.as_slice() else {
        return Err("无法唯一定位官网校历图片，请打开官网查看".into());
    };
    let asset = source.strip_prefix(ORIGIN).unwrap_or(source);
    let Some(local) = asset.strip_prefix("/__local/") else {
        return Err("官网校历图片不在预期的同站资源目录".into());
    };
    if local.len() > 300
        || !local.split('/').all(|part| {
            !part.is_empty()
                && part != "."
                && part != ".."
                && part
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
        })
        || ![".jpg", ".jpeg", ".png"]
            .iter()
            .any(|ext| local.to_ascii_lowercase().ends_with(ext))
    {
        return Err("官网校历图片地址格式异常".into());
    }
    Ok(format!("{ORIGIN}{asset}"))
}

fn read_notes(img: &[u8]) -> Result<(String, RgbImage), Box<dyn Error>> {
    let mut reader = image::ImageReader::new(Cursor::new(img)).with_guessed_format()?;
    if !matches!(
        reader.format(),
        Some(image::ImageFormat::Jpeg | image::ImageFormat::Png)
    ) {
        return Err("官网校历资源不是 JPEG 或 PNG".into());
    }
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(8192);
    limits.max_image_height = Some(8192);
    limits.max_alloc = Some(128 * 1024 * 1024);
    reader.limits(limits);
    let picture = reader.decode()?.into_rgb8();
    let (w, h) = picture.dimensions();
    let crop = image::imageops::crop_imm(
        &picture,
        w * 9 / 100,
        h * 72 / 100,
        w * 83 / 100,
        h * 24 / 100,
    )
    .to_image();
    let dir = super::paths::models()?;
    rusto::init();
    let conf = InitializeConfig::ppv6(
        dir.join("det.rten"),
        dir.join("rec.rten"),
        dir.join("dict.txt"),
    );
    let mut engine = RustO::initialize(conf)?;
    let result = DetectTextBuilder::new_rgb(
        &mut engine,
        crop.as_raw(),
        crop.width(),
        crop.height(),
        crop.width() as usize * 3,
    )
    .with_auto_unwarp(false)
    .with_orientation_detection(false)
    .with_line_classification(false)
    .with_layout_reading(false)
    .as_lines()
    .run()?;
    let DetectTextResult::Structured(mut lines) = result else {
        return Err("OCR 没有返回可读的文字行".into());
    };
    lines.sort_by(|a, b| {
        a.frame
            .top
            .total_cmp(&b.frame.top)
            .then(a.frame.left.total_cmp(&b.frame.left))
    });
    let text = lines
        .iter()
        .map(|line| line.text.trim())
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("\n");
    if !text.contains("秋季学期") || !text.contains("春季学期") {
        return Err("未识别出官网图片中的两个学期；请查看原图".into());
    }
    Ok((text, picture))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
struct DateRange {
    start_date: NaiveDate,
    end_date: NaiveDate,
}

fn take_number(s: &str) -> Option<(&str, &str)> {
    let n = s.bytes().take_while(u8::is_ascii_digit).count();
    (n > 0).then(|| s.split_at(n))
}

fn parse_date(s: &str) -> Option<NaiveDate> {
    let (year, s) = take_number(s)?;
    if year.len() != 4 {
        return None;
    }
    let (month, s) = take_number(s.strip_prefix('年')?)?;
    let (day, s) = take_number(s.strip_prefix('月')?)?;
    s.strip_prefix('日')?;
    NaiveDate::from_ymd_opt(year.parse().ok()?, month.parse().ok()?, day.parse().ok()?)
}

fn range_for(notes: &str, heading: &str) -> Option<DateRange> {
    let line = notes.lines().find_map(|line| {
        line.match_indices(heading).find_map(|(i, found)| {
            let prefix = &line[..i];
            if heading.starts_with("暑假") && prefix.ends_with('寒') {
                return None;
            }
            Some(&line[i + found.len()..])
        })
    })?;
    let mut digits = Vec::new();
    let mut in_digits = false;
    for (i, c) in line.char_indices() {
        if c.is_ascii_digit() && !in_digits {
            digits.push(i);
        }
        in_digits = c.is_ascii_digit();
    }
    let mut dates = digits.into_iter().filter_map(|i| parse_date(&line[i..]));
    let (start_date, end_date) = (dates.next()?, dates.next()?);
    (start_date <= end_date).then_some(DateRange {
        start_date,
        end_date,
    })
}

fn ranges(notes: &str) -> Result<Vec<(&'static str, DateRange)>, Box<dyn Error>> {
    let fall = range_for(notes, "秋季学期").ok_or("未读出秋季学期起止日期")?;
    let spring = range_for(notes, "春季学期").ok_or("未读出春季学期起止日期")?;
    if fall.end_date.checked_add_days(Days::new(1)) != Some(spring.start_date) {
        return Err("图片识别出的两个学期边界不连续，请查看原图".into());
    }
    let contains = |term: DateRange, r: DateRange| {
        term.start_date <= r.start_date && r.end_date <= term.end_date
    };
    let mut items = vec![("秋季学期", fall), ("春季学期", spring)];
    for (label, term) in [("寒假", fall), ("暑假", spring)] {
        if let Some(r) = range_for(notes, &format!("{}:", label))
            .or_else(|| {
                let formatted = notes.replace(" : ", ":").replace('：', ":");
                range_for(&formatted, &format!("{}:", label))
            })
            .filter(|r| contains(term, *r))
        {
            items.push((label, r));
        }
    }
    Ok(items)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
enum Ink {
    Red,
    Dark,
    Unclear,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
enum DayKind {
    Vacation,
    Weekend,
    RedWeekdayPendingNotice,
    OrdinaryWeekday,
    UnclearWeekday,
}

#[derive(Debug, Serialize)]
struct Day {
    date: NaiveDate,
    week: u16,
    weekday_from_monday: u32,
    ink: Ink,
    kind: DayKind,
}

impl DayKind {
    fn label(self) -> &'static str {
        match self {
            Self::Vacation => "寒暑假（校历说明）",
            Self::Weekend => "周末（调休以学校通知为准）",
            Self::RedWeekdayPendingNotice => "红字工作日（初步标记，放假待通知）",
            Self::OrdinaryWeekday => "普通工作日（按星期与图示）",
            Self::UnclearWeekday => "工作日（颜色不明）",
        }
    }
}

fn ink(boxed: impl Iterator<Item = image::Rgb<u8>>) -> Ink {
    let (mut red, mut dark) = (0u32, 0u32);
    for image::Rgb([r, g, b]) in boxed {
        if r.saturating_sub(g) > 38 && r.saturating_sub(b) > 36 && g.min(b) < 170 {
            red += 1;
        } else if r.max(g).max(b) < 140 && r.max(g).max(b) - r.min(g).min(b) < 38 {
            dark += 1;
        }
    }
    if red >= 16 && red > dark * 2 {
        Ink::Red
    } else if dark >= 16 && dark > red * 2 {
        Ink::Dark
    } else {
        Ink::Unclear
    }
}

fn classify(date: NaiveDate, ink: Ink, ranges: &[(&str, DateRange)]) -> DayKind {
    if ranges
        .iter()
        .any(|(n, r)| matches!(*n, "寒假" | "暑假") && r.start_date <= date && date <= r.end_date)
    {
        DayKind::Vacation
    } else if matches!(date.weekday(), Weekday::Sat | Weekday::Sun) {
        DayKind::Weekend
    } else {
        match ink {
            Ink::Red => DayKind::RedWeekdayPendingNotice,
            Ink::Dark => DayKind::OrdinaryWeekday,
            Ink::Unclear => DayKind::UnclearWeekday,
        }
    }
}

// Coordinates are for the current official two-panel layout, at a reference
// size of 2048x2896. Validate the blue date-grid separator pattern before using
// colors so a future redesign never silently produces false holiday labels.
fn grid_days(img: &RgbImage, ranges: &[(&str, DateRange)]) -> Option<Vec<Day>> {
    let (width, height) = img.dimensions();
    if width < 800 || height < 1000 || !(0.69..=0.74).contains(&(width as f64 / height as f64)) {
        return None;
    }
    let x = |v: f64| (v * width as f64 / 2048.0).round() as u32;
    let y = |v: f64| (v * height as f64 / 2896.0).round() as u32;
    let mut days = Vec::with_capacity(364);
    for (&(_, range), (left, right)) in ranges
        .get(..2)?
        .iter()
        .zip([(208.0, 988.0), (1126.0, 1908.0)])
    {
        if range.start_date.weekday() != Weekday::Sun
            || (range.end_date - range.start_date).num_days() != 181
        {
            return None;
        }
        let (top, bottom) = (454.0, 1978.0);
        let (dx, dy) = ((right - left) / 8.0, (bottom - top) / 26.0);
        let verified = (0..=26)
            .filter(|&row| {
                let mid = y(top + row as f64 * dy);
                let radius = (height / 450).max(1);
                (mid.saturating_sub(radius)..=(mid + radius).min(height - 1)).any(|yy| {
                    (1..=7)
                        .filter(|&c| {
                            let image::Rgb([r, g, b]) =
                                *img.get_pixel(x(left + (c as f64 + 0.57) * dx), yy);
                            b.saturating_sub(r) > 15 && g.saturating_sub(r) > 7
                        })
                        .count()
                        >= 5
                })
            })
            .count();
        if verified < 21 {
            return None;
        }
        for row in 0..26 {
            for col in 0..7 {
                let sx = left + (col + 1) as f64 * dx;
                let sy = top + row as f64 * dy;
                let area = image::imageops::crop_imm(
                    img,
                    x(sx + dx * 0.06),
                    y(sy + dy * 0.11),
                    x(sx + dx * 0.91) - x(sx + dx * 0.06),
                    y(sy + dy * 0.87) - y(sy + dy * 0.11),
                );
                let ink = ink(area.to_image().pixels().copied());
                let date = range
                    .start_date
                    .checked_add_days(Days::new((row * 7 + col) as u64))?;
                days.push(Day {
                    date,
                    week: row + 1,
                    weekday_from_monday: date.weekday().number_from_monday(),
                    ink,
                    kind: classify(date, ink, ranges),
                });
            }
        }
    }
    Some(days)
}

fn annual(
    flags: super::reference::Flags,
    expected: NaiveDate,
) -> Result<(serde_json::Value, super::reference::Metadata), Box<dyn Error>> {
    super::reference::get(
        "annual-calendar",
        flags,
        PAGE,
        |v: &serde_json::Value| {
            let Some(days) = v["days"].as_array() else {
                return false;
            };
            v["grid_verified"] == true
                && days.iter().any(|row| row["date"] == expected.to_string())
                && v["date_ranges"].as_array().is_some_and(|r| r.len() == 4)
        },
        || {
            let mut out = Vec::new();
            run(None, None, Format::Json, &mut out)?;
            Ok(serde_json::from_slice(&out)?)
        },
    )
}

pub(super) fn refresh() -> Result<(), Box<dyn Error>> {
    annual(
        super::reference::Flags {
            refresh: true,
            offline: false,
        },
        super::calendar::beijing_date(std::time::SystemTime::now())?,
    )
    .map(|_| ())
}

pub(super) fn cached(
    date: Option<NaiveDate>,
    format: Format,
    flags: super::reference::Flags,
    mut out: impl Write,
) -> Result<(), Box<dyn Error>> {
    let expected = date.unwrap_or(super::calendar::beijing_date(std::time::SystemTime::now())?);
    let (mut data, meta) = annual(flags, expected)?;
    if let Some(date) = date {
        data["date"] = data["days"]
            .as_array()
            .and_then(|days| days.iter().find(|row| row["date"] == date.to_string()))
            .cloned()
            .ok_or("Date not covered by calendar")?;
        data["days"] = serde_json::Value::Null;
    }
    match format {
        Format::Json => {
            data["reference"] = serde_json::to_value(meta)?;
            serde_json::to_writer_pretty(&mut out, &data)?;
            writeln!(out)?;
        }
        Format::Text => {
            writeln!(out, "校历图片识别｜{} ({})", meta.source, meta.updated)?;
            writeln!(out, "原图：{}", data["image_url"].as_str().unwrap_or("-"))?;
            if let Some(rows) = data["date_ranges"].as_array() {
                for row in rows {
                    writeln!(
                        out,
                        "{}\t{} 至 {}",
                        row["name"].as_str().unwrap_or("-"),
                        row["start_date"].as_str().unwrap_or("-"),
                        row["end_date"].as_str().unwrap_or("-")
                    )?;
                }
            }
            if let Some(d) = date {
                writeln!(
                    out,
                    "{d}｜第 {} 周｜{}（节假日以学校通知为准）",
                    data["date"]["week"],
                    data["date"]["kind"].as_str().unwrap_or("-")
                )?;
            }
            writeln!(
                out,
                "\n图下注释（OCR 原文）\n{}",
                data["notes_ocr"].as_str().unwrap_or("")
            )?;
        }
    }
    Ok(())
}

pub(super) fn run(
    input: Option<&Path>,
    date: Option<NaiveDate>,
    format: Format,
    mut out: impl Write,
) -> Result<(), Box<dyn Error>> {
    let (bytes, url) = if let Some(path) = input {
        let mut bytes = Vec::new();
        if !std::fs::metadata(path)?.is_file() {
            return Err("校历图片必须是普通文件".into());
        }
        let f = std::fs::File::open(path)?;
        if !f.metadata()?.is_file() {
            return Err("校历图片必须是普通文件".into());
        }
        f.take(MAX_IMAGE as u64 + 1).read_to_end(&mut bytes)?;
        if bytes.len() > MAX_IMAGE {
            return Err("校历图片超过 12 MiB".into());
        }
        (bytes, None)
    } else {
        let url = image_url(std::str::from_utf8(&fetch(PAGE, 1024 * 1024)?)?)?;
        (fetch(&url, MAX_IMAGE)?, Some(url))
    };
    let (notes, picture) = read_notes(&bytes)?;
    let ranges = ranges(&notes)?;
    let days = grid_days(&picture, &ranges);
    let picked = if let Some(d) = date {
        Some(
            days.as_ref()
                .ok_or("未能验证图片表格的网格位置，请查看原图")?
                .iter()
                .find(|row| row.date == d)
                .ok_or("指定日期不在这张官网学年校历内")?,
        )
    } else {
        None
    };
    let marks = days.as_ref().map(|ds| {
        ds.iter()
            .filter(|d| d.kind == DayKind::RedWeekdayPendingNotice)
            .map(|d| d.date)
            .collect::<Vec<_>>()
    });
    match format {
        Format::Text => {
            writeln!(out, "校历图片识别")?;
            if let Some(url) = url.as_deref() {
                writeln!(out, "来源：{PAGE}\n原图：{url}\n")?;
            } else {
                writeln!(out, "来源：本地图片\n")?;
            }
            for (name, r) in ranges {
                writeln!(out, "{name}\t{} 至 {}", r.start_date, r.end_date)?;
            }
            if let Some(d) = picked {
                writeln!(out, "\n{}｜第 {} 周｜{}", d.date, d.week, d.kind.label())?;
            } else if let Some(marks) = marks.as_ref() {
                writeln!(
                    out,
                    "\n红字工作日（法定节日放假及调休以学校通知为准）：{}",
                    marks
                        .iter()
                        .map(ToString::to_string)
                        .collect::<Vec<_>>()
                        .join("、")
                )?;
            } else {
                writeln!(out, "\n未能验证日期格位置，仅显示注释识别结果。")?;
            }
            writeln!(out, "\n图下注释（OCR 原文）\n{notes}")?;
        }
        Format::Json => {
            let items=ranges.into_iter().map(|(name,r)|json!({"name":name,"start_date":r.start_date,"end_date":r.end_date})).collect::<Vec<_>>();
            serde_json::to_writer_pretty(
                &mut out,
                &json!({"source":if url.is_some() {"neu-official-calendar-image"} else {"local-calendar-image"},
                "page_url":url.as_ref().map(|_| PAGE),"image_url":url,"date_ranges":items,"notes_ocr":notes,
                "date":picked,"grid_verified":days.is_some(),"days":if date.is_none(){days.as_deref()}else{None},
                "red_weekdays_pending_notice":marks}),
            )?;
            writeln!(out)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_only_same_site_calendar_asset() {
        assert_eq!(image_url("<img src='/logo.png'><IMG class='x img_vsb_content' alt='abc' src='/__local/A/1.jpg'/>").unwrap(),
            format!("{ORIGIN}/__local/A/1.jpg"));
        for s in [
            "//evil.example/__local/a.jpg",
            "/__local/../a.jpg",
            "/__local/a%20.jpg",
            "/__local/a.jpg?x=1",
        ] {
            assert!(image_url(&format!("<img class='img_vsb_content' src='{s}'>")).is_err());
        }
        assert!(image_url("<img class='img_vsb_content' src='/__local/1.jpg'><img class='img_vsb_content' src='/__local/2.jpg'>").is_err());
    }

    #[test]
    fn verifies_chronology_and_extracts_recognized_holidays() {
        let notes = "秋季学期 : 2026年8月30日(周日)至2027年2月27日(周六)\n春季学期 : 2027年2月28日至2027年8月28日\n寒暑假：共12周。其中寒假 : 2027年1月17日至2027年2月27日；\n暑假：2027年7月18日至2027年8月28日。";
        let dates = ranges(notes).unwrap();
        assert_eq!(dates.len(), 4);
        assert_eq!(dates[2].1.start_date.to_string(), "2027-01-17");
        assert!(ranges(&notes.replace("2月28日", "2月26日")).is_err());
    }
    #[test]
    fn red_ink_is_not_automatically_a_confirmed_holiday() {
        let date = |s| NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap();
        let marker = ink(std::iter::repeat_n(image::Rgb([190, 30, 20]), 40));
        assert_eq!(marker, Ink::Red);
        assert_eq!(
            classify(date("2026-10-01"), marker, &[]),
            DayKind::RedWeekdayPendingNotice
        );
        assert_eq!(classify(date("2026-10-03"), marker, &[]), DayKind::Weekend);
        let vacation = DateRange {
            start_date: date("2027-01-17"),
            end_date: date("2027-02-27"),
        };
        assert_eq!(
            classify(date("2027-01-18"), Ink::Dark, &[("寒假", vacation)]),
            DayKind::Vacation
        );
        assert_eq!(
            classify(date("2026-12-14"), Ink::Dark, &[]),
            DayKind::OrdinaryWeekday
        );
    }

    #[test]
    fn rejects_images_without_the_date_grid() {
        let img = RgbImage::from_pixel(1024, 1448, image::Rgb([255, 255, 255]));
        let dates = ranges(
            "秋季学期：2026年8月30日至2027年2月27日。\n春季学期：2027年2月28日至2027年8月28日。",
        )
        .unwrap();
        assert!(grid_days(&img, &dates).is_none());
    }
}
