# herdr-agent

Runs my agent TUIs — claude, codex, pi, agy — inside `herdr`, one session per checkout, so they
survive cmux closing and I can reach them from my phone. cmux stays the UI.

Start an agent the way I always do. In a cmux tab it lands in herdr instead of the tab itself.

    claude              # runs in herdr, shown in this tab
    herdr-agent ps      # what's running, and where
    herdr-agent attach  # show one of them in this tab
    herdr-agent status  # what's wired, and what isn't
    herdr-agent check   # the self-check; --with-claude adds the one live case it skips

Ctrl+B then q detaches and leaves the agent running. Ctrl+B Ctrl+B sends a literal Ctrl+B.

## Installing it

herdr-agent is installed with the fork, by copy, so it runs from `~/.local` and not from the
checkout. From a herdr-rbf checkout:

    rbf/scripts/install-rbf.sh --dry-run                # the plan, herdr-agent's part included
    rbf/scripts/install-rbf.sh                          # herdr and herdr-agent together
    rbf/scripts/install-rbf.sh --herdr-agent            # herdr-agent alone: no build, no handoff
    rbf/scripts/install-rbf.sh --herdr-agent --rollback # the previous herdr-agent back
    herdr-agent cmux-restart                            # cmux's restart entries (formerly `install`)

A copy is checked before it goes live: the launcher and `hook-cmux` have to parse, the launcher
has to answer `--help`, and each agent link has to read `../../../bin/herdr-agent`. A copy that
fails is refused and nothing changes. Installing the same copy twice changes nothing either.
Running agents keep the copy they started with; the next launch uses the new one.

`--herdr-agent --rollback` exchanges the current and previous copies, so running it again
returns to the newer one. It never touches `herdr` or a session, and `--rollback` without the
flag never touches herdr-agent. The install also adds cmux's restart entries when they're
missing, and cmux asks to approve them. Without `jq` it can't, and says so: install jq, then
run `herdr-agent cmux-restart`.

### The installed layout

| Path | What it is |
| --- | --- |
| `~/.local/bin/herdr-agent` | the launcher, a regular file |
| `~/.local/share/herdr-agent` | a link to the current tree, `herdr-agent@<time>.<unique>` beside it |
| `~/.local/bin/herdr-agent.previous` | the launcher before, kept as it was: a file stays a file, a link a link |
| `~/.local/share/herdr-agent.previous` | a link to the tree before |

The first two paths are the contract. cmux's saved restore records, running agents'
environments and open shells all store them, so what sits behind the link can change and the
paths can't. Every tree sits at the same depth as the link, so the relative agent links in
`bin/` resolve to `~/.local/bin/herdr-agent`. Only the current and previous trees are kept.

The launcher finds its tree from its own resolved path, `${0:A}`: the installed one uses
`~/.local/share/herdr-agent`, and one run from a checkout uses the tree beside it there.

### What the shell needs

The installer doesn't touch your shell setup. herdr-agent depends on two blocks at the top
of `~/.zshenv`, in this order. The first drops herdr's pane variables from a shell that isn't
inside a herdr pane: an app started from a pane hands them to every terminal it opens, and
herdr and herdr-agent then refuse to run there.

```zsh
if [[ -o interactive && -n "$HERDR_ENV" && -z "$HERDR_AGENT_LAUNCH" ]]; then
  herdr_pid=$PPID herdr_line=
  while (( herdr_pid > 1 )); do
    herdr_line=$(/bin/ps -o ppid=,command= -p $herdr_pid 2>/dev/null) || break
    [[ $herdr_line == *herdr(|\ --session\ *)\ server* ]] && break
    herdr_pid=${${=herdr_line}[1]}
  done
  if [[ $herdr_line != *herdr(|\ --session\ *)\ server* ]]; then
    unset HERDR_ENV HERDR_PANE_ID HERDR_TAB_ID HERDR_WORKSPACE_ID HERDR_SOCKET_PATH \
      HERDR_SESSION HERDR_BIN_PATH
  fi
  unset herdr_pid herdr_line
fi
```

The second turns a herdr tab opened for an agent straight into it. It runs before the rest of
your shell setup because the launch file restores the whole environment itself:

