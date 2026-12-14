use chrono::NaiveDate;
use clap::{Args, ValueEnum};
use serde_json::Value;
use std::{
    cell::RefCell,
    error::Error,
    io::{Read, Write},
    path::{Path, PathBuf},
    process::{Child, ChildStdin, ChildStdout, Command, Stdio},
    time::{Duration, Instant},
};

const ORIGIN: &str = "https://jwxt.neu.edu.cn";
#[cfg(any(target_os = "linux", test))]
const MAX_COOKIE: usize = 8192;
const MAX_RESPONSE: u64 = super::INPUT_LIMIT;
pub(super) const BELL_TIMES_BUDGET_SECS: u64 = 3;

#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
pub enum Query {
    /// Current term code and name.
    Term,
    /// Teaching-week boundaries. Requires --term.
    TermWeeks,
    /// Campus codes for the signed-in account. Requires --term.
    PersonalCampuses,
    /// Period layout for a campus. Requires --term and --campus.
    PersonalSections,
    /// Personal timetable. Requires --term and --campus; --week is optional.
    PersonalTimetable,
    /// Signed-in student course list. Requires --term.
    Courses,
    /// Signed-in student exam summary from the homepage. Requires --term.
    Exams,
    /// Full exam arrangements for the signed-in student. Requires --term.
    MyExams,
    /// Signed-in student score summary. Requires --term.
    Scores,
    /// Personal grades for a term. Requires --term.
    Grades,
    /// List study plans.
    Plans,
    /// Read the selected study plan. Requires --plan-code.
    Plan,
    /// Read the selected plan’s course-group requirements. Requires --plan-code.
    PlanGroups,
    /// List courses in the selected plan.
    PlanCourses,
    /// Teaching week for a date in the homepage calendar. Requires --date.
    CalendarWeek,
    /// Homepage calendar events for a month. Requires --date and --role.
    CalendarMonth,
    /// Homepage calendar events for a day. Requires --date and --role.
    CalendarDay,
    /// Raw homepage class-period times across campuses. No query arguments.
    BellTimes,
    /// Menus visible to a role in the signed-in session. Requires --role.
    Menus,
    /// Applications visible to the signed-in account.
    Apps,
    /// Available NEU timetable types and identifiers.
    ClassTypes,
    /// Raw class timetable. Requires --term, --campus, --class-code, and --kind-code.
    ClassDetail,
}

