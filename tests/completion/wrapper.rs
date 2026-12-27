use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;

use tempfile::TempDir;

use crate::support::*;

#[test]
fn loading_the_integration_before_the_completion_system_registers_nothing() {
    if !have_zsh() {
        return;
    }

    let directory = TempDir::new().expect("creates a temporary directory");

    // A startup file can evaluate the integration before it loads `compinit`.
    // The wrapper is still defined, no completion is registered, and nothing is
    // reported: this runs on every shell start.
    let output = run_in_zsh(
        directory.path(),
        r#"
eval "$(bay shell init zsh)"
print -r -- "wrapper: ${+functions[bay]}"
print -r -- "completer: ${+functions[_clap_dynamic_completer_bay]}"
print -r -- "bound: ${_comps[bay]-none}"
"#,
    );

    let reported = success(&output);
    assert!(
        reported.contains("wrapper: 1"),
        "the integration defined no wrapper: {reported}"
    );
    assert!(
        reported.contains("completer: 0"),
        "a completer was registered without the completion system: {reported}"
    );
    assert!(
        reported.contains("bound: none"),
        "a completion was bound without the completion system: {reported}"
    );
}

#[test]
fn the_integration_registers_a_completer_with_the_completion_system() {
    if !have_zsh() {
        return;
    }

    let directory = TempDir::new().expect("creates a temporary directory");

    let output = run_in_zsh(
        directory.path(),
        r#"
autoload -Uz compinit
compinit -u -d "$HOME/.zcompdump"
eval "$(bay shell init zsh)"
print -r -- "completer: ${+functions[_clap_dynamic_completer_bay]}"
print -r -- "wrapper: ${+functions[bay]}"
print -r -- "bound: ${_comps[bay]-none}"
"#,
    );

    let reported = success(&output);
    assert!(
        reported.contains("completer: 1"),
        "the integration registered no completer: {reported}"
    );
    assert!(
        reported.contains("wrapper: 1"),
        "the integration defined no wrapper: {reported}"
    );
    assert!(
        reported.contains("bound: _clap_dynamic_completer_bay"),
        "the completer is not bound to the command: {reported}"
    );
}

#[test]
fn the_wrapper_runs_the_binary_and_reports_its_status() {
    if !have_zsh() {
        return;
    }

    let directory = TempDir::new().expect("creates a temporary directory");
    create_bay(directory.path(), "alpha");

    let output = run_in_zsh(
        directory.path(),
        r#"
eval "$(bay shell init zsh)"
print -r -- "$(type -w bay)"
bay --version
bay status --bay alpha >/dev/null
print -r -- "found: $?"
bay status --bay missing >/dev/null 2>&1
print -r -- "missing: $?"
"#,
    );

    let reported = success(&output);
    assert!(
        reported.starts_with("bay: function\n"),
        "the integration does not define a wrapper: {reported}"
    );
    assert!(
        reported.contains(&format!("bay {}", env!("CARGO_PKG_VERSION"))),
        "unexpected version: {reported}"
    );
    assert!(
        reported.contains("found: 0"),
        "unexpected status: {reported}"
    );
    assert!(
        reported.contains("missing: 1"),
        "a failure was not reported as one: {reported}"
    );
}

#[test]
fn completion_through_the_wrapper_answers_the_shell() {
    if !have_zsh() {
        return;
    }

    let directory = TempDir::new().expect("creates a temporary directory");
    create_bay(directory.path(), "alpha");
    let shim = directory.path().join("shim");
    fs::create_dir_all(&shim).expect("creates a directory");

    // A `mktemp` that records being used. Completion runs on every TAB press,
    // and it must answer without reaching the temporary directory at all.
    let marker = directory.path().join("mktemp-was-called");
    let mktemp = shim.join("mktemp");
    fs::write(
        &mktemp,
        format!("#!/bin/sh\n: > '{}'\nexit 1\n", marker.display()),
    )
    .expect("writes the shim");
    fs::set_permissions(&mktemp, fs::Permissions::from_mode(0o755))
        .expect("makes the shim executable");

    let output = run_in_zsh(
        directory.path(),
        &format!(
            r#"
eval "$(bay shell init zsh)"
path=('{}' $path)
COMPLETE=zsh _CLAP_COMPLETE_INDEX=3 bay -- bay status --bay a
"#,
            shim.display()
        ),
    );

    assert_eq!(success(&output), "alpha");
    assert!(
        !marker.exists(),
        "completion made a temporary file for a directive"
    );
}

