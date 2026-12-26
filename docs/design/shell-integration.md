# Shell integration

`bay shell init` prints the code that registers completions and lets a command
change the working directory of the shell that ran it. A shell startup file
evaluates that code, so `bay` completes bay names and project names, and a
command that means to move the shell can ask for it.

For why the integration is dynamic completions behind a wrapper function rather
than a generated completion script, see [Install shell integration as a wrapper
with dynamic
completions](../decisions/2026-12-09-install-shell-integration-as-a-wrapper.md).

## Installing it

One line in the shell's startup file:

```zsh
if command -v bay >/dev/null 2>&1; then eval "$(command bay shell init zsh)"; fi
```

The line has three parts, each of which earns its place:

- The guard keeps the startup file working on a machine where `bay` is not
  installed, so a shared dotfiles repository does not fail to start a shell.
- `command` reaches the binary even though the integration defines a function
  named `bay`, so re-evaluating the line in a live shell regenerates the
  integration instead of calling the function.
- Evaluating it on every shell start is what keeps the printed code current
  across an upgrade. A copy saved to a file would drift from the binary that
  answers it, and a mismatch between the two is a completion that offers the
  wrong values or nothing at all.

Completions need zsh's completion system, which the startup file should load
before this line:

```zsh
autoload -Uz compinit && compinit
```

When `compdef` does not exist yet, the printed code still defines the wrapper
and registers nothing, and reports nothing: a startup file can load the
integration first, and this runs on every shell start. The shell then has a
working `bay` and no completions, which the troubleshooting section of the
[user guide](../user/shell-integration.md) covers.

## Supported shells

`bay shell init <shell>` takes the shell as an argument, and only `zsh` is
supported today. The argument stays because each shell needs its own wrapper
syntax and registration, and a new shell is a new value rather than a new
command or flag.

| Shell | Supported |
|---|---|
| zsh | Yes |
| bash, fish, elvish, powershell | No; deferred |

## The wrapper

A command cannot change the working directory of the process that ran it, so the
integration defines a function that runs the binary and then acts on what the
binary asked for:

```zsh
bay() {
    if [[ -n "${COMPLETE:-}" && "${COMPLETE}" != 0 ]]; then
        command bay "$@"
        return
    fi

    local directive exit_code=0
    directive="$(mktemp 2>/dev/null)"
    if [[ -z "$directive" ]]; then
        command bay "$@"
        return
    fi

    {
        BAY_DIRECTIVE_FILE="$directive" command bay "$@"
    } always {
        exit_code=$?
        if [[ -s "$directive" ]]; then
            builtin cd -- "$(<"$directive")"
        fi
        command rm -f "$directive"
    }
    return "$exit_code"
}
```

| Situation | What the wrapper does |
|---|---|
| The shell is completing a word | Runs the binary directly, with no directive file |
| `COMPLETE` is `0`, which turns completion off | A normal run, which makes a directive file when it can |
| The temporary file cannot be created | Runs the binary directly, with no directive file, and reports nothing |
| The command writes a directive | Changes into that directory once the command has finished |
| The command writes no directive | Leaves the shell where it is |
| The command fails | Keeps its exit status, and still acts on a directive it wrote |

Five details are deliberate:

- Completion mode skips the directive file. Completion runs on every TAB press,
  and two extra processes per press is a cost the user feels.
- `COMPLETE` is treated as on only when it is neither empty nor `0`, which is
  the rule the binary applies. A shell that exports `COMPLETE=0` to turn
  completion off gets a normal run, directive file included, rather than a run
  that can never move it.
- A temporary file that cannot be created is not reported, and the command runs
  without one. A broken `TMPDIR` is not something to raise above every command's
  output, and a shell that cannot be moved is still a shell where `bay` works.
- The directory change uses `builtin cd`, so a `cd` alias or function of the
  user's is not substituted into the wrapper.
- The directive file is removed in an `always` block, so an interrupted command
  still cleans up and still honours a directive the binary wrote before it was
  interrupted.

The cost of the wrapper is that `bay` is a shell function in an interactive
shell. `type bay` reports the function and `command bay` reaches the binary, so
a script or an agent running `bay` outside an interactive shell sees the binary
and nothing changes for it.

## The directive

A command asks the shell to move by writing an absolute directory path into the
file named by the `BAY_DIRECTIVE_FILE` environment variable. The wrapper creates
that file with `mktemp` for every run and removes it afterwards, so a command
writes into a file that exists for its own run only.

| Rule | Why |
|---|---|
| The contents are one absolute path | The wrapper reads it with `$(<"$file")` and passes it to `cd` unchanged |
| An empty or absent file means no movement | A command that has nothing to say says nothing |
| The wrapper moves the shell only when the variable is set | The binary runs without a wrapper too, and a wrapper that could not make a file exports no variable rather than an empty one |
| A set variable names a usable file the wrapper created | The wrapper creates it with `mktemp` before running the command, so a path that is not there is no wrapper listening for this run |
| One directive per run, last write wins | The wrapper acts once, after the command finishes |
| A command whose only job is to move the shell fails when the directive file is not there | `bay cd` can do nothing else, so it reports that rather than succeeding without moving |
| A command with a result of its own must not fail because the variable is unset | It still has something to report, and the shell moving is a bonus; `bay create`, `bay restore` and `bay close` taking the shell with them must keep working without one |

