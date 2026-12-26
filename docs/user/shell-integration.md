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
| `bay cd <TAB>`, `bay status --bay <TAB>`, `bay close --bay <TAB>` | Live bay names |
| `bay add <TAB>` | Project names from your libraries, with the library each comes from |
| `bay add <project> --bay <TAB>` | Live bay names |
| `bay restore <TAB>` | Archived bay names, including their archive date |

Nothing completes for the slug `bay create` takes, because when supplied it is
a name you are inventing and when omitted it is generated. Its flags complete
like any other command's.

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
would change directory.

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

A shell that is not inside the archive entry stays put by default, and a
restore that cannot move the shell succeeds and warns.

One case does not wait to be asked. If your shell is standing in the archive
entry being restored, the restore renames that directory, so the shell follows
the bay back to its live path:

```console
$ pwd
/Users/woba/workbays/.archive/20261117T221412Z-fix-retry
$ bay restore 20261117T221412Z-fix-retry
✓ Restored bay fix-retry to ~/workbays/fix-retry
$ pwd
/Users/woba/workbays/fix-retry
```

`cd_after_restore` does not govern that move, because the alternative is a
working directory that no longer exists. `bay restore --no-cd` declines it, and
the command then warns that the directory is gone and names the bay's live path.

`bay close` treats the shell differently, because closing a bay the shell is
standing in leaves it holding a directory that no longer exists. When that
happens, the shell is moved to your home directory, or to whatever
`cd_after_close_target` names:

```console
$ pwd
/Users/woba/workbays/fix-retry
$ bay close
✓ Archived bay fix-retry to ~/workbays/.archive/20261117T221412Z-fix-retry
$ pwd
/Users/woba
```

This happens by default. `bay close --no-cd` leaves the shell where it is,
setting `cd_after_close = false` does the same for every close, and `--cd` asks
for the move for one run. A close you run from outside the bay moves nothing.

Unlike `bay cd`, a close that cannot move the shell still succeeds, because the
bay is archived either way. It warns that your working directory now points into
the archive, and names where to go:

```console
$ bay close --no-cd
✓ Archived bay fix-retry to ~/workbays/.archive/20261117T221412Z-fix-retry
warning: the working directory was inside the bay, so it now points into the archive; run cd ~ to leave it
```

When you asked for the move, either with `--cd` or with `cd_after_close = true`
in your configuration, that warning is followed by the one `bay create` and
`bay restore` print, which says why the shell did not move. That is what a
script gets, and what `command bay close` gets, because neither has a shell to
move.

The directory you are moved to must already exist. Configure it with a path
setting, which `bay close` reports rather than attempts when it is missing:

```toml
cd_after_close_target = "~/src"
```

## Check it works

```console
$ bay create scratch
$ bay status --bay scr<TAB>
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
$ COMPLETE=zsh _CLAP_COMPLETE_INDEX=3 bay -- bay status --bay scr
scratch
```

That is the request zsh makes on a TAB press. An empty answer means the shell
and the binary disagree, or the bay does not exist.

## Uninstall

Remove the `if command -v bay ...` line from `~/.zshrc` and start a new shell.
Nothing else is written anywhere.
