---
title: herdr-rbf RBF
---

This directory holds this flavour's docs, scripts, and version metadata. The upstream project's own README stays at the repo root.

# 🔵⋯ Use
<who this is for, and what you're not taking on — issues, contributions, support>

# 🔵⋯ Context
<what this is a flavour of, why it exists, where the idea started>

# 🔵⋯ Features
## 🟠⋯ Separate keys for a compact sidebar and a hidden sidebar
- `prefix+shift+b` hides the sidebar completely. Press it again and you get back the shape you had, compact strip or full sidebar
- `keys.toggle_sidebar_compact` switches straight to the 4-column status strip, even when `ui.sidebar_collapsed_mode = "hidden"`. It's unset by default — add it under `[keys]` in `~/.config/herdr/config.toml`, e.g. `toggle_sidebar_compact = "prefix+shift+c"`
- Rebind the hide key with `keys.toggle_sidebar_hidden`
- `prefix+b` works as it always has
- The shape and what hide returns to survive a relaunch or reattach
- A hidden sidebar has no click target, so the key is the only way back. `prefix+?` lists both keys under `toggle sidebar`

## 🟠⋯ Hide the tab bar
- `prefix+t` hides the tab bar and gives its row to your panes. Press it again to bring it back
- Hidden stays hidden at any tab count, even where `ui.hide_tab_bar_when_single_tab` would show it, with the tab bar at the top or the bottom
- It stays hidden across a relaunch or reattach
- Hide the sidebar too (`prefix+shift+b`) and your pane fills the whole terminal
- `prefix+n`, `prefix+p`, and `prefix+1..9` still switch tabs while it's hidden
- Rebind it with `keys.toggle_tab_bar` under `[keys]`, e.g. `toggle_tab_bar = "prefix+y"`. `prefix+?` lists it under the sidebar keys

## 🟠⋯ Copy Codex replies without their display wrapping
- Drag across a Codex reply in herdr's full view and copy it to get the text Codex actually wrote: display-only wrap breaks and the reply gutter are removed, while Codex's own line breaks remain
- This applies only to reply prose and code. Prompts, command output, diffs, tool rows, Claude Code, and other agents copy exactly as drawn
- Run `herdr pane get <pane>` on the machine running the server and check that it shows `agent_session` with `"agent": "codex"`. If it doesn't, run `herdr integration install codex` on that machine and start the Codex pane again
- Herdr uses Codex's saved session reply as the authority. When it wanted that text and could not get it — no session hook, no session ID, an unreadable session file, or the lookup ran past its budget — it copies the rows as drawn and says `copied as shown · agent text unavailable`. It says the same when the rows match two saved replies differently, because joining would mean guessing
- Rows that match no saved reply are an ordinary copy, not a failure: command output, diffs and tool rows in a Codex pane copy as drawn and say `copied to clipboard`
- A successful reconstruction says how many wrapped lines it rejoined. Ordinary copies still say `copied to clipboard`
- To always copy the drawn rows, set `join_agent_wraps = false` under `[ui.copy]` in `~/.config/herdr/config.toml`, then run `herdr server reload-config` on that machine. For a remote pane, edit and reload the remote server's config

## 🟠⋯ Session names on Herdr tabs
- Herdr tabs show their saved label followed by the current agent session title, such as `codex · my session`. Renaming the conversation in the agent updates that title
- Manual tab labels stay visible. This changes the displayed text without renaming the saved tab
- A tab with one agent uses that agent’s title. A tab with multiple agents uses the focused agent’s title; an unfocused ambiguous tab keeps its saved label
- A missing, blank or duplicate title adds no extra text. Existing cmux title forwarding keeps working

## 🟠⋯ Agent names on attached tabs
- A window running `herdr terminal attach` shows its pane's title, status symbol included (`✳ my session`). cmux names the tab from it, so a tab showing a herdr-held agent reads the same as the agent running directly in cmux
- The name follows every change: renames, and the symbol while the agent works
- A pane with no title sends nothing, and the tab keeps the name its shell gave it. When a program clears its title, the tab keeps the last one
- Detaching doesn't bring back the tab's old name. Your shell's prompt renames it
- Turn it off with `window_title = ""` under `[ui]` in `~/.config/herdr/config.toml`. That also stops herdr setting the full view's window title
- Pane titles now survive an install (a live handoff), so `herdr pane list` keeps every name, and a tab that attaches again is named at once