A file is used rather than the command's output so that `bay`'s human output and
its `--json` records stay exactly what they are. stdout is a contract; a side
channel for the shell is not part of it.

`bay cd` writes a directive. `bay create` and `bay restore` write one when they
were asked to move the shell into the bay they put in place, and `bay restore`
and `bay close` write one when the directory the shell is holding is the one the
command renames, because nothing is left where the shell was standing. For `bay
cd` the wrapper's read is what makes the command possible at all, and because it
has nothing else to do it checks that the file is there before it resolves the
bay: a variable that a shell did not export for this run would otherwise leave
it succeeding with nothing to move.

A command with a result of its own, such as `bay create` or `bay restore`,
writes the directive after the bay exists and treats a shell that cannot move as
a warning rather than a failure. The warning names the bay it put in place, so a
reader who sees only stderr still knows the command worked. That holds whether
the shell was asked to move into a bay or, as with `bay close`, out of one the
command archived.

A directive names a directory the command has already confirmed exists, and that
it chose rather than echoing from its argument, so the wrapper's `cd` enters a
directory rather than failing above the command's output. For `bay cd`, `bay
create` and `bay restore` that directory is a bay; for `bay close` it is the
directory the configuration says to leave the archive for.

## Completion

Completion is [clap](https://docs.rs/clap)'s dynamic engine: on a TAB press the
shell runs `bay` with the words of the command line, and the binary answers with
the values that fit the word being completed. The values come from the machine
rather than from a fixed list, which is the reason the engine is dynamic at all.

| Command line | Values offered |
|---|---|
| `bay cd <slug>`, `bay status --bay <slug>` | Live bay names |
| `bay add <target> --bay <slug>` | Live bay names for `--bay`, whether or not the target is entered |
| `bay add <target>` | Project names from the configured libraries, unless the word is written as a URL or a path |
| `bay restore <name>` | Archive entry names, including their archive date. `--cd` and `--no-cd` complete as flags |
| `bay close --bay <slug>` | Live bay names. `--cd` and `--no-cd` complete as flags |
| `bay create [slug]` | Nothing, because the name is new when supplied and generated when omitted. `--cd` and `--no-cd` complete as flags |
| `bay shell init <shell>` | Supported shell names |

### Where the values come from

- **Bay names** come from the same discovery every other command uses: a
  directory directly below the workbays root that a manifest makes a bay. A
  stray directory in the root, and the archive directory itself, are not
  offered, and neither is an entry whose manifest cannot be read.
- **Archive names** come from the same listing with `--archived`, so the name
  offered is the name `bay restore` accepts.
- **Project names** come from the immediate children of each configured
  library whose directory and `.git` are both real directories. That is what
  `bay add` copies, so a symbolic link, a linked worktree, and a submodule are
  not offered: a suggestion the command then refuses is worse than no
  suggestion. A library is a directory of projects, so no directory below it is
  searched. A name that appears in more than one library is offered once, with
  the path of the first library holding something that looks like a checkout
  beside it. That is the library `bay add` reads unless git disagrees with the
  entry, for example because its `.git` is damaged, and a later library holds a
  real checkout, in which case the help text names the earlier library and the
  command uses the later one.

### What a candidate may do

Every TAB press runs the binary in a process the user is waiting on, so the
candidate functions keep to two rules:

- **No process per candidate.** A library checkout is recognised by a real
  `.git` directory, not by asking git whether the directory is one. Asking git
  runs two processes per candidate, which is exactly the cost that makes
  completion feel slow. The command validates the name it is given.
- **No reporting, and nothing written.** A configuration that cannot be loaded,
  a root that does not exist yet, and a library that is not there all produce no
  candidates rather than an error, and nothing is created. A failure printed
  above the prompt is worse than a suggestion that does not appear, and
  completion never creates a directory, a file, or a manifest.

## Deferred

- **Other shells.** bash, fish, elvish, and powershell need their own wrapper
  syntax and registration, each with tests, and none has been written. The
  argument to `bay shell init` exists so that adding one is a new value rather
  than a change to the command.
- **Filtering in bash and powershell.** The binary filters the candidates it
  builds itself against the word being completed, but a value completer's
  results are returned as they are, and those are what `bay add` offers. bash
  and PowerShell do not filter candidates themselves, so a partial word there
  would be offered every project name. zsh and fish match on what they are given,
  which is part of why zsh is the supported shell now.
- **Homebrew-provided completions.** The tap could install a completion file
  into `fpath` instead of the startup line, but clap's registration assumes it
  is evaluated rather than autoloaded, so the file would need rewriting to
  perform the completion itself. The startup line covers a Homebrew install
  today.
- **`bay shell install` and `bay shell uninstall`.** Editing and unediting a
  user's startup file is a destructive operation with its own error surface, and
  the line is one paste. The user guide shows the line instead.

## Related

- [Install shell integration as a wrapper with dynamic
  completions](../decisions/2026-12-09-install-shell-integration-as-a-wrapper.md)
- [Bays](bays.md)
- [Configuration](configuration.md)
- [Shell integration](../user/shell-integration.md)
