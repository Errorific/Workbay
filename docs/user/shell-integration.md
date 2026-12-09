# Shell integration

`bay` can complete bay names, archived bay names, and the project names in your
libraries, and it can move your shell as part of a command. Both come from one
line in your shell's startup file.

For what the integration is and why it is shaped the way it is, see the
[design](../design/shell-integration.md).

## Install

Add this to `~/.zshrc`, after zsh's completion system is loaded:

```zsh
autoload -Uz compinit && compinit
if command -v bay >/dev/null 2>&1; then eval "$(command bay shell init zsh)"; fi
```

If `~/.zshrc` already loads zsh's completion system, which most zsh
configurations do, add only the second line. Then start a new shell.

`bay shell init zsh` prints the code the line evaluates, so you can read it
first, and it names the line to add in its own header.

Only zsh is supported. `bay shell init bash`, `fish`, `elvish`, or `powershell`
report that the shell is not supported yet.

## What you get

| Type | Completes |
|---|---|
| `bay status <TAB>`, `bay close <TAB>` | Live bay names |
| `bay add <TAB>` | Project names from your libraries, with the library each comes from |
| `bay add <project> <TAB>` | Live bay names |
| `bay restore <TAB>` | Archived bay names, including their archive date |

Nothing completes for `bay create`, because the name is one you are inventing.

The values are read from your configuration and directories at the moment you
press TAB, so a bay you just created appears without doing anything else.

## What it changes

In an interactive shell, `bay` becomes a function rather than the binary,
because that is the only way a command can change the shell's working directory.

| Command | Runs |
|---|---|
| `bay status` | The function, which then runs the binary |
| `command bay status` | The binary directly |
| `bay` in a script, a Makefile, or an agent | The binary, because those shells never load your startup file |

`type bay` reports the function, and `which bay` still reports the binary. If
you want to bypass the function, `command bay` does it.

## Check it works

```console
$ bay create scratch
$ bay status scr<TAB>
```

That should complete `scratch`. If nothing completes, check that `compdef`
exists in a new shell:

```console
$ type compdef
compdef is a shell function
```

If it does not, zsh's completion system is not loaded in that shell, and the
lines above are out of order or missing.

To ask the binary what a completion would offer, without a shell, run:

```console
$ COMPLETE=zsh _CLAP_COMPLETE_INDEX=2 bay -- bay status scr
scratch
```

That is the request zsh makes on a TAB press. An empty answer means the shell
and the binary disagree, or the bay does not exist.

## Uninstall

Remove the `if command -v bay ...` line from `~/.zshrc` and start a new shell.
Nothing else is written anywhere.