```zsh
# herdr-agent: a herdr tab opened for an agent turns straight into it. This runs
# first because the launch file restores the whole environment itself.
if [[ -o interactive && -n "$HERDR_ENV" && -n "$HERDR_AGENT_LAUNCH" ]]; then
  herdr_agent_launch="$HERDR_AGENT_LAUNCH"
  unset HERDR_AGENT_LAUNCH
  [[ -x "$herdr_agent_launch" ]] && exec "$herdr_agent_launch"
  unset herdr_agent_launch
fi
```

And `~/.zshrc`, which sends bare `herdr`, cmux's claude and codex wrappers and your `pi`, `agy` and
`herdr --remote` through the installed links:

```zsh
# herdr-agent: agent TUIs run inside herdr, so they outlive the tab that started them
# (`herdr-agent off` turns it off)
herdr_agent_bin="$HOME/.local/share/herdr-agent/bin"
if [[ -x "$herdr_agent_bin/claude" ]]; then
  export CMUX_CUSTOM_CLAUDE_PATH="$herdr_agent_bin/claude"  # cmux's claude wrapper runs it
  export CMUX_CUSTOM_CODEX_PATH="$herdr_agent_bin/codex"    # cmux's codex wrapper runs it
  function pi { "$herdr_agent_bin/pi" "$@"; }
  function agy { "$herdr_agent_bin/agy" "$@"; }
  # bare `herdr` opens this folder's herdr session, in a shell here. `herdr --remote …` in a
  # cmux tab is noted so the tab comes back after a cmux restart. Both go through
  # herdr-agent; every other herdr call runs as is
  function herdr {
    if (( $# == 0 )); then
      "${herdr_agent_bin:h:h:h}/bin/herdr-agent" open
    elif [[ $1 == --remote && -n ${CMUX_SURFACE_ID:-} ]]; then
      "${herdr_agent_bin:h:h:h}/bin/herdr-agent" attach "$@"
    else
      command herdr "$@"
    fi
  }
fi
```

The `-x` guard keeps the whole section off on a machine that never ran the installer, so
agents there run in the tab as before.

A shell reads this once, when it starts, so only tabs opened after the change use the
installed copy. Tabs already open, and the agents started from them, keep the copy they had
until they close.

## Bare herdr

In a project folder, bare `herdr` opens this folder's herdr session, in a shell here: the session `herdr-agent session` prints.
It lands in a tab labelled `shell` at the folder. It takes a `shell` tab back when it has one pane, that pane sits at the folder, and herdr lists no agent in it, and otherwise opens one.
Another window showing that session's full view moves to the `shell` tab too, and a window showing one agent doesn't.

`command herdr` is plain herdr for one call.
`herdr-agent off` switches bare `herdr` back to plain herdr.
`herdr --session default` still opens the old session.

If it cannot open, it prints two lines and exits 1. The first line is one of:
- `herdr-agent: can't find herdr`
- `herdr-agent: needs jq (brew install jq)`
- `herdr-agent: couldn't lock <lock file>`
- `herdr-agent: herdr's <session> server didn't start (log: <log file>)`
- `herdr-agent: herdr at <path> can't start a server that survives logout (status <n>: <what it said>). Reinstall the pair with rbf/scripts/install-rbf.sh`
- `herdr-agent: herdr couldn't open a shell tab in <session>`
- `herdr-agent: herdr couldn't show the shell tab in <session>`

The second line is always:
- `herdr-agent: nothing opened. For plain herdr: command herdr`

## Recovery and hook notes

The tab and pane notes are written by `attach()`, and point opposite ways. A Claude
launch also records its original profile, before the first attach.

| Note | Path | Answers |
| --- | --- | --- |
| tab → pane | `$state_dir/tabs/<surface>` | which pane to show when cmux restarts this tab |
| pane → tab | `$state_dir/panes/<session>.<pane>` | which tab an agent's hooks should reach now |
| Claude launch | `$state_dir/claude-launch/<encoded session and terminal>.json` | which profile started this terminal (kept, no longer read for a restart) |
| Claude account | `$state_dir/claude-accounts/<conversation id>.json` | which account a restart resumes this conversation on |

