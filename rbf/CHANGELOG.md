---
title: herdr-rbf RBF Changelog
---

Flavour releases use the version in `rbf/RBF_VERSION`; upstream's release history stays in the root `CHANGELOG.md`.

# 🔵⋯ [Unreleased]

---

# 🔵⋯ v0.19.0 (2026-12-29)
## 🟠⋯ Added for End Users
- 2026-12-29 - feat (herdr-agent attach) | Paste an agent's session ID into the `herdr-agent attach` picker, or type 4 or more characters of it, to find that agent while it runs. If you press Enter before the list has loaded, it opens the agent once it's found, and it never opens one your text doesn't match. The picker and `herdr-agent ps` show the ID in a new last column, SESSION ID. The picker needs an fzf with `change-nth` (tested on 0.73.1) (#hrdr-54)

---

# 🔵⋯ v0.18.2 (2026-12-29)
*Note: `v0.18.1` was claimed by `#hrdr-51` (PR #26, merged on `master` at `b873aa37`) but never cut in `rbf/RBF_VERSION` or `rbf/CHANGELOG.md`; both `#hrdr-51` and `#hrdr-53` are included in this build.*

## 🟠⋯ Fixed for End Users
- 2026-12-29 - fix | On my phone (Rex, Moshi), I see the full bottom prompt and wrapped lines of an agent pane even while it's open in cmux, and I copy the lines I pick. cmux gets its size back when I return to it, switch tabs or disconnect (#hrdr-53)
- 2026-12-24 - fix | An agy session's name now shows on its herdr tab, and renaming the session updates it. Needs agy 1.6.1 or later. An agy that was already running before v0.18.0 shows its name after you restart it (#hrdr-51)

---

# 🔵⋯ v0.18.0 (2026-12-23)
## 🟠⋯ Added for End Users
- 2026-12-23 - feat | I can trust the status on each agent's tab, because Claude, Codex, agy and Pi now tell herdr themselves (upstream #6349). agy shows working while it writes, Pi shows it needs me when it asks something, and Claude shows working until its background job ends. An agent that was already running when you install keeps its old status until you restart it. Known gap, there before this release: a Claude tab showing the question form can still read idle (#hrdr-50)
- 2026-12-23 - feat | herdr-rbf now builds on upstream Herdr's master `fc0f99a5` (2026-12-05), with every fork feature carried. Upstream also reads the current Copilot CLI's status better. The install closes every attached tab, so reattach them afterwards with `herdr-agent attach` (#hrdr-50)

## 🟠⋯ Fixed for End Users
- 2026-12-23 - fix | Launching agy raises no false alert, even when it starts slowly: herdr waits out the "sign in required" agy reports for a moment at every launch. A real sign-in request, or anything else that needs you right at launch, shows about 2 seconds later than it otherwise would (#hrdr-50)
- 2026-12-23 - fix | After a restart, an agent that reports its own status comes back to the conversation it was in, and one you quit stays gone (#hrdr-50)

---

# 🔵⋯ v0.17.2 (2026-12-03)
## 🟠⋯ Fixed for End Users
- 2026-12-03 - fix | Every program in a herdr pane, not only the agents `herdr-agent` starts, reaches cmux RBF with every `cmux` command: a plain shell, pi, agy and a restored codex now get cmux RBF's own CLI, so the Agent Pane and cmux RBF's other commands work there. A herdr server carries the CLI of the cmux whose tab started it, until it restarts; servers already running get it at their next restart (#hrdr-49)

---

# 🔵⋯ v0.17.1 (2026-12-03)
## 🟠⋯ Fixed for End Users
- 2026-12-03 - fix | After a restart, the Claude agents herdr brings back reach cmux RBF with every `cmux` command, as the ones you start fresh do, so the Agent Pane and cmux RBF's other commands work in them. Before, they reached the cmux app in `/Applications/cmux.app`, which has no Agent Pane, and an agent asked for the Agent Pane drew two plain splits instead (#hrdr-48)

---

# 🔵⋯ v0.17.0 (2026-12-03)
## 🟠⋯ Added for End Users
- 2026-12-03 - feat | herdr-rbf now builds on upstream Herdr's master `e8d7d970` (2026-11-30), with every fork feature carried. Upstream's fixes since `ee5bfb50` reach the fork: an install's live handoff carries on through an interrupted read (#6107), an attached client that stops reading no longer has old screens queued up for it (#6097), and herdr's own chrome stays readable on light terminals (#6092). The install closes every attached tab, so reattach them afterwards with `herdr-agent attach` (#hrdr-47)

## 🟠⋯ Fixed for End Users
- 2026-12-03 - fix | An attached agent tab finishes attaching while the server is busy. Since upstream #6097 the server can skip a screen update it hadn't sent yet, and the tab could time out waiting for that exact update instead of taking the next one (#hrdr-16, #hrdr-47)

---

# 🔵⋯ v0.16.3 (2026-11-29)
## 🟠⋯ Fixed for End Users
- 2026-11-29 - fix | After a restart, each Claude conversation comes back once, on the account you last started it on, and still notifies its cmux tab. A reboot no longer brings a conversation back twice, once inside herdr and once outside it, or moves it to the default account. A conversation that never had its account saved comes back as a shell with the command that resumes it (#hrdr-34)
- 2026-11-29 - fix | After a reboot, each cmux tab that showed a Claude conversation shows it again by itself, including one where you just typed `claude`, so there's no more `herdr`, then `herdr-agent attach`, tab by tab. A tab waits up to 30 seconds for herdr to bring its conversation back, and when it can't show it, it says why in one line that fits a narrow tab (#hrdr-41)

## 🟠⋯ Changed for End Users
- 2026-11-29 - fix | The `--herdr-agent` install adds one guarded `SessionStart` entry to `~/.claude/settings.json`, backing the file up first, and run from a terminal it asks once which account each running Claude conversation is on. Without a terminal it prints `herdr-agent accounts` to run once. After `--rollback` the entry does nothing (#hrdr-34, #hrdr-41)

---

# 🔵⋯ v0.16.2 (2026-11-23)
## 🟠⋯ Fixed for End Users
- 2026-11-23 - fix | The `herdr-agent attach` picker and `herdr-agent ps` keep their columns lined up in a tab of any width. Tab name, status and age come first, and a row never slides sideways while you type. Typing a feature ID, or just its number, keeps only the tabs whose name holds it, and typing a session name keeps that session's tabs, so `42` no longer matches an agent's age or folder (#hrdr-42)

## 🟠⋯ Changed for End Users
- 2026-11-23 - fix (BREAKING) | `herdr-agent ps` prints its columns in the new order: tab name, status, age, agent, session, workspace, tab number, folder. On a terminal it cuts each line at the terminal's width. Piped, lines stay whole, so `herdr-agent ps | less -S` shows every row. In the picker, typing an agent name, a status or a folder no longer filters the list (#hrdr-42)

---

# 🔵⋯ v0.16.1 (2026-11-22)
## 🟠⋯ Fixed for End Users
- 2026-11-22 - fix | After a cmux restart, Claude running in a herdr tab still tells cmux which tab shows it now and which attach process is alive there, so cmux puts its status and notifications on that tab. cmux now sends most of Claude's hooks as `hooks enqueue claude <event>`, which herdr-agent's hook shim didn't read: those hooks kept the tab and process Claude started with, and a new session after `/clear` never reached cmux. Running Claudes pick up the fix as soon as herdr-agent is installed, with no restart (#hrdr-38)

---

# 🔵⋯ v0.16.0 (2026-11-09)
## 🟠⋯ Added for End Users
- 2026-11-09 - feat | herdr-rbf now builds on upstream Herdr's master `ee5bfb50` (2026-10-29, after 0.9.5), with every fork feature carried. Upstream's fixes since 0.9.1 reach the fork: typing echoes sooner (#5149), sessions are saved before a macOS restart (#5092) and written safely (#5152), big sessions use less CPU and memory (#5085, #4845, #4847, #4873, #4669–#4671), prefix bindings work when the terminal sends plain text (#5277), and the server keeps running when its terminal closes (#4965, #5236). The install closes every attached tab, so reattach them afterwards, and run `herdr integration install codex` once so Codex keeps reporting its session (#hrdr-33)

## 🟠⋯ Changed for End Users
- 2026-11-09 - feat (BREAKING) | from upstream: closing a workspace's last pane now asks first (#5173); set `ui.confirm_close = false` to turn it off. Closing the shell that started herdr no longer stops the server (#4965). On macOS, ⌘-hover and ⌘-click on a wrapped link still cover the whole link with mouse capture on, where upstream #5064 would drop it to the first row (#hrdr-33)

## 🟠⋯ Changed for Technical Users
- 2026-11-09 - feat (BREAKING) | from upstream: the socket's `pane.graphics.*` methods are gone and return `unknown_method`; images now go through native kitty rendering (#4561) (#hrdr-33)

---

# 🔵⋯ v0.15.2 (2026-10-31)
## 🟠⋯ Fixed for End Users
- 2026-10-31 - fix | A tab showing one agent now prints only that agent's notifications, and prints them even if you never clicked into the tab. Before, a tab could print "finished" or "needs attention" for any other agent in the same herdr session, and a tab you hadn't clicked stayed quiet about its own agent. Reattach every tab after installing, since the install closes them. An agent with no tab now notifies only tabs running bare `herdr`. Where cmux drops herdr notifications from a tab (cmux-rbf `cm-132`), that tab stays silent until that's fixed (#hrdr-30)

---

# 🔵⋯ v0.15.1 (2026-10-27)
## 🟠⋯ Fixed for End Users
- 2026-10-27 - fix | Restore each Claude conversation with its original account profile after its Herdr pane is gone. Unknown profiles or uncertain terminal identity stop with recovery guidance; older dead-pane records require deliberate account-specific resume (#hrdr-29)

---

# 🔵⋯ v0.15.0 (2026-10-20)
## 🟠⋯ Added for End Users
- 2026-10-20 - feat | Find a renamed agent conversation on its Herdr tab. The tab shows its saved label followed by the current session title, such as `codex · my session`, and keeps manual tab names intact (#hrdr-28)

---

# 🔵⋯ v0.14.0 (2026-10-16)
## 🟠⋯ Added for End Users
- 2026-10-16 - feat (user need) | Find a running agent by workspace name, tab number, directory and process age in `herdr-agent ps` and the attach picker. The title appears before the directory, and pane IDs are hidden from the table (#herdr-20)

## 🟠⋯ Added for Technical Users
- 2026-10-16 - feat (technical) | `AGE` shows local agent-process uptime when identifiable, with `-` for unavailable or ambiguous data. It is a snapshot when listing opens, not conversation age. Explicit attachment still accepts a session and pane ID; use `herdr --session <session> pane list` to find IDs (#herdr-20)

---

# 🔵⋯ v0.13.1 (2026-10-09)
## 🟠⋯ Fixed for End Users
- 2026-10-09 - fix (user need) | Web links that wrap across terminal rows in Herdr underline across every line and open the complete browser address when clicked, including in attached agent tabs (#hrdr-25)

---

# 🔵⋯ v0.13.0 (2026-10-09)
## 🟠⋯ Added for End Users
- 2026-10-09 - feat (user need) | Triple-click a terminal row to highlight the whole row, including its blank right margin. Hold the third click and drag to select more whole rows, in the full view or an attached agent tab. Double-click still selects a word, and double-clicking blank space still clears selection (#hrdr-22)

## 🟠⋯ Added for Technical Users
- 2026-10-09 - feat (technical) | Whole-row selection uses the existing `ui.copy_on_select` setting: release copies when enabled; when disabled, the highlight stays for `Ctrl+C`. Existing copy formatting trims trailing blanks and preserves the selected row boundaries (#hrdr-22)

---

# 🔵⋯ v0.12.0 (2026-10-09)
## 🟠⋯ 🚨 Breaking Changes for End Users
- 2026-10-09 - feat (BREAKING ux) | With the new shell block in `~/.zshrc`, bare `herdr` no longer opens the `default` session at my home folder. It opens the session for the folder I'm in. The old session is still there: `herdr --session default`. Without the new shell block, nothing changes (#hrdr-24)

## 🟠⋯ Added for End Users
- 2026-10-09 - feat (user need) | When I type `herdr` in a project folder, it opens there instead of in my home folder: this folder's session, in a tab labelled `shell` at this folder. Typing it again brings the same shell back. A subfolder gets its own shell, and a `shell` tab I started an agent in is passed over. A window already showing an agent stays where it is. If it can't open, it prints one reason and `nothing opened. For plain herdr: command herdr`, and never falls back to the old session without saying so (#hrdr-24)

## 🟠⋯ Added for Technical Users
- 2026-10-09 - feat (technical) | `herdr-agent open` does the work, and the `herdr` function in `~/.zshrc` sends bare `herdr` to it; the block to paste is in the `herdr-agent` README. Every other `herdr` call runs as before. `herdr-agent off`, a terminal that isn't interactive, and a shell already inside herdr all get plain herdr. `herdr-agent check` gains a section for it (#hrdr-24)

---

# 🔵⋯ v0.11.0 (2026-10-07)
## 🟠⋯ 🚨 Breaking Changes for End Users
- 2026-10-07 - feat (BREAKING ux) | herdr now removes a stopped session 3 days after it was last in use, and a removed session can't be restored. The first removal runs a few minutes after the install and takes every stopped session already past 3 days. To keep one, attach to it once before installing. `default` is never removed (#hrdr-19)

## 🟠⋯ Added for End Users
- 2026-10-07 - feat (user need) | My session list stops filling up with sessions I finished with weeks ago. A session counts as in use while a terminal window shows it or one of its agents is working or blocked. Running sessions are left alone (#hrdr-19)

## 🟠⋯ Added for Technical Users
- 2026-10-07 - feat (technical) | `[session] remove_inactive_after_hours` sets the limit in hours, default `72`, decimals allowed. `0` turns removal off, and so does a value herdr can't read. Each running server checks once a minute and picks up a changed value without a restart. Each session folder gains two empty files, `in-use` and `in-use-check`. `herdr session list` only reads (#hrdr-19)

---

# 🔵⋯ v0.10.0 (2026-10-05)
## 🟠⋯ 🚨 Breaking Changes for End Users
- 2026-10-05 - feat (BREAKING ux) | A failed agent's output prints in a new order: its lines first, with no indent, then a blank line, then herdr's line. They used to follow herdr's line, indented two spaces (#hrdr-23)

## 🟠⋯ Added for End Users
- 2026-10-05 - feat (user need) | When I quit an agent, the tab keeps what it printed on the way out, such as its resume command, with herdr's line under it. I can paste the resume command instead of hunting for the conversation. It holds for an agent that was already running when I installed. Sessions pick it up at install, no restart needed (#hrdr-23)

## 🟠⋯ Changed for Technical Users
- 2026-10-05 - feat (technical) | The error text of a refused `terminal.attach`, and the `reason` in the `terminal.closed` JSON line from `herdr terminal session observe` and `control`, carry the program's last lines after every exit, not only a failed one. Control characters are removed from those lines and from the name. The status line's wording is unchanged (#hrdr-23)

---

# 🔵⋯ v0.9.3 (2026-09-28)
## 🟠⋯ Fixed for End Users
- 2026-09-28 - fix (user need) | When an agent I start quits right away, the tab says which agent quit, its exit status, and its last lines of output, instead of "server shut down: terminal … exited". A normal quit prints one status line. Sessions pick it up at install, no restart needed (#hrdr-18)

---

# 🔵⋯ v0.9.2 (2026-09-27)
## 🟠⋯ Fixed for End Users
- 2026-09-27 - fix (user need) | Codex and agy keep starting in a herdr-agent session after I log out of macOS and back in. A session whose server started before this update keeps the old behavior until its work is saved and the server is stopped and restarted (#hrdr-17)

---

# 🔵⋯ v0.9.1 (2026-09-23)
## 🟠⋯ Fixed for End Users
- 2026-09-23 - fix (user need) | attached agent tabs (`herdr terminal attach`, `herdr-agent attach`) stay connected again; on v0.9.0 they dropped within a second of attaching to a busy agent with `lost connection to server` (#hrdr-16)

---

# 🔵⋯ v0.9.0 (2026-09-23)
## 🟠⋯ 🚨 Breaking Changes for End Users
- 2026-09-23 - refactor (user need) | ⌘K now clears through upstream Herdr's `clear_pane`, which ships unbound: add `clear_pane = "super+k"` under `[keys]` in `~/.config/herdr/config.toml` to get it back. The fork's own `keys.clear_screen` is gone (#hrdr-11)

## 🟠⋯ 🚨 Breaking Changes for Technical Users
- 2026-09-23 - refactor (technical) | the socket method `pane.clear_screen` is gone; use upstream's `pane.clear` (#hrdr-11)

## 🟠⋯ Improved for End Users
- 2026-09-23 - feat (user need) | herdr-rbf now builds on upstream Herdr 0.9.1 (`23479dd1`), with every fork feature carried except the fork's own ⌘K above (#hrdr-11)

## 🟠⋯ Added for Technical Users
- 2026-09-23 - feat (technical) | `rbf/scripts/upstream-sync.sh` replaces the old live-rebase upstream sync with a staged, resumable workflow (`check` → `stage` → `inspect` → `integrate` → resolve by hand → `finish`): the rebase happens as a detached jj operation you can inspect before anything moves, `master` follows it only at explicit `integrate`, every fork change is proven carried, empty, or deliberately dropped before `finish` records `verified-local-master`, and no phase ever pushes, installs, or releases. `rbf/scripts/verify-fork.sh` is the fork's own full check — `just ci`, `just docs-contract-test`, and this fork's harnesses — and the command to pass `finish` as `--verify-cmd` (#hrdr-11)

---

# 🔵⋯ v0.8.0 (2026-09-22)
## 🟠⋯ Added for End Users
- 2026-09-19 - feat (user need) | ordinary drag now highlights and copies in attached agent tabs while the wheel keeps scrolling Herdr's retained history (#hrdr-8.3)

## 🟠⋯ Added for Technical Users
- 2026-09-19 - feat (technical) | new advertised endpoint method `terminal.attach` gives compatible clients a full-size one-pane semantic surface; older servers keep the existing ANSI attachment (#hrdr-8.3)

---

# 🔵⋯ v0.7.0 (2026-09-19)
## 🟠⋯ 🚨 Breaking Changes for End Users
- 2026-09-19 - refactor (user need) | `herdr-agent install` is now `herdr-agent cmux-restart`, and it only adds cmux's restart entries; `rbf/scripts/install-rbf.sh` installs the command itself (#hrdr-9)

## 🟠⋯ Added for End Users
- 2026-09-19 - feat (user need) | herdr-agent now lives in the fork (`rbf/src/herdr-agent`) and installs with it into `~/.local`: type `claude`, `codex`, `pi` or `agy` in a cmux tab and the agent runs in this checkout's herdr session, so closing the tab or restarting cmux doesn't stop it (#hrdr-9)
- 2026-09-19 - feat (user need) | `rbf/scripts/install-rbf.sh --herdr-agent` installs herdr-agent alone, with no build and no session handoff. Each copy is checked before it goes live, and `--herdr-agent --rollback` puts the previous one back without touching `herdr` or any session (#hrdr-9)

## 🟠⋯ Added for Technical Users
- 2026-09-19 - feat (technical) | exit code `3` now also means herdr-agent's part didn't finish after `herdr` installed: herdr-agent itself, cmux's restart entries, or keeping its rollback target. `--herdr-agent` needs `python3`, as the plain install already did (#hrdr-9)

## 🟠⋯ Fixed for Builders
- 2026-09-19 - fix (technical) | the install test harness no longer names a home folder or drive: it takes its scratch root from `$EXTERNAL_DRIVE` (override with `RBF_TEST_ROOT`) (#hrdr-9)

---

# 🔵⋯ v0.6.0 (2026-09-18)
## 🟠⋯ Added for End Users
- 2026-09-17 - feat (user need) | copy Codex replies without display-only wrap breaks or reply gutters while preserving Codex's real line breaks, with an explicit copied-as-shown fallback whenever the saved reply cannot prove the reconstruction
- 2026-09-18 - feat (user need) | the copy toast now says what happened: `copied · rejoined N wrapped lines` when herdr changed the text, `copied as shown · agent text unavailable` when it wanted Codex's text and couldn't get it — no hook, no session id, an unreadable session file, a spent budget, or rows matching two saved replies differently — and `copied to clipboard` otherwise, including every drag over command output, a diff or a tool row in a Codex pane

## 🟠⋯ Added for Technical Users
- 2026-09-18 - feat (technical) | `join_agent_wraps` under `[ui.copy]` turns the joining off (default `true`); the server reads it on `herdr server reload-config`. The join runs server-side, so the machine hosting the pane is the one to configure
- 2026-09-18 - feat (technical) | new advertised method `pane.selection.read_joined`, alongside the unchanged `pane.selection.read`. A client that meets a server without it copies exactly as before

---

# 🔵⋯ v0.5.0 (2026-09-17)
## 🟠⋯ Added for End Users
- 2026-09-17 - feat (user need) | a cmux tab showing an agent through `herdr terminal attach` now shows the agent's own title, status symbol included, and follows its renames, so you can find an agent by its tab name

## 🟠⋯ Added for Technical Users
- 2026-09-17 - feat (technical) | `herdr terminal attach` writes its pane's title to the terminal it runs in and keeps it current; a pane with no title sends nothing. `ui.window_title = ""` turns this off too, along with herdr's own window titles

## 🟠⋯ Fixed for End Users
- 2026-09-17 - fix (user need) | `herdr pane list` no longer loses pane titles after an install, so the `herdr-agent` picker keeps its names and a tab that attaches again is named at once

---

# 🔵⋯ v0.4.0 (2026-09-14)
## 🟠⋯ Added for End Users
- 2026-09-14 - feat (user need) | `rbf/scripts/install-rbf.sh` builds the checked-out fork and installs it as your daily `herdr`, handing every running session to the new build without stopping its panes. `--dry-run` previews and `--rollback` undoes

## 🟠⋯ Added for Technical Users
- 2026-09-14 - feat (technical) | fork builds refuse `herdr update`, and the update notice and `herdr channel set` name the install script. Breaking: `herdr update` no longer works on fork builds, and open windows close during an install (reattach with `herdr session attach <name>`)

## 🟠⋯ Fixed for End Users
- 2026-09-14 - fix (user need) | one unrecognized value in your saved sidebar preferences no longer resets all of them; only that value falls back to its default

---

# 🔵⋯ v0.3.0 (2026-09-14)
## 🟠⋯ Added for End Users
- 2026-09-14 - feat (user need) | ⌘K clears the focused pane's screen and scrollback, the same as in cmux. Full-screen programs like vim only get a redraw

## 🟠⋯ Added for Technical Users
- 2026-09-14 - feat (technical) | new `keys.clear_screen` (default `cmd+k`) and socket method `pane.clear_screen`

---

# 🔵⋯ v0.2.0 (2026-09-13)
## 🟠⋯ Added for End Users
- 2026-09-13 - feat (user need) | hide the tab bar with `prefix+t` and give its row to your panes, and bring it back by pressing it again

## 🟠⋯ Added for Technical Users
- 2026-09-13 - feat (technical) | rebind the tab bar key with `keys.toggle_tab_bar`; a hidden tab bar stays hidden across relaunch and wins over `ui.hide_tab_bar_when_single_tab`

---

# 🔵⋯ v0.1.0 (2026-09-13)
## 🟠⋯ Added for End Users
- 2026-09-13 - feat (user need) | hide the sidebar with `prefix+shift+b`, and get back the shape you had by pressing it again

## 🟠⋯ Added for Technical Users
- 2026-09-13 - feat (technical) | bind `keys.toggle_sidebar_compact` to switch straight to the compact strip, and rebind hide with `keys.toggle_sidebar_hidden`
