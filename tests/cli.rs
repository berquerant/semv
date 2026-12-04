use assert_cmd::Command;

fn bin() -> assert_cmd::Command {
    Command::cargo_bin("semv").unwrap()
}

#[test]
fn test_help() {
    bin().arg("--help").assert().success();
}

#[test]
fn test_help_includes_mcp() {
    bin()
        .arg("--help")
        .assert()
        .success()
        .stdout(predicates::str::contains("--mcp"));
}

#[test]
fn test_filter_semver_args() {
    bin()
        .args(["a", "0.1.2", "b", "1.2.3-alpha.1"])
        .assert()
        .success()
        .stdout(predicates::str::diff(
            r#"0.1.2
1.2.3-alpha.1
"#,
        ));
}

#[test]
fn test_filter_non_semver_stdin() {
    bin()
        .arg("--nonsemver")
        .write_stdin(
            r#"a
0.1.2
b
1.2.3-alpha.1"#,
        )
        .assert()
        .success()
        .stdout(predicates::str::diff(
            r#"a
b
"#,
        ));
}

#[test]
fn test_filter_semver_tag_args() {
    bin()
        .args(["a", "v0.1.2", "b", "1.2.3-alpha.1"])
        .assert()
        .success()
        .stdout(predicates::str::diff(
            r#"v0.1.2
1.2.3-alpha.1
"#,
        ));
}

#[test]
fn test_sort() {
    bin()
        .arg("--sort")
        .write_stdin(
            r#"1.2.3
1.2.2
2.0.0"#,
        )
        .assert()
        .success()
        .stdout(predicates::str::diff(
            r#"1.2.2
1.2.3
2.0.0
"#,
        ));
}

#[test]
fn test_sort_reverse() {
    bin()
        .arg("--sort-reverse")
        .write_stdin(
            r#"1.2.3
1.2.2
2.0.0"#,
        )
        .assert()
        .success()
        .stdout(predicates::str::diff(
            r#"2.0.0
1.2.3
1.2.2
"#,
        ));
}

#[test]
fn test_sort_tags() {
    bin()
        .arg("--sort")
        .write_stdin(
            r#"v1.2.3
v1.2.2
v2.0.0"#,
        )
        .assert()
        .success()
        .stdout(predicates::str::diff(
            r#"v1.2.2
v1.2.3
v2.0.0
"#,
        ));
}

#[test]
fn test_requirement() {
    bin()
        .arg("-r")
        .arg(">=1.2.0")
        .write_stdin(
            r#"1.1.0
1.3.0
2.0.0"#,
        )
        .assert()
        .success()
        .stdout(predicates::str::diff(
            r#"1.3.0
2.0.0
"#,
        ));
}

#[test]
fn test_verbose() {
    bin()
        .arg("-v")
        .write_stdin(
            r#"1.1.0
1.3.0-alpha.1
2.0.0-alpha.1+dev"#,
        )
        .assert()
        .success()
        .stdout(predicates::str::diff(
            r#"{"build":"","major":1,"minor":1,"original":"1.1.0","patch":0,"pre":""}
{"build":"","major":1,"minor":3,"original":"1.3.0-alpha.1","patch":0,"pre":"alpha.1"}
{"build":"dev","major":2,"minor":0,"original":"2.0.0-alpha.1+dev","patch":0,"pre":"alpha.1"}
"#,
        ));
}

#[test]
fn test_requirement_sort_verbose() {
    bin()
        .arg("-r")
        .arg(">1.2.0")
        .arg("-s")
        .arg("-v")
        .write_stdin(
            r#"3.0.0
1.0.0
2.1.3
1.5.0"#,
        )
        .assert()
        .success()
        .stdout(predicates::str::diff(
            r#"{"build":"","major":1,"minor":5,"original":"1.5.0","patch":0,"pre":""}
{"build":"","major":2,"minor":1,"original":"2.1.3","patch":3,"pre":""}
{"build":"","major":3,"minor":0,"original":"3.0.0","patch":0,"pre":""}
"#,
        ));
}

#[test]
fn test_mcp_initialize_and_list_tools() {
    use std::io::Write;

    let init_req = r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2024-11-05","capabilities":{},"clientInfo":{"name":"test-client","version":"1.0.0"}}}"#;
    let initialized_notif = r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#;
    let list_tools_req = r#"{"jsonrpc":"2.0","id":2,"method":"tools/list","params":{}}"#;

    let input = format!("{init_req}\n{initialized_notif}\n{list_tools_req}\n");

    let mut child = std::process::Command::new(assert_cmd::cargo::cargo_bin("semv"))
        .arg("--mcp")
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .spawn()
        .expect("spawn semv --mcp");

    {
        let stdin = child.stdin.as_mut().expect("stdin");
        stdin.write_all(input.as_bytes()).expect("write to stdin");
    }

    let output = child.wait_with_output().expect("wait on child");
    assert!(output.status.success(), "status: {:?}", output.status);
    let stdout = String::from_utf8_lossy(&output.stdout);

    assert!(stdout.contains(r#""serverInfo""#), "stdout: {stdout}");
    assert!(
        stdout.contains(r#""readOnlyHint":true"#),
        "stdout: {stdout}"
    );
    assert!(
        stdout.contains(r#""idempotentHint":true"#),
        "stdout: {stdout}"
    );
    assert!(
        stdout.contains(r#""openWorldHint":false"#),
        "stdout: {stdout}"
    );

    let list_line = stdout
        .lines()
        .find(|line| line.contains(r#""id":2"#))
        .expect("missing tools/list response");
    let list_json: serde_json::Value =
        serde_json::from_str(list_line).expect("parse tools/list response");
    let tools = list_json["result"]["tools"]
        .as_array()
        .expect("tools array");
    for name in ["semv", "parse_semver", "match_requirement"] {
        let tool = tools
            .iter()
            .find(|t| t["name"] == name)
            .unwrap_or_else(|| panic!("missing tool {name} in {list_line}"));
        let ann = &tool["annotations"];
        assert_eq!(ann["readOnlyHint"], serde_json::json!(true), "{name}");
        assert_eq!(ann["idempotentHint"], serde_json::json!(true), "{name}");
        assert_eq!(ann["openWorldHint"], serde_json::json!(false), "{name}");
    }
}