#[test]
fn the_wrapper_runs_without_a_temporary_file() {
    if !have_zsh() {
        return;
    }

    let directory = TempDir::new().expect("creates a temporary directory");
    let shim = directory.path().join("shim");
    let stub = directory.path().join("stub");
    fs::create_dir_all(&shim).expect("creates a directory");
    fs::create_dir_all(&stub).expect("creates a directory");

    let mktemp = shim.join("mktemp");
    fs::write(
        &mktemp,
        "#!/bin/sh\necho 'mktemp: no temporary directory' >&2\nexit 1\n",
    )
    .expect("writes the shim");
    fs::set_permissions(&mktemp, fs::Permissions::from_mode(0o755))
        .expect("makes the shim executable");

    // The command records whether the wrapper exported a directive path at all,
    // and fails, so the test can see that it ran and that its status survives.
    let recorded = directory.path().join("recorded");
    let command = stub.join("bay");
    fs::write(
        &command,
        format!(
            "#!/bin/sh\nprintf '%s' \"${{BAY_DIRECTIVE_FILE+exported}}\" > '{}'\nexit 3\n",
            recorded.display()
        ),
    )
    .expect("writes the command");
    fs::set_permissions(&command, fs::Permissions::from_mode(0o755))
        .expect("makes the command executable");

    let output = run_in_zsh(
        directory.path(),
        &format!(
            r#"
eval "$(bay shell init zsh)"
path=('{}' '{}' $path)
bay
print -r -- "status: $?"
"#,
            shim.display(),
            stub.display()
        ),
    );

    // `success` asserts stderr is empty, which is what proves the failed
    // `mktemp` was not allowed to print above the command's output.
    let reported = success(&output);
    assert!(recorded.exists(), "the command did not run: {reported}");
    assert_eq!(
        fs::read_to_string(&recorded).expect("reads the record"),
        "",
        "the wrapper exported an empty directive path"
    );
    assert!(
        reported.contains("status: 3"),
        "the command's status was lost: {reported}"
    );
}

#[test]
fn the_wrapper_changes_directory_when_a_command_asks_it_to() {
    if !have_zsh() {
        return;
    }

    let directory = TempDir::new().expect("creates a temporary directory");
    let target = directory.path().join("target");
    fs::create_dir_all(&target).expect("creates a directory");

    // A command that writes a directory and fails, so the test covers the shell
    // moving, the status surviving, and the temporary file being cleaned up
    // whatever the status.
    let (stub, recorded) = directive_stub(directory.path(), &target, 3);

    let output = run_in_zsh(
        directory.path(),
        &format!(
            r#"
eval "$(bay shell init zsh)"
path=('{}' $path)
bay
print -r -- "status: $?"
print -r -- "directory: $PWD"
"#,
            stub.display()
        ),
    );

    let reported = success(&output);
    assert!(
        reported.contains("status: 3"),
        "the command's status was not kept: {reported}"
    );
    assert!(
        reported.contains(&format!("directory: {}", target.display())),
        "the shell did not change directory: {reported}"
    );

    let directive = fs::read_to_string(&recorded).expect("reads the record");
    assert!(!directive.is_empty(), "the command was given no file");
    assert!(
        !Path::new(&directive).exists(),
        "the wrapper left the temporary file behind: {directive}"
    );
}

