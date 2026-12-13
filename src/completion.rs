//! Shell integration, and the values a command takes from the machine.
//!
//! The integration is a wrapper function, which is the only way a command can
//! change the working directory of the shell that ran it, plus clap's dynamic
//! completion registration. `bay shell init` prints both for a shell startup
//! file to evaluate.
//!
//! The candidate functions run on every TAB press, in a process the user waits
//! on, so two rules hold. A candidate never starts a process, and a candidate
//! never reports: a value that cannot be listed is left out, because a failure
//! printed above the prompt is worse than a suggestion that does not appear.

use std::collections::BTreeSet;
use std::env;
use std::ffi::OsStr;
use std::fs;
use std::path::{Path, PathBuf};

use clap::ValueEnum;
use clap_complete::engine::CompletionCandidate;
use clap_complete::env::{EnvCompleter, Zsh};

use crate::bay::{self, Location};
use crate::config;
use crate::error::Error;
use crate::git;
use crate::library;
use crate::repo;

/// The binary name the integration is registered under.
const BIN_NAME: &str = "bay";

/// The environment variable that puts a shell in completion mode.
///
/// The two halves agree on it: the completion engine in `main` reads it, and the
/// registration written by [`init`] sets it on the command it runs.
pub const COMPLETE_VAR: &str = "COMPLETE";

/// The environment variable a wrapper exports to the command it runs, so the
/// command can name a directory for the wrapper to change into.
pub const DIRECTIVE_FILE_VAR: &str = "BAY_DIRECTIVE_FILE";

/// Why this run has no shell listening for it, and how to install one, as a
/// clause the error a command fails with and the warning `bay create` prints
/// both use.
///
/// It names the condition and the fix rather than the consequence, because the
/// two commands report different consequences: one has nothing else to do, and
/// the other created a bay and left the shell where it was.
pub const NO_SHELL_REASON: &str = "BAY_DIRECTIVE_FILE is unset or names no usable file; install the shell integration with the line printed by bay shell init zsh, which needs a temporary file it can create";

/// A shell that `bay shell init` prints integration for.
#[derive(Clone, Copy, Debug, Eq, PartialEq, ValueEnum)]
pub enum Shell {
    /// The Z shell
    Zsh,
}

impl Shell {
    /// The shell's name on the command line and in the integration.
    fn name(self) -> String {
        self.to_possible_value()
            .expect("every shell has a name")
            .get_name()
            .to_owned()
    }

    /// The startup file the integration is evaluated from.
    fn startup_file(self) -> &'static str {
        match self {
            Self::Zsh => "~/.zshrc",
        }
    }
}

/// The integration for a shell, to be evaluated from its startup file.
pub fn init(shell: Shell) -> String {
    match shell {
        Shell::Zsh => zsh(),
    }
}

/// The file the shell integration gave this run, which is where a command
/// writes the directory it wants the shell to change into.
///
/// The wrapper creates the file with `mktemp` before it runs the command, so a
/// missing or empty variable, or one that names no regular file, means no shell
/// is listening for this run: there is no integration, the wrapper was bypassed
/// with `command bay`, or the wrapper could not create a file. A command that
/// exists to move the shell reports that rather than succeeding without moving
/// anything.
pub fn directive_file() -> Result<PathBuf, Error> {
    let Some(value) = env::var_os(DIRECTIVE_FILE_VAR).filter(|value| !value.is_empty()) else {
        return Err(Error::NoShellToMove);
    };

    let path = PathBuf::from(value);
    match fs::metadata(&path) {
        Ok(metadata) if metadata.is_file() => Ok(path),
        _ => Err(Error::NoShellToMove),
    }
}

/// Asks the shell that ran `bay` to change into `directory`.
///
/// The path is written as bytes rather than through `display`, because a home
/// directory that is not UTF-8 still names a directory a shell can enter.
pub fn write_directive(file: &Path, directory: &Path) -> Result<(), Error> {
    fs::write(file, directory.as_os_str().as_encoded_bytes()).map_err(|source| {
        Error::WriteDirective {
            path: file.to_path_buf(),
            source,
        }
    })
}

/// The line a startup file evaluates to load the integration.
///
/// The guard keeps a startup file working on a machine where `bay` is not
/// installed, and `command` reaches the binary even after the wrapper defines a
/// function with the same name. Evaluating the line on every shell start is what
/// keeps the registration current across an upgrade.
pub fn startup_line(shell: Shell) -> String {
    format!(
        "if command -v {BIN_NAME} >/dev/null 2>&1; then eval \"$(command {BIN_NAME} shell init {})\"; fi",
        shell.name()
    )
}