`$state_dir` is `$HERDR_AGENT_STATE_DIR`, else `$XDG_STATE_HOME/herdr-agent`, else
`~/.local/state/herdr-agent`. The pane note remains three tab-separated fields:
`<surface>\t<workspace>\t<attach pid>`. Non-Claude local tab notes remain
`<session>\t<pane>\t<agent>\t<agent session>`. Remote tab notes remain the herdr arguments,
starting with `--remote`.

New Claude tab notes are version 1 JSON: `session`, `pane`, `terminal_id`, `agent`,
conversation `id`, and `claude_config`. Launch records use the same version and selector,
keyed by session and `original_terminal_id`; an attach never replaces that binding.
New JSON files are mode 0600 in mode 0700 directories, and are published atomically.
They contain profile selectors, never OAuth tokens, API keys, or the full environment.
If saving fails, the pane stays running and attachable, with a warning that automatic
recovery is unavailable. The old tab record is invalidated so it cannot resume a different
conversation. If even invalidation fails, the launcher keeps the pane alive and asks you to
repair the record directory before attaching this tab.

### Parallel Claude profiles

Start each account with its own `CLAUDE_CONFIG_DIR`, directly or through `cswap run`.
Shared history, memory, skills and agents can keep their existing shared paths. The launcher
records the exact explicit directory, or that the variable was unset. Claude continues to
manage authentication within that profile. Attaching from a different account's shell does
not change the saved profile. The selector identifies a directory, not an immutable email:
replacing credentials inside that profile changes the account Claude will use.

### After a restart