#[test]
fn the_wrapper_changes_directory_into_a_bay() {
    if !have_zsh() {
        return;
    }

    let directory = TempDir::new().expect("creates a temporary directory");
    create_bay(directory.path(), "alpha");

    // The command the shell moves for has to be the real one: the wrapper's
    // stub tests cover its failure paths, and this covers the two halves of the
    // directive contract meeting. A bay that is not there is the failure a user
    // hits by mistyping, so the shell has to stay where it was.
    let output = run_in_zsh(
        directory.path(),
        r#"
eval "$(bay shell init zsh)"
bay cd alpha
print -r -- "status: $?"
print -r -- "directory: $PWD"
bay cd missing
print -r -- "failed status: $?"
print -r -- "stayed: $PWD"
"#,
    );

    assert!(
        output.status.success(),
        "the shell script failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let reported = String::from_utf8(output.stdout).expect("stdout is UTF-8");
    let bay = workbays_root(directory.path()).join("alpha");
    assert!(
        reported.contains("status: 0"),
        "the command's status was not kept: {reported}"
    );
    assert!(
        reported.contains(&format!("directory: {}", bay.display())),
        "the shell did not move into the bay: {reported}"
    );
    assert!(
        reported.contains("failed status: 1"),
        "a failed cd did not report a failure: {reported}"
    );
    assert!(
        reported.contains(&format!("stayed: {}", bay.display())),
        "a failed cd moved the shell: {reported}"
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stderr),
        format!(
            "bay: no bay at {}\n",
            workbays_root(directory.path()).join("missing").display()
        ),
        "a failed cd did not report exactly why"
    );
}

#[test]
fn the_wrapper_moves_the_shell_into_a_created_bay() {
    if !have_zsh() {
        return;
    }

    let directory = TempDir::new().expect("creates a temporary directory");
    // The configuration asks for the move, so the run that stays put proves
    // `--no-cd` overrides it, and the other two prove the flag and the
    // configuration ask for the same thing by different means.
    write_config(directory.path(), "cd_after_create = true\n");

    let output = run_in_zsh(
        directory.path(),
        r#"
eval "$(bay shell init zsh)"
bay create alpha --cd
print -r -- "created status: $?"
print -r -- "moved: $PWD"
bay create beta --no-cd
print -r -- "stayed: $PWD"
bay create gamma
print -r -- "configured: $PWD"
"#,
    );

    assert!(
        output.status.success(),
        "the shell script failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let reported = String::from_utf8(output.stdout).expect("stdout is UTF-8");
    let root = workbays_root(directory.path());
    let moved = root.join("alpha");
    assert!(
        reported.contains("created status: 0"),
        "the command's status was not kept: {reported}"
    );
    assert!(
        reported.contains(&format!("moved: {}", moved.display())),
        "the shell did not move into the created bay: {reported}"
    );
    assert!(
        reported.contains(&format!("stayed: {}", moved.display())),
        "a create that declined the move moved the shell anyway: {reported}"
    );
    assert!(
        reported.contains(&format!("configured: {}", root.join("gamma").display())),
        "the configured move did not happen: {reported}"
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stderr),
        "",
        "a create that moved the shell warned anyway"
    );
}

#[test]
fn the_wrapper_moves_the_shell_into_a_restored_bay() {
    if !have_zsh() {
        return;
    }

    let directory = TempDir::new().expect("creates a temporary directory");
    // The configuration asks for the move, so the run that stays put proves
    // `--no-cd` overrides it, and the other two prove the flag and the
    // configuration ask for the same thing by different means.
    write_config(directory.path(), "cd_after_restore = true\n");
    let alpha = archived_bay(directory.path(), "alpha");
    let beta = archived_bay(directory.path(), "beta");
    let gamma = archived_bay(directory.path(), "gamma");

    let output = run_in_zsh(
        directory.path(),
        &format!(
            r#"
eval "$(bay shell init zsh)"
bay restore {alpha} --cd
print -r -- "restored status: $?"
print -r -- "moved: $PWD"
bay restore {beta} --no-cd
print -r -- "stayed: $PWD"
bay restore {gamma}
print -r -- "configured: $PWD"
"#
        ),
    );

    assert!(
        output.status.success(),
        "the shell script failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let reported = String::from_utf8(output.stdout).expect("stdout is UTF-8");
    let root = workbays_root(directory.path());
    let moved = root.join("alpha");
    assert!(
        reported.contains("restored status: 0"),
        "the command's status was not kept: {reported}"
    );
    assert!(
        reported.contains(&format!("moved: {}", moved.display())),
        "the shell did not move into the restored bay: {reported}"
    );
    assert!(
        reported.contains(&format!("stayed: {}", moved.display())),
        "a restore that declined the move moved the shell anyway: {reported}"
    );
    assert!(
        reported.contains(&format!("configured: {}", root.join("gamma").display())),
        "the configured move did not happen: {reported}"
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stderr),
        "",
        "a restore that moved the shell warned anyway"
    );
}