/// Bay names, for the commands that target an existing bay.
pub fn bay_names() -> Vec<CompletionCandidate> {
    names_in(Location::Root)
}

/// Archived bay names, with their archive dates, for `bay restore`.
pub fn archived_names() -> Vec<CompletionCandidate> {
    names_in(Location::Archive)
}

/// Project names from the configured libraries, for the repository `bay add`
/// is given.
pub fn project_names() -> Vec<CompletionCandidate> {
    let Ok(resolved) = config::load() else {
        return Vec::new();
    };
    let Ok(libraries) = resolved.config.absolute_project_library() else {
        return Vec::new();
    };

    let home = env::var_os("HOME");
    let mut seen = BTreeSet::new();
    let mut candidates = Vec::new();

    // The first library holding a name is the one `bay add` reads, so the help
    // beside a name is the library the project will come from.
    for library in libraries {
        let help = bay::abbreviate_home(library, home.clone());
        for name in checkouts(library) {
            if seen.insert(name.clone()) {
                candidates.push(CompletionCandidate::new(name).help(Some(help.clone().into())));
            }
        }
    }

    candidates
}

/// Project names for the repository `bay add` is given, unless what has been
/// typed is already a URL.
pub fn project_target(current: &OsStr) -> Vec<CompletionCandidate> {
    let Some(current) = current.to_str() else {
        return Vec::new();
    };

    if current.contains('/') || repo::looks_like_url(current) {
        return Vec::new();
    }

    project_names()
}

/// Bay names in the workbays root or in its archive.
fn names_in(location: Location) -> Vec<CompletionCandidate> {
    let Ok(resolved) = config::load() else {
        return Vec::new();
    };
    let Ok(root) = resolved.config.absolute_workbays_root() else {
        return Vec::new();
    };
    let Ok(listing) = bay::list(root, location, None) else {
        return Vec::new();
    };

    // A bay is found the way every other command finds one: a directory below
    // the workbays root holding a manifest. The listing orders them by name.
    listing
        .bays
        .iter()
        .filter_map(|bay| bay.path.file_name())
        .map(|name| CompletionCandidate::new(name.to_os_string()))
        .collect()
}

/// The names in a library that could be added as a project.
///
/// A library is a directory of projects rather than a tree, so only its
/// immediate children are names, and a project is a checkout, so a real `.git`
/// directory is what selects one. The test is deliberately not the one `bay add`
/// makes: that one runs git, and a process per candidate is felt on every TAB
/// press. The command validates the name it is given.
fn checkouts(library: &Path) -> Vec<String> {
    let Ok(entries) = fs::read_dir(library) else {
        return Vec::new();
    };

    let mut names: Vec<String> = entries
        .filter_map(Result::ok)
        .filter(|entry| looks_like_a_checkout(&entry.path()))
        .filter_map(|entry| entry.file_name().to_str().map(str::to_owned))
        .filter(|name| library::is_usable_directory_name(name))
        .collect();
    names.sort();
    names
}

/// Whether a library entry is worth offering for `bay add`.
///
/// The command copies a project whose directory and `.git` are both real
/// directories, so a symbolic link, a linked worktree, and a submodule are left
/// out: a suggestion that the command then refuses is worse than no suggestion.
/// A `.git` that exists but is damaged passes this test, which is left to the
/// command to reject.
fn looks_like_a_checkout(path: &Path) -> bool {
    git::is_real_directory(path) && git::is_real_directory(&path.join(".git"))
}

/// The integration for zsh.
///
/// The registration, which is clap's, is registered only once zsh's completion
/// system is loaded. Nothing is reported when it is not, because this runs on
/// every shell start and a startup file can load the integration before
/// `compinit`.
fn zsh() -> String {
    let shell = Shell::Zsh;
    let registration = indent(&zsh_registration(), "        ");

    ZSH_TEMPLATE
        .replace("STARTUP_FILE", shell.startup_file())
        .replace("STARTUP_LINE", &startup_line(shell))
        .replace("COMMAND_NAME", &shell.name())
        .replace("COMPLETE_VAR", COMPLETE_VAR)
        .replace("DIRECTIVE_FILE_VAR", DIRECTIVE_FILE_VAR)
        .replace("BIN_NAME", BIN_NAME)
        .replace("REGISTRATION", &registration)
}

/// clap's dynamic completion registration for zsh.
fn zsh_registration() -> String {
    let mut registration = Vec::new();
    Zsh.write_registration(
        COMPLETE_VAR,
        BIN_NAME,
        BIN_NAME,
        BIN_NAME,
        &mut registration,
    )
    .expect("writing to memory cannot fail");

    String::from_utf8(registration).expect("clap writes UTF-8")
}

