use serde_json::Value;
use std::{
    io::Write,
    process::{Command, Stdio},
};

fn run(args: &[&str]) -> std::process::Output {
    let cache = tempfile::tempdir().unwrap();
    Command::new(env!("CARGO_BIN_EXE_neu-jw"))
        .env("NEU_JW_CACHE_DIR", cache.path())
        .args(args)
        .output()
        .unwrap()
}

fn json(output: &std::process::Output) -> Value {
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).unwrap()
}

#[test]
fn exact_week_is_chronological_and_filters_courses() {
    let o = run(&[
        "timetable",
        "--input",
        "fixtures/demo.json",
        "--week",
        "3",
        "--format",
        "json",
    ]);
    let j = json(&o);
    assert_eq!(j["scope"]["name"], "演示班");
    assert_eq!(j["days"].as_array().unwrap().len(), 7);
    assert_eq!(j["days"][1]["classes"][0]["course"], "数据结构");
    assert_eq!(j["days"][3]["classes"][0]["course"], "操作系统");
    assert_eq!(j["days"][0]["date"], "2099-09-21");
    assert!(j["days"][2]["classes"].as_array().unwrap().is_empty());
}

#[test]
fn exact_date_and_scope_are_preserved() {
    let o = run(&[
        "timetable",
        "--input",
        "fixtures/demo.json",
        "--date",
        "2099-09-22",
        "--format",
        "json",
    ]);
    let j = json(&o);
    assert_eq!(j["week"], 3);
    assert_eq!(j["days"].as_array().unwrap().len(), 1);
    assert_eq!(j["days"][0]["classes"][0]["room"], "A101");
}

#[test]
fn rejects_conflicting_flags_and_out_of_range_week() {
    for arg in [
        vec!["--week", "0"],
        vec!["--week", "61"],
        vec!["--week", "3", "--date", "2099-09-22"],
    ] {
        let mut args = vec!["timetable", "--input", "fixtures/demo.json"];
        args.extend(arg);
        assert!(!run(&args).status.success());
    }
}

