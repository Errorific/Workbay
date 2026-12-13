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

Only zsh is supported. `bay shell init bash` fails and names the shell it
accepts.

## What you get

| Type | Completes |
|---|---|
| `bay cd <TAB>`, `bay status <TAB>`, `bay close <TAB>` | Live bay names |
| `bay add <TAB>` | Project names from your libraries, with the library each comes from |
| `bay add <project> <TAB>` | Live bay names |
| `bay restore <TAB>` | Archived bay names, including their archive date |

Nothing completes for the name `bay create` takes, because that is a name you
are inventing. Its flags complete like any other command's.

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

`bay cd <slug>` moves the shell into a bay. The command runs, and the directory
change happens after it finishes, which is the only way a command can move the
shell that ran it:

```console
$ bay cd fix-retry
$ pwd
/Users/woba/workbays/fix-retry
```

It is silent on success, and it fails when the integration is not there,
including for `command bay cd` and for any script or agent, because nothing
would change directory. That is the command to use after `bay close` has left
the shell inside the archive.

`bay create` moves the shell into the bay it created when you ask it to, either
with `--cd` or by setting `cd_after_create = true` in your configuration. It
stays put by default, and `--no-cd` overrides the setting for one run:

```console
$ bay create fix-retry --cd
✓ Created bay fix-retry at ~/workbays/fix-retry
$ pwd
/Users/woba/workbays/fix-retry
```

Unlike `bay cd`, it does not fail when the integration is not there: the bay is
created either way, so the command succeeds and warns that the shell did not
move. That warning is worth reading in a script or an agent, which have no shell
to move and can pass `--no-cd` to say so.

`bay restore` treats the shell the same way, with `--cd`, `--no-cd`, and the
`cd_after_restore` setting:

```console
$ bay restore 20261117T221412Z-fix-retry --cd
✓ Restored bay fix-retry to ~/workbays/fix-retry
$ pwd
/Users/woba/workbays/fix-retry
```

It stays put by default, and a restore that cannot move the shell succeeds and
warns.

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
