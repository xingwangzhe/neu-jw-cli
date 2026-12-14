use chrono::NaiveDate;
use clap::{Args, ValueEnum};
use serde_json::Value;
use std::{
    error::Error,
    fs::{self, File},
    io::{Read, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

const ORIGIN: &str = "https://jwxt.neu.edu.cn";
const MAX_COOKIE: usize = 8192;
const MAX_RESPONSE: u64 = super::INPUT_LIMIT;

#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
pub enum Query {
    Term,
    TermWeeks,
    PersonalCampuses,
    PersonalSections,
    PersonalTimetable,
    Courses,
    Exams,
    Scores,
    CalendarWeek,
    CalendarMonth,
    CalendarDay,
    Menus,
    Apps,
    ClassTypes,
    ClassDetail,
}

#[derive(Args)]
pub struct RequestArgs {
    #[arg(value_enum)]
    query: Query,
    /// A private, owner-only mode-0600 file containing one Cookie header value.
    #[arg(long, value_name = "PRIVATE_FILE")]
    session_file: PathBuf,
    #[arg(long, value_name = "YYYY-YYYY-N")]
    term: Option<String>,
    #[arg(long, value_name = "CODE")]
    campus: Option<String>,
    #[arg(long, value_name = "N", value_parser = clap::value_parser!(u16).range(1..=60))]
    week: Option<u16>,
    #[arg(long, value_name = "YYYY-MM-DD")]
    date: Option<NaiveDate>,
    /// Role code displayed in the authorized owner session (menus/day/month only).
    #[arg(long, value_name = "CODE")]
    role: Option<String>,
    /// Class record CODE returned by the official class list; not the display name.
    #[arg(long, value_name = "CODE")]
    class_code: Option<String>,
    /// Authorized class schedule type KBLX returned by ClassTypes.
    #[arg(long, value_name = "CODE")]
    kind_code: Option<String>,
}

#[derive(Debug, Eq, PartialEq)]
enum Method {
    Get,
    Post,
}

struct Request {
    path: &'static str,
    method: Method,
    params: Vec<(&'static str, String)>,
}

fn checked_code(value: Option<&str>, name: &str) -> Result<String, String> {
    let value = value.ok_or_else(|| format!("missing --{name}"))?;
    if !(1..=24).contains(&value.len())
        || !value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    {
        return Err(format!("invalid --{name}"));
    }
    Ok(value.to_owned())
}

fn checked_term(value: Option<&str>) -> Result<String, String> {
    let s = checked_code(value, "term")?;
    let fields = s.split('-').collect::<Vec<_>>();
    if fields.len() != 3
        || fields[0].len() != 4
        || fields[1].len() != 4
        || !fields[0].bytes().all(|b| b.is_ascii_digit())
        || !fields[1].bytes().all(|b| b.is_ascii_digit())
        || !matches!(fields[2], "1" | "2" | "3")
    {
        return Err("invalid --term: expected YYYY-YYYY-N".into());
    }
    Ok(s)
}

fn build(args: &RequestArgs) -> Result<Request, String> {
    use Query::*;
    let has_term = matches!(
        args.query,
        TermWeeks
            | PersonalCampuses
            | PersonalSections
            | PersonalTimetable
            | ClassDetail
            | Courses
            | Exams
            | Scores
    );
    let has_campus = matches!(
        args.query,
        PersonalSections | PersonalTimetable | ClassDetail
    );
    let has_date = matches!(args.query, CalendarWeek | CalendarMonth | CalendarDay);
    let has_role = matches!(args.query, CalendarMonth | CalendarDay | Menus);
    for (present, allowed, name) in [
        (args.term.is_some(), has_term, "term"),
        (args.campus.is_some(), has_campus, "campus"),
        (
            args.week.is_some(),
            matches!(args.query, PersonalTimetable | ClassDetail),
            "week",
        ),
        (args.date.is_some(), has_date, "date"),
        (args.role.is_some(), has_role, "role"),
        (
            args.class_code.is_some(),
            args.query == ClassDetail,
            "class-code",
        ),
        (
            args.kind_code.is_some(),
            args.query == ClassDetail,
            "kind-code",
        ),
    ] {
        if present && !allowed {
            return Err(format!("--{name} does not apply to this query"));
        }
    }
    let (path, method) = match args.query {
        Term => ("/jwapp/sys/jwpubapp/modules/gg/cxmrxnxq.do", Method::Post),
        TermWeeks => (
            "/jwapp/sys/kbbpapp/api/schoolCalendar/getTermWeeks.do",
            Method::Post,
        ),
        PersonalCampuses => (
            "/jwapp/sys/kbapp/api/wdkbcx/getMyScheduledCampus.do",
            Method::Post,
        ),
        PersonalSections => (
            "/jwapp/sys/kbapp/api/wdkbcx/getMySectionList.do",
            Method::Post,
        ),
        PersonalTimetable => (
            "/jwapp/sys/kbapp/api/wdkbcx/getMyScheduleDetail.do",
            Method::Post,
        ),
        Courses => (
            "/jwapp/sys/homeapp/api/home/student/courses.do",
            Method::Get,
        ),
        Exams => ("/jwapp/sys/homeapp/api/home/student/exams.do", Method::Get),
        Scores => ("/jwapp/sys/homeapp/api/home/student/scores.do", Method::Get),
        CalendarWeek => (
            "/jwapp/sys/homeapp/api/home/teachingSchedule/classWeek.do",
            Method::Get,
        ),
        CalendarMonth => (
            "/jwapp/sys/homeapp/api/home/teachingSchedule/list.do",
            Method::Get,
        ),
        CalendarDay => (
            "/jwapp/sys/homeapp/api/home/teachingSchedule/detail.do",
            Method::Get,
        ),
        Menus => ("/jwapp/sys/homeapp/api/home/menus.do", Method::Post),
        Apps => ("/jwapp/sys/homeapp/api/home/myApps.do", Method::Post),
        ClassTypes => (
            "/jwapp/sys/kbapp/api/qxkbcx/getScheduleTypeList.do",
            Method::Post,
        ),
        ClassDetail => (
            "/jwapp/sys/kbapp/api/qxkbcx/getScheduleDetail.do",
            Method::Post,
        ),
    };
    let mut params = Vec::new();
    if args.query == Term {
        params.extend([
            ("CSDM", "SYS".into()),
            ("ZCSDM", "DQXNXQDM".into()),
            ("SFSY", "1".into()),
        ]);
    }
    if has_term {
        let key = if matches!(args.query, Courses | Exams | Scores) {
            "termCode"
        } else {
            "XNXQDM"
        };
        params.push((key, checked_term(args.term.as_deref())?));
    }
    if has_campus {
        params.push(("XQDM", checked_code(args.campus.as_deref(), "campus")?));
    }
    if let Some(week) = args.week {
        params.push(("ZC", week.to_string()));
    }
    if has_date {
        params.push(("rq", args.date.ok_or("missing --date")?.to_string()));
    }
    if has_role {
        let key = if args.query == Menus {
            "userType"
        } else {
            "lxdm"
        };
        params.push((key, checked_code(args.role.as_deref(), "role")?));
    }
    if args.query == ClassDetail {
        let id = args.class_code.as_deref().ok_or("missing --class-code")?;
        if !(1..=64).contains(&id.len())
            || !id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        {
            return Err("invalid --class-code; use the official class record CODE".into());
        }
        params.push(("CODE", id.to_owned()));
        params.push((
            "KBLX",
            checked_code(args.kind_code.as_deref(), "kind-code")?,
        ));
    }
    Ok(Request {
        path,
        method,
        params,
    })
}

#[cfg(target_os = "linux")]
fn read_cookie(path: &Path) -> Result<String, Box<dyn Error>> {
    use std::os::unix::{fs::MetadataExt, fs::OpenOptionsExt};
    // Reject nonregular files before opening; O_NOFOLLOW|O_NONBLOCK additionally
    // prevents symlink/FIFO races on Linux (portable GUI support is not assumed).
    let before = fs::symlink_metadata(path).map_err(|_| "cannot open private session file")?;
    let uid = fs::metadata("/proc/self")?.uid();
    let valid = |m: &fs::Metadata| m.is_file() && m.uid() == uid && m.mode() & 0o7777 == 0o600;
    if !valid(&before) {
        return Err("session file must be a regular file owned by this user, mode 0600".into());
    }
    const O_NOFOLLOW: i32 = 0o400000;
    const O_NONBLOCK: i32 = 0o4000;
    let file = File::options()
        .read(true)
        .custom_flags(O_NOFOLLOW | O_NONBLOCK)
        .open(path)
        .map_err(|_| "cannot open private session file")?;
    let after = file.metadata()?;
    if !valid(&after) || before.ino() != after.ino() || before.dev() != after.dev() {
        return Err("session file changed during open or is not private".into());
    }
    let mut data = String::new();
    file.take((MAX_COOKIE + 3) as u64)
        .read_to_string(&mut data)
        .map_err(|_| "session file is unreadable or not UTF-8")?;
    let value = data.strip_suffix('\n').unwrap_or(&data);
    let value = value.strip_suffix('\r').unwrap_or(value);
    if !valid_cookie(value) {
        return Err("session file must contain one nonempty Cookie header value only".into());
    }
    Ok(value.to_owned())
}

#[cfg(not(target_os = "linux"))]
fn read_cookie(_: &Path) -> Result<String, Box<dyn Error>> {
    Err("live session-file mode is supported on Linux only".into())
}

fn valid_cookie(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= MAX_COOKIE
        && value.bytes().all(|b| (0x20..=0x7e).contains(&b))
        && value.split(';').all(|part| {
            part.trim().split_once('=').is_some_and(|(name, _)| {
                !name.is_empty()
                    && name
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b"_-.!#$%&'*+`^|~".contains(&b))
            })
        })
}

fn curl(request: &Request) -> Command {
    let mut cmd = Command::new("/usr/bin/curl");
    cmd.env_clear().args([
        "--disable",
        "--silent",
        "--proto",
        "=https",
        "--proto-redir",
        "=https",
        "--noproxy",
        "*",
        "--max-redirs",
        "0",
        "--connect-timeout",
        "8",
        "--max-time",
        "25",
        "--max-filesize",
        "33554432",
        "--header",
        "@-",
        "--header",
        "Accept: application/json",
        "--header",
        "X-Requested-With: XMLHttpRequest",
        "--header",
        "Fetch-Api: true",
        "--write-out",
        "\n%{http_code}",
    ]);
    // No --location; a redirect never causes the header to reach another endpoint.
    match request.method {
        Method::Get => {
            cmd.arg("--get");
        }
        Method::Post => {
            cmd.args([
                "--request",
                "POST",
                "--header",
                "Content-Type: application/x-www-form-urlencoded",
            ]);
        }
    }
    for (name, value) in &request.params {
        cmd.args(["--data-urlencode", &format!("{name}={value}")]);
    }
    cmd.arg(format!("{ORIGIN}{}", request.path))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    cmd
}

fn decode_wire(buf: &[u8]) -> Result<Value, Box<dyn Error>> {
    let (body, status) = buf.split_last_chunk::<4>().ok_or("missing HTTP status")?;
    if status[0] != b'\n' || !status[1..].iter().all(u8::is_ascii_digit) {
        return Err("invalid HTTP status".into());
    }
    let status = ((status[1] - b'0') as u16) * 100
        + ((status[2] - b'0') as u16) * 10
        + ((status[3] - b'0') as u16);
    match status {
        200 => {}
        301..=399 | 401 => return Err("school session missing or expired (redirect or HTTP 401); follow normal school sign-in".into()),
        403 => return Err("HTTP 403: school refused this request or role".into()),
        _ => return Err(format!("unexpected school HTTP status {status}").into()),
    }
    let json: Value = serde_json::from_slice(body).map_err(
        |_| "school did not return JSON; this may be a login page or an intermediary error",
    )?;
    match json.get("code").and_then(Value::as_str) {
        Some("0") if json.get("datas").is_some_and(|data| !data.is_null()) => Ok(json),
        Some("401") => Err("school session expired (code 401); follow normal school sign-in".into()),
        Some("403") => Err("school refused this request or role (code 403)".into()),
        _ => Err("school did not return a recognized success envelope (expected code string 0 and non-null datas)".into()),
    }
}

pub fn run(args: RequestArgs, mut out: impl Write) -> Result<(), Box<dyn Error>> {
    let request = build(&args)?;
    let cookie = read_cookie(&args.session_file)?;
    let mut child = curl(&request)
        .spawn()
        .map_err(|_| "unable to run /usr/bin/curl")?;
    let mut input = child
        .stdin
        .take()
        .ok_or("unable to open private header pipe")?;
    // Credentials never appear in a process argument or environment variable.
    let written = std::io::Write::write_fmt(&mut input, format_args!("Cookie: {cookie}\n"));
    drop(input);
    drop(cookie);
    let mut bytes = Vec::new();
    let received = child
        .stdout
        .take()
        .ok_or("unable to open HTTP result pipe")?
        .take(MAX_RESPONSE + 5)
        .read_to_end(&mut bytes);
    if received.is_err() || bytes.len() as u64 > MAX_RESPONSE + 4 {
        let _ = child.kill();
        let _ = child.wait();
        return Err("response read failed or size limit exceeded".into());
    }
    let status = child.wait()?;
    if !status.success() {
        return Err(format!(
            "HTTPS transport failed (curl status {}); no data emitted",
            status.code().unwrap_or(-1)
        )
        .into());
    }
    written.map_err(|_| "unable to pass private session headers")?;
    let data = decode_wire(&bytes)?;
    serde_json::to_writer_pretty(&mut out, &data)?;
    writeln!(out)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn example(query: Query) -> RequestArgs {
        RequestArgs {
            query,
            session_file: "not-opened".into(),
            term: None,
            campus: None,
            week: None,
            date: None,
            role: None,
            class_code: None,
            kind_code: None,
        }
    }

    #[test]
    fn tests_method_and_parameter_names_are_fixed() {
        let mut a = example(Query::PersonalTimetable);
        a.term = Some("2026-2027-1".into());
        a.campus = Some("01".into());
        a.week = Some(16);
        let built = build(&a).unwrap();
        assert_eq!(built.method, Method::Post);
        assert_eq!(
            built.params,
            [
                ("XNXQDM", "2026-2027-1".into()),
                ("XQDM", "01".into()),
                ("ZC", "16".into())
            ]
        );
        a.query = Query::Courses;
        assert!(build(&a).is_err());
        a.campus = None;
        a.week = None;
        let course = build(&a).unwrap();
        assert_eq!(course.method, Method::Get);
        assert_eq!(course.params, [("termCode", "2026-2027-1".into())]);
    }

    #[test]
    fn login_failures_never_look_like_empty_data() {
        assert!(decode_wire(b"<html>secret</html>\n200").is_err());
        assert!(decode_wire(b"\n302").is_err());
        assert!(decode_wire(b"{\"code\":\"403\"}\n200").is_err());
        assert!(decode_wire(b"{\"code\":0,\"datas\":[]}\n200").is_err());
        assert!(decode_wire(b"{\"code\":\"0\",\"datas\":[]}\n200").is_ok());
    }

    #[test]
    fn curl_invocation_is_pinned_and_does_not_follow_redirects() {
        let request = build(&example(Query::Apps)).unwrap();
        let invocation = curl(&request);
        let argv = invocation
            .get_args()
            .map(|arg| arg.to_str().unwrap())
            .collect::<Vec<_>>();
        assert_eq!(argv.first(), Some(&"--disable"));
        assert!(!argv.contains(&"--location"));
        assert!(argv.windows(2).any(|p| p == ["--noproxy", "*"]));
        assert!(argv.windows(2).any(|p| p == ["--header", "@-"]));
        assert!(
            argv.windows(2)
                .any(|p| p == ["--header", "Fetch-Api: true"])
        );
        assert_eq!(
            argv.last(),
            Some(&"https://jwxt.neu.edu.cn/jwapp/sys/homeapp/api/home/myApps.do")
        );
    }

    #[test]
    fn class_detail_uses_only_the_authorized_code_and_type() {
        let types = build(&example(Query::ClassTypes)).unwrap();
        assert!(types.params.is_empty());
        assert_eq!(types.method, Method::Post);
        let mut detail = example(Query::ClassDetail);
        detail.term = Some("2026-2027-1".into());
        detail.campus = Some("01".into());
        detail.week = Some(16);
        assert!(build(&detail).is_err());
        detail.class_code = Some("演示班".into());
        detail.kind_code = Some("demo".into());
        assert!(build(&detail).is_err());
        detail.class_code = Some("DEMO-CLASS-CODE".into());
        let built = build(&detail).unwrap();
        assert_eq!(
            built.path,
            "/jwapp/sys/kbapp/api/qxkbcx/getScheduleDetail.do"
        );
        assert!(built.params.contains(&("CODE", "DEMO-CLASS-CODE".into())));
        assert!(built.params.contains(&("KBLX", "demo".into())));
        assert!(built.params.contains(&("ZC", "16".into())));
        assert_eq!(built.method, Method::Post);
    }

    #[test]
    fn cookie_validation_blocks_header_injection() {
        assert!(valid_cookie("SESSION=abcd==; SSO=efgh"));
        assert!(!valid_cookie("SESSION=abcd\r\nX-Test: nope"));
        assert!(!valid_cookie("Cookie: SESSION=abcd"));
    }
}