#[test]
fn normalized_api_preserves_sunday_two_distinct_rooms_and_parity() {
    let o = run(&[
        "normalize",
        "--input",
        "fixtures/personal-api-demo.json",
        "--term",
        "demo",
        "--first-monday",
        "2099-09-07",
    ]);
    let j = json(&o);
    assert_eq!(j["scope"]["kind"], "personal");
    assert_eq!(j["entries"].as_array().unwrap().len(), 3);
    assert_eq!(j["entries"][0]["weekday"], 2);
    assert_eq!(j["entries"][0]["room"], "A101");
    assert_eq!(j["entries"][1]["weeks"], serde_json::json!([4, 6]));
    assert_eq!(j["entries"][1]["room"], "B202");
    assert_eq!(j["entries"][2]["weekday"], 7);
    let mut child = Command::new(env!("CARGO_BIN_EXE_neu-jw"))
        .args(["timetable", "--week", "3", "--format", "json"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(&o.stdout).unwrap();
    let pipe = child.wait_with_output().unwrap();
    let parsed = json(&pipe);
    assert_eq!(parsed["days"][1]["classes"][0]["room"], "A101");
    assert_eq!(parsed["days"][6]["classes"][0]["room"], "C303");
}

#[test]
fn portal_contains_only_expected_official_routes() {
    let o = run(&["portal"]);
    assert!(o.status.success());
    let lines = String::from_utf8(o.stdout).unwrap();
    assert!(lines.contains("https://jwxt.neu.edu.cn/jwapp/sys/kbapp/*default/index.do#/qxkbcx"));
    assert!(lines.contains("https://jwxt.neu.edu.cn/jwapp/sys/kbapp/*default/index.do#/wdkb"));
}

#[test]
fn wrong_input_schema_never_silently_becomes_no_classes() {
    let o = run(&[
        "timetable",
        "--input",
        "fixtures/personal-api-demo.json",
        "--week",
        "1",
    ]);
    assert!(!o.status.success());
    let error = String::from_utf8(o.stderr).unwrap();
    assert!(error.contains("native API responses must be converted"));
    assert!(!error.contains("演示老师"));
}

#[test]
fn exact_class_gate_rejects_other_and_personal() {
    let o = run(&[
        "timetable",
        "--input",
        "fixtures/demo.json",
        "--class",
        "演示班",
        "--week",
        "3",
        "--format",
        "json",
    ]);
    assert_eq!(json(&o)["days"][0]["weekday"], 1);
    assert!(
        !run(&[
            "timetable",
            "--input",
            "fixtures/demo.json",
            "--class",
            "另一个示例班",
            "--week",
            "3"
        ])
        .status
        .success()
    );
    let p = Command::new(env!("CARGO_BIN_EXE_neu-jw"))
        .args(["timetable", "--class", "演示班", "--week", "3"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut p = p;
    let mut mock: Value = serde_json::from_str(include_str!("../fixtures/demo.json")).unwrap();
    mock["scope"] = serde_json::json!({"kind":"personal"});
    p.stdin
        .take()
        .unwrap()
        .write_all(mock.to_string().as_bytes())
        .unwrap();
    assert!(!p.wait_with_output().unwrap().status.success());
}

#[test]
fn catalogs_frontend_routes_without_promising_live_class_access() {
    let j = json(&run(&["catalog", "--format", "json"]));
    assert_eq!(j["network_enabled"], false);
    let rows = j["endpoints"].as_array().unwrap();
    let names = rows
        .iter()
        .map(|r| r["query"].as_str().unwrap())
        .collect::<std::collections::HashSet<_>>();
    assert_eq!(names.len(), rows.len());
    for name in [
        "grades",
        "plans",
        "plan",
        "plan-groups",
        "plan-courses",
        "personal-timetable",
    ] {
        let row = rows.iter().find(|r| r["query"] == name).unwrap();
        assert_eq!(row["method"], "POST");
        assert!(
            row["evidence"]
                .as_str()
                .unwrap()
                .contains("browser-observed")
        );
    }
    assert!(
        rows.iter()
            .all(|e| e["path"].as_str().unwrap().starts_with("/jwapp/sys/"))
    );
    let class = rows
        .iter()
        .find(|e| e["kind"] == "class-timetable")
        .unwrap();
    assert!(class["evidence"].as_str().unwrap().contains("not verified"));
}

fn inspect_stdin(kind: &str, fixture: &str) -> std::process::Output {
    let mut p = Command::new(env!("CARGO_BIN_EXE_neu-jw"))
        .args(["inspect", kind, "--format", "json"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    p.stdin
        .take()
        .unwrap()
        .write_all(fixture.as_bytes())
        .unwrap();
    p.wait_with_output().unwrap()
}

#[test]
fn handles_course_exam_score_and_calendar_exports_as_local() {
    let d = r#"{"code":"0","datas":[{"courseName":"演示课"}]}"#;
    for kind in [
        "courses",
        "exams",
        "scores",
        "calendar-day",
        "calendar-month",
    ] {
        let v = json(&inspect_stdin(kind, d));
        assert_eq!(v["dataset"], kind);
        assert_eq!(v["source"], "local-export");
        assert_eq!(v["records"][0]["courseName"], "演示课");
    }
    let week = json(&inspect_stdin(
        "calendar-week",
        r#"{"code":"0","datas":{"classWeek":16}}"#,
    ));
    assert_eq!(week["class_week"], 16);
}

#[test]
fn refutes_failed_or_malformed_exports_and_keeps_valid_empty_results() {
    for fixture in [
        "<html>login</html>",
        r#"{"code":"401","datas":[]}"#,
        r#"{"code":"0","datas":null}"#,
        r#"{"code":0,"datas":[]}"#,
        r#"{"code":"0","datas":[1]}"#,
    ] {
        let o = inspect_stdin("courses", fixture);
        assert!(!o.status.success());
        assert!(o.stdout.is_empty());
    }
    assert_eq!(
        json(&inspect_stdin("courses", r#"{"code":"0","datas":[]}"#))["records"],
        serde_json::json!([])
    );
    assert!(
        !inspect_stdin("class-timetable", r#"{"code":"0","datas":[]}"#)
            .status
            .success()
    );
}

#[test]
fn timetable_table_includes_multiple_rooms_and_cell_fallback() {
    let output = run(&[
        "show",
        "personal-timetable",
        "--input",
        "fixtures/personal-api-demo.json",
    ]);
    assert!(output.status.success());
    let text = String::from_utf8(output.stdout).unwrap();
    assert_eq!(text.lines().count(), 3);
    for room in ["A101", "B202", "C303"] {
        assert!(text.contains(room));
    }
}

#[test]
fn live_class_commands_advertise_list_filters_and_distinct_output_filters() {
    for cmd in ["class-list", "class-week"] {
        let output = run(&[cmd, "--help"]);
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let help = String::from_utf8(output.stdout).unwrap();
        for flag in [
            "--scheduled",
            "--code",
            "--name-contains",
            "--grade",
            "--college",
            "--major",
            "--direction",
            "--teaching-week",
            "--meeting-weekday",
            "--meeting-period",
        ] {
            assert!(help.contains(flag), "{cmd} is missing {flag}");
        }
        assert_eq!(help.contains("--period "), cmd == "class-week");
    }
}

#[test]
fn room_cli_reports_optional_filters_and_requires_a_selection_for_detail() {
    for cmd in ["room-list", "room-week"] {
        let output = run(&[cmd, "--help"]);
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let help = String::from_utf8(output.stdout).unwrap();
        for name in [
            "scheduled",
            "code",
            "name-contains",
            "campus",
            "building",
            "teaching-week",
            "meeting-weekday",
            "meeting-period",
            "usage",
            "lab-center",
            "capacity",
            "floor",
            "room-type",
            "managing-unit",
            "keyword",
        ] {
            assert!(help.contains(&format!("--{name}")), "{cmd} missing {name}");
        }
    }
    assert!(!run(&["room-week"]).status.success());
    assert!(
        !run(&["room-week", "A101", "--code", "12345"])
            .status
            .success()
    );
}

#[test]
fn teacher_commands_share_filters_and_do_not_default_to_an_identity() {
    for command in ["teacher-list", "teacher-week"] {
        let output = run(&[command, "--help"]);
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let help = String::from_utf8(output.stdout).unwrap();
        for flag in [
            "scheduled",
            "code",
            "name-contains",
            "unit",
            "title",
            "teaching-week",
            "meeting-weekday",
            "meeting-period",
            "gender",
            "external",
            "keyword",
        ] {
            assert!(
                help.contains(&format!("--{flag}")),
                "{command} missing {flag}"
            );
        }
        assert_eq!(help.contains("--campus"), command == "teacher-week");
    }
    assert!(!run(&["teacher-week"]).status.success());
    assert!(
        !run(&["teacher-week", "示例", "--code", "T01"])
            .status
            .success()
    );
}

#[test]
fn calendar_modes_are_optional_and_date_selectors_are_exclusive() {
    let out = run(&["calendar", "--help"]);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let help = String::from_utf8(out.stdout).unwrap();
    for flag in [
        "--term",
        "--date",
        "--week",
        "--today",
        "--official",
        "--format",
    ] {
        assert!(help.contains(flag), "missing {flag}");
    }
    assert!(
        !run(&["calendar", "--today", "--date", "2026-12-14"])
            .status
            .success()
    );
    assert!(!run(&["calendar", "--week", "0"]).status.success());
    assert!(
        !run(&["calendar", "--official", "--term", "2026-2027-1"])
            .status
            .success()
    );
}

#[test]
fn accepts_unicode_file_paths_with_spaces_from_another_working_directory() {
    let tmp = tempfile::Builder::new()
        .prefix("教务 测试 ")
        .tempdir()
        .unwrap();
    let assets = tmp.path().join("课程 数据");
    std::fs::create_dir(&assets).unwrap();
    let file = assets.join("班级 周表.json");
    std::fs::copy(
        concat!(env!("CARGO_MANIFEST_DIR"), "/fixtures/demo.json"),
        &file,
    )
    .unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_neu-jw"))
        .current_dir(tmp.path())
        .args(["timetable", "--input"])
        .arg(&file)
        .args(["--week", "3", "--format", "json"])
        .output()
        .unwrap();
    assert_eq!(json(&output)["days"].as_array().unwrap().len(), 7);
    assert!(output.stderr.is_empty());
}

#[test]
fn completion_is_offline_and_keeps_the_platform_executable_name() {
    for shell in ["bash", "zsh", "fish", "powershell"] {
        let output = run(&["completions", shell]);
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let script = String::from_utf8(output.stdout).unwrap();
        assert!(script.contains("calendar"), "{shell}");
        assert!(script.contains("teacher-week"), "{shell}");
        if shell == "powershell" {
            assert!(script.contains("'neu-jw','neu-jw.exe'"));
        }
    }
    let invalid = run(&["completions", "cmd"]);
    assert_eq!(invalid.status.code(), Some(2));
    assert!(invalid.stdout.is_empty());
}

#[test]
fn top_level_and_subcommand_help_are_english_and_include_examples() {
    let top = run(&["--help"]);
    assert_eq!(top.status.code(), Some(0));
    let text = String::from_utf8(top.stdout).unwrap();
    assert!(text.contains("Read-only Northeastern University"));
    assert!(!text.chars().any(|c| ('\u{4e00}'..='\u{9fff}').contains(&c)));

    for (command, clue) in [
        ("request", "allowed fields"),
        ("class-week", "schedule output"),
        ("class-list", "before pagination"),
        ("calendar", "no sign-in required"),
        ("room-list", "building code"),
        ("room-week", "exact name"),
        ("teacher-list", "staff code"),
        ("teacher-week", "every campus"),
    ] {
        let out = run(&[command, "--help"]);
        assert_eq!(out.status.code(), Some(0), "{command}");
        let text = String::from_utf8(out.stdout).unwrap();
        assert!(text.contains(clue), "{command}: missing {clue}");
        assert!(
            !text.chars().any(|c| ('\u{4e00}'..='\u{9fff}').contains(&c)),
            "{command}"
        );
    }
}

#[test]
fn includes_bell_times_in_help_and_the_parameterless_endpoint_catalog() {
    let help = run(&["bell-times", "--help"]);
    let text = String::from_utf8(help.stdout).unwrap();
    assert!(help.status.success());
    assert!(
        text.contains("--campus")
            && text.contains("--period")
            && text.contains("No term is required")
    );
    let catalog = json(&run(&["catalog", "--format", "json"]));
    let row = catalog["endpoints"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["query"] == "bell-times")
        .unwrap();
    assert_eq!(row["method"], "GET");
    assert_eq!(
        row["path"],
        "/jwapp/sys/homeapp/api/dzhome/querySectionInfo.do"
    );
    assert!(row["params"].as_array().unwrap().is_empty());
    assert_ne!(
        run(&["request", "bell-times", "--term", "2026-2027-1"])
            .status
            .code(),
        Some(0)
    );
    assert_eq!(run(&["bell-times", "--period", "0"]).status.code(), Some(2));
}

#[test]
fn bell_times_without_login_uses_the_same_snapshot_as_offline() {
    let isolated = tempfile::tempdir().unwrap();
    let invoke = |flags: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_neu-jw"))
            .env("XDG_STATE_HOME", isolated.path())
            .env("NEU_JW_CACHE_DIR", isolated.path().join("refs"))
            .args([
                "bell-times",
                "--campus",
                "浑南",
                "--period",
                "3-4",
                "--format",
                "json",
            ])
            .args(flags)
            .output()
            .unwrap()
    };
    let fallback = json(&invoke(&[]));
    let cached = json(&invoke(&["--offline"]));
    assert_eq!(fallback["campuses"], cached["campuses"]);
    assert_eq!(cached["source"], "cache");
    assert_eq!(fallback["source"], "bundled-snapshot");
    assert_eq!(fallback["snapshot_date"], "2026-12-14");
    assert_eq!(fallback["campuses"][0]["periods"][0]["start_time"], "10:30");
    assert_eq!(fallback["campuses"][0]["periods"][1]["end_time"], "12:10");
    assert!(invoke(&[]).stderr.is_empty());
    assert_eq!(invoke(&["--live-only"]).status.code(), Some(1));
    assert_eq!(invoke(&["--offline", "--live-only"]).status.code(), Some(2));

    let all = json(&run(&["bell-times", "--offline", "--format", "json"]));
    let campuses = all["campuses"].as_array().unwrap();
    assert_eq!(campuses.len(), 2);
    assert!(
        campuses
            .iter()
            .all(|c| c["periods"].as_array().unwrap().len() == 12)
    );
}

#[cfg(unix)]
#[test]
fn bell_times_refresh_writes_json_and_timeout_preserves_it() {
    use std::{
        fs,
        os::unix::fs::PermissionsExt,
        time::{Duration, Instant},
    };
    let dir = tempfile::tempdir().unwrap();
    let node = dir.path().join("node");
    let path = std::env::join_paths(std::iter::once(dir.path().to_path_buf()).chain(
        std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default()),
    ))
    .unwrap();
    // Stand-in for the bundled runtime, not a live network call.
    fs::write(&node, r#"#!/bin/sh
cat >/dev/null
if [ "$NEU_TEST_SLOW" = "1" ]; then exec sleep 12; fi
printf '%s' '{"code":"0","datas":[{"campusName":"浑南校区","sectionName":"第三节","startTime":"10:31","endTime":"11:15"}]}'
"#).unwrap();
    fs::set_permissions(&node, fs::Permissions::from_mode(0o700)).unwrap();
    let state = dir.path().join("neu-jw-state");
    fs::create_dir_all(state.join("neu-jw")).unwrap();
    fs::write(state.join("neu-jw/login.json"), "{}").unwrap();

    let invoke = |slow: &str, flags: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_neu-jw"))
            .env("PATH", &path)
            .env("XDG_STATE_HOME", &state)
            .env("NEU_JW_CACHE_DIR", dir.path().join("refs"))
            .env("NEU_TEST_SLOW", slow)
            .args(["bell-times", "--format", "json"])
            .args(flags)
            .output()
            .unwrap()
    };
    let live = json(&invoke("0", &["--refresh"]));
    assert_eq!(live["source"], "neu-homepage-bell-times");
    assert!(live["snapshot_date"].is_null());
    assert_eq!(live["campuses"][0]["periods"][0]["start_time"], "10:31");

    let started = Instant::now();
    assert!(!invoke("1", &["--refresh"]).status.success());
    let fallback = json(&invoke("1", &[]));
    assert!(started.elapsed() < Duration::from_secs(8));
    assert_eq!(fallback["source"], "cache");
    assert_eq!(fallback["campuses"], live["campuses"]);
}

#[test]
fn my_exams_is_a_distinct_read_only_query_with_a_term_filter() {
    let help = run(&["exams", "--help"]);
    assert!(help.status.success());
    let text = String::from_utf8_lossy(&help.stdout);
    assert!(text.contains("--term") && text.contains("YYYY-YYYY-N"));
    let catalog = json(&run(&["catalog", "--format", "json"]));
    let rows = catalog["endpoints"].as_array().unwrap();
    let exam = rows.iter().find(|row| row["query"] == "my-exams").unwrap();
    assert_eq!(exam["method"], "POST");
    assert_eq!(exam["params"], serde_json::json!(["XNXQDM"]));
    assert!(
        exam["path"]
            .as_str()
            .unwrap()
            .ends_with("/queryMyExamArrangeMent.do")
    );
    let homepage = rows.iter().find(|row| row["query"] == "exams").unwrap();
    assert_eq!(homepage["method"], "GET");
    assert!(!run(&["request", "my-exams"]).status.success());
    assert!(!run(&["exams", "--term", "malformed"]).status.success());
}

#[test]
fn help_gate_every_request_has_english_help_and_only_applicable_options() {
    let catalog = json(&run(&["catalog", "--format", "json"]));
    for row in catalog["endpoints"].as_array().unwrap() {
        let query = row["query"].as_str().unwrap();
        let out = run(&["request", query, "--help"]);
        assert!(out.status.success(), "{query}");
        let help = String::from_utf8(out.stdout).unwrap();
        assert!(help.contains(&format!("Usage: neu-jw request {query} ")));
        assert!(help.contains(row["path"].as_str().unwrap()));
        assert!(!help.contains("Possible values:"));
        assert!(!help.chars().any(|c| ('\u{4e00}'..='\u{9fff}').contains(&c)));
    }

    let help = |query| String::from_utf8(run(&["request", query, "-h"]).stdout).unwrap();
    let exam = help("my-exams");
    assert!(exam.contains("--term <YYYY-YYYY-N> (required)"));
    assert!(!exam.contains("--campus") && !exam.contains("--table"));
    let bell = help("bell-times");
    assert!(!bell.contains("--term"));
    let plan = help("plans");
    assert!(plan.contains("--page") && plan.contains("defaults to 1") && plan.contains("--table"));
    let timetable = help("personal-timetable");
    assert!(timetable.contains("--campus <CODE> (required)") && timetable.contains("--week"));
}

#[test]
fn free_room_help_and_invalid_ranges_are_available_offline() {
    let output = run(&["free-rooms", "--help"]);
    assert!(output.status.success());
    let help = String::from_utf8_lossy(&output.stdout);
    for flag in [
        "--campus",
        "--building",
        "--room-type",
        "--name-contains",
        "--date",
        "--start-period",
        "--end-period",
        "--period",
        "--page",
        "--page-size",
        "--list-values",
        "--format",
    ] {
        assert!(help.contains(flag), "{flag}");
    }
    for args in [
        vec!["free-rooms", "--period", "12-13"],
        vec!["free-rooms", "--start-period", "9", "--end-period", "3"],
        vec!["free-rooms", "--period", "1-3", "--end-period", "4"],
        vec!["free-rooms", "--page", "0"],
        vec![
            "free-rooms",
            "--list-values",
            "buildings",
            "--date",
            "2099-12-14",
        ],
    ] {
        let out = run(&args);
        assert!(!out.status.success(), "{args:?}");
    }
}

#[test]
fn help_gate_actual_binary_checks_every_listed_subcommand() {
    let root = run(&["--help"]);
    assert!(root.status.success() && root.stderr.is_empty());
    let help = String::from_utf8(root.stdout).unwrap();
    let commands = help
        .split_once("Commands:\n")
        .unwrap()
        .1
        .split_once("\n\n")
        .unwrap()
        .0;
    let names = commands
        .lines()
        .filter_map(|line| line.split_whitespace().next())
        .filter(|name| *name != "help")
        .collect::<Vec<_>>();
    assert!(names.contains(&"request") && names.contains(&"free-rooms"));
    for name in names {
        let output = run(&[name, "--help"]);
        assert!(
            output.status.success() && output.stderr.is_empty(),
            "{name} --help"
        );
        let text = String::from_utf8(output.stdout).unwrap();
        assert!(
            text.contains("Usage:") && text.contains("--help"),
            "{name}: incomplete help"
        );
        assert!(
            !text.chars().any(|c| ('\u{4e00}'..='\u{9fff}').contains(&c)),
            "{name}: non-English help"
        );
    }
}

#[test]
fn academic_report_requires_only_valid_local_query_options() {
    let out = run(&["academic-report", "--help"]);
    assert!(out.status.success());
    let help = String::from_utf8_lossy(&out.stdout);
    for flag in [
        "--list-plans",
        "--section",
        "--plan-code",
        "--group",
        "--course",
        "--course-code",
        "--term",
        "--selection-term",
        "--planned-term",
        "--status",
        "--include-identity",
        "--format",
    ] {
        assert!(help.contains(flag), "{flag}");
    }
    for invalid in [
        vec!["academic-report", "--section", "unrecognized"],
        vec!["academic-report", "--term", "2026-Q4"],
        vec!["academic-report", "--list-plans", "--course-code", "TEST"],
        vec!["academic-report", "--refresh"],
        vec!["academic-report", "--student-id", "TEST"],
    ] {
        assert_eq!(run(&invalid).status.code(), Some(2), "{invalid:?}");
    }
}

#[test]
fn grades_help_documents_the_filters_and_read_only_modes() {
    let output = run(&["grades", "--help"]);
    assert!(output.status.success());
    let help = String::from_utf8_lossy(&output.stdout);
    for flag in [
        "--term",
        "--all-terms",
        "--list-terms",
        "--summary-only",
        "--recognized",
        "--indicators",
        "--name-contains",
        "--code-contains",
        "--course-code",
        "--credits",
        "--category",
        "--nature",
        "--exam-type",
        "--general-elective-type",
        "--retake",
        "--recognition-method",
        "--replacement-name",
        "--replacement-code",
        "--recognized-course",
        "--passed",
        "--valid",
        "--sort",
        "--descending",
        "--page",
        "--page-size",
        "--all-rows",
        "--details",
        "--format",
        "--session-file",
    ] {
        assert!(help.contains(flag), "{flag}");
    }
    for invalid in [
        vec!["grades", "--recognized", "--term", "2023-2024-1"],
        vec!["grades", "--recognized", "--details"],
        vec!["grades", "--summary-only", "--course-code", "DEMO"],
        vec!["grades", "--list-terms", "--page", "2"],
        vec!["grades", "--all-rows", "--page", "1"],
        vec!["grades", "--credits", "2-1"],
        vec!["grades", "--review"],
    ] {
        assert_eq!(run(&invalid).status.code(), Some(2), "{invalid:?}");
    }
}

#[test]
fn message_help_documents_read_only_categories_and_cache_controls() {
    let output = run(&["messages", "--help"]);
    assert!(output.status.success());
    let help = String::from_utf8_lossy(&output.stdout);
    for feature in [
        "--kind",
        "announcement",
        "manual",
        "system-audit",
        "system-reminder",
        "--title",
        "--body-contains",
        "--id",
        "--sender",
        "--app",
        "--read-status",
        "--reply-status",
        "--since",
        "--until",
        "--page",
        "--page-size",
        "--list-only",
        "--no-download",
        "--format",
    ] {
        assert!(help.contains(feature), "{feature}");
    }
    for invalid in [
        vec!["messages", "--page-size", "3"],
        vec!["messages", "--since", "2099-02-01", "--until", "2099-01-01"],
        vec!["messages", "--list-only", "--body-contains", "DEMO"],
        vec!["messages", "--mark-read"],
    ] {
        assert!(!run(&invalid).status.success(), "{invalid:?}");
    }
}

#[test]
fn reference_seed_initialization_and_offline_queries() {
    let dir = tempfile::tempdir().unwrap();
    let run = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_neu-jw"))
            .env("NEU_JW_CACHE_DIR", dir.path())
            .args(args)
            .output()
            .unwrap()
    };
    let first = run(&["--init-cache"]);
    assert!(
        first.status.success(),
        "{}",
        String::from_utf8_lossy(&first.stderr)
    );
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 9);
    let rooms = json(&run(&["room-directory", "--offline", "--format", "json"]));
    assert_eq!(rooms["total"], 994);
    assert!(rooms["rooms"][0].get("scheduled").is_none());
    assert!(rooms["rooms"][0].get("managing_unit").is_none());
    let fields = json(&run(&[
        "free-rooms",
        "--list-values",
        "buildings",
        "--offline",
        "--format",
        "json",
    ]));
    assert_eq!(fields["values"].as_array().unwrap().len(), 11);
    let annual = json(&run(&[
        "calendar",
        "--official",
        "--date",
        "2027-01-18",
        "--offline",
        "--format",
        "json",
    ]));
    assert_eq!(annual["date"]["date"], "2027-01-18");
    assert!(
        !run(&[
            "calendar",
            "--official",
            "--date",
            "2099-01-01",
            "--offline"
        ])
        .status
        .success()
    );
    let teaching = json(&run(&[
        "calendar",
        "--term",
        "2026-2027-1",
        "--offline",
        "--format",
        "json",
    ]));
    assert_eq!(teaching["total_weeks"], 26);
    assert!(!run(&["grades", "--refresh"]).status.success());
    assert!(!run(&["free-rooms", "--refresh"]).status.success());
    assert!(run(&["--init-cache"]).status.success());
}