## 🟠⋯ Select and copy in attached agent tabs
- Ordinary mouse drag in an attached agent tab (`herdr terminal attach`, cmux tabs launched via `herdr-agent`) visibly highlights and copies text, while the mouse wheel continues scrolling Herdr's retained scrollback buffer
- Supported servers provide a one-pane semantic attach surface; older servers fall back to ANSI attachment with Shift-drag copy
- When `ui.copy_on_select` is false, Ctrl+C (or Cmd+C if forwarded) copies the retained selection
- If the selected cells change, or you resize the tab itself, the selection clears with a notice: `selection changed · drag again`. When only the pane behind it changes size, because a phone took it over or gave it back, the selection stays as long as its cells look the same

## 🟠⋯ Read an agent on my phone while it's open in cmux
- On a phone, an agent pane that's also open in cmux shows its full bottom prompt, with lines wrapped to the phone's width once you tap, type or switch to its tab. Until then you see the bottom rows as cmux laid them out, cut at the phone's right edge. cmux gets its size back when you use it again, or when the phone switches tabs or disconnects

## 🟠⋯ Wrapped web links
- HTTP and HTTPS addresses that wrap across terminal rows remain one complete clickable link in the full view and attached agent tabs
- Use the host terminal’s link gesture: in cmux, hold Command while hovering or clicking any wrapped row. The underline covers the link and the browser receives its complete address
- Display wrapping is supported; a hard newline ends a plain-text address. Explicit hyperlinks keep their original target

## 🟠⋯ Whole-line selection on triple-click
- Triple unmodified left click in an ordinary pane or attached agent tab synchronously selects the entire clicked visual row (columns 0 through pane width minus one)
- Holding the third click and dragging vertically extends inclusive whole visual rows in either direction; horizontal movement never narrows row endpoints
- Double-click word/token selection and whitespace cancellation stay unchanged
- Automatic copy follows `ui.copy_on_select`: when true, copies on release with a brief stationary highlight flash; when false, selection is retained for `Ctrl+C` (or `Cmd+C` when forwarded by the host)
- Retains existing live-buffer selection in ordinary panes across output; ordinary pane resize clears selection silently, while attached agent tabs show the `selection changed · drag again` notice when selected cells change or the tab itself resizes. A pane that changes size behind the tab, because a phone took it over or gave it back, clears the selection only when the selected cells change