herdr's own resume is the only thing that starts a Claude conversation: each Claude pane carries
the saved command `herdr-agent resume claude <id>` (see `agent_resume` in herdr's `session.json`),
and herdr types it into the restored pane. The verb reads `claude-accounts/<id>.json` and starts
Claude on exactly that profile (`CLAUDE_CONFIG_DIR` set to the saved folder, or removed for an
unset one), with cmux's hook settings. In a pane it also claims the start for this launcher's `claude`
link, in the `CMUX_AGENT_LAUNCH_*` variables cmux's own wrapper sets. cmux saves the claimed program
and replays it after its next restart; with no claim it saves Claude's own, and its replay starts a
second copy in the tab. When Claude's hooks attach, the verb also exports `CMUX_BUNDLED_CLI_PATH` as the
cmux they use, so a bare `cmux` in the pane reaches that app as it does in a fresh tab. It names the real
CLI, never the hook shim (see *The one untried lever*); with no hooks it exports nothing.

A server herdr-agent starts carries, in `CMUX_BUNDLED_CLI_PATH`, the CLI of the cmux whose terminal started it, so a bare
`cmux` in any of its panes reaches that cmux. It is never the hook shim, absent when the server starts outside cmux, and
fixed until the server restarts.

A tab only reattaches: `herdr-agent attach --restore`, and cmux's replay of `claude --resume <id>`,
find the conversation by its id (or, for a shell the verb left behind, by the record's last pane, on an
exact session, pane and terminal id) and never start Claude. A herdr server can answer before it has put its
panes back, so both keep looking for up to 30 s (`HERDR_AGENT_REPLAY_WAIT`), and say they're waiting,
before they refuse. A `claude --resume <id>` you type waits the same way while herdr's own resume is due to bring
the conversation back (its server started within the last minute and its saved session holds it),
then shows it instead of starting a second copy. When several tab notes name one
conversation, the tab that attached last wins.

The record is written by the `SessionStart` hook (`hook-session`, run through the one guarded entry
`install-rbf.sh` adds to `~/.claude/settings.json`), from the Claude process's own environment:
a launch typed in a cmux tab replaces it, a conversation with no record gets one from its first
start, and a restore, an attach, herdr's own resume or cmux's replay never write it. The same hook
reports the resume command to herdr, and keeps the tab note's conversation id current, so a restart
still finds a conversation after `/clear`. A `claude -p`, or a Claude started inside another one,
changes nothing. Records hold profile folders, never tokens or keys.

Automatic recovery stops, leaving a shell and one line, when there is no record, the record says the
profile is unknown, the saved profile directory is inaccessible, or an authentication override is set.
An explicitly empty or relative directory, or an original launch using `ANTHROPIC_API_KEY`,
`ANTHROPIC_AUTH_TOKEN` or `CLAUDE_CODE_OAUTH_TOKEN`, records an unknown profile. The line carries the
command that resumes it on the account you choose: `herdr-agent resume claude <id> --profile <default
or label or folder>`, which also records your choice. `herdr-agent accounts` asks once for each running
conversation that has no record.

For example, if your shell already defines `claude1` and `claude2` for the two cswap
profiles, resume deliberately from the project folder with `claude1 --resume <id>` or
`claude2 --resume <id>` in a cmux tab, choosing the intended account. The launcher does not add these aliases.

Older tab notes still attach a living Claude pane. Rolling back to an older launcher preserves remote
and other-agent notes and leaves the hook entry doing nothing; Claude panes that already carry
`herdr-agent resume …` come back as shells until resumed by hand.

Run the launcher regression fixtures without model requests:

```bash
RBF_TEST_ROOT=<scratch> bash rbf/scripts/herdr-agent-restore.test.sh profile-pair
```

`rbf/scripts/herdr-agent-restart.test.sh <case>` proves a restart against a real herdr server stopped
and started in a throwaway home (`RBF_TEST_ROOT`, and `RBF_TEST_HERDR` set to a release build of herdr),
with stand-ins for Claude and cmux.

The existing `herdr-agent check` TSV assertion exercises Pi's tab note; that format
remains unchanged. Claude JSON recovery is covered by the separate harness above.

The script lists its other cases at the top. `live-auth-status` additionally needs the real
Claude executable, two already logged-in profile paths, and their expected emails in the
`REAL_CLAUDE_BIN` and `HERDR_TEST_PROFILE_A/B` / `HERDR_TEST_EXPECTED_EMAIL_A/B` environment
variables. It compares native `claude auth status --json` before and after restoration;
it sends no prompt and does not prove that a conversation was resumed by Claude.
Set `HERDR_TEST_CLAUDE_WRAPPER` to the installed cmux Claude wrapper to include it in the
execution path, with its hooks disabled so the fixture sends no cmux requests. The native
case retains the real home and OS user variables for macOS authentication; Herdr and XDG
state remain isolated.

## Remote herdr tabs

`herdr --remote <host>` in a cmux tab comes back after a cmux restart, like a local one:

- the `herdr` function in `.zshrc` sends `herdr --remote …` to `herdr-agent attach --remote …`,
  but only in a cmux tab and only when `--remote` is the first argument. Every other herdr call
  runs as is
- the launcher notes the arguments against the tab, then runs herdr under the name
  `herdr-agent-attach` with `--remote` first
- cmux's `herdr-agent-attach-remote` restart entry matches that name plus `--remote`, and after
  a restart runs `herdr-agent attach --restore`, which reruns the noted arguments
- the local entry matches the same name with `--session` first, so no process matches both.
  cmux accepts two entries with one process name when something else tells them apart

Switched off (`herdr-agent off`), inside herdr, or outside a cmux tab, it's plain herdr and
nothing is noted.

What it can't do:

- **bring status back.** Agents on the remote machine send their hooks to that machine's
  cmux, if any, never this one
- **reach a host that's gone.** If the host is unreachable after a restart, ssh's error shows
  once and the tab drops to its shell. cmux runs a restart command only once, so nothing retries

Every attach rewrites the pane note, so it tracks the tab live.

## Why the shim exists

An agent's environment is fixed when it starts. Its hooks keep naming the tab it started in and
the attach process that was alive then. Move the pane to another tab and those hooks aim at a
closed tab and a dead process.

`hook-cmux` stands in for cmux in the agent's hooks. It reads the pane note, rewrites
`CMUX_SURFACE_ID`, `CMUX_WORKSPACE_ID` and the agent's pid variable, then `exec`s the real cmux.
Anything missing or stale, it runs cmux unchanged — a hook never fails because of us.

**cmux treats what we export as a claim, not an answer.** It verifies the surface against
`surface.list` for the workspace, and falls through to the pid's terminal — which it calls ground
truth — when that fails. So the pid export is what actually saves a moved pane: the surface claim
often fails, because the note's workspace goes stale the moment a tab is moved between workspaces.

Hooks arrive in three shapes, and all three have to be recognised:

    cmux [--socket …] hooks <agent> <event>
    cmux [--socket …] hooks enqueue <agent> <event>
    cmux [--socket …] hooks feed --source <agent>

As of cmux on 2026-11-19, `CLI/CMUXCLI+ClaudeHookSettings.swift` installs 16 hooks for claude:
2 of the first, 12 of the second and 2 of the third. Matching only the first leaves 14 of them
unrouted, carrying the dead pid. Count them there again after a cmux update, and change `route()`
in `hook-cmux` with this list.

## What can be routed, and what can't

Only claude. The rest were each traced to cmux's own source and the installed wrappers — none of
this is inferred from behaviour.

| Agent | Routed | Why |
| --- | --- | --- |
| claude | yes | its hooks call `"${CMUX_CLAUDE_HOOK_CMUX_BIN:-cmux}"`, which we set |
| codex | no | `cmux-codex-wrapper` overwrites `CMUX_CODEX_HOOK_CMUX_BIN` at launch, and the hook it injects resolves cmux from `CMUX_BUNDLED_CLI_PATH` or `$PATH` and never reads that variable |
| pi | no | its hooks carry `--surface`/`--workspace` built from pi's own environment, and an explicit flag beats anything we export; it also spawns hooks through an allowlist that drops every `HERDR_*` |
| agy | no | its hook in `~/.gemini/config/hooks.json` hardcodes cmux's absolute path, and cmux regenerates that file |

So codex, pi and agy keep their status on the tab they started in. That is a limitation, not a bug
to go fix — each was tried and each has a named reason.

**The one untried lever** is `CMUX_BUNDLED_CLI_PATH`: codex's injected hook reads it, so pointing
it at the shim would route codex. Don't, without reading this first.

The shim refuses to exec itself, so the lever no longer produces an endless exec loop — it falls
through to whatever `cmux` is on `$PATH`. The rest of the blast radius stands. That variable also
feeds `cmux-codex-wrapper`'s `CMUX_INJECT_CLI`, which it runs to emit codex's hook arguments, and
the wrapper treats an empty result as "leave codex alone":

> If the emit fails or yields nothing, we fall back to the original argv so installing the
> wrapper can never break codex.

So a shim that comes back empty there doesn't error — it silently strips codex's cmux hooks
entirely. For a cosmetic gain on an agent that already runs and survives, it isn't worth it.

`CMUX_PI_PID` is read nowhere in cmux. If you find yourself adding it back for symmetry, don't.

## One tab per agent, and seeing it in two places

`herdr-agent attach` runs `herdr terminal attach`, a direct client, and herdr allows one per
pane (`headless.rs:1830` in herdr-rbf). A second one fails unless it passes `--takeover`, which
disconnects the first. So the launcher's re-attaches take over: the choice herdr offers is
take over or fail, never share.

My guess at why herdr allows only one: a direct client sizes the pane to its own terminal and
locks it there. A pane is one pseudo-terminal with one size.

herdr's full view (`herdr session attach <session>`) is the other kind of client. Any number
can run, and none of them can disconnect the tab's direct client. So it's the way to see an
agent in a second place, like another tab or a phone. It shows the agent, but its
notifications keep following the tab `herdr-agent attach` wrote the pane note for.

## Not built yet

- **`herdr-agent view [session pane]`**: open herdr's full view already on an agent's pane,
  so a second place to see it is one command instead of `herdr session attach` and then
  finding the pane. It's an idea for later (2026-09-18): build it once opening a second view
  becomes a habit. Two questions to settle first: can the full view open on a given pane,
  and should a second view get notifications too? Today only the tab with the pane note
  does.

## Verifying it

`herdr-agent check` covers the shim in isolation and the launcher wiring, and mutation-testing
each case is the habit worth keeping — a green test here proved nothing twice before.

What the check can't reach is delivery: whether cmux accepts what the shim hands it. That needs a
person:

1. Start a throwaway agent in a cmux tab (`claude --model haiku`), name the tab, prompt it, and
   confirm the notification lands — the control
2. Detach with Ctrl+B q, close the tab
3. Open a new tab, `herdr-agent attach`, pick that pane. It must be this command; attaching
   through `herdr` directly skips the note
4. Confirm the pane note now names the new tab, while the agent's own environment still names the
   closed one — that divergence is the thing under test
5. Prompt it again and switch away. The notification should land on the new tab

An agent started before the shim existed keeps its old routing until it's restarted.
