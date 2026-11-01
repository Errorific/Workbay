use std::process::Command;

#[test]
fn version_prints_name_and_package_version() {
    let output = Command::new(env!("CARGO_BIN_EXE_bay"))
        .arg("--version")
        .output()
        .expect("failed to run bay");

    assert!(output.status.success());
    assert_eq!(
        String::from_utf8(output.stdout).unwrap(),
        format!("bay {}\n", env!("CARGO_PKG_VERSION"))
    );
    assert!(output.stderr.is_empty());
}