#[test]
fn the_wrapper_takes_the_shell_out_of_a_closed_bay() {
    if !have_zsh() {
        return;
    }

    let directory = TempDir::new().expect("creates a temporary directory");
    create_bay(directory.path(), "alpha");

    // The bay an interactive shell is inside is renamed away by the close, so
    // the wrapper's change of directory is the only thing keeping the shell
    // somewhere that exists.
    let output = run_in_zsh(
        directory.path(),
        r#"
eval "$(bay shell init zsh)"
cd "$HOME/workbays/alpha"
bay close --bay alpha
print -r -- "closed status: $?"
print -r -- "moved: $PWD"
"#,
    );

    assert!(
        output.status.success(),
        "the shell script failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let reported = String::from_utf8(output.stdout).expect("stdout is UTF-8");
    assert!(
        reported.contains("closed status: 0"),
        "the command's status was not kept: {reported}"
    );
    assert!(
        reported.contains(&format!("moved: {}", directory.path().display())),
        "the shell stayed in the archived bay: {reported}"
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stderr),
        "",
        "a close that moved the shell warned anyway"
    );
}

#[test]
fn the_wrapper_follows_a_restored_bay_out_of_the_archive() {
    if !have_zsh() {
        return;
    }

    let directory = TempDir::new().expect("creates a temporary directory");
    let name = archived_bay(directory.path(), "alpha");

    // Nothing in the configuration asks for the move. The shell is standing in
    // the archive entry the restore renames, so following the bay is what keeps
    // it somewhere that exists.
    let output = run_in_zsh(
        directory.path(),
        &format!(
            r#"
eval "$(bay shell init zsh)"
cd "$HOME/workbays/.archive/{name}"
bay restore {name}
print -r -- "restored status: $?"
print -r -- "moved: $PWD"
"#
        ),
    );

    assert!(
        output.status.success(),
        "the shell script failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let reported = String::from_utf8(output.stdout).expect("stdout is UTF-8");
    assert!(
        reported.contains("restored status: 0"),
        "the command's status was not kept: {reported}"
    );
    assert!(
        reported.contains(&format!(
            "moved: {}",
            workbays_root(directory.path()).join("alpha").display()
        )),
        "the shell stayed in the archive entry: {reported}"
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stderr),
        "",
        "a restore that moved the shell warned anyway"
    );
}

#[test]
fn turning_completion_off_runs_a_normal_command() {
    if !have_zsh() {
        return;
    }

    let directory = TempDir::new().expect("creates a temporary directory");
    let target = directory.path().join("target");
    fs::create_dir_all(&target).expect("creates a directory");
    let (stub, recorded) = directive_stub(directory.path(), &target, 3);

    // `COMPLETE=0` turns completion off for the binary, so the wrapper has to
    // treat it as an ordinary run: a directive file is made, and the shell moves.
    let output = run_in_zsh(
        directory.path(),
        &format!(
            r#"
eval "$(bay shell init zsh)"
path=('{}' $path)
COMPLETE=0 bay
print -r -- "status: $?"
print -r -- "directory: $PWD"
"#,
            stub.display()
        ),
    );

    let reported = success(&output);
    assert!(
        reported.contains("status: 3"),
        "the command's status was not kept: {reported}"
    );
    assert!(
        reported.contains(&format!("directory: {}", target.display())),
        "a completion request was not treated as an ordinary run: {reported}"
    );
    assert!(
        !fs::read_to_string(&recorded)
            .expect("reads the record")
            .is_empty(),
        "the wrapper exported no directive path"
    );
}

#[test]
fn the_wrapper_leaves_the_shell_where_it_was_without_a_directive() {
    if !have_zsh() {
        return;
    }

    let directory = TempDir::new().expect("creates a temporary directory");
    create_bay(directory.path(), "alpha");

    let output = run_in_zsh(
        directory.path(),
        r#"
eval "$(bay shell init zsh)"
bay status --bay alpha >/dev/null
print -r -- "directory: $PWD"
"#,
    );

    let reported = success(&output);
    let expected = directory.path().canonicalize().expect("resolves the path");
    assert!(
        reported.contains(&format!("directory: {}", expected.display())),
        "the shell moved without a directive: {reported}"
    );
}