/// Indents every line, so a substituted block lines up with its surroundings.
fn indent(text: &str, prefix: &str) -> String {
    text.lines()
        .map(|line| {
            if line.is_empty() {
                String::new()
            } else {
                format!("{prefix}{line}")
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// The zsh integration, with `STARTUP_FILE`, `STARTUP_LINE`, `COMMAND_NAME`,
/// `COMPLETE_VAR`, `DIRECTIVE_FILE_VAR`, `BIN_NAME`, and `REGISTRATION`
/// standing in for what [`zsh`] substitutes.
///
/// Substitution rather than a format string, because the script is mostly
/// braces, which a format string would need escaped.
const ZSH_TEMPLATE: &str = r#"# BIN_NAME shell integration for COMMAND_NAME
#
# Add this to STARTUP_FILE, then start a new shell:
#
#   STARTUP_LINE
#
# Completion needs zsh's completion system, which STARTUP_FILE should load
# before this runs:
#
#   autoload -Uz compinit && compinit

if command -v BIN_NAME >/dev/null 2>&1; then

    # A command cannot change the working directory of the shell that ran it, so
    # a command that means to move the shell writes the directory into the file
    # named by DIRECTIVE_FILE_VAR, and this wrapper changes into it afterwards.
    BIN_NAME() {
        # Completion mode: call the binary directly, without a directive file,
        # because this runs on every TAB press. `COMPLETE=0` turns completion
        # off, which is the rule the binary itself applies.
        if [[ -n "${COMPLETE_VAR:-}" && "${COMPLETE_VAR:-}" != 0 ]]; then
            command BIN_NAME "$@"
            return
        fi

        # Without a temporary file there is nowhere for a command to ask for a
        # directory, so the command runs anyway rather than failing, and
        # nothing is reported: an unusable temporary directory still leaves a
        # working bay, and the noise would land above every command's output.
        local directive exit_code=0
        directive="$(mktemp 2>/dev/null)"
        if [[ -z "$directive" ]]; then
            command BIN_NAME "$@"
            return
        fi

        {
            DIRECTIVE_FILE_VAR="$directive" command BIN_NAME "$@"
        } always {
            exit_code=$?
            if [[ -s "$directive" ]]; then
                # `builtin` bypasses a `cd` alias or function of the user's.
                builtin cd -- "$(<"$directive")"
            fi
            command rm -f "$directive"
        }
        return "$exit_code"
    }

    # Registering needs zsh's completion system. A startup file may load this
    # before `compinit`, and this runs on every shell start, so a shell without
    # it is left with the wrapper and no completions rather than with a report.
    if (( $+functions[compdef] )); then
REGISTRATION
    fi
fi
"#;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zsh_integration_substitutes_every_placeholder() {
        let script = init(Shell::Zsh);

        for placeholder in [
            "STARTUP_FILE",
            "STARTUP_LINE",
            "COMMAND_NAME",
            "COMPLETE_VAR",
            "DIRECTIVE_FILE_VAR",
            "BIN_NAME",
            "REGISTRATION",
        ] {
            assert!(
                !script.contains(placeholder),
                "{placeholder} was left in the integration: {script}"
            );
        }
    }

    #[test]
    fn zsh_integration_registers_the_completer() {
        let script = init(Shell::Zsh);

        assert!(script.contains("_clap_dynamic_completer_bay"));
        assert!(script.contains("compdef _clap_dynamic_completer_bay bay"));
        assert!(script.contains("if (( $+functions[compdef] ))"));
    }

    #[test]
    fn zsh_integration_names_the_variables_the_binary_reads() {
        let script = init(Shell::Zsh);

        assert!(script.contains(&format!("${{{COMPLETE_VAR}:-}}")));
        assert!(script.contains(&format!("\"${{{COMPLETE_VAR}:-}}\" != 0")));
        assert!(script.contains(&format!("{DIRECTIVE_FILE_VAR}=\"$directive\"")));
    }

    #[test]
    fn zsh_integration_names_the_line_the_startup_file_holds() {
        let script = init(Shell::Zsh);

        assert!(script.contains(&format!("#   {}", startup_line(Shell::Zsh))));
    }

    #[test]
    fn a_startup_line_guards_a_missing_binary() {
        assert_eq!(
            startup_line(Shell::Zsh),
            "if command -v bay >/dev/null 2>&1; then eval \"$(command bay shell init zsh)\"; fi"
        );
    }
}