#[derive(Args)]
pub struct RequestArgs {
    #[arg(value_enum)]
    query: Query,
    /// Linux only: private mode-0600 file containing a single Cookie header value.
    #[arg(long, value_name = "PRIVATE_FILE", value_hint=clap::ValueHint::FilePath)]
    session_file: Option<PathBuf>,
    /// Study plan identifier (PYFADM) returned by request plans.
    #[arg(long, value_name = "PLAN_CODE")]
    plan_code: Option<String>,
    /// Page number for plans; defaults to 1.
    #[arg(long,value_parser=clap::value_parser!(u32).range(1..))]
    page: Option<u32>,
    /// Print selected fields instead of the JSON envelope
    #[arg(long)]
    table: bool,
    /// Academic term code for queries that require a term (e.g. 2026-2027-1).
    #[arg(long, value_name = "YYYY-YYYY-N")]
    term: Option<String>,
    /// Campus code (XQDM) for timetable and period queries.
    #[arg(long, value_name = "CODE")]
    campus: Option<String>,
    /// Optional teaching week for a raw timetable query (1-60).
    #[arg(long, value_name = "N", value_parser = clap::value_parser!(u16).range(1..=60))]
    week: Option<u16>,
    /// Date for the corresponding homepage calendar query.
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

pub(super) fn checked_term(value: Option<&str>) -> Result<String, String> {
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

impl Query {
    fn route(self) -> (&'static str, Method) {
        use Query::*;
        match self {
            Grades => ("/jwapp/sys/cjzhcxapp/modules/wdcj/cxwdcj.do", Method::Post),
            Plans => (
                "/jwapp/sys/pyfagl/modules/pyfacxcd/pyfacdxxcx.do",
                Method::Post,
            ),
            Plan => (
                "/jwapp/sys/pyfagl/modules/pyfaglepg/pyfacx.do",
                Method::Post,
            ),
            PlanGroups => (
                "/jwapp/sys/pyfagl/modules/pyfaglepg/pyfakzcx.do",
                Method::Post,
            ),
            PlanCourses => (
                "/jwapp/sys/pyfagl/modules/pyfaglepg/pyfakzkccx.do",
                Method::Post,
            ),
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
            MyExams => (
                "/jwapp/sys/wdkwapp/api/wdks/queryMyExamArrangeMent.do",
                Method::Post,
            ),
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
            BellTimes => (
                "/jwapp/sys/homeapp/api/dzhome/querySectionInfo.do",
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
        }
    }
    pub fn endpoint(self) -> (&'static str, &'static str) {
        let (path, method) = self.route();
        (
            path,
            match method {
                Method::Get => "GET",
                Method::Post => "POST",
            },
        )
    }
}
impl Query {
    fn requires(self, name: &str) -> bool {
        use Query::*;
        match name {
            "term" => matches!(
                self,
                TermWeeks
                    | PersonalCampuses
                    | PersonalSections
                    | PersonalTimetable
                    | ClassDetail
                    | Courses
                    | Exams
                    | MyExams
                    | Grades
                    | Scores
            ),
            "campus" => matches!(self, PersonalSections | PersonalTimetable | ClassDetail),
            "date" => matches!(self, CalendarWeek | CalendarMonth | CalendarDay),
            "role" => matches!(self, CalendarMonth | CalendarDay | Menus),
            "plan-code" => matches!(self, Plan | PlanGroups | PlanCourses),
            "class-code" | "kind-code" => self == ClassDetail,
            _ => false,
        }
    }

    fn accepts(self, name: &str) -> bool {
        self.requires(name)
            || match name {
                "session-file" => true,
                "page" => self == Self::Plans,
                "table" => columns(self).is_some(),
                "week" => matches!(self, Self::PersonalTimetable | Self::ClassDetail),
                _ => false,
            }
    }
}

/// Handle query-specific help without changing the established request syntax.
pub(super) fn query_help(
    args: &[std::ffi::OsString],
    mut out: impl Write,
) -> std::io::Result<bool> {
    let [_, request, name, help] = args else {
        return Ok(false);
    };
    if request != "request" || !(help == "--help" || help == "-h") {
        return Ok(false);
    }
    let Some(query) = name
        .to_str()
        .and_then(|name| Query::from_str(name, false).ok())
    else {
        return Ok(false);
    };
    let cli = <super::Args as clap::CommandFactory>::command();
    let req = cli.find_subcommand("request").expect("request command");
    let flags = || {
        req.get_arguments().filter_map(|arg| {
            let name = arg.get_long()?;
            query.accepts(name).then_some((name, arg))
        })
    };
    let value_name = |arg: &clap::Arg| {
        arg.get_value_names()
            .and_then(|names| names.first())
            .map_or("", |v| v.as_str())
            .to_owned()
    };
    let meta = query.to_possible_value().expect("visible query");
    let (path, method) = query.endpoint();
    writeln!(out, "{}", meta.get_help().expect("documented query"))?;
    writeln!(out, "\nEndpoint: {method} {path}\n")?;
    write!(out, "Usage: neu-jw request {} [OPTIONS]", meta.get_name())?;
    for (name, arg) in flags().filter(|(name, _)| query.requires(name)) {
        write!(out, " --{name} <{}>", value_name(arg))?;
    }
    writeln!(out, "\n\nOptions:")?;
    for (name, arg) in flags() {
        let value = value_name(arg);
        let marker = if query.requires(name) {
            " (required)"
        } else {
            ""
        };
        if !arg.get_action().takes_values() {
            writeln!(out, "  --{name}{marker}")?;
        } else {
            let placeholder = if value.is_empty() { "VALUE" } else { &value };
            writeln!(out, "  --{name} <{placeholder}>{marker}")?;
        }
        if let Some(help) = arg.get_long_help().or_else(|| arg.get_help()) {
            writeln!(out, "      {help}")?;
        }
    }
    writeln!(
        out,
        "  -h, --help\n      Print this query's help without connecting to NEU."
    )?;
    Ok(true)
}

fn build(args: &RequestArgs) -> Result<Request, String> {
    use Query::*;
    let has_term = args.query.requires("term");
    let has_campus = args.query.requires("campus");
    let has_date = args.query.requires("date");
    let has_role = args.query.requires("role");
    for (present, name) in [
        (args.plan_code.is_some(), "plan-code"),
        (args.page.is_some(), "page"),
        (args.table, "table"),
        (args.term.is_some(), "term"),
        (args.campus.is_some(), "campus"),
        (args.week.is_some(), "week"),
        (args.date.is_some(), "date"),
        (args.role.is_some(), "role"),
        (args.class_code.is_some(), "class-code"),
        (args.kind_code.is_some(), "kind-code"),
    ] {
        if present && !args.query.accepts(name) {
            return Err(format!("--{name} does not apply to this query"));
        }
    }
    let (path, method) = args.query.route();
    let mut params = Vec::new();
    if args.query == Term {
        params.extend([
            ("CSDM", "SYS".into()),
            ("ZCSDM", "DQXNXQDM".into()),
            ("SFSY", "1".into()),
        ]);
    }
    if args.query == Plans {
        params.extend([
            ("querySetting", "[]".into()),
            ("pageSize", "10".into()),
            ("pageNumber", args.page.unwrap_or(1).to_string()),
        ]);
    }
    if matches!(args.query, Plan | PlanGroups | PlanCourses) {
        params.push((
            "PYFADM",
            checked_code(args.plan_code.as_deref(), "plan-code")?,
        ));
    }
    if args.query == Grades {
        let term = checked_term(args.term.as_deref())?;
        params.push(("querySetting",serde_json::json!([{"name":"XNXQDM","value":term,"builder":"m_value_equal","linkOpt":"AND"}]).to_string()));
    } else if has_term {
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
    use std::{
        fs::{self, File},
        os::unix::{fs::MetadataExt, fs::OpenOptionsExt},
    };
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

#[cfg(any(target_os = "linux", test))]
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

fn curl(request: &Request, max_time: Option<u64>) -> Command {
    let connect = max_time.unwrap_or(8).to_string();
    let total = max_time.unwrap_or(25).to_string();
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
        &connect,
        "--max-time",
        &total,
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
    if request.path.starts_with("/jwapp/code/") {
        cmd.args([
            "--referer",
            concat!(
                "https://jwxt.neu.edu.cn",
                "/jwapp/sys/kxjas/*default/index.do"
            ),
        ]);
    }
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
    success(json)
}
pub(super) fn success(json: Value) -> Result<Value, Box<dyn Error>> {
    match json.get("code").and_then(Value::as_str) {
        Some("0") if json.get("datas").is_some_and(|data| !data.is_null()) => Ok(json),
        Some("401") => Err("school session expired (code 401); follow normal school sign-in".into()),
        Some("403") => Err("school refused this request or role (code 403)".into()),
        _ => Err("school did not return a recognized success envelope (expected code string 0 and non-null datas)".into()),
    }
}

fn helper(mode: &str) -> Result<Command, Box<dyn Error>> {
    let (runtime, script) = super::paths::login()?;
    let mut cmd = Command::new(runtime);
    cmd.arg(script)
        .arg(mode)
        .env("XDG_STATE_HOME", super::paths::state_home()?);
    Ok(cmd)
}
pub(super) fn login(info: bool, browser: Option<&Path>) -> Result<(), Box<dyn Error>> {
    let mut command = helper(if info { "browser-info" } else { "login" })?;
    if let Some(path) = browser {
        command.arg(path);
    }
    if !command.status()?.success() {
        return Err("Browser selection or NEU sign-in did not complete".into());
    }
    Ok(())
}
pub fn auth(mode: &str) -> Result<(), Box<dyn Error>> {
    let status = helper(mode)?.status()?;
    if !status.success() {
        return Err("登录状态操作未完成".into());
    }
    Ok(())
}
// One private helper per CLI invocation. There is no background service or
// listening socket. Single-request commands still start the helper only on demand.
thread_local! {
    static WORKER: RefCell<Option<QueryWorker>> = const { RefCell::new(None) };
}

const MAX_QUERY: usize = 1024 * 1024;
const ERROR_FRAME: u32 = 1 << 31;

struct QueryWorker {
    child: Child,
    input: ChildStdin,
    output: ChildStdout,
}

impl QueryWorker {
    fn start() -> Result<Self, Box<dyn Error>> {
        let mut child = helper("request-worker")?
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()?;
        let input = child.stdin.take().expect("worker stdin is piped");
        let output = child.stdout.take().expect("worker stdout is piped");
        Ok(Self {
            child,
            input,
            output,
        })
    }

    fn exchange(&mut self, data: &[u8]) -> std::io::Result<(bool, Vec<u8>)> {
        let size = u32::try_from(data.len()).map_err(std::io::Error::other)?;
        self.input.write_all(&size.to_be_bytes())?;
        self.input.write_all(data)?;
        read_query_frame(&mut self.output)
    }
}

impl Drop for QueryWorker {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn read_query_frame(mut source: impl Read) -> std::io::Result<(bool, Vec<u8>)> {
    let mut header = [0; 4];
    source.read_exact(&mut header)?;
    let bits = u32::from_be_bytes(header);
    let len = bits & !ERROR_FRAME;
    if u64::from(len) > MAX_RESPONSE {
        return Err(std::io::Error::other("response exceeds size limit"));
    }
    let mut payload = vec![0; len as usize];
    source.read_exact(&mut payload)?;
    Ok((bits & ERROR_FRAME != 0, payload))
}

fn request_payload(request: &Request) -> Value {
    serde_json::json!({"path":request.path,"method":match request.method{Method::Get=>"GET",Method::Post=>"POST"},"params":request.params})
}

fn decode_saved(bytes: &[u8]) -> Result<Value, Box<dyn Error>> {
    let mut json: Value =
        serde_json::from_slice(bytes).map_err(|_| "school did not return valid JSON")?;
    canonicalize_integral_numbers(&mut json);
    success(json)
}

// The old helper round-tripped through JavaScript and exposed integral JSON
// numbers such as 12.0 as integers. Keep that API contract without rounding
// exact large integer tokens through an IEEE-754 JavaScript Number.
fn canonicalize_integral_numbers(value: &mut Value) {
    match value {
        Value::Number(n) if n.is_f64() => {
            const SAFE: f64 = 9_007_199_254_740_991.0;
            if let Some(f) = n.as_f64().filter(|v| v.abs() <= SAFE && v.fract() == 0.0) {
                *n = (f as i64).into();
            }
        }
        Value::Array(values) => values.iter_mut().for_each(canonicalize_integral_numbers),
        Value::Object(values) => values.values_mut().for_each(canonicalize_integral_numbers),
        _ => {}
    }
}

fn saved(request: &Request) -> Result<Value, Box<dyn Error>> {
    let data = serde_json::to_vec(&request_payload(request))?;
    if data.len() > MAX_QUERY {
        return Err("query exceeds 1 MiB".into());
    }
    WORKER.with(|cell| {
        let mut worker = cell.borrow_mut();
        if worker.is_none() {
            *worker = Some(QueryWorker::start()?);
        }
        let result = worker.as_mut().expect("worker started").exchange(&data);
        let (error, bytes) = match result {
            Ok(frame) => frame,
            Err(err) => {
                worker.take();
                return Err(format!("NEU query helper did not complete: {err}").into());
            }
        };
        if error {
            return Err(String::from_utf8_lossy(&bytes).into_owned().into());
        }
        decode_saved(&bytes)
    })
}

fn saved_with_budget(request: &Request, budget: Duration) -> Result<Value, Box<dyn Error>> {
    let mut cmd = helper("request")?;
    cmd.stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    let mut child = cmd.spawn()?;
    let result = serde_json::to_writer(
        child.stdin.take().ok_or("missing query pipe")?,
        &request_payload(request),
    );
    let bytes = read_with_deadline(child, budget)?;
    result.map_err(|err| format!("Unable to send request to login helper: {err}"))?;
    decode_saved(&bytes)
}
// Drain stdout concurrently so a full pipe cannot prevent the helper from exiting.
fn read_with_deadline(mut child: Child, budget: Duration) -> Result<Vec<u8>, Box<dyn Error>> {
    let deadline = Instant::now() + budget;
    let stdout = child.stdout.take().expect("request helper stdout is piped");
    let (sender, reader) = std::sync::mpsc::sync_channel(1);
    std::thread::spawn(move || {
        let result = (|| {
            let mut bytes = Vec::new();
            stdout.take(MAX_RESPONSE + 1).read_to_end(&mut bytes)?;
            if bytes.len() as u64 > MAX_RESPONSE {
                return Err(std::io::Error::other("response exceeds size limit"));
            }
            Ok(bytes)
        })();
        let _ = sender.send(result);
    });
    loop {
        match child.try_wait() {
            Ok(Some(status)) if status.success() => {
                return Ok(
                    reader.recv_timeout(deadline.saturating_duration_since(Instant::now()))??
                );
            }
            Ok(Some(_)) => {
                return Err("Live request failed; check your NEU session or network".into());
            }
            Ok(None) if Instant::now() < deadline => {
                std::thread::sleep(
                    Duration::from_millis(10)
                        .min(deadline.saturating_duration_since(Instant::now())),
                );
            }
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(
                    "Live request exceeded the time limit or could not be monitored".into(),
                );
            }
        }
    }
}

fn direct(request: &Request, session_file: &Path) -> Result<Value, Box<dyn Error>> {
    direct_with_budget(request, session_file, None)
}

fn direct_with_budget(
    request: &Request,
    session_file: &Path,
    max_time: Option<u64>,
) -> Result<Value, Box<dyn Error>> {
    let cookie = read_cookie(session_file)?;
    let mut child = curl(request, max_time)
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
    decode_wire(&bytes)
}
pub(super) fn class_read(
    action: super::class_week::Action,
    params: Vec<(&'static str, String)>,
    session: Option<&Path>,
) -> Result<Value, Box<dyn Error>> {
    use super::class_week::Action::*;
    let path = match action {
        Term => Query::Term.route().0,
        Weeks => Query::TermWeeks.route().0,
        Types => Query::ClassTypes.route().0,
        Lookup => "/jwapp/sys/kbapp/modules/qxkbcx/bjlb.do",
        RoomLookup => "/jwapp/sys/kbapp/modules/qxkbcx/jslb.do",
        TeacherLookup => "/jwapp/sys/kbapp/modules/qxkbcx/lslb.do",
        TeacherCampuses => "/jwapp/sys/kbapp/api/qxkbcx/getMyScheduledCampus.do",
        Detail => Query::ClassDetail.route().0,
    };
    let request = Request {
        path,
        method: Method::Post,
        params,
    };
    match session {
        Some(file) => direct(&request, file),
        None => saved(&request),
    }
}
#[derive(Clone, Copy)]
pub(super) enum MessageAction {
    Announcements,
    Manual,
    SystemAudit,
    SystemReminder,
    AnnouncementDetail,
}

pub(super) fn messages(
    action: MessageAction,
    params: Vec<(&'static str, String)>,
) -> Result<Value, Box<dyn Error>> {
    let (path, key) = match action {
        MessageAction::Announcements => ("/jwapp/sys/xxzxapp/modules/gg/qtcxgglb.do", "qtcxgglb"),
        MessageAction::Manual => ("/jwapp/sys/xxzxapp/modules/rgxx/cxwsddxx.do", "cxwsddxx"),
        MessageAction::SystemAudit => ("/jwapp/sys/xxzxapp/modules/xtxx/cxshxxlb.do", "cxshxxlb"),
        MessageAction::SystemReminder => {
            ("/jwapp/sys/xxzxapp/modules/xtxx/cxtxxxlb.do", "cxtxxxlb")
        }
        MessageAction::AnnouncementDetail => ("/jwapp/sys/xxzxapp/api/gggl/detail.do", "detail"),
    };
    let request = Request {
        path,
        method: Method::Post,
        params,
    };
    let mut response = saved(&request)?;
    let data = response["datas"][key].take();
    if data.is_null() {
        Err(format!("NEU did not return {key}").into())
    } else {
        Ok(data)
    }
}

pub(super) fn message_attachments(token: &str, download: bool) -> Result<Value, Box<dyn Error>> {
    let mut child = helper("message-attachments")?
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()?;
    let data = serde_json::json!({"token":token,"download":download});
    let write = serde_json::to_writer(
        child.stdin.take().ok_or("missing attachment query pipe")?,
        &data,
    );
    let output = child.wait_with_output()?;
    if !output.status.success() {
        return Err("NEU attachment request failed".into());
    }
    write?;
    let mut v: Value = serde_json::from_slice(&output.stdout)?;
    let results = v["items"].take();
    if !results.is_array() {
        return Err("NEU attachment result is not a list".into());
    }
    Ok(results)
}

#[derive(Clone, Copy)]
pub(super) enum GradeAction {
    Terms,
    Summary,
    List,
    Recognized,
    Details,
    Indicators,
}

impl GradeAction {
    pub(super) fn key(self) -> &'static str {
        match self {
            Self::Terms => "cxwdcjxnxq",
            Self::Summary => "queryPjxfjd",
            Self::List => "cxwdcj",
            Self::Recognized => "cxwdcjrd",
            Self::Details => "details",
            Self::Indicators => "myTarget",
        }
    }
}

pub(super) fn student_grades(
    action: GradeAction,
    params: Vec<(&'static str, String)>,
    session: Option<&Path>,
) -> Result<Value, Box<dyn Error>> {
    let path = match action {
        GradeAction::Terms => "/jwapp/sys/cjzhcxapp/modules/wdcj/cxwdcjxnxq.do",
        GradeAction::Summary => "/jwapp/sys/cjzhcxapp/api/wdcj/queryPjxfjd.do",
        GradeAction::List => Query::Grades.route().0,
        GradeAction::Recognized => "/jwapp/sys/cjzhcxapp/modules/wdcjrd/cxwdcjrd.do",
        GradeAction::Details => "/jwapp/sys/cjzhcxapp/api/wdcj/details.do",
        GradeAction::Indicators => "/jwapp/sys/cjzhcxapp/api/wdcj/myTarget.do",
    };
    let request = Request {
        path,
        method: Method::Post,
        params,
    };
    match session {
        Some(file) => direct(&request, file),
        None => saved(&request),
    }
}

#[derive(Clone, Copy)]
pub(super) enum AcademicAction {
    Profile,
    Performance,
    Trend,
    GraduationYear,
    Graduation,
}

impl AcademicAction {
    pub(super) fn key(self) -> &'static str {
        match self {
            Self::Profile => "queryXsjbxx",
            Self::Performance => "queryXyzhbx",
            Self::Trend => "cxxsxqxf",
            Self::GraduationYear => "queryByj",
            Self::Graduation => "cxbysxxb",
        }
    }
}

pub(super) fn academic_report(
    action: AcademicAction,
    params: Vec<(&'static str, String)>,
    session: Option<&Path>,
) -> Result<Value, Box<dyn Error>> {
    use AcademicAction::*;
    let path = match action {
        Profile => "/jwapp/sys/byshapp/api/grbg/queryXsjbxx.do",
        Performance => "/jwapp/sys/byshapp/api/grbg/queryXyzhbx.do",
        Trend => "/jwapp/sys/byshapp/modules/grbg/cxxsxqxf.do",
        GraduationYear => "/jwapp/sys/byshapp/api/grbg/queryByj.do",
        Graduation => "/jwapp/sys/byshapp/modules/grbg/cxbysxxb.do",
    };
    let request = Request {
        path,
        method: Method::Post,
        params,
    };
    match session {
        Some(file) => direct(&request, file),
        None => saved(&request),
    }
}

pub(super) fn study_plan_page(
    query: Query,
    code: Option<&str>,
    page: u32,
    page_size: usize,
    session: Option<&Path>,
) -> Result<Value, Box<dyn Error>> {
    use Query::*;
    let (path, method) = query.route();
    let mut params = match query {
        Plans => vec![("querySetting", "[]".into())],
        Plan | PlanGroups | PlanCourses => vec![("PYFADM", checked_code(code, "plan-code")?)],
        _ => return Err("Not a study plan query".into()),
    };
    if query != Plan {
        params.extend([
            ("pageSize", page_size.to_string()),
            ("pageNumber", page.to_string()),
        ]);
    }
    let request = Request {
        path,
        method,
        params,
    };
    match session {
        Some(file) => direct(&request, file),
        None => saved(&request),
    }
}

pub(super) enum FreeRoomAction {
    Search,
    Campuses,
    Buildings,
    Types,
    Periods,
}

pub(super) fn free_rooms(
    action: FreeRoomAction,
    params: Vec<(&'static str, String)>,
    session: Option<&Path>,
) -> Result<Value, Box<dyn Error>> {
    use FreeRoomAction::*;
    let (path, method) = match action {
        Search => ("/jwapp/sys/kxjas/modules/kxjscxxs/cxkxjs.do", Method::Post),
        Campuses => (
            "/jwapp/code/83a986fc-e677-400e-99a4-c7bb39c2ca35.do",
            Method::Post,
        ),
        Buildings => (
            "/jwapp/code/f16d9776-48f4-44a5-a536-e569f574b5d4.do",
            Method::Post,
        ),
        Types => (
            "/jwapp/code/97dee530-5ccd-4e37-ad15-e2ee05f7cd0a.do",
            Method::Get,
        ),
        Periods => ("/jwapp/sys/kxjas/modules/kxjscxxs/jc.do", Method::Post),
    };
    let request = Request {
        path,
        method,
        params,
    };
    match session {
        Some(file) => direct(&request, file),
        None => saved(&request),
    }
}

pub(super) fn my_exams(term: &str, session: Option<&Path>) -> Result<Value, Box<dyn Error>> {
    let (path, method) = Query::MyExams.route();
    let request = Request {
        path,
        method,
        params: vec![("XNXQDM", checked_term(Some(term))?)],
    };
    match session {
        Some(file) => direct(&request, file),
        None => saved(&request),
    }
}

pub(super) fn bell_times(session: Option<&Path>) -> Result<Value, Box<dyn Error>> {
    let (path, method) = Query::BellTimes.route();
    let request = Request {
        path,
        method,
        params: Vec::new(),
    };
    match session {
        Some(file) => direct_with_budget(&request, file, Some(BELL_TIMES_BUDGET_SECS)),
        None => {
            let root = super::paths::state_home()?;
            let filename = if cfg!(windows) {
                "login.dpapi"
            } else {
                "login.json"
            };
            if !root.join("neu-jw").join(filename).is_file() {
                return Err("No saved NEU session; run neu-jw login for live data".into());
            }
            saved_with_budget(&request, Duration::from_secs(BELL_TIMES_BUDGET_SECS))
        }
    }
}

pub fn run(args: RequestArgs, mut out: impl Write) -> Result<(), Box<dyn Error>> {
    let request = build(&args)?;
    let data = match args.session_file.as_deref() {
        Some(path) => direct(&request, path)?,
        None => saved(&request)?,
    };
    if args.table {
        return show(args.query, &data, out);
    }
    serde_json::to_writer_pretty(&mut out, &data)?;
    writeln!(out)?;
    Ok(())
}

fn columns(q: Query) -> Option<(&'static str, &'static str, &'static str)> {
    use Query::*;
    Some(match q {
        Grades => (
            "cxwdcj",
            "学期 课号 课程 成绩 学分 绩点 有效",
            "XNXQDM KCH KCM XSZCJ XF JD SFYX_DISPLAY",
        ),
        Plans => (
            "pyfacdxxcx",
            "方案代码 方案 年级 专业 最少学分",
            "PYFADM PYFAMC NJDM_DISPLAY ZYDM_DISPLAY ZSYQXF",
        ),
        Plan => (
            "pyfacx",
            "方案代码 方案 修读类型 修读要求",
            "PYFADM PYFAMC XDLXDM_DISPLAY XDYQ",
        ),
        PlanGroups => (
            "pyfakzcx",
            "组号 父组 课组 最少学分 修读要求",
            "KZH FKZH KZM ZSXDXF XDYQ",
        ),
        PlanCourses => (
            "pyfakzkccx",
            "组号 课组 课号 课程 学分 性质 建议开课学期",
            "KZH KZM KCH KCM XF KCXZDM_DISPLAY JYKKXQ",
        ),
        PersonalTimetable => (
            "getMyScheduleDetail",
            "星期 起节 末节 课程 校区 地点 周次教师地点明细",
            "dayOfWeek beginSection endSection courseName campusName placeName weeksAndTeachers",
        ),
        _ => return None,
    })
}

fn schedule_details(row: &Value) -> Option<String> {
    for key in [
        "titleWeekTeacherClassroomDetail",
        "cellWeekTeacherClassroomDetail",
    ] {
        if let Some(entries) = row[key].as_array() {
            let lines = entries
                .iter()
                .filter_map(|entry| entry.as_str().or_else(|| entry["text"].as_str()))
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>();
            if !lines.is_empty() {
                return Some(lines.join(" / ").replace(char::is_control, " "));
            }
        }
    }
    None
}

pub fn show(q: Query, data: &Value, mut out: impl Write) -> Result<(), Box<dyn Error>> {
    let (key, header, fields) = columns(q).ok_or("unsupported table")?;
    if data["code"] != "0" {
        return Err("expected school success code 0".into());
    }
    let dataset = &data["datas"][key];
    let array = if q == Query::PersonalTimetable {
        "arrangedList"
    } else {
        "rows"
    };
    let rows = dataset[array]
        .as_array()
        .ok_or("unexpected response for this query")?;
    if rows
        .iter()
        .any(|r| !fields.split_whitespace().any(|k| r.get(k).is_some()))
    {
        return Err("unrecognized row fields".into());
    }
    if let Some(n) = dataset["totalSize"]
        .as_u64()
        .filter(|n| *n > rows.len() as u64)
    {
        eprintln!("本页 {} 条，共 {n} 条", rows.len());
    }
    if q == Query::PersonalTimetable {
        for (key, label) in [("notArrangeList", "未排课"), ("practiceList", "实践课程")] {
            if let Some(list) = dataset[key].as_array().filter(|a| !a.is_empty()) {
                eprintln!(
                    "另有{}条{label}记录，请去掉 --table 查看原始数据",
                    list.len()
                );
            }
        }
    }
    writeln!(out, "{}", header.replace(' ', "\t"))?;
    for r in rows {
        let cells = fields
            .split_whitespace()
            .map(|k| {
                if k == "weeksAndTeachers" {
                    if let Some(details) = schedule_details(r) {
                        return details;
                    }
                }
                match &r[k] {
                    Value::Null => "-".into(),
                    Value::String(s) => s.replace(char::is_control, " "),
                    v => v.to_string(),
                }
            })
            .collect::<Vec<String>>();
        writeln!(out, "{}", cells.join("\t"))?;
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn student_grades_use_only_the_term_filter() {
        let mut a = example(Query::Grades);
        assert!(build(&a).is_err());
        a.term = Some("2026-2027-1".into());
        let r = build(&a).unwrap();
        assert_eq!(r.method, Method::Post);
        assert_eq!(r.params.len(), 1);
        assert_eq!(r.params[0].0, "querySetting");
        assert_eq!(
            serde_json::from_str::<Value>(&r.params[0].1).unwrap(),
            serde_json::json!([{"name":"XNXQDM","value":"2026-2027-1","builder":"m_value_equal","linkOpt":"AND"}])
        );
    }
    #[test]
    fn plan_list_and_detail_forms_are_distinct() {
        let mut a = example(Query::Plans);
        assert_eq!(
            build(&a).unwrap().params,
            [
                ("querySetting", "[]".into()),
                ("pageSize", "10".into()),
                ("pageNumber", "1".into())
            ]
        );
        for q in [Query::Plan, Query::PlanGroups, Query::PlanCourses] {
            a.query = q;
            a.plan_code = None;
            assert!(build(&a).is_err());
            a.plan_code = Some("0012".into());
            assert_eq!(build(&a).unwrap().params, [("PYFADM", "0012".into())]);
        }
        a.page = Some(2);
        assert!(build(&a).is_err());
    }
    #[test]
    fn tables_reject_cross_module_and_hide_unselected_fields() {
        let d = serde_json::json!({"code":"0","datas":{"cxwdcj":{"rows":[{"KCM":"测试\n课程","XSZCJ":0,"WID":"private"}]}}});
        let mut out = Vec::new();
        assert!(show(Query::Plans, &d, &mut out).is_err());
        show(Query::Grades, &d, &mut out).unwrap();
        let text = String::from_utf8(out).unwrap();
        assert!(text.contains("测试 课程\t0"));
        assert!(!text.contains("private"));
    }

    fn example(query: Query) -> RequestArgs {
        RequestArgs {
            query,
            plan_code: None,
            page: None,
            table: false,
            session_file: Some("not-opened".into()),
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
        let invocation = curl(&request, None);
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

    #[test]
    fn query_frames_keep_payloads_bounded_and_distinguish_errors() {
        let body = br#"{"code":"0","datas":{}}"#;
        let mut stream = Vec::new();
        stream.extend((body.len() as u32).to_be_bytes());
        stream.extend(body);
        stream.extend((ERROR_FRAME | 8).to_be_bytes());
        stream.extend(b"no token");
        let mut cursor = std::io::Cursor::new(stream);
        assert_eq!(
            read_query_frame(&mut cursor).unwrap(),
            (false, body.to_vec())
        );
        assert_eq!(
            read_query_frame(&mut cursor).unwrap(),
            (true, b"no token".to_vec())
        );
        assert!(read_query_frame(&mut cursor).is_err());
        assert!(read_query_frame(((MAX_RESPONSE + 1) as u32).to_be_bytes().as_slice()).is_err());
        assert!(read_query_frame(&[0, 0, 0, 2, 1][..]).is_err());
    }
    #[test]
    fn saved_json_keeps_integral_values_and_large_integer_precision() {
        let data =
            decode_saved(br#"{"code":"0","datas":[12.0,0.25,9007199254740993,-0.0]}"#).unwrap();
        assert_eq!(data["datas"][0].as_u64(), Some(12));
        assert_eq!(data["datas"][1].as_f64(), Some(0.25));
        assert_eq!(data["datas"][2].as_u64(), Some(9_007_199_254_740_993));
        assert_eq!(data["datas"][3].as_u64(), Some(0));
    }
}