## 🟠⋯ Agents that outlive the terminal (herdr-agent)
- In a project folder, bare `herdr` opens this folder's herdr session, in a shell here: the session that holds the project's agents, in a tab called `shell`. Type it there again and you get the same shell back. `command herdr` is plain herdr for one call. `herdr-agent off` switches bare `herdr` back to plain herdr. `herdr --session default` still opens the old session
- Type `claude`, `codex`, `pi` or `agy` in a cmux tab and the agent runs inside this checkout's herdr session, shown in that tab. Closing the tab, or quitting or restarting cmux, doesn't stop it
- A running session is never removed. Once a session has stopped, after a reboot for example, herdr removes it 3 days after it was last in use — see "Sessions I've stopped using are removed" below
- `herdr-agent ps` and the `herdr-agent attach` picker show tab name, status, age, agent, session, workspace name, tab number, working directory and session ID, lined up under a header. SESSION is herdr's named group of agents; SESSION ID is the agent's own conversation. Select a row to open that agent in this tab. The picker never scrolls a row sideways: a row wider than the tab is cut at its right edge. Typing matches the tab name and the session, exactly (`42` or `hrdr-42`, not `hrdr42`). Text of 4 or more characters, all 0–9, a–f or dashes, also matches the session ID, from any part of it, so you can paste an ID to find its agent. The picker needs an fzf with `change-nth` (tested on 0.73.1). `ps` cuts each line at the terminal's width and prints whole lines when piped: `herdr-agent ps | less -S` shows every row whole
- `AGE` is the local agent process's uptime, such as `12m`, `1h33m` or `2d4h`; `-` means its process could not be identified or timed. It is captured when listing opens and resets when the process restarts, even when it resumes an older conversation
- Pane IDs are hidden in the table. For explicit `herdr-agent attach <session> <pane>`, find IDs with `herdr --session <session> pane list`. For another view in a second tab or on a phone over SSH, use `herdr session attach <session>`
- Resuming a session that's already running attaches to it instead of starting a second copy
- After a cmux restart, a tab that showed an agent, or ran `herdr --remote <host>`, shows it again. claude's status and notifications follow the tab showing it
- Claude, Codex, agy and Pi tell herdr their own status, so `ps`, the picker and alerts show what the agent says it's doing, not a guess from its screen. An agent started before you installed v0.18.0 keeps the old guess until you restart it. herdr holds a "needs attention" that comes right at an agent's launch for about 2 seconds, because agy reports one for a moment each time it starts
- A tab showing one agent prints only that agent's herdr notifications, "finished" and "needs attention", even if you never clicked into it. A tab running bare `herdr` prints every agent's. An agent with no tab prints in no agent tab; `herdr-agent ps` lists which agents have one. After installing a new build, reattach every agent tab: the install closes them
- After a restart, herdr's own resume is the only thing that starts a Claude conversation, and it starts each one once, through `herdr-agent resume claude <id>`, on the account you last started that conversation on. The tab that showed it, in cmux, only reattaches: `herdr-agent attach --restore` finds the conversation by its id and never starts Claude. A conversation no tab showed comes back in herdr too, in no tab. When its cmux hooks attach, a bare `cmux` in the restored pane reaches the same cmux they use, cmux RBF, as in a fresh tab
- Every pane of a server `herdr-agent` starts reaches the cmux whose tab started that server: the server carries that cmux's CLI in `CMUX_BUNDLED_CLI_PATH`, so a bare `cmux` in a shell, pi, agy or a restored codex reaches cmux RBF. It's fixed until the server restarts, never the hook shim, and absent when the server starts outside cmux
- Each conversation's account is a record in `~/.local/state/herdr-agent/claude-accounts/<conversation id>.json`, read from the Claude process's own environment when it starts, and never guessed. The `claude` you type in a cmux tab replaces the record, so `CLAUDE_CONFIG_DIR=<profile folder> claude --resume <id>` moves a conversation to that account; a restore, an attach, herdr's own resume and cmux's replay never do. Inside a herdr pane use `herdr-agent resume claude <id> --profile <default or label or folder>` instead. `jq` on a record, or on `~/.config/herdr/sessions/<session>/session.json` (`agent_resume`), says what the next restart will do
- A resumed conversation in a pane a tab showed last gets that tab's id (`CMUX_SURFACE_ID`, from the pane's note), because cmux's lifecycle hooks do nothing without it; one no tab ever showed notifies nobody. A conversation with no usable record comes back as a shell reading `didn't restart: no saved account`, with the command that resumes it on the account you choose; that command also records the choice. Records are `0600`, hold only a profile folder, and are kept across installs and rollbacks
- A refusal prints one line naming the conversation by its title and 8-character id: its saved profile is unavailable, an authentication override is set, or its record is invalid (all unchanged from before, now printed by the pane). A tab whose note names a conversation no pane holds says it isn't running, one held by two panes says so, and a conversation another tab shows is left to that tab. An older tab note with no conversation id and no live terminal says so once; `herdr-agent attach` fixes it
- The install adds one guarded `SessionStart` entry to `~/.claude/settings.json` (backed up beside it first, only if missing) that runs the hook recording all of this, and asks you, in a terminal, to confirm which account each running Claude conversation comes back on. With no terminal, or under `--dry-run`, it asks nothing and prints `herdr-agent accounts` to run once. The saved profile selects a profile folder; replacing credentials inside it changes the account Claude uses
- `install-rbf.sh --herdr-agent --rollback` leaves the entry in place (it does nothing without the hook script); panes that already carry `herdr-agent resume …` then come back as shells reading `unknown command: resume`, so run `claude --resume <id>` in each
- It installs with the fork (below) into `~/.local`, so it runs from the copy and not the checkout. It needs two blocks in `~/.zshenv` and one in `~/.zshrc`, given in `rbf/src/herdr-agent/share/herdr-agent/README.md`
- `herdr-agent status` says what's wired and what isn't; `herdr-agent off` and `on` are the switch
- When an agent quits, the tab it was shown in keeps the agent's last 10 lines of output, as plain text, with herdr's line under them naming the agent and, when herdr knows it, its exit status. That holds for a normal quit too, so a resume command the agent prints stays on screen. An agent that dies at startup shows its real error the same way
- **Default session routing and reused servers**: By default, `herdr-agent` routes agent launches to the session for the current folder/repo root, reusing any server already running for that session. An install, live handoff, or launcher update does not alter the process context of an already running server. A server that outlives a macOS logout/login loses its macOS service context unless it was started by this launcher with the paired binary. If an existing server suffers from degraded or broken macOS service context (for example, failing default Keychain search list access or agent TLS/bootstrap errors), newly launched agents continue to inherit that existing server's context until the server is stopped and restarted.
- **Temporary routing to a healthy session**: While an existing session is in use or draining, you can route new agent launches to a separate, verified healthy named session using the environment override:
  ```bash
  HERDR_AGENT_SESSION=<healthy-session-name> <agent>
  ```
  Or export `HERDR_AGENT_SESSION=<healthy-session-name>` in the shell. This starts or attaches to that named session without modifying other running sessions.
- **Drain-first session migration**: To migrate an affected named session to a fresh server with verified persistent user service context:
  1. **Drain and save work first**: Finish active tasks and save editor files in all open panes.
  2. **Stop the server**: Run `herdr --session <session-name> server stop`. Stopping the server ends all active pane processes in that session.
  3. **Restart the session**: Launch an agent into that session from a healthy outer shell (for example, `HERDR_AGENT_SESSION=<session-name> <agent>`). The updated launcher verifies binary capability and starts a fresh server with the strict user context request. Stopping the server ends its pane processes; restart restores the workspace and tab layout with fresh shell processes.
  4. Never delete the session with `herdr session delete` during migration, or saved layout will be lost.
- **Paired install requirement**: Strict macOS context adoption requires both the capability-bearing Herdr binary (`herdr --capability macos-strict-user-context`) and the matching `herdr-agent` launcher. Run `rbf/scripts/install-rbf.sh` to install both together. Do not use `rbf/scripts/install-rbf.sh --herdr-agent` alone when updating for this fix: an older Herdr binary will fail the capability check, and the launcher will refuse to start new servers until `install-rbf.sh` installs the matching binary.

## 🟠⋯ Sessions I've stopped using are removed
- A stopped session other than `default` is removed 3 days after it was last in use. Nothing to run: any running herdr server does it, within a minute or two of the session passing the limit
- In use means a terminal window is showing the session, or an agent in it is `working` or `blocked`. Agent work counts: the 3 days start over each time an agent is `working` or `blocked`, so a session is still there 3 days after its agent finished
- Any other program left running in a session, a dev server or a build watcher, doesn't count as use
- Starting a session counts as using it. Stopping one doesn't, and neither does an install: a session keeps the time it was last in use across both
- A running session is never removed, and neither is `default`
- `herdr session list` deletes nothing. With no herdr server running, nothing is removed either: a stopped session past the limit stays in the list until a server has been up for two minutes
- A removed session can't be restored. herdr deletes its saved layout and what it resumes each agent from, and `herdr session attach <name>` then starts an empty session with that name. Each agent's own history still has its conversation, such as `claude --resume` in the project folder
- After a reboot, attach to a session within 3 days to keep it
- herdr keeps no record of a removal. The server that did it writes one line to its own log, and that is all
- Turn removal off with `remove_inactive_after_hours = 0` under `[session]` in `~/.config/herdr/config.toml`:
  ```toml
  [session]
  remove_inactive_after_hours = 0
  ```
- The same key changes the limit. It's in hours, the default is `72`, and decimals work: `1.5` is 90 minutes
- `inf` keeps every session too, and so does any value under `1`: the installed build treats a limit shorter than an hour as off
- A change needs no restart. Every running server reads the file again each minute: `0` takes effect within a minute, a new limit within two
- A value herdr can't read, or a config file that doesn't parse, turns removal off until it's fixed. A misspelled key is ignored and the default applies; `herdr config check` reports it
- A server started with `HERDR_CONFIG_PATH` reads the limit from that file
- After a rollback to a herdr older than 0.11.0, nothing is removed while it runs. At the next install a running session starts a fresh 3 days, and a stopped one the older herdr ran is aged by its newest file

# 🔵⋯ Install
## 🟠⋯ Install your fork build as your daily `herdr`
- From the herdr-rbf checkout, run `rbf/scripts/install-rbf.sh --dry-run`, read the plan, then run `rbf/scripts/install-rbf.sh`
- It builds whatever revision is checked out (`cargo build --release --locked`) and puts it at `~/.local/bin/herdr`. The binary it replaces is kept as `~/.local/bin/herdr.previous`
- Every running session is handed to the new build, and pane processes keep running, agents included. The session you typed the install into goes last
- Every attached `herdr` window closes during its session's handoff. Reattach with `herdr` for `default`, or `herdr session attach <name>`. The install prints each command, and panes redraw when a window reattaches
- `rbf/scripts/install-rbf.sh --rollback` swaps `herdr.previous` back in and hands off the same way. Run it again to undo the rollback. It never touches herdr-agent
- The same run installs herdr-agent from `rbf/src/herdr-agent`, after `herdr` and before any handoff: the launcher at `~/.local/bin/herdr-agent`, the rest behind the link `~/.local/share/herdr-agent`. The copy it replaces is kept as `herdr-agent.previous`
- `rbf/scripts/install-rbf.sh --herdr-agent` installs herdr-agent alone, with no build and no handoff. `--herdr-agent --rollback` puts the previous herdr-agent back and leaves `herdr` and every session alone; run it again to return to the newer copy (note: on macOS, fresh server starts require a paired capability-bearing `herdr` binary from a full `install-rbf.sh` run; the launcher will refuse to start servers if paired with an older binary)
- Exit codes: `0` installed, and every step after it finished; `1` nothing installed (with `--herdr-agent`, herdr-agent unchanged); `2` usage error; `3` installed, but a later step didn't finish: a session handoff, herdr-agent after `herdr`, cmux's restart entries, or keeping herdr-agent's rollback target
- Each run logs to `~/Library/Logs/herdr-rbf-install.log`
- Needs the Rust toolchain from `rust-toolchain.toml`, Zig 0.16.0, `python3`, and `~/.local/bin` on `PATH` ahead of any other `herdr`. herdr-agent's restart entries need `jq`

## 🟠⋯ `herdr update` is refused on fork builds
- `herdr update` and `herdr update --handoff` exit with `self-update is disabled for herdr-rbf builds` rather than swap your fork back to upstream's release
- The update notice still tells you when upstream ships a release, and names the install script, so you know to sync

# 🔵⋯ Sync with upstream
## 🟠⋯ Bring upstream Herdr into the fork
- `rbf/scripts/upstream-sync.sh` moves the fork forward from Herdr's upstream `master` one checked step at a time: `check` → `stage <receipt>` → `inspect <receipt>` → `integrate <receipt>` → resolve by hand → `finish <receipt>`. Nothing is pushed, installed, or released — the workflow stops at a verified local `master`
- Once per clone, make local `master` track `master@origin` so it names the fork and not upstream (`check` refuses and prints these same four lines until they've run):
  ```
  jj bookmark untrack master@upstream
  jj bookmark set master -r master@origin --allow-backwards
  jj bookmark track master@origin
  jj config set --repo 'revset-aliases."immutable_heads()"' 'builtin_immutable_heads() | remote_bookmarks(remote=exact:"origin")'
  ```
- Fold any work above the fork tip under `master` before running `check`: commit it as its own change, then `jj bookmark set master -r <that change>`. A commit between `check` and `stage` also advances the operation log, which `stage` refuses
- Make an isolated task worktree for resolving conflicts in, e.g. `jj workspace add <path> -r master` (its `@` is an empty child of `master`, which moves along with the stack), and run `stage` → `inspect` → `integrate` from that same worktree
- `check` fetches `upstream`, reports the divergence (source and upstream tips, merge base, fork stack size, bookmarks that will move), and writes a receipt at `${XDG_STATE_HOME:-$HOME/.local/state}/herdr-rbf-upstream-sync/<run-id>.receipt` (override the directory with `UPSTREAM_SYNC_STATE_DIR`, the branch with `UPSTREAM_BRANCH`, default `master`). `<receipt>` in every later command is that path or just the run ID it prints (e.g. `20260922-1412`). It refuses while the source range already holds conflicts, or while no upstream remote or branch is configured
- `stage <receipt>` rebases the fork stack as a detached jj operation — your live checkout, its bookmarks, and the active operation don't move. It refuses if any non-empty revision outside the fork stack would be rewritten, naming it, and creates nothing when it refuses
- `inspect <receipt>` reads that detached operation without changing anything: the rebased stack, a conflict ledger (each change's own conflict regions, by path — a region a change inherits from a lower change isn't counted again), and a carried/empty/missing preview of every fork change
- `integrate <receipt>` applies exactly that operation, refusing if the repository moved since `stage`. jj carries `master` and every other local bookmark on the stack to the rebased tip, so between `integrate` and `finish`, `master` names an unverified tree — don't install or release from it. Other workspaces go stale; `jj workspace update-stale` there catches them up. If conflicts remain, `integrate` prints the bottom-up resolve recipe, flagging any fork-owned, deleted/renamed, or otherwise unusual conflict next to its path — a plain upstream-file edit isn't auto-resolved either, just unflagged
- Resolve each conflicted change bottom-up, lowest first: `jj new <change>` → edit (upstream's code, with the fork's change on top) → `jj squash --from '<change>..@' --into <change>`. Then `jj new master` so the checkout is `master` again
- `finish <receipt> --verify-cmd <cmd>` (or set `UPSTREAM_SYNC_VERIFY_CMD`) refuses remaining conflicts, a checkout that isn't `master` or its empty child, and a missing verify command. It walks the receipt's change map and refuses unless every fork change is carried or empty; a change no longer found needs `--dropped <change-id>` to record that the drop was deliberate — repeat the flag for more than one, and a rerun remembers past drops. Only then does it run `<cmd>`, streaming its output, and only if that exits zero does it record the receipt `verified-local-master` and print `✓ verified local master; master@origin unchanged at <id>`. It writes no bookmark: `master` already names the rebased tip, jj having carried it there at `integrate`. `--skip-verify` doesn't exist — `finish` has no bypass
- Recover before integrating by leaving the detached operation unintegrated and running `check` again — same for any refusal naming a stale operation. After integrating, fix and rerun `finish`; to abandon the whole sync, `jj op restore <pre-op>`, only after confirming `jj op log` shows no unrelated operation since
- `rbf/scripts/verify-fork.sh` is the fork's own full check, and today's `--verify-cmd`: `just ci`, `just docs-contract-test`, and this fork's own harnesses (`upstream-sync.test.sh`, every `install-rbf.test.sh` case but `real-agent`, which needs a logged-in `claude` first). It builds the release binary once, needs `RBF_TEST_ROOT` or `EXTERNAL_DRIVE` for the harnesses' scratch root, and turns `tag.gpgsign` off for the run. `just check` would stop at `windows-lint`, which this Mac can't run
- Run `stage` → `inspect` → `integrate` back to back, with no other session editing herdr-rbf meanwhile: any jj operation in between makes them refuse, and the way back is a fresh `check`
- After `finish`, the tree carries upstream's commits while `rbf/RBF_VERSION` is unchanged — it stays unreleased until a separate `deliver-feat`, which runs the human checks of each carried feature the sync reaches, on the new build: before it replaces the installed one, or, for a small sync, right after the install with `rbf/scripts/install-rbf.sh --rollback` ready
- **If it doesn't work:** `✗ 1 fork change is missing` → bring it back from `jj op log`, or rerun `finish` with `--dropped <change>` if it was dropped on purpose; `✗ no upstream remote` → `git remote add upstream git@github.com:herdrdev/herdr.git`; `✗ master tracks master@upstream` → run the one-time fix above; any `✗` naming an operation ID → run `check` again for a fresh receipt

# 🔵⋯ Versions
- This flavour's release version lives in `rbf/RBF_VERSION`, its history in `rbf/CHANGELOG.md`
- Upstream's own version file tracks upstream, not this flavour
