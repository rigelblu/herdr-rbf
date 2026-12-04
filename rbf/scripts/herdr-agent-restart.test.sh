#!/bin/bash
# Restart lane for herdr-agent: a real herdr server (stopped and started) in a throwaway HOME,
# with stand-ins for claude, cmux and its wrapper. Nothing here touches the real herdr
# sessions, ~/.claude, ~/.local or ~/.config.
#
# Needs
#   RBF_TEST_ROOT=<scratch dir>        where the lane's folder goes (or EXTERNAL_DRIVE)
#   RBF_TEST_HERDR=<path to herdr>     a release build under test (a debug build uses herdr-dev)
# Optional
#   RBF_TEST_LAUNCHER_TREE=<dir>       a herdr-agent tree to run instead of rbf/src/herdr-agent
#                                      (bin/herdr-agent and share/herdr-agent/)
#
# Usage: bash rbf/scripts/herdr-agent-restart.test.sh <case>
# Cases: restart replay no-record refusals note-id attach-restore restore-server hand-attached
#        hook-rules typed-writes replay-refusal replay-advice install-notty install-tty
#        install-interrupt full-install install-hook install-notes skipped-shell surface accounts-cmux seq default-session
#        unreadable replay-stopped no-cmux-record wrapper-token notice-width replay-no-tabs accounts-prep hook-clear-unmarked saved-replay
#        replay-late restore-late replay-slow-start parallel-restore hook-other-pane hook-note-fail bad-id
#        no-claude two-profiles launch-files report-refused widths-static hook-old-launcher server-cmux
#
# bash 3.2 (macOS /bin/bash): no associative arrays, no mapfile.
set -uo pipefail

REPO=$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)
CASE=${CASE:-${1:-restart}}
CAND=$(cd "${RBF_TEST_LAUNCHER_TREE:-$REPO/rbf/src/herdr-agent}" && pwd -P) # as the launcher resolves its own path
ROOT=${RBF_TEST_ROOT:-${EXTERNAL_DRIVE:+$EXTERNAL_DRIVE/tmp/hrdr-34-tests}}
SESSION=rbf-probe
WEDGE=rbf-wedge
TAB=AAAAAAAA-AAAA-4AAA-8AAA-AAAAAAAAAAAA
TAB2=BBBBBBBB-BBBB-4BBB-8BBB-BBBBBBBBBBBB
WORKSPACE=CCCCCCCC-CCCC-4CCC-8CCC-CCCCCCCCCCCC
FAILS=0
T=

say() { printf '%s\n' "$*"; }
ok() { say "  ok    $*"; }
bad() { say "  FAIL  $*"; FAILS=$((FAILS + 1)); }
# check <label> <command...> [+++ <command...>]...: passes when every command, split on +++, succeeds
check() {
  local label=$1 rc=0
  shift
  local -a cmd=()
  while [ $# -gt 0 ]; do
    if [ "$1" = +++ ]; then
      "${cmd[@]}" > /dev/null || rc=1
      cmd=()
    else
      cmd+=("$1")
    fi
    shift
  done
  [ ${#cmd[@]} -eq 0 ] || "${cmd[@]}" > /dev/null || rc=1
  if [ "$rc" = 0 ]; then ok "$label"; else bad "$label"; fi
}

lane() { "${LANE_ENV[@]}" "$@"; }
hd() { lane herdr --session "$SESSION" "$@"; }
# the real herdr's own session list, to prove the lane touched nothing else
real_sessions() { env -u HERDR_SOCKET_PATH -u HERDR_SESSION "$RBF_TEST_HERDR" session list --json; }

lane_up() {
  [ -n "$ROOT" ] || { say 'set RBF_TEST_ROOT or EXTERNAL_DRIVE' >&2; exit 64; }
  [ -x "${RBF_TEST_HERDR:-}" ] || { say 'set RBF_TEST_HERDR to a release herdr build' >&2; exit 64; }
  mkdir -p "$ROOT"
  # short: a unix socket path under it must fit 104 bytes
  T=$(mktemp -d "$ROOT/l.XXXXXX")
  mkdir -p "$T"/{config,run,state,tmp,bin,standin,profileB,profileC,cmux-cli-shims} "$T/home/.claude" "$T/project/.jj"
  real_sessions > "$T/live-before.json"
  # the lane's own HOME: a real ~/.zshenv puts ~/.local/bin first on PATH, so with it every pane
  # would run the installed herdr-agent. A server herdr-agent starts forwards only a fixed list of
  # variables, so the lane's exports live in this file too
  cat > "$T/home/.zshenv" <<EOF
[[ -r "$T/lane-env" ]] && source "$T/lane-env"
export PATH="$T/bin:/usr/bin:/bin:/usr/sbin:/sbin"
if [[ -o interactive && -n "\$HERDR_ENV" && -n "\$HERDR_AGENT_LAUNCH" ]]; then
  f="\$HERDR_AGENT_LAUNCH"; unset HERDR_AGENT_LAUNCH; [[ -x "\$f" ]] && exec "\$f"
fi
EOF
  : > "$T/lane-env"
  # a login shell runs path_helper after .zshenv, which puts /usr/bin (and its jq) ahead of the lane's bin
  printf 'export PATH="%s/bin:/usr/bin:/bin:/usr/sbin:/sbin"\n' "$T" > "$T/home/.zprofile"
  LANE_ENV=(env -i HOME="$T/home" USER="${USER:-lane}" SHELL=/bin/zsh TERM="${TERM:-xterm}" LANG="${LANG:-en_US.UTF-8}"
    TMPDIR="$T/tmp" PATH="$T/bin:/usr/bin:/bin:/usr/sbin:/sbin"
    XDG_CONFIG_HOME="$T/config" XDG_RUNTIME_DIR="$T/run" XDG_STATE_HOME="$T/state" DISABLE_AUTOUPDATER=1
    HERDR_AGENT_CHECK_AGENT="$T/standin/claude" FAKE_BASE="$T"
    # a tab waits this long for herdr to bring a conversation back; the cases about that wait set their own
    HERDR_AGENT_REPLAY_WAIT=3)
  ln -s "$RBF_TEST_HERDR" "$T/bin/herdr"
  ln -s "$(command -v jq)" "$T/bin/jq"
  ln -s "$CAND/bin/herdr-agent" "$T/bin/herdr-agent"
  ln -s "$CAND/share/herdr-agent/bin/claude" "$T/bin/claude"
  # herdr's own SessionStart entry, as the real settings.json holds it
  cat > "$T/home/.claude/settings.json" <<'JSON'
{"hooks":{"SessionStart":[{"matcher":"^(startup|resume|clear|compact|fork)$","hooks":[{"type":"command","command":"bash '~/.claude/hooks/herdr-agent-state.sh' session"}]}]}}
JSON
  : > "$T/calls.jsonl" && : > "$T/cmux.jsonl" && : > "$T/attaches.jsonl" && : > "$T/wrapper.jsonl"

  cat > "$T/bin/attach-observer" <<'SH'
#!/bin/bash
jq -cn --args '$ARGS.positional' -- "$@" >> "$FAKE_BASE/attaches.jsonl"
jq -cn --arg tab "${CMUX_SURFACE_ID:-}" --args '[$tab] + $ARGS.positional' -- "$@" >> "$FAKE_BASE/attaches-by-tab.jsonl"
# a real attach stays up while the tab shows the pane: the hook only follows a tab whose attach process lives
[ -z "${FAKE_ATTACH_HOLD:-}" ] || exec sleep "$FAKE_ATTACH_HOLD"
SH
  cat > "$T/bin/cmux" <<'SH'
#!/bin/bash
jq -cn --args '$ARGS.positional' -- "$@" >> "$FAKE_BASE/cmux.jsonl"
if [ "${1:-}" = hooks ] && [ "${2:-}" = enqueue ]; then
  jq -cn --arg s "${CMUX_SURFACE_ID:-}" --arg k "${CMUX_SOCKET_PATH:-}" --args '{surface:$s,socket:$k,argv:$ARGS.positional}' -- "$@" >> "$FAKE_BASE/cmux-hooks.jsonl"
fi
if [ "${1:-}" = hooks ] && [ "${2:-}" = claude ] && [ "${3:-}" = inject-settings ]; then
  # the real settings guard every lifecycle hook on CMUX_SURFACE_ID in Claude's environment
  hook() { printf '[{"hooks":[{"type":"command","command":"cmux_cli=\\"${CMUX_CLAUDE_HOOK_CMUX_BIN:-}\\"; if [ -n \\"$CMUX_SURFACE_ID\\" ] && [ -n \\"$cmux_cli\\" ]; then \\"$cmux_cli\\" hooks %s; else cat >/dev/null; echo {}; fi"}]}]' "$1"; }
  printf '{"hooks":{"SessionStart":%s,"Stop":%s}}\n' "$(hook 'claude session-start')" "$(hook 'enqueue claude stop')"
fi
if [ "${1:-} ${2:-} ${3:-}" = "hooks claude session-start" ]; then
  # the program cmux replays for a conversation: the one its launch claims, else its process's own. A process that
  # isn't a claude (a tab's attach) changes nothing, and the last one saved wins (cmux-rbf 0.65.2, CLI/cmux.swift)
  id=$(jq -r .session_id)
  if [ "${CMUX_AGENT_LAUNCH_KIND:-}" = claude ]; then
    program=${CMUX_AGENT_LAUNCH_EXECUTABLE:-}
  else
    program=$(ps -ww -o command= -p "${CMUX_CLAUDE_PID:-0}" | cut -d' ' -f1)
  fi
  case $program in */claude) printf '%s\n' "$program" > "$FAKE_BASE/saved-$id" ;; esac
fi
exit 0
SH
  # a wrapper stand-in, recognised by its path (*/cmux-cli-shims/claude): it claims the program it runs, which a
  # replay sets to the one cmux saved
  cat > "$T/cmux-cli-shims/claude" <<'SH'
#!/bin/bash
jq -cn --args '$ARGS.positional' -- "$@" >> "$FAKE_BASE/wrapper.jsonl"
settings=$("$FAKE_BASE/bin/cmux" hooks claude inject-settings)
program=${CMUX_CUSTOM_CLAUDE_PATH:-$FAKE_CAND/share/herdr-agent/bin/claude}
CMUX_AGENT_LAUNCH_ARGV_B64=$(printf '%s\0' "$program" "$@" | base64 | tr -d '\n')
export CMUX_AGENT_LAUNCH_KIND=claude CMUX_AGENT_LAUNCH_EXECUTABLE="$program" CMUX_AGENT_LAUNCH_ARGV_B64 CMUX_AGENT_LAUNCH_CWD="$PWD"
exec "$program" --settings "$settings" "$@"
SH
  # Claude Code: logs what it got, reports its id through both hooks after 3 s, then stays up.
  # FAKE_HOOK_ORDER=herdr-first|ours-first; HERDR_AGENT_TEST_NO_HOOK=1 runs neither hook
  cat > "$T/standin/claude" <<'SH'
#!/bin/bash
id=; args=("$@")
for ((i = 0; i < ${#args[@]}; i++)); do case ${args[i]} in --resume) id=${args[i + 1]:-} ;; esac; done
src=resume
if [ -z "$id" ]; then src=startup; id=$(uuidgen | tr 'A-F' 'a-f'); fi
set_cfg=false; [ -z "${CLAUDE_CONFIG_DIR+x}" ] || set_cfg=true
jq -cn --argjson set "$set_cfg" --arg cfg "${CLAUDE_CONFIG_DIR-}" --arg id "$id" --args \
  '{argv:$ARGS.positional,config_set:$set,config:$cfg,id:$id,
    env:{HERDR_SESSION:$ENV.HERDR_SESSION,HERDR_PANE_ID:$ENV.HERDR_PANE_ID,
         HERDR_AGENT_LAUNCH_KIND:$ENV.HERDR_AGENT_LAUNCH_KIND,
         HERDR_AGENT_LAUNCH_TARGET:$ENV.HERDR_AGENT_LAUNCH_TARGET,
         CMUX_AGENT_RESTORE_LAUNCH:$ENV.CMUX_AGENT_RESTORE_LAUNCH,CMUX_SURFACE_ID:$ENV.CMUX_SURFACE_ID,CMUX_SOCKET_PATH:$ENV.CMUX_SOCKET_PATH,
         CMUX_BUNDLED_CLI_PATH:$ENV.CMUX_BUNDLED_CLI_PATH,HERDR_AGENT_CMUX_BIN:$ENV.HERDR_AGENT_CMUX_BIN,
         ANTHROPIC_API_KEY:$ENV.ANTHROPIC_API_KEY},
    claim:[$ENV.CMUX_AGENT_LAUNCH_KIND,$ENV.CMUX_AGENT_LAUNCH_EXECUTABLE,
           ($ENV.CMUX_AGENT_LAUNCH_ARGV_B64 // "" | @base64d | split("\u0000")[:-1]),
           $ENV.CMUX_AGENT_LAUNCH_CWD == $ENV.PWD]}' -- "$@" >> "$FAKE_BASE/calls.jsonl"
# a system binary hides its environment from `ps eww`, so the process herdr sees as `claude` is a small program
# built in the lane, named for this script as the real Claude's is for its own; it runs the body below and waits for it
exec -a "$0" "$FAKE_BASE/standin/bin/claude" "$id" "$src" "$@"
SH
  mkdir -p "$T/standin/bin"
  cat > "$T/standin/claude.c" <<'C'
#include <stdlib.h>
#include <stdio.h>
#include <string.h>
#include <unistd.h>
#include <sys/wait.h>
int main(int argc, char **argv) {
  const char *base = getenv("FAKE_BASE");
  char body[4096];
  snprintf(body, sizeof body, "%s/standin/body", base ? base : ".");
  char **args = calloc(argc + 3, sizeof *args);
  args[0] = "/bin/bash";
  args[1] = body;
  for (int i = 1; i < argc; i++) args[i + 1] = argv[i];
  pid_t pid = fork();
  if (pid == 0) { execv("/bin/bash", args); _exit(127); }
  int status = 0;
  waitpid(pid, &status, 0);
  return WIFEXITED(status) ? WEXITSTATUS(status) : 1;
}
C
  cc -o "$T/standin/bin/claude" "$T/standin/claude.c" || { say 'needs cc (Xcode command line tools) to build the Claude stand-in' >&2; exit 64; }
  cat > "$T/standin/body" <<'SH'
#!/bin/bash
# the running Claude: reports its conversation through both hooks after a delay, then waits.
# SIGUSR1 reports FAKE_BASE/next.json as a second SessionStart (a /clear); SIGUSR2 starts a nested `claude -p`
id=$1 src=$2
shift 2
echo $$ > "$FAKE_BASE/pid-$id"
settings=; args=("$@")
for ((i = 0; i < ${#args[@]}; i++)); do [ "${args[i]}" != --settings ] || settings=${args[i + 1]:-}; done
cmux_hook() { # cmux_hook <event>: that hook of cmux's settings, as Claude runs it, its input on stdin
  [ -n "$settings" ] || return 0
  CMUX_CLAUDE_PID=${CMUX_CLAUDE_PID:-$PPID} sh -c "$(printf '%s' "$settings" | jq -r --arg e "$1" '.hooks[$e][0].hooks[0].command')" > /dev/null 2>&1
}
run_hooks() { # run_hooks <session id> <source>
  local json
  json=$(jq -cn --arg id "$1" --arg s "$2" '{hook_event_name:"SessionStart",session_id:$id,source:$s}')
  printf '%s' "$json" | cmux_hook SessionStart
  # HERDR_AGENT_TEST_NO_HOOK=1: herdr's own hook still reports the id (as it does for a Claude herdr resumed by
  # itself), but herdr-agent's hook never runs, so no record and no resume command are made
  if [ -n "${HERDR_AGENT_TEST_NO_HOOK:-}" ]; then
    printf '%s' "$json" | sh "$HERDR_HOOK" session
  elif [ "${FAKE_HOOK_ORDER:-herdr-first}" = ours-first ]; then
    printf '%s' "$json" | $OURS; printf '%s' "$json" | sh "$HERDR_HOOK" session
  else
    printf '%s' "$json" | sh "$HERDR_HOOK" session; printf '%s' "$json" | $OURS
  fi
}
HERDR_HOOK="$FAKE_REPO/src/integration/assets/claude/herdr-agent-state.sh"
OURS=${FAKE_OURS_CMD:-"/bin/zsh -f $FAKE_CAND/share/herdr-agent/hook-session"}
sleep "${FAKE_HOOK_DELAY:-3}"
run_hooks "$id" "${FAKE_SOURCE:-$src}"
: > "$FAKE_BASE/hooked-$id"
echo '{}' | cmux_hook Stop # a turn ends
: > "$FAKE_BASE/stopped-$id"
case " $* " in *" -p "*|*" --print "*) exit 0 ;; esac
trap 'run_hooks "$(jq -r .session_id "$FAKE_BASE/next.json")" "$(jq -r .source "$FAKE_BASE/next.json")"; : > "$FAKE_BASE/hooked-$(jq -r .session_id "$FAKE_BASE/next.json")"' USR1
trap '"$FAKE_BASE/standin/claude" $(cat "$FAKE_BASE/nested-args" 2>/dev/null || echo "-p hi") &' USR2
while :; do sleep 1; done
SH
  chmod 755 "$T/bin/"* "$T/cmux-cli-shims/claude" "$T/standin/"*
  # a live unix socket file stands in for cmux's: resume exports a recorded socket only when it is one
  /usr/bin/python3 -c 'import socket,sys; s=socket.socket(socket.AF_UNIX); s.bind(sys.argv[1])' "$T/cmux.sock"
  lane_export FAKE_CAND "$CAND"
  lane_export FAKE_REPO "$REPO"
  lane_export FAKE_BASE "$T"
  lane_export HERDR_AGENT_CHECK_AGENT "$T/standin/claude"
  lane_export HERDR_AGENT_CMUX_FALLBACK "$T/bin/cmux"

  /usr/bin/python3 - "$T/ptydrive.py" <<'PY'
import sys
open(sys.argv[1], 'w').write(r'''
import errno, fcntl, os, pty, select, signal, struct, sys, termios, time
# ptydrive.py [--on PATTERN TEXT]... -- cmd args : run cmd on a pty. Each --on waits, in order, until the output since the
# last one holds PATTERN, then writes TEXT (python escapes: \\n, \\x03). Output goes to stdout; the exit status is the child's
steps = []
argv = sys.argv[1:]
while argv and argv[0] == '--on':
    steps.append((argv[1].encode(), argv[2].encode().decode('unicode_escape').encode('latin-1')))
    argv = argv[3:]
if argv and argv[0] == '--':
    argv = argv[1:]
width = int(os.environ.get('TTY_COLS', '120'))
pid, fd = pty.fork()
if pid == 0:
    fcntl.ioctl(0, termios.TIOCSWINSZ, struct.pack('HHHH', 40, width, 0, 0))
    os.execvpe(argv[0], argv, os.environ)
deadline = time.monotonic() + float(os.environ.get('TTY_TIMEOUT', '120'))
status = None
seen = b''
def emit(data):
    global seen
    seen += data
    sys.stdout.buffer.write(data); sys.stdout.buffer.flush()
def drain():
    while select.select([fd], [], [], .05)[0]:
        try:
            data = os.read(fd, 65536)
        except OSError:
            return
        if not data:
            return
        emit(data)
while True:
    if time.monotonic() > deadline:
        os.kill(pid, signal.SIGKILL); os.waitpid(pid, 0); sys.exit(124)
    while steps and steps[0][0] in seen:
        pattern, text = steps.pop(0)
        seen = seen.split(pattern, 1)[1]
        time.sleep(.2)
        os.write(fd, text)
    if select.select([fd], [], [], .05)[0]:
        try:
            data = os.read(fd, 65536)
        except OSError as e:
            if e.errno == errno.EIO:
                break
            raise
        if not data:
            break
        emit(data)
    waited, result = os.waitpid(pid, os.WNOHANG)
    if waited:
        status = result
        drain()
        break
if status is None:
    _, status = os.waitpid(pid, 0)
os.close(fd)
sys.exit(os.waitstatus_to_exitcode(status))
''')
PY
  lane_start_server
}

# a variable every lane program sees: the tabs, the server, and the shells it starts for itself
lane_export() {
  printf 'export %s=%q\n' "$1" "$2" >> "$T/lane-env"
  LANE_ENV+=("$1=$2")
}

lane_start_server() {
  ("${LANE_ENV[@]}" herdr --session "$SESSION" server > "$T/server.log" 2>&1 &)
  local i
  for i in $(seq 1 100); do
    hd workspace list > /dev/null 2>&1 && return 0
    sleep 0.1
  done
  say "lane server didn't start" >&2
  bad "the lane's server never started"
  return 1
}

lane_stop_server() {
  forget_markers   # whatever runs next is a new start of the stand-ins
  hd server stop > /dev/null 2>&1
  local i
  for i in $(seq 1 100); do
    hd workspace list > /dev/null 2>&1 || return 0
    sleep 0.1
  done
  bad "the lane's server never stopped"
  return 1
}

# the lane must run only its own programs; anything else, tear down and run nothing
lane_gate() {
  local ws pane out
  ws=$(hd workspace create --cwd "$T/project" --label gate 2> /dev/null | jq -r '.result.root_pane.pane_id // empty')
  [ -n "$ws" ] || { say 'gate: no pane' >&2; return 1; }
  hd pane run "$ws" 'command -v herdr-agent claude herdr cmux jq' > /dev/null 2>&1
  poll 20 '[ "$(hd pane read "$ws" --source visible 2> /dev/null | grep -c "^$T/bin/")" = 5 ]'
  out=$(hd pane read "$ws" --source visible 2> /dev/null)
  local n
  n=$(printf '%s\n' "$out" | grep -c "^$T/bin/")
  if [ "$n" != 5 ]; then
    say "gate failed: expected 5 paths under $T/bin" >&2
    printf '%s\n' "$out" >&2
    return 1
  fi
  hd pane close "$ws" > /dev/null 2>&1
  ok "the lane runs its own five programs ($T/bin)"
}

lane_down() {
  [ -n "$T" ] || return 0
  hd server stop > /dev/null 2>&1
  hd session delete "$SESSION" > /dev/null 2>&1
  local after
  after=$(real_sessions)
  if [ -f "$T/live-before.json" ] &&
    [ "$(printf '%s' "$after" | jq -c '[.sessions[] | {name, running}]')" != "$(jq -c '[.sessions[] | {name, running}]' "$T/live-before.json")" ]; then
    bad "the real herdr's session list changed"
  fi
  [ "${RBF_TEST_KEEP:-}" = 1 ] || command rm -rf -- "$T"
}

# the fake cmux tab: its own surface id, the attach observer, a pty
tab() { # tab <surface> <command...>
  local surface=$1
  shift
  lane CMUX_SURFACE_ID="$surface" CMUX_WORKSPACE_ID="$WORKSPACE" CMUX_BUNDLED_CLI_PATH="$T/bin/cmux" CMUX_SOCKET_PATH="$T/cmux.sock" HERDR_AGENT_ATTACH="$T/bin/attach-observer" \
    HERDR_AGENT_SESSION="$SESSION" /usr/bin/python3 "$T/ptydrive.py" -- "$@"
}

# poll <seconds> '<shell expression>': evaluated again each tenth of a second until it holds
poll() {
  local n=$(($1 * 10))
  shift
  while [ "$n" -gt 0 ]; do
    eval "$*" > /dev/null 2>&1 && return 0
    sleep 0.1
    n=$((n - 1))
  done
  return 1
}

agent_ids() { hd agent list 2> /dev/null | jq -r '.result.agents[].agent_session.value // empty' | sort; }
agent_count() { agent_ids | grep -c "^$1\$"; }
# the pane showing a conversation
pane_of() { hd agent list 2> /dev/null | jq -r --arg id "$1" 'first(.result.agents[] | select(.agent_session.value == $id) | .pane_id) // empty'; }
terminal_of() { hd pane list 2> /dev/null | jq -r --arg p "$1" '.result.panes[] | select(.pane_id == $p) | .terminal_id'; }
# herdr keeps its default session's file one folder up
session_json() {
  if [ "$SESSION" = default ]; then echo "$T/config/herdr/session.json"; else echo "$T/config/herdr/sessions/$SESSION/session.json"; fi
}
# agent_resume.argv saved for a pane's conversation, as one json line
saved_resume() { jq -c --arg id "$1" '[.. | objects | select(.agent_session? and .agent_session.value? == $id) | .agent_resume?.argv?] | map(select(. != null)) | first // empty' "$(session_json)" 2> /dev/null; }
record_file() { echo "$T/state/herdr-agent/claude-accounts/$1.json"; }
last_call() { tail -1 "$T/calls.jsonl"; }
calls_for() { jq -c --arg id "$1" 'select(.argv | index($id))' "$T/calls.jsonl"; }
newid() { uuidgen | tr 'A-F' 'a-f'; }

# start Claude in a fake tab and wait until herdr holds its conversation id
start_claude() { # start_claude <surface> [env=value...] -- [claude args]
  local surface=$1
  shift
  local -a extra=()
  while [ $# -gt 0 ] && [ "$1" != -- ]; do extra+=("$1"); shift; done
  [ "${1:-}" = -- ] && shift
  (TTY_TIMEOUT=25 tab "$surface" env "${extra[@]+"${extra[@]}"}" "$T/bin/claude" "$@" > "$T/start-$surface.out" 2>&1 || true)
}


# ---- cases ----------------------------------------------------------------------------------

# a tab holds an attach open (the hook follows only a tab whose attach process lives)
HOLD_PIDS=
hold_tab() { # hold_tab <surface> <env=value...> -- <command...>: a tab left running in the background
  local surface=$1
  shift
  (TTY_TIMEOUT=300 tab "$surface" env FAKE_ATTACH_HOLD=300 "$@" > "$T/hold-$surface.out" 2>&1 &)
}

# start a typed Claude in a fake tab and wait until herdr keeps its resume command; sets CID
start_typed() { # start_typed <surface> [env=value...]
  local surface=$1 before
  shift
  before=$(wc -l < "$T/calls.jsonl")
  hold_tab "$surface" "$@" "$T/bin/claude"
  poll 15 '[ "$(wc -l < "$T/calls.jsonl")" -gt "$before" ]' || { bad "Claude never started in tab $surface"; return 1; }
  CID=$(last_call | jq -r .id)
  case " $* " in *HERDR_AGENT_TEST_NO_HOOK=1*)
    poll 15 '[ -n "$(pane_of "$CID")" ]' || { bad "herdr never learned the id of $CID"; return 1; }
    return 0 ;;
  esac
  poll 15 '[ -n "$(saved_resume "$CID")" ]' || { bad "herdr kept no resume command for $CID"; return 1; }
  poll 5 '[ -f "$(record_file "$CID")" ]' || { bad "no account record for $CID"; return 1; }
}

case_restart() {
  local A B calls0 n
  lane_export HERDR_AGENT_CMUX_FALLBACK "$T/no-such-cmux"
  mkdir -p "$T/app"
  command cp -f "$T/bin/cmux" "$T/app/cmux"
  chmod 755 "$T/app/cmux"
  start_typed $TAB && A=$CID
  start_typed $TAB2 CLAUDE_CONFIG_DIR="$T/profileB" CMUX_BUNDLED_CLI_PATH="$T/app/cmux" && B=$CID
  [ -n "${A:-}" ] && [ -n "${B:-}" ] || return
  check "before the stop herdr holds herdr-agent's command for A and for B" \
    test "$(saved_resume "$A")" = "[\"herdr-agent\",\"resume\",\"claude\",\"$A\"]" -a "$(saved_resume "$B")" = "[\"herdr-agent\",\"resume\",\"claude\",\"$B\"]"
  check "A is recorded unset, B on profileB, both by a session start" \
    test "$(jq -c '[.claude_config.kind, .recorded]' "$(record_file "$A")")" = '["unset","session-start"]' -a \
    "$(jq -r '.claude_config.value' "$(record_file "$B")")" = "$T/profileB"
  calls0=$(wc -l < "$T/calls.jsonl")
  lane_stop_server
  lane_start_server
  poll 20 '[ "$(wc -l < "$T/calls.jsonl")" -ge $((calls0 + 2)) ]' || bad "herdr's resume started fewer than two Claudes"
  stopped "$A"; stopped "$B"
  check "each conversation runs in exactly one pane" test "$(agent_count "$A")" = 1 -a "$(agent_count "$B")" = 1
  n=$(tail -n +$((calls0 + 1)) "$T/calls.jsonl" | jq -c --arg a "$A" 'select(.argv | index($a))' | wc -l | tr -d ' ')
  check "A was started once, through herdr-agent: --resume A, CLAUDE_CONFIG_DIR unset" \
    test "$n" = 1 -a "$(tail -n +$((calls0 + 1)) "$T/calls.jsonl" | jq -c --arg a "$A" 'select(.argv | index($a)) | [.config_set, .env.HERDR_AGENT_LAUNCH_KIND]')" = '[false,"resume"]'
  check "B was started once with CLAUDE_CONFIG_DIR=profileB" \
    test "$(tail -n +$((calls0 + 1)) "$T/calls.jsonl" | jq -c --arg b "$B" 'select(.argv | index($b)) | [.config_set, .config]')" = "[true,\"$T/profileB\"]"
  check "both argvs carry cmux's hook settings (--settings ... hooks enqueue claude stop)" \
    test "$(tail -n +$((calls0 + 1)) "$T/calls.jsonl" | jq -r 'select(.argv | index("--settings")) | .argv[(.argv | index("--settings")) + 1]' | grep -c 'hooks enqueue claude stop')" = 2
  check "one inject-settings call per resume" \
    test "$(jq -c 'select(.[2] == "inject-settings")' "$T/cmux.jsonl" | wc -l | tr -d ' ')" = 2
  check "herdr still holds the command for both after the restart" \
    test -n "$(saved_resume "$A")" -a -n "$(saved_resume "$B")"
  check "each resumed Claude carries CMUX_BUNDLED_CLI_PATH = its own HERDR_AGENT_CMUX_BIN: A $T/bin/cmux, B $T/app/cmux" \
    test "$(tail -n +$((calls0 + 1)) "$T/calls.jsonl" | jq -c --arg a "$A" 'select(.argv | index($a)) | [.env.CMUX_BUNDLED_CLI_PATH, .env.HERDR_AGENT_CMUX_BIN]')" = "[\"$T/bin/cmux\",\"$T/bin/cmux\"]" -a \
    "$(tail -n +$((calls0 + 1)) "$T/calls.jsonl" | jq -c --arg b "$B" 'select(.argv | index($b)) | [.env.CMUX_BUNDLED_CLI_PATH, .env.HERDR_AGENT_CMUX_BIN]')" = "[\"$T/app/cmux\",\"$T/app/cmux\"]"
}


shell_pane() { # a plain shell pane in the lane's server: its pane id
  hd workspace create --cwd "$T/project" --label "sh$RANDOM" 2> /dev/null | jq -r '.result.root_pane.pane_id // empty'
}
pane_screen() { hd pane read "$1" --source visible 2> /dev/null; }
# type a command into a shell pane and wait for text on its screen
pane_do() { # pane_do <pane> <command> <expected text>
  local pane=$1 text=$3
  hd pane run "$1" "$2" > /dev/null 2>&1
  poll 15 'pane_screen "$pane" | grep -qF -- "$text"'
}
sha() { shasum "$1" | cut -d' ' -f1; }
tab_note() { echo "$T/state/herdr-agent/tabs/$1"; }
id8() { printf '%s' "${1:0:8}"; }
head_line() { echo "herdr-agent: Claude conversation $(id8 "$1")"; }
shows() { # shows <pane> <line...>: every line is on the pane's screen
  local pane=$1 screen line
  shift
  screen=$(pane_screen "$pane")
  for line in "$@"; do
    printf '%s\n' "$screen" | grep -qF -- "$line" || { say "     missing on screen: $line"; return 1; }
  done
}

# The stand-in leaves a marker when its hooks (hooked-<id>) and its Stop hook (stopped-<id>) have run, so a check that
# something did NOT happen waits for the moment it could have, not for a fixed time
forget_markers() { command rm -f "$T"/hooked-* "$T"/stopped-*; }
# a wait that times out fails the run: a check that nothing happened must not pass because nothing ran
# (poll evaluates its expression in its own scope, where $1 is not the caller's: the expressions read these locals)
hooked() { local id=$1; poll 30 '[ -f "$T/hooked-$id" ]' || bad "$id never ran its SessionStart hooks"; }
stopped() { local id=$1; poll 30 '[ -f "$T/stopped-$id" ]' || bad "$id never ran its Stop hook"; }

# a restart: the server stops and starts again, and herdr's resume starts each saved Claude
restart_server() { forget_markers; lane_stop_server; lane_start_server; }

case_replay() { # a tab's replay attaches instead of opening a second pane (34 S2, 41 S3)
  local A calls0 pane
  start_typed $TAB && A=$CID || return
  calls0=$(wc -l < "$T/calls.jsonl")
  lane_stop_server
  # before anything else starts the server: the tab's own launch of the same conversation starts it
  TTY_TIMEOUT=40 tab $TAB2 "$T/bin/claude" --resume "$A" > "$T/replay.out" 2>&1
  poll 15 '[ -n "$(pane_of "$A")" ]'
  pane=$(pane_of "$A")
  poll 30 '[ "$(tail -1 "$T/attaches.jsonl" | jq -r ".[2]")" = "$pane" ]'
  stopped "$A"
  check "the observer attached the tab to A's restored pane" \
    test "$(tail -1 "$T/attaches.jsonl" | jq -r '.[2]')" = "$pane" -a -n "$pane"
  check "A shows in one pane" test "$(agent_count "$A")" = 1
  check "the only Claude started is herdr's resume, through herdr-agent" \
    test "$(tail -n +$((calls0 + 1)) "$T/calls.jsonl" | wc -l | tr -d ' ')" = 1 -a \
    "$(tail -n +$((calls0 + 1)) "$T/calls.jsonl" | jq -r '.env.HERDR_AGENT_LAUNCH_KIND')" = resume
}

case_no_record() { # no record: a shell and one line; its command keeps the hooks (34 S3, S15 first half)
  local C pane
  start_typed $TAB && C=$CID || return
  command rm -f -- "$(record_file "$C")"
  restart_server
  poll 15 '[ -n "$(hd pane list | jq -r --arg id "$C" "first(.result.panes[] | select(.agent_session.value == \$id) | .pane_id) // empty")" ]'
  pane=$(hd pane list | jq -r '.result.panes[0].pane_id')
  poll 30 'pane_screen "$pane" | grep -qF "account you want:"'
  check "the pane shows the five no-record lines for C" shows "$pane" "$(head_line "$C")" \
    "  didn't restart: no saved account. Resume it on the" "  account you want:" \
    '    herdr-agent resume claude \' "      $C \\" '      --profile <default>'
  check "no Claude started for C" test "$(calls_for "$C" | wc -l | tr -d ' ')" = 0
  check "the record is unknown/unrecorded and names this pane" \
    test "$(jq -c '[.claude_config, (.last_pane.pane != null)]' "$(record_file "$C")")" = '[{"kind":"unknown","reason":"unrecorded"},true]'
  pane_do "$pane" "herdr-agent resume claude $C --profile default" 'Claude' > /dev/null
  poll 10 '[ "$(calls_for "$C" | wc -l | tr -d " ")" = 1 ]'
  check "the typed command starts Claude with CLAUDE_CONFIG_DIR unset and cmux's settings" \
    test "$(calls_for "$C" | tail -1 | jq -c '[.config_set, (.argv | index("--settings") != null)]')" = '[false,true]'
  check "the record is now unset, confirmed by you" \
    test "$(jq -c '[.claude_config.kind, .recorded]' "$(record_file "$C")")" = '["unset","confirmed"]'
}

case_refusals() { # resume refusals keep #hrdr-29's lines (34 S5)
  local A B pane before cfgA cfgB
  start_typed $TAB && A=$CID
  start_typed $TAB2 CLAUDE_CONFIG_DIR="$T/profileB" && B=$CID
  [ -n "${A:-}" ] && [ -n "${B:-}" ] || return
  cfgA=$(jq -c '[.claude_config,.recorded]' "$(record_file "$A")")
  cfgB=$(jq -c '[.claude_config,.recorded]' "$(record_file "$B")")
  before=$(wc -l < "$T/calls.jsonl")
  pane=$(shell_pane)
  mv "$T/profileB" "$T/profileB.off"
  pane_do "$pane" "herdr-agent resume claude $B" 'Restore access'
  check "an unavailable profile prints its lines, the folder JSON-escaped" shows "$pane" \
    "  can't restore: saved account profile is unavailable" "  Profile: \"$T/profileB\"" \
    "  Restore access to the saved profile, then retry."
  mv "$T/profileB.off" "$T/profileB"
  pane_do "$pane" "ANTHROPIC_API_KEY=x herdr-agent resume claude $A" 'Retry from a shell'
  check "an authentication override prints its lines" shows "$pane" \
    "  can't restore: an authentication override is set" "  Retry from a shell without authentication overrides."
  pane_do "$pane" 'herdr-agent resume claude ../x' 'nothing changed'
  check "a bad id prints exactly one line" shows "$pane" "herdr-agent: not a Claude conversation id; nothing changed"
  pane_do "$pane" 'herdr-agent resume claude ../y --bogus' 'nothing changed' > /dev/null
  check "a bad id wins over a bad option: the same line, nothing written" test "$(pane_screen "$pane" | grep -c 'not a Claude conversation id')" = 2
  pane_do "$pane" "herdr-agent resume claude $A --profile default extra" 'usage: herdr-agent resume' > /dev/null
  check "extra arguments after --profile X print the usage line" shows "$pane" "herdr-agent: usage: herdr-agent resume claude <id> \\" "  [--profile default|<label>|<folder>]"
  check "no Claude started, and no account changed" \
    test "$(wc -l < "$T/calls.jsonl")" = "$before" -a "$(jq -c '[.claude_config,.recorded]' "$(record_file "$A")")" = "$cfgA" -a \
    "$(jq -c '[.claude_config,.recorded]' "$(record_file "$B")")" = "$cfgB"
  check "no record was made for ../x" test "$(ls "$T/state/herdr-agent/claude-accounts" | grep -c x)" = 0
}


INSTALL=${RBF_TEST_INSTALL:-$REPO/rbf/scripts/install-rbf.sh}
# an older herdr-agent tree (bin/herdr-agent, share/herdr-agent/) to prove a new note still parses, and what today's code does
OLD_TREE=${RBF_TEST_OLD_TREE:-}
tab_id() { uuidgen | tr 'a-f' 'A-F'; }
# three conversations running with the hook off, so nothing is recorded: D unset, E on profileB, F with an API key
start_three() {
  start_typed "$(tab_id)" HERDR_AGENT_TEST_NO_HOOK=1 && D=$CID
  start_typed "$(tab_id)" HERDR_AGENT_TEST_NO_HOOK=1 CLAUDE_CONFIG_DIR="$T/profileB" && E=$CID
  start_typed "$(tab_id)" HERDR_AGENT_TEST_NO_HOOK=1 ANTHROPIC_API_KEY=sentinel-never-store && F=$CID
  [ -n "${D:-}" ] && [ -n "${E:-}" ] && [ -n "${F:-}" ]
}
accounts_dir() { echo "$T/state/herdr-agent/claude-accounts"; }
count_records() { ls "$(accounts_dir)" 2> /dev/null | grep -c json; }
settings() { echo "$T/home/.claude/settings.json"; }

case_install_notty() { # the install with no terminal never waits, and --dry-run writes nothing (34 S4, 41 S9)
  local D E F rc
  start_three || return
  local before
  before=$(sha "$(settings)")
  lane "$INSTALL" --herdr-agent --dry-run > "$T/dry.out" 2>&1
  check "--dry-run plans the accounts row and the hook row" \
    grep -qF -- "  accounts       would ask about 3 running conversations" "$T/dry.out" +++ \
    grep -qF -- "  claude hook    would add one SessionStart entry" "$T/dry.out"
  check "--dry-run ends its plan with the same run-once lines a run with no terminal prints" \
    grep -qF -- "⚠ 3 running Claude conversations have no saved account." "$T/dry.out" +++ \
    grep -qF -- "  Run once, in a terminal: herdr-agent accounts" "$T/dry.out"
  check "--dry-run writes nothing: settings.json, records, installed launcher" \
    test "$(sha "$(settings)")" = "$before" -a "$(count_records)" = 0 -a ! -e "$T/home/.local/bin/herdr-agent"
  lane /usr/bin/perl -e 'alarm 120; exec @ARGV' "$INSTALL" --herdr-agent < /dev/null > "$T/install.out" 2>&1
  rc=$?
  check "the install finishes before its alarm (status $rc, not 142)" test "$rc" = 0 -o "$rc" = 3
  check "no account record was written" test "$(count_records)" = 0
  check "it prints the two no-terminal lines with n = 3" \
    grep -qF -- "⚠ 3 running Claude conversations have no saved account." "$T/install.out" +++ \
    grep -qF -- "  Run once, in a terminal: herdr-agent accounts" "$T/install.out"
  check "the hook entry was added once, behind a backup" \
    test "$(jq '[.hooks.SessionStart[].hooks[].command | select(contains("herdr-agent/hook-session"))] | length' "$(settings)")" = 1 -a \
    "$(ls "$T/home/.claude" | grep -c 'settings.json.bak-herdr-agent-')" = 1
  check "no sentinel in state or the server log" \
    test "$(grep -rc sentinel-never-store "$T/state" "$T/server.log" 2> /dev/null | grep -vc ':0$')" = 0
}

case_install_tty() { # in a terminal the install asks, and saves your answers (34 S4, 41 S9)
  local D E F rc
  start_three || return
  TTY_TIMEOUT=100 lane /usr/bin/python3 "$T/ptydrive.py" --on '; or d' '\n' --on '; or d' 'd\n' --on '; or d' '\n' -- \
    "$INSTALL" --herdr-agent > "$T/install-tty.out" 2>&1
  rc=$?
  check "exit status 0" test "$rc" = 0
  check "the question shows what each runs on now" \
    grep -qF -- "now on default" "$T/install-tty.out" +++ grep -qF -- "now on profileB" "$T/install-tty.out" +++ \
    grep -qF -- "now on unknown" "$T/install-tty.out" +++ grep -qF -- "Enter skips; or d" "$T/install-tty.out"
  check "D is unset/confirmed, E was corrected to unset/confirmed, F is unknown/skipped" \
    test "$(jq -c '[.claude_config.kind, .recorded]' "$(accounts_dir)/$D.json")" = '["unset","confirmed"]' -a \
    "$(jq -c '[.claude_config.kind, .recorded]' "$(accounts_dir)/$E.json")" = '["unset","confirmed"]' -a \
    "$(jq -c '[.claude_config.kind, .claude_config.reason, .recorded]' "$(accounts_dir)/$F.json")" = '["unknown","skipped","confirmed"]'
  check "the one result line, then the singular skip line" \
    grep -qF -- "✓ saved 2 accounts; they apply from the next restart" "$T/install-tty.out" +++ \
    grep -qF -- "⚠ 1 skipped; it comes back as a shell after a restart." "$T/install-tty.out" +++ \
    grep -qF -- "  Ask again: herdr-agent accounts" "$T/install-tty.out"
  check "the folder is 0700 and each record 0600" \
    test "$(stat -f %Lp "$(accounts_dir)")" = 700 -a "$(stat -f %Lp "$(accounts_dir)/$D.json")" = 600
  check "no sentinel in state, the server log or the output" \
    test "$(grep -rc sentinel-never-store "$T/state" "$T/server.log" "$T/install-tty.out" 2> /dev/null | grep -vc ':0$')" = 0
}

case_install_interrupt() { # Ctrl-C keeps what was answered, exits 3, and names the retry (34 S14)
  local D E F rc
  start_typed "$(tab_id)" HERDR_AGENT_TEST_NO_HOOK=1 && D=$CID
  start_typed "$(tab_id)" HERDR_AGENT_TEST_NO_HOOK=1 CLAUDE_CONFIG_DIR="$T/profileB" && E=$CID
  TTY_TIMEOUT=100 lane /usr/bin/python3 "$T/ptydrive.py" --on '; or d' '\n' --on '; or d' '\x03' -- \
    "$INSTALL" --herdr-agent > "$T/install-int.out" 2>&1
  rc=$?
  check "exit status 3" test "$rc" = 3
  check "D is saved and E has no record" test -f "$(accounts_dir)/$D.json" -a ! -f "$(accounts_dir)/$E.json"
  check "the stopped lines, singular" \
    grep -qF -- "⚠ question stopped: 1 account saved, 1 still unknown" "$T/install-int.out" +++ \
    grep -qF -- "  Ask again: herdr-agent accounts" "$T/install-int.out"
  # a stop before the question (an interrupt after the swap) names the same retry
  out=$(lane RBF_INSTALL_SOURCE_ONLY=1 /bin/bash -c ". \"$INSTALL\"; ha_interrupted_installed" 2>&1)
  rc=$?
  check "an interrupt before the question ends with the finish row and status 3" \
    test "$rc" = 3 +++ test "$(printf '%s\n' "$out" | grep -c '^finish       herdr-agent accounts$')" = 1
  check "no false 'not checked' line, and the finish row names the retry" \
    test "$(grep -c 'not checked' "$T/install-int.out")" = 0 +++ grep -qF -- "finish       herdr-agent accounts" "$T/install-int.out"
}

case_full_install() { # the full install asks before any handoff (34 S13)
  local D rc first handing
  start_typed "$(tab_id)" HERDR_AGENT_TEST_NO_HOOK=1 && D=$CID
  TTY_TIMEOUT=200 lane RBF_INSTALL_PREBUILT="$T/bin/herdr" /usr/bin/python3 "$T/ptydrive.py" --on '; or d' '\n' -- \
    "$INSTALL" > "$T/install-full.out" 2>&1
  rc=$?
  first=$(grep -n 'Which account should' "$T/install-full.out" | head -1 | cut -d: -f1)
  handing=$(grep -n 'handing off' "$T/install-full.out" | head -1 | cut -d: -f1)
  check "the question is asked, and before the first handoff line" test -n "$first" -a -n "$handing" -a "${first:-999}" -lt "${handing:-0}"
  check "the saved line follows the answer" grep -qF -- "✓ saved 1 account; they apply from the next restart" "$T/install-full.out"
  check "D was saved" test -f "$(accounts_dir)/$D.json"
}

case_install_hook() { # the guarded SessionStart entry (34 S10, 41 S10)
  local before real_before
  real_before=$(shasum "$HOME/.claude/settings.json" 2> /dev/null)
  before=$(sha "$(settings)")
  lane "$INSTALL" --herdr-agent --dry-run > "$T/dry.out" 2>&1
  check "--dry-run says it would add the entry and leaves settings.json alone" \
    grep -qF -- "  claude hook    would add one SessionStart entry" "$T/dry.out" +++ test "$(sha "$(settings)")" = "$before"
  lane "$INSTALL" --herdr-agent < /dev/null > "$T/install1.out" 2>&1
  check "the install prints the added line and the backup name" \
    grep -qF -- "✓ SessionStart hook added to ~/.claude/settings.json" "$T/install1.out" +++ \
    grep -q -- "^  backup: settings.json.bak-herdr-agent-[0-9]\{8\}-[0-9]\{6\}$" "$T/install1.out"
  check "the backup is the seed, byte for byte" \
    test "$(sha "$(ls "$T/home/.claude/"settings.json.bak-herdr-agent-* | head -1)")" = "$before"
  check "SessionStart keeps herdr's object and gains one guarded object" \
    test "$(jq -c '[.hooks.SessionStart[0].matcher, (.hooks.SessionStart | length), (.hooks.SessionStart[1].hooks[0].command | contains("herdr-agent/hook-session") and contains("[ -x"))]' "$(settings)")" = '["^(startup|resume|clear|compact|fork)$",2,true]'
  local after1
  after1=$(sha "$(settings)")
  lane "$INSTALL" --herdr-agent < /dev/null > "$T/install2.out" 2>&1
  check "a second install says it's already in and changes nothing" \
    grep -qF -- "✓ SessionStart hook already in ~/.claude/settings.json" "$T/install2.out" +++ test "$(sha "$(settings)")" = "$after1" -a \
    "$(ls "$T/home/.claude/" | grep -c 'settings.json.bak-herdr-agent-')" = 1
  command rm -f -- "$T/home/.local/share/herdr-agent/hook-session"
  rm_ok=$?
  check "with the hook script gone the entry exits 0 and writes nothing" \
    test "$(printf '%s' '{"hook_event_name":"SessionStart","session_id":"11111111-1111-4111-8111-111111111111","source":"startup"}' | lane sh -c "$(jq -r '.hooks.SessionStart[-1].hooks[0].command' "$(settings)")"; echo $?)" = 0 -a "$(count_records)" = 0
  check "the real settings.json is untouched" test "$(shasum "$HOME/.claude/settings.json" 2> /dev/null)" = "$real_before"
}


# the stand-in's process id for a conversation, to signal it
standin_pid() { cat "$T/pid-$1"; }
# make a running stand-in report a new conversation, as /clear does
send_clear() { # send_clear <running id> <new id>
  jq -cn --arg id "$2" '{session_id: $id, source: "clear"}' > "$T/next.json"
  kill -USR1 "$(standin_pid "$1")"
}
# a conversation's process ends, its pane closes
stop_claude() { local id=$1; kill "$(standin_pid "$id")"; poll 10 '[ -z "$(pane_of "$id")" ]' || bad "the pane of $id never closed"; }

case_note_id() { # a typed claude gets its id into the tab's note, and the note follows /clear (41 S1)
  local A N before id0 pid pane
  hold_tab $TAB env CLAUDE_CONFIG_DIR="$T/profileB" "$T/bin/claude"
  poll 15 '[ -f "$(tab_note $TAB)" ]' || { bad "no tab note"; return; }
  id0=$(jq -r .id "$(tab_note $TAB)")
  check "right after the attach the note names no conversation" test -z "$id0"
  poll 15 '[ -n "$(jq -r .id "$(tab_note $TAB)")" ]'
  A=$(last_call | jq -r .id)
  check "5 s later the note holds the conversation's id" test "$(jq -r .id "$(tab_note $TAB)")" = "$A"
  N=$(newid)
  send_clear "$A" "$N"
  poll 10 '[ "$(jq -r .id "$(tab_note $TAB)")" = "$N" ]'
  check "after /clear the note holds the new id" test "$(jq -r .id "$(tab_note $TAB)")" = "$N"
  check "the new id has a record from that Claude's own environment (a first start): profileB" \
    test "$(jq -r .claude_config.value "$(record_file "$N")")" = "$T/profileB"
  # a pane note whose workspace field is empty (surface TAB TAB pid): zsh `read` would merge the tabs.
  # herdr itself keeps the pane's first conversation here: it replaces a Claude session only for a process it detects
  pane=$(pane_of "$A")
  pid=$(cut -f3 "$T/state/herdr-agent/panes/$SESSION.$pane")
  printf '%s\t\t%s\n' "$TAB" "$pid" > "$T/state/herdr-agent/panes/$SESSION.$pane"
  local M
  M=$(newid)
  send_clear "$A" "$M"
  poll 10 '[ "$(jq -r .id "$(tab_note $TAB)")" = "$M" ]'
  check "an empty workspace field in the pane note still finds the tab" test "$(jq -r .id "$(tab_note $TAB)")" = "$M"
  check "the note keeps v1's shape" test "$(jq -c 'keys' "$(tab_note $TAB)")" = '["agent","claude_config","id","pane","session","terminal_id","version"]'
}

case_attach_restore() { # a Claude tab only reattaches (34 S8, 41 S2, S5)
  local A pane calls0 note2 note3 note4 rc out
  hold_tab $TAB "$T/bin/claude"
  poll 15 '[ -f "$(tab_note $TAB)" ]'
  poll 15 '[ -n "$(jq -r .id "$(tab_note $TAB)")" ]'
  A=$(last_call | jq -r .id)
  poll 15 '[ -n "$(saved_resume "$A")" ]'
  command cp "$(tab_note $TAB)" "$(tab_note $TAB2)"
  restart_server
  poll 20 '[ -n "$(pane_of "$A")" ]'
  poll 15 '[ "$(wc -l < "$T/calls.jsonl")" -ge 2 ]'
  stopped "$A"
  pane=$(pane_of "$A")
  calls0=$(wc -l < "$T/calls.jsonl")
  TTY_TIMEOUT=30 tab $TAB "$CAND/bin/herdr-agent" attach --restore > "$T/restore1.out" 2>&1
  rc=$?
  check "the tab's restore attaches to the one pane holding A and exits 0" \
    test "$rc" = 0 +++ test "$(tail -1 "$T/attaches.jsonl" | jq -r '.[2]')" = "$pane"
  check "the restore starts no Claude" test "$(wc -l < "$T/calls.jsonl")" = "$calls0"
  TTY_TIMEOUT=30 tab $TAB2 "$CAND/bin/herdr-agent" attach --restore > "$T/restore2.out" 2>&1
  rc=$?
  check "a second tab naming A, which the panes note doesn't name, prints 'is in another tab' and exits 1" \
    test "$rc" = 1 +++ grep -qF -- "  is in another tab. Show it here: herdr-agent attach" "$T/restore2.out" +++ grep -qF -- "herdr-agent: Claude conversation $(id8 "$A")" "$T/restore2.out"
  note3=$(tab_id)
  jq --arg id "00000000-0000-4000-8000-000000000000" '.id = $id' "$(tab_note $TAB)" > "$(tab_note $note3)"
  TTY_TIMEOUT=30 tab $note3 "$CAND/bin/herdr-agent" attach --restore > "$T/restore3.out" 2>&1
  rc=$?
  check "a note whose conversation runs nowhere prints 'isn't running' and exits 1" \
    test "$rc" = 1 +++ grep -qF -- "  isn't running in herdr. See what runs: herdr-agent ps" "$T/restore3.out" +++ grep -qF -- "  Show one here: herdr-agent attach" "$T/restore3.out"
  note4=$(tab_id)
  jq '.id = "" | .terminal_id = "t_gone"' "$(tab_note $TAB)" > "$(tab_note $note4)"
  TTY_TIMEOUT=30 tab $note4 "$CAND/bin/herdr-agent" attach --restore > "$T/restore4.out" 2>&1
  rc=$?
  check "a note with no id and a dead terminal says it names no conversation, exit 1" \
    test "$rc" = 1 +++ grep -qF -- "herdr-agent: this tab's note names no Claude conversation." "$T/restore4.out"
  # two panes hold A: a second copy started by hand in a shell pane
  local sp
  sp=$(shell_pane)
  hd pane run "$sp" "claude --resume $A" > /dev/null 2>&1
  poll 15 '[ "$(agent_count "$A")" = 2 ]'
  TTY_TIMEOUT=30 tab $TAB "$CAND/bin/herdr-agent" attach --restore > "$T/restore5.out" 2>&1
  rc=$?
  check "two panes holding A: 'runs in 2 herdr panes', exit 1, nothing attached" \
    test "$rc" = 1 +++ grep -qF -- "  runs in 2 herdr panes. Show one: herdr-agent attach" "$T/restore5.out" +++ test "$(tail -1 "$T/attaches.jsonl" | jq -r '.[2]')" = "$pane"
}

case_restore_server() { # the restore starts the session's server, and a removed session is left alone (41 S3, S11)
  local A pane rc calls0
  hold_tab $TAB "$T/bin/claude"
  poll 15 '[ -n "$(jq -r .id "$(tab_note $TAB)" 2>/dev/null)" ]'
  A=$(last_call | jq -r .id)
  poll 15 '[ -n "$(saved_resume "$A")" ]'
  calls0=$(wc -l < "$T/calls.jsonl")
  lane_stop_server
  TTY_TIMEOUT=40 tab $TAB "$CAND/bin/herdr-agent" attach --restore > "$T/restore1.out" 2>&1
  rc=$?
  pane=$(pane_of "$A")
  check "with no server running the restore starts it and attaches to A's pane within 10 s" \
    test "$rc" = 0 +++ test -n "$pane" +++ test "$(tail -1 "$T/attaches.jsonl" | jq -r '.[2]')" = "$pane"
  poll 10 '[ "$(( $(wc -l < "$T/calls.jsonl") - calls0 ))" -ge 1 ]'
  stopped "$A"
  check "the only new Claude is herdr's resume" test "$(( $(wc -l < "$T/calls.jsonl") - calls0 ))" = 1
  lane_stop_server
  hd session delete "$SESSION" > /dev/null 2>&1
  calls0=$(wc -l < "$T/calls.jsonl")
  TTY_TIMEOUT=40 tab $TAB "$CAND/bin/herdr-agent" attach --restore > "$T/restore2.out" 2>&1
  rc=$?
  check "a removed session prints 'isn't running', exits 1, and starts no server" \
    test "$rc" = 1 +++ grep -qF -- "  isn't running in herdr. See what runs: herdr-agent ps" "$T/restore2.out" +++ \
    test "$(real_sessions | jq -r --arg s "$SESSION" '[.sessions[] | select(.name == $s)] | length')" = 0 +++ \
    test ! -d "$T/config/herdr/sessions/$SESSION" +++ test "$(wc -l < "$T/calls.jsonl")" = "$calls0"
}

case_hand_attached() { # a pane attached by hand comes back too: no unrecorded account stops it (41 S4)
  local sp A rc pane
  sp=$(shell_pane)
  hd pane run "$sp" claude > /dev/null 2>&1
  poll 15 '[ "$(wc -l < "$T/calls.jsonl")" -ge 1 ]'
  A=$(last_call | jq -r .id)
  poll 15 '[ -n "$(saved_resume "$A")" ]'
  hold_tab $TAB2 "$CAND/bin/herdr-agent" attach "$SESSION" "$sp"
  poll 15 '[ -f "$(tab_note $TAB2)" ]'
  poll 30 '[ "$(jq -r .id "$(tab_note $TAB2)")" = "$A" ]'
  check "the note holds the conversation's id" test "$(jq -r .id "$(tab_note $TAB2)")" = "$A"
  restart_server
  poll 20 '[ -n "$(pane_of "$A")" ]'
  stopped "$A"
  pane=$(pane_of "$A")
  TTY_TIMEOUT=30 tab $TAB2 "$CAND/bin/herdr-agent" attach --restore > "$T/restore.out" 2>&1
  rc=$?
  check "the second tab's restore attaches to the conversation's pane" \
    test "$rc" = 0 +++ test "$(tail -1 "$T/attaches.jsonl" | jq -r '.[2]')" = "$pane"
  check "no line mentions an account" test "$(grep -ci account "$T/restore.out")" = 0
}

case_hook_rules() { # the hook writes only what its rules allow (34 S11)
  local A N sp calls0 before_rec before_note before_cmd Q
  hold_tab $TAB env CLAUDE_CONFIG_DIR="$T/profileB" "$T/bin/claude"
  poll 15 '[ -n "$(jq -r .id "$(tab_note $TAB)" 2>/dev/null)" ]'
  A=$(last_call | jq -r .id)
  poll 15 '[ -n "$(saved_resume "$A")" ]'
  restart_server
  poll 20 '[ -n "$(pane_of "$A")" ]'
  poll 15 '[ "$(wc -l < "$T/calls.jsonl")" -ge 2 ]'
  stopped "$A"
  N=$(newid)
  send_clear "$A" "$N"
  poll 10 '[ -f "$(record_file "$N")" ]'
  check "in a pane herdr resumed, /clear writes the new id as explicit profileB (a first start)" \
    test "$(jq -c '[.claude_config.kind, .claude_config.value, .recorded]' "$(record_file "$N")")" = "[\"explicit\",\"$T/profileB\",\"session-start\"]"
  # an unmarked resume never writes: typed inside a pane (through launch), and herdr's own, bypassing it
  sp=$(shell_pane)
  local U U2
  U=$(newid)
  hd pane run "$sp" "claude --resume $U" > /dev/null 2>&1
  poll 15 '[ "$(agent_count "$U")" = 1 ]'
  hooked "$U"
  check "claude --resume U typed in a pane, with no record for U, writes none" test ! -f "$(record_file "$U")"
  U2=$(newid)
  sp=$(shell_pane)
  hd pane run "$sp" "$T/standin/claude --resume $U2" > /dev/null 2>&1
  poll 15 '[ "$(agent_count "$U2")" = 1 ]'
  hooked "$U2"
  check "herdr's own claude --resume U2 writes none" test ! -f "$(record_file "$U2")"
  # a nested or -p Claude changes nothing for the pane it inherited
  before_rec=$(sha "$(record_file "$A")")
  before_note=$(sha "$(tab_note $TAB)")
  calls0=$(wc -l < "$T/calls.jsonl")
  kill -USR2 "$(standin_pid "$A")"
  poll 30 '[ -n "$(tail -n +$((calls0 + 1)) "$T/calls.jsonl" | jq -r "select(.argv | index(\"-p\")) | .id" | head -1)" ]'
  Q=$(tail -n +$((calls0 + 1)) "$T/calls.jsonl" | jq -r 'select(.argv | index("-p")) | .id' | head -1)
  hooked "$Q"
  check "a nested claude -p ran inside N's pane (the test is real)" test -n "$Q"
  check "it changed no record, no tab note, and reported no resume command for itself" \
    test "$(sha "$(record_file "$A")")" = "$before_rec" +++ test "$(sha "$(tab_note $TAB)")" = "$before_note" +++ \
    test ! -f "$(record_file "${Q:-none}")" +++ \
    test "$(jq -c --arg q "${Q:-none}" '[.. | objects | .agent_resume?.argv? // empty | select(index($q))] | length' "$(session_json)")" = 0
  echo '--model x' > "$T/nested-args"
  calls0=$(wc -l < "$T/calls.jsonl")
  kill -USR2 "$(standin_pid "$A")"
  poll 30 '[ "$(wc -l < "$T/calls.jsonl")" -gt "$calls0" ]'
  Q=$(tail -n +$((calls0 + 1)) "$T/calls.jsonl" | jq -r '.id' | head -1)
  hooked "$Q"
  check "a Claude nested in the pane's Claude, not -p, ran" test -n "$Q"
  check "it wrote no record for itself" test ! -f "$(record_file "${Q:-none}")"
  check "it changed no record of the pane's conversation and no tab note" \
    test "$(sha "$(record_file "$A")")" = "$before_rec" +++ test "$(sha "$(tab_note $TAB)")" = "$before_note"
  # herdr's own hook (not ours) may take a nested Claude's session for the pane, so the pane's own command can move;
  # what ours must not do is report a command for the nested conversation
  check "it reported no resume command for itself" \
    test "$(jq -c --arg q "${Q:-none}" '[.. | objects | .agent_resume?.argv? // empty | select(index($q))] | length' "$(session_json)")" = 0
  # claude -p alone in a fresh pane
  sp=$(shell_pane)
  calls0=$(wc -l < "$T/calls.jsonl")
  hd pane run "$sp" "claude -p hi" > /dev/null 2>&1
  poll 15 '[ "$(wc -l < "$T/calls.jsonl")" -gt "$calls0" ]'
  Q=$(last_call | jq -r .id)
  hooked "$Q"
  check "claude -p alone in a pane writes no record" test ! -f "$(record_file "$Q")"
}

case_typed_writes() { # only a launch you type replaces the record (34 S9)
  local A R sp sha0
  start_typed $TAB && A=$CID || return
  stop_claude "$A"
  # typed in a cmux tab, with another account, the conversation not running: replaces
  TTY_TIMEOUT=30 tab $TAB2 env CLAUDE_CONFIG_DIR="$T/profileB" "$T/bin/claude" --resume "$A" > "$T/typed.out" 2>&1
  poll 15 '[ "$(jq -r .claude_config.kind "$(record_file "$A")")" = explicit ]'
  check "a typed claude --resume A on another account replaces the record: explicit profileB" \
    test "$(jq -r .claude_config.value "$(record_file "$A")")" = "$T/profileB"
  sha0=$(sha "$(record_file "$A")")
  # cmux's replay of the same launch, with the conversation running: attaches, writes nothing
  TTY_TIMEOUT=30 tab $TAB2 env CMUX_AGENT_RESTORE_LAUNCH="claude:$A" CLAUDE_CONFIG_DIR="$T/profileC" "$T/bin/claude" --resume "$A" > "$T/replay.out" 2>&1
  check "a replay leaves the record byte-identical" test "$(sha "$(record_file "$A")")" = "$sha0"
  restart_server
  poll 20 '[ -n "$(pane_of "$A")" ]'
  stopped "$A"
  check "a restart (herdr's resume through the verb) leaves it byte-identical" test "$(sha "$(record_file "$A")")" = "$sha0"
  TTY_TIMEOUT=30 tab $TAB2 "$CAND/bin/herdr-agent" attach --restore > "$T/restore.out" 2>&1
  check "an attach --restore leaves it byte-identical" test "$(sha "$(record_file "$A")")" = "$sha0"
  # typed inside a herdr pane: unmarked, never replaces
  stop_claude "$A"
  sp=$(shell_pane)
  command rm -f "$T/hooked-$A"
  hd pane run "$sp" "CLAUDE_CONFIG_DIR=$T/profileC claude --resume $A" > /dev/null 2>&1
  poll 15 '[ -n "$(pane_of "$A")" ]'
  hooked "$A"
  check "a resume typed inside a herdr pane leaves it byte-identical" test "$(sha "$(record_file "$A")")" = "$sha0"
  stop_claude "$A"
  pane_do "$sp" "herdr-agent resume claude $A --profile default" 'Claude' > /dev/null
  poll 15 '[ "$(jq -r .claude_config.kind "$(record_file "$A")")" = unset ]'
  check "herdr-agent resume claude A --profile default sets it back to unset" \
    test "$(jq -c '[.claude_config.kind, .recorded]' "$(record_file "$A")")" = '["unset","confirmed"]'
}

case_replay_refusal() { # a replay with nothing to show refuses; a typed resume of a running conversation says so (34 S12, 41 S11)
  local A rc calls0 sha0
  start_typed $TAB && A=$CID || return
  sha0=$(sha "$(record_file "$A")")
  calls0=$(wc -l < "$T/calls.jsonl")
  TTY_TIMEOUT=30 tab $TAB2 env CLAUDE_CONFIG_DIR="$T/profileB" "$T/bin/claude" --resume "$A" > "$T/typed.out" 2>&1
  rc=$?
  check "a typed resume on another profile of a running conversation prints the notice and attaches" \
    test "$rc" = 0 +++ grep -qF -- "  default; showing it here. To switch accounts," "$T/typed.out" +++ grep -qF -- "  is already running on its recorded account," "$T/typed.out" +++ \
    grep -qF -- "  exit it first, then run your command again." "$T/typed.out" +++ test "$(tail -1 "$T/attaches.jsonl" | jq -r '.[2]')" = "$(pane_of "$A")"
  check "it starts nothing and changes no record" test "$(wc -l < "$T/calls.jsonl")" = "$calls0" +++ test "$(sha "$(record_file "$A")")" = "$sha0"
  lane_stop_server
  hd session delete "$SESSION" > /dev/null 2>&1
  TTY_TIMEOUT=30 tab $TAB2 env CMUX_AGENT_RESTORE_LAUNCH="claude:$A" "$T/bin/claude" --resume "$A" > "$T/refusal.out" 2>&1
  rc=$?
  check "a replay for a removed session refuses with the recorded account's command, exit 1" \
    test "$rc" = 1 +++ grep -qF -- "  isn't running in herdr, and cmux's restore doesn't" "$T/refusal.out" +++ \
    grep -qF -- "  start it again. Resume it on its recorded account:" "$T/refusal.out" +++ \
    grep -qF -- "      $A \\" "$T/refusal.out" +++ grep -qF -- "      --profile default" "$T/refusal.out"
  check "it started no server and no Claude, and created no session folder" \
    test "$(wc -l < "$T/calls.jsonl")" = "$calls0" +++ test "$(real_sessions | jq -r --arg s "$SESSION" '[.sessions[] | select(.name == $s)] | length')" = 0 +++ \
    test ! -d "$T/config/herdr/sessions/$SESSION"
}

case_replay_advice() { # the refusal's advice works from the tab (34 S15)
  local A rc
  start_typed $TAB env CLAUDE_CONFIG_DIR="$T/profileB" && A=$CID || return
  lane_stop_server
  hd session delete "$SESSION" > /dev/null 2>&1
  TTY_TIMEOUT=30 tab $TAB2 env CMUX_AGENT_RESTORE_LAUNCH="claude:$A" "$T/bin/claude" --resume "$A" > "$T/refusal.out" 2>&1
  check "the refusal names the recorded account: --profile profileB" grep -qF -- "      --profile profileB" "$T/refusal.out"
  : > "$T/wrapper.jsonl"
  local calls0
  calls0=$(wc -l < "$T/calls.jsonl")
  TTY_TIMEOUT=40 tab $TAB2 env PATH="$T/cmux-cli-shims:$T/bin:/usr/bin:/bin:/usr/sbin:/sbin" "$T/bin/herdr-agent" resume claude "$A" --profile profileB > "$T/advice.out" 2>&1
  rc=$?
  poll 15 '[ "$(wc -l < "$T/calls.jsonl")" -gt "$calls0" ]'
  check "the command went through the wrapper once" test "$(jq -c 'select(index("--resume"))' "$T/wrapper.jsonl" | wc -l | tr -d ' ')" = 1
  check "exactly one pane opened: one Claude, on profileB, typed, with cmux's settings" \
    test "$(( $(wc -l < "$T/calls.jsonl") - calls0 ))" = 1 +++ \
    test "$(last_call | jq -c '[.config, .env.HERDR_AGENT_LAUNCH_KIND, (.argv | index("--settings") != null), (.argv | index("--resume") != null)]')" = "[\"$T/profileB\",\"typed\",true,true]"
  poll 15 '[ -n "$(pane_of "$A")" ]'
  check "the observer attached the tab to it" test -n "$(pane_of "$A")" +++ test "$(tail -1 "$T/attaches.jsonl" | jq -r '.[2]')" = "$(pane_of "$A")"
  poll 10 '[ "$(jq -r .recorded "$(record_file "$A")")" = session-start ]'
  check "the record is profileB from a typed session start" \
    test "$(jq -c '[.claude_config.value, .recorded]' "$(record_file "$A")")" = "[\"$T/profileB\",\"session-start\"]"
}

case_install_notes() { # the install fills the empty note ids it can prove (41 S6)
  local D live dead before_dead sp
  start_typed $TAB HERDR_AGENT_TEST_NO_HOOK=1 && D=$CID || return
  sp=$(pane_of "$D")
  local term
  term=$(terminal_of "$sp")
  mkdir -p "$T/state/herdr-agent/tabs"
  live=$(tab_id)
  dead=$(tab_id)
  jq -cn --arg p "$sp" --arg t "$term" '{version:1,session:"rbf-probe",pane:$p,terminal_id:$t,agent:"claude",id:"",claude_config:{kind:"unset"}}' > "$(tab_note $live)"
  jq -cn '{version:1,session:"rbf-probe",pane:"w9:p9",terminal_id:"t_made_up",agent:"claude",id:"",claude_config:{kind:"unset"}}' > "$(tab_note $dead)"
  chmod 600 "$(tab_note $live)" "$(tab_note $dead)"
  before_dead=$(sha "$(tab_note $dead)")
  lane "$INSTALL" --herdr-agent < /dev/null > "$T/install.out" 2>&1
  check "the note with a live terminal got the pane's id" test "$(jq -r .id "$(tab_note $live)")" = "$D"
  check "the note whose terminal is gone is byte-identical" test "$(sha "$(tab_note $dead)")" = "$before_dead"
  # two notes can be proved: the one written above and the tab that started D (its note was made at the attach, before herdr knew the id)
  check "the install log counts the two notes it could prove, and the screen shows no count" \
    grep -q 'claude-prep: reported [0-9]* filled 2$' "$T/home/Library/Logs/herdr-rbf-install.log" +++ test "$(grep -c 'filled' "$T/install.out")" = 0
  check "the install reported the pane's resume command" test -n "$(poll 10 '[ -n "$(saved_resume "$D")" ]' && saved_resume "$D")"
  if [ -x "$OLD_TREE/bin/herdr-agent" ]; then
    ln -sf "$OLD_TREE/bin/herdr-agent" "$T/bin/herdr-agent-old"
    TTY_TIMEOUT=30 tab "$live" "$OLD_TREE/bin/herdr-agent" attach --restore > "$T/old.out" 2>&1
    check "the old launcher still parses and attaches the rewritten note" test "$(tail -1 "$T/attaches.jsonl" | jq -r '.[2]')" = "$sp"
  fi
}


case_skipped_shell() { # a conversation you skip comes back as a shell its tab still finds (41 S9, S5)
  local G pane rc sp
  hold_tab $TAB env HERDR_AGENT_TEST_NO_HOOK=1 "$T/bin/claude"
  poll 15 '[ "$(wc -l < "$T/calls.jsonl")" -ge 1 ]'
  G=$(last_call | jq -r .id)
  poll 15 '[ -n "$(pane_of "$G")" ]'
  TTY_TIMEOUT=100 lane /usr/bin/python3 "$T/ptydrive.py" --on '; or d' 's\n' -- "$INSTALL" --herdr-agent > "$T/install-tty.out" 2>&1
  check "G is recorded unknown/skipped" \
    test "$(jq -c '[.claude_config.kind, .claude_config.reason]' "$(accounts_dir)/$G.json")" = '["unknown","skipped"]'
  poll 10 '[ -n "$(saved_resume "$G")" ]'
  restart_server
  pane=$(hd pane list | jq -r '.result.panes[0].pane_id')
  poll 30 'pane_screen "$pane" | grep -qF "account you want:"'
  check "after the restart G's pane is a shell showing the no-record line" shows "$pane" "$(head_line "$G")" \
    "  didn't restart: no saved account. Resume it on the" "      $G \\"
  TTY_TIMEOUT=30 tab $TAB "$CAND/bin/herdr-agent" attach --restore > "$T/restore.out" 2>&1
  rc=$?
  check "the tab's restore attaches to that shell pane, found by the record's last pane" \
    test "$rc" = 0 +++ test "$(tail -1 "$T/attaches.jsonl" | jq -r '.[2]')" = "$pane"
  check "the tab's note still names G after that attach" test "$(jq -r .id "$(tab_note $TAB)")" = "$G"
  # a second restart: the shell pane has no conversation id left, and the tab must still find it
  restart_server
  pane=$(hd pane list | jq -r '.result.panes[0].pane_id')
  poll 30 'pane_screen "$pane" | grep -qF "account you want:"'
  TTY_TIMEOUT=30 tab $TAB "$CAND/bin/herdr-agent" attach --restore > "$T/restore2.out" 2>&1
  rc=$?
  check "after a second restart the tab still finds the shell pane" \
    test "$rc" = 0 +++ test "$(tail -1 "$T/attaches.jsonl" | jq -r '.[2]')" = "$pane"
}


case_surface() { # a restored pane with a tab note gets its tab's id, so cmux's guarded hooks run; one with none changes nothing
  local A B sp calls0 mine theirs
  hold_tab $TAB "$T/bin/claude"
  poll 15 '[ -n "$(jq -r .id "$(tab_note $TAB)" 2>/dev/null)" ]'
  A=$(last_call | jq -r .id)
  poll 15 '[ -n "$(saved_resume "$A")" ]'
  sp=$(shell_pane)
  hd pane run "$sp" claude > /dev/null 2>&1
  poll 15 '[ "$(wc -l < "$T/calls.jsonl")" -ge 2 ]'
  B=$(last_call | jq -r .id)
  poll 15 '[ -n "$(saved_resume "$B")" ]'
  : > "$T/cmux-hooks.jsonl"
  calls0=$(wc -l < "$T/calls.jsonl")
  restart_server
  poll 20 '[ "$(wc -l < "$T/calls.jsonl")" -ge $((calls0 + 2)) ]'
  stopped "$A"; stopped "$B"
  poll 30 '[ -s "$T/cmux-hooks.jsonl" ]'
  mine=$(tail -n +$((calls0 + 1)) "$T/calls.jsonl" | jq -c --arg a "$A" 'select(.argv | index($a)) | .env.CMUX_SURFACE_ID')
  theirs=$(tail -n +$((calls0 + 1)) "$T/calls.jsonl" | jq -c --arg b "$B" 'select(.argv | index($b)) | .env.CMUX_SURFACE_ID')
  check "the pane a tab showed gets that tab's id; the pane no tab showed gets none" \
    test "$mine" = "\"$TAB\"" +++ test "$theirs" = null
  check "the tab's socket, recorded at its typed launch, comes back too; the other pane gets none" \
    test "$(tail -n +$((calls0 + 1)) "$T/calls.jsonl" | jq -c --arg a "$A" 'select(.argv | index($a)) | .env.CMUX_SOCKET_PATH')" = "\"$T/cmux.sock\"" +++ \
    test "$(jq -r .socket "$T/cmux-hooks.jsonl")" = "$T/cmux.sock"
  check "the Stop hook of cmux's settings reached cmux, naming the tab, once" \
    test "$(jq -c '.surface' "$T/cmux-hooks.jsonl" | tr '\n' ' ')" = "\"$TAB\" "
}


case_accounts_cmux() { # an answer saved by `accounts` remembers its cmux, so the restored pane's hooks reach it
  local A calls0
  hold_tab $TAB env HERDR_AGENT_TEST_NO_HOOK=1 "$T/bin/claude"
  poll 15 '[ "$(wc -l < "$T/calls.jsonl")" -ge 1 ]'
  A=$(last_call | jq -r .id)
  poll 15 '[ -n "$(pane_of "$A")" ]'
  lane herdr-agent claude-prep > /dev/null 2>&1
  poll 10 '[ -n "$(saved_resume "$A")" ]'
  TTY_TIMEOUT=60 lane CMUX_BUNDLED_CLI_PATH="$T/bin/cmux" CMUX_SOCKET_PATH="$T/cmux.sock" /usr/bin/python3 "$T/ptydrive.py" \
    --on '; or d' '\n' -- "$T/bin/herdr-agent" accounts > "$T/accounts.out" 2>&1
  check "the saved record carries the cmux program and socket of the tab that asked" \
    test "$(jq -c '[.recorded, .cmux_cli, .cmux_socket]' "$(record_file "$A")")" = "[\"confirmed\",\"$T/bin/cmux\",\"$T/cmux.sock\"]"
  : > "$T/cmux-hooks.jsonl"
  calls0=$(wc -l < "$T/calls.jsonl")
  restart_server
  poll 20 '[ "$(wc -l < "$T/calls.jsonl")" -gt "$calls0" ]'
  stopped "$A"
  poll 30 '[ -s "$T/cmux-hooks.jsonl" ]'
  check "the restored pane gets the tab and the socket, and its Stop hook reaches cmux by them" \
    test "$(last_call | jq -c '[.env.CMUX_SURFACE_ID, .env.CMUX_SOCKET_PATH]')" = "[\"$TAB\",\"$T/cmux.sock\"]" +++ \
    test "$(jq -c '[.surface, .socket]' "$T/cmux-hooks.jsonl" | head -1)" = "[\"$TAB\",\"$T/cmux.sock\"]"
  # a recorded socket that isn't live is not exported
  rm -f "$T/cmux.sock"
  : > "$T/cmux-hooks.jsonl"
  calls0=$(wc -l < "$T/calls.jsonl")
  restart_server
  poll 20 '[ "$(wc -l < "$T/calls.jsonl")" -gt "$calls0" ]'
  stopped "$A"
  check "a dead socket is not exported" test "$(last_call | jq -c '.env.CMUX_SOCKET_PATH')" = null
}

case_seq() { # our report's sequence number is a sane time_ns, and a herdr-style report can't clear its command
  local A pane now seq before
  start_typed $TAB && A=$CID || return
  pane=$(pane_of "$A")
  now=$(python3 -c 'import time; print(time.time_ns())')
  seq=$(zsh -f -c 'zmodload zsh/datetime; eval "$(sed "/^case \$invoked in/,\$d" "$1")"; report_seq' x "$CAND/bin/herdr-agent")
  check "report_seq is 19 digits, about 5 s after now" \
    test "${#seq}" = 19 +++ test "$seq" -ge $((now + 4000000000)) +++ test "$seq" -le $((now + 7000000000))
  before=$(saved_resume "$A")
  hd pane report-agent-session "$pane" --source herdr:claude --agent claude \
    --seq "$(python3 -c 'import time; print(time.time_ns())')" --agent-session-id "$A" > /dev/null 2>&1
  hd pane list > /dev/null 2>&1   # herdr answers requests in order: the report is done by now
  check "a herdr-style report for the same pane and session leaves the saved command unchanged" \
    test -n "$before" +++ test "$(saved_resume "$A")" = "$before"
}


case_default_session() { # herdr leaves HERDR_SESSION out of its default session: the resume command is still kept
  local A
  start_typed $TAB && A=$CID || return
  check "the stand-in saw no HERDR_SESSION (herdr's default session)" test "$(calls_for_id "$A" | jq -c '.env.HERDR_SESSION')" = null
  check "herdr keeps herdr-agent's resume command for a Claude in the default session" \
    test "$(saved_resume "$A")" = "[\"herdr-agent\",\"resume\",\"claude\",\"$A\"]"
  check "its record exists and its tab note follows the conversation" \
    test -f "$(record_file "$A")" +++ test "$(jq -r .id "$(tab_note $TAB)")" = "$A"
  restart_server
  poll 20 '[ "$(agent_count "$A")" = 1 ]'
  stopped "$A"
  check "after a restart it comes back once, through the verb" \
    test "$(agent_count "$A")" = 1 +++ test "$(last_call | jq -r .env.HERDR_AGENT_LAUNCH_KIND)" = resume
}
calls_for_id() { jq -c --arg id "$1" 'select(.id == $id)' "$T/calls.jsonl" | tail -1; }

case_unreadable() { # a session that doesn't answer hides conversations: never the all-clear, and the install says so
  local A pid rc
  start_typed $TAB && A=$CID || return
  (lane herdr --session "$WEDGE" server > "$T/wedge.log" 2>&1 &)
  poll 15 'lane herdr --session "$WEDGE" workspace list'
  pid=$(pgrep -f "session $WEDGE server" | head -1)
  kill -STOP "$pid"
  TTY_TIMEOUT=60 lane HERDR_AGENT_TIMEOUT=3 /usr/bin/python3 "$T/ptydrive.py" -- "$T/bin/herdr-agent" accounts > "$T/accounts.out" 2>&1
  rc=$?
  check "accounts names the session it couldn't read, never the all-clear, and exits 4" \
    test "$rc" = 4 +++ grep -qF -- "⚠ no answer from herdr's session $WEDGE." "$T/accounts.out" +++ grep -qF -- "  Its conversations weren't asked about." "$T/accounts.out" +++ grep -qF -- "  Ask again: herdr-agent accounts" "$T/accounts.out" +++ test "$(grep -c '✓ every running' "$T/accounts.out")" = 0
  lane HERDR_AGENT_TIMEOUT=3 "$T/bin/herdr-agent" accounts --count > "$T/count.out" 2>&1
  rc=$?
  check "accounts --count prints what it saw and exits 4" test "$rc" = 4 +++ test "$(head -1 "$T/count.out")" = 0
  lane "$INSTALL" --herdr-agent < /dev/null > "$T/install.out" 2>&1
  check "the install with no terminal prints its run-once line, not silence" \
    grep -qF -- "  Run once, in a terminal: herdr-agent accounts" "$T/install.out" +++ grep -qF -- "couldn't read every herdr session" "$T/install.out"
  lane HERDR_AGENT_TIMEOUT=3 "$INSTALL" --herdr-agent --dry-run > "$T/dry.out" 2>&1
  check "--dry-run says a session didn't answer" grep -qF -- "  accounts       no answer from some herdr sessions;" "$T/dry.out"
  check "no record was written for a conversation it couldn't see" test "$(count_records)" = 1
  kill -CONT "$pid"
  lane herdr --session "$WEDGE" server stop > /dev/null 2>&1
}

case_replay_stopped() { # the real post-reboot replay: stopped server, cmux's token (34 S2 with the token, ER6)
  local A pane sha0 calls0 rc B
  start_typed $TAB && A=$CID || return
  sha0=$(sha "$(record_file "$A")")
  command cp "$(tab_note $TAB)" "$(tab_note $TAB2)"
  lane_stop_server
  calls0=$(wc -l < "$T/calls.jsonl")
  TTY_TIMEOUT=40 tab $TAB env CMUX_AGENT_RESTORE_LAUNCH="claude:$A" "$T/bin/claude" --resume "$A" > "$T/replay.out" 2>&1
  rc=$?
  poll 15 '[ -n "$(pane_of "$A")" ]'
  pane=$(pane_of "$A")
  poll 30 '[ "$(tail -1 "$T/attaches.jsonl" | jq -r ".[2]")" = "$pane" ]'
  stopped "$A"
  check "the replay attached the tab once, to the restored pane, and exited 0" \
    test "$rc" = 0 +++ test "$(grep -c "\"$pane\"" "$T/attaches.jsonl")" -ge 1 +++ test "$(tail -1 "$T/attaches.jsonl" | jq -r '.[2]')" = "$pane"
  check "one copy: A runs in one pane, started once, by herdr's resume" \
    test "$(agent_count "$A")" = 1 +++ test "$(( $(wc -l < "$T/calls.jsonl") - calls0 ))" = 1 +++ \
    test "$(last_call | jq -r .env.HERDR_AGENT_LAUNCH_KIND)" = resume
  check "the record is unchanged" test "$(sha "$(record_file "$A")")" = "$sha0"
  # a second tab whose note also names A replays it: the tab that attached last keeps the pane
  TTY_TIMEOUT=30 tab $TAB2 env CMUX_AGENT_RESTORE_LAUNCH="claude:$A" "$T/bin/claude" --resume "$A" > "$T/replay2.out" 2>&1
  rc=$?
  check "the other tab is told it's in another tab, exit 1, and takes nothing" \
    test "$rc" = 1 +++ grep -qF -- "  is in another tab. Show it here: herdr-agent attach" "$T/replay2.out" +++ \
    test "$(tail -1 "$T/attaches.jsonl" | jq -r '.[2]')" = "$pane"
}

# a reboot: every tab and the attach in it end, herdr stops, and what cmux saved so far is set aside, so a program
# found saved afterwards is one that start saved
reboot() { # reboot <conversation>
  local id=$1 note
  forget_markers
  command rm -f "$T"/saved-*
  pkill -9 -f "$T/ptydrive.py"
  for note in "$T"/state/herdr-agent/panes/*; do
    poll 10 "! kill -0 $(cut -f3 "$note") 2> /dev/null" || bad "an attach outlived its tab"
  done
  lane_stop_server
  poll 20 '[ "$(copies "$id")" = 0 ]' || bad "a copy of $id outlived the reboot"
}
# every running copy of a conversation: herdr's list can't show one that runs outside it
copies() { ps -axww -o command= | grep -c "^$T/standin/claude $1 "; }
saved_program() { cat "$T/saved-$1" 2> /dev/null; }

case_saved_replay() { # two restarts in a row: the program cmux saves when herdr resumes a Claude is the one it replays next time
  local A X program calls0 attaches0 link=$CAND/share/herdr-agent/bin/claude
  hold_tab $TAB "$T/cmux-cli-shims/claude"
  poll 15 '[ "$(wc -l < "$T/calls.jsonl")" -ge 1 ]'
  A=$(last_call | jq -r .id)
  hooked "$A"
  check "(setup) cmux saves herdr-agent's link for a Claude typed in a tab" test "$(saved_program "$A")" = "$link"
  # the first restart: herdr resumes A before any tab is back
  reboot "$A"
  lane_start_server
  hooked "$A"
  program=$(saved_program "$A")
  check "after the first restart cmux has the link saved again, not Claude's own program" test "$program" = "$link"
  check "the claim is the link's own command for A, in the pane's folder" \
    test "$(last_call | jq -c .claim)" = "[\"claude\",\"$link\",[\"$link\",\"--resume\",\"$A\"],true]"
  # outside herdr, resume runs Claude in the tab: its replay must start it there again, which the link would refuse
  X=$(newid)
  hold_tab $TAB2 "$T/bin/herdr-agent" resume claude "$X" --profile default
  hooked "$X"
  check "a Claude resumed outside herdr keeps its own program saved" test "$(saved_program "$X")" = "$T/standin/claude"
  # the second: the tab runs what cmux saved, and you open herdr
  reboot "$A"
  calls0=$(wc -l < "$T/calls.jsonl")
  attaches0=$(wc -l < "$T/attaches.jsonl")
  hold_tab $TAB CMUX_CUSTOM_CLAUDE_PATH="$program" CMUX_AGENT_RESTORE_LAUNCH="claude:$A" "$T/cmux-cli-shims/claude" --resume "$A"
  poll 30 '[ "$(wc -l < "$T/calls.jsonl")" -gt "$calls0" ]' || bad "the tab's replay started nothing"
  hd workspace list > /dev/null 2>&1 || lane_start_server
  # herdr lists A from the moment it restores the pane; its own start of Claude comes after
  poll 30 'tail -n +$((calls0 + 1)) "$T/calls.jsonl" | jq -r .env.HERDR_AGENT_LAUNCH_KIND | grep -qx resume' || bad "herdr never resumed $A"
  check "after the second restart the tab attaches to A's pane" \
    poll 20 '[ "$(wc -l < "$T/attaches.jsonl")" -gt "$attaches0" ] && [ "$(tail -1 "$T/attaches.jsonl" | jq -r ".[2]")" = "$(pane_of "$A")" ]'
  check "one copy of A runs, and herdr started it" \
    test "$(copies "$A")" = 1 +++ test "$(( $(wc -l < "$T/calls.jsonl") - calls0 ))" = 1
  # a server started from an agent's own shell hands that agent's claim to every pane
  reboot "$A"
  lane_export CMUX_AGENT_LAUNCH_KIND claude
  lane_export CMUX_AGENT_LAUNCH_EXECUTABLE "$T/standin/claude"
  lane_export CMUX_AGENT_LAUNCH_ARGV_B64 "$(printf '%s\0' "$T/standin/claude" | base64)"
  lane_start_server
  hooked "$A"
  check "a claim already in herdr's environment doesn't replace the link" test "$(saved_program "$A")" = "$link"
}

case_no_cmux_record() { # a record made with no cmux in its environment borrows the newest record's cmux for the hooks
  local C pane calls0
  lane_export HERDR_AGENT_CMUX_FALLBACK "$T/no-such-cmux"
  start_typed $TAB && local D=$CID
  pane=$(shell_pane)
  hd pane run "$pane" claude > /dev/null 2>&1
  poll 15 '[ "$(wc -l < "$T/calls.jsonl")" -ge 2 ]'
  C=$(last_call | jq -r .id)
  poll 15 '[ -n "$(saved_resume "$C")" ]'
  check "the pane-typed conversation's record has no cmux; the tab-typed one has" \
    test "$(jq -r '.cmux_cli // "none"' "$(record_file "$C")")" = none +++ test "$(jq -r '.cmux_cli // "none"' "$(record_file "$D")")" = "$T/bin/cmux"
  calls0=$(wc -l < "$T/calls.jsonl")
  restart_server
  poll 20 '[ "$(wc -l < "$T/calls.jsonl")" -ge $((calls0 + 2)) ]'
  stopped "$C"
  check "C comes back with cmux's hook settings, through D's recorded cmux, as the app fallback names none" \
    test "$(tail -n +$((calls0 + 1)) "$T/calls.jsonl" | jq -c --arg c "$C" 'select(.argv | index($c)) | (.argv | index("--settings") != null)')" = true
  check "C, borrowing D's cmux, carries CMUX_BUNDLED_CLI_PATH = its HERDR_AGENT_CMUX_BIN = $T/bin/cmux" \
    test "$(tail -n +$((calls0 + 1)) "$T/calls.jsonl" | jq -c --arg c "$C" 'select(.argv | index($c)) | [.env.CMUX_BUNDLED_CLI_PATH, .env.HERDR_AGENT_CMUX_BIN]')" = "[\"$T/bin/cmux\",\"$T/bin/cmux\"]"
  # a donor whose socket is gone points the hooks at nothing: the app fallback (missing here) decides, so no settings
  command rm -f "$T/cmux.sock"
  calls0=$(wc -l < "$T/calls.jsonl")
  restart_server
  poll 20 '[ "$(wc -l < "$T/calls.jsonl")" -ge $((calls0 + 2)) ]'
  stopped "$C"
  check "with the donor's socket dead, C starts without cmux's settings" \
    test "$(tail -n +$((calls0 + 1)) "$T/calls.jsonl" | jq -c --arg c "$C" 'select(.argv | index($c)) | (.argv | index("--settings") != null)')" = false
  check "with the donor's socket dead, C carries no CMUX_BUNDLED_CLI_PATH" \
    test "$(tail -n +$((calls0 + 1)) "$T/calls.jsonl" | jq -c --arg c "$C" 'select(.argv | index($c)) | .env.CMUX_BUNDLED_CLI_PATH')" = null
  # a fallback cmux that runs but prints no settings: the hooks don't attach, so nothing is exported
  printf '#!/bin/bash\nexit 0\n' > "$T/bin/cmux-mute"
  chmod 755 "$T/bin/cmux-mute"
  lane_export HERDR_AGENT_CMUX_FALLBACK "$T/bin/cmux-mute"
  calls0=$(wc -l < "$T/calls.jsonl")
  restart_server
  poll 20 '[ "$(wc -l < "$T/calls.jsonl")" -ge $((calls0 + 2)) ]'
  stopped "$C"
  check "with a fallback cmux that runs but prints no settings, C starts without settings and carries no CMUX_BUNDLED_CLI_PATH" \
    test "$(tail -n +$((calls0 + 1)) "$T/calls.jsonl" | jq -c --arg c "$C" 'select(.argv | index($c)) | [(.argv | index("--settings") != null), .env.CMUX_BUNDLED_CLI_PATH]')" = "[false,null]"
}

# the CMUX_BUNDLED_CLI_PATH a program in a shell pane of the lane's server sees
pane_cli() { # pane_cli <pane>
  command rm -f "$T/pane-cli"
  hd pane run "$1" 'printf %s "${CMUX_BUNDLED_CLI_PATH:-unset}" > "$FAKE_BASE/pane-cli"' > /dev/null 2>&1
  poll 15 '[ -s "$T/pane-cli" ]'
  cat "$T/pane-cli" 2> /dev/null
}
# stop the server and start it again through a tab's restore, launched with CMUX_BUNDLED_CLI_PATH=<cli>, or none for "-"
restart_from_tab() { # restart_from_tab <cli|->
  local cli=$1 calls0
  calls0=$(wc -l < "$T/calls.jsonl")
  lane_stop_server
  if [ "$cli" = - ]; then
    TTY_TIMEOUT=40 tab $TAB env -u CMUX_BUNDLED_CLI_PATH "$CAND/bin/herdr-agent" attach --restore > "$T/restore.out" 2>&1
  else
    TTY_TIMEOUT=40 tab $TAB env CMUX_BUNDLED_CLI_PATH="$cli" "$CAND/bin/herdr-agent" attach --restore > "$T/restore.out" 2>&1
  fi
  poll 20 '[ "$(wc -l < "$T/calls.jsonl")" -gt "$calls0" ]'
}

case_server_cmux() { # a server herdr-agent starts carries its launching cmux terminal's CLI, so every pane's bare `cmux` reaches that cmux (49)
  local A C pane calls0
  start_typed $TAB && A=$CID || return
  mkdir -p "$T/other (dogfood)" && printf '#!/bin/bash\nexit 0\n' > "$T/other (dogfood)/cmux"
  chmod 755 "$T/other (dogfood)/cmux"
  ln -s "$CAND/share/herdr-agent/hook-cmux" "$T/shim-link"
  restart_from_tab "$T/other (dogfood)/cmux"
  stopped "$A"
  pane=$(shell_pane)
  check "a server herdr-agent starts carries CMUX_BUNDLED_CLI_PATH = the launching terminal's" \
    test "$(pane_cli "$pane")" = "$T/other (dogfood)/cmux"
  check "a restored Claude in a server started from a tab with CMUX_BUNDLED_CLI_PATH=$T/other (dogfood)/cmux carries its record's $T/bin/cmux" \
    test "$(calls_for "$A" | tail -1 | jq -r '.env.CMUX_BUNDLED_CLI_PATH')" = "$T/bin/cmux"
  calls0=$(wc -l < "$T/calls.jsonl")
  hd pane run "$pane" claude > /dev/null 2>&1
  poll 15 '[ "$(wc -l < "$T/calls.jsonl")" -gt "$calls0" ]'
  C=$(last_call | jq -r .id)
  poll 15 '[ -n "$(saved_resume "$C")" ]'
  poll 5 '[ -f "$(record_file "$C")" ]'
  check "a Claude typed in a pane of that server, with no CMUX_SOCKET_PATH, saves no cmux_cli" \
    test -f "$(record_file "$C")" +++ test "$(jq -r '.cmux_cli // "none"' "$(record_file "$C")")" = none
  restart_from_tab "$T/shim-link"
  stopped "$A"
  check "a launch whose CMUX_BUNDLED_CLI_PATH is the hook shim gives the server none" \
    test "$(pane_cli "$(shell_pane)")" = unset
  restart_from_tab -
  stopped "$A"
  check "a launch with no CMUX_BUNDLED_CLI_PATH starts a server without one, though a live record and HERDR_AGENT_CMUX_FALLBACK exist" \
    test -S "$T/cmux.sock" +++ test -x "$T/bin/cmux" +++ test "$(pane_cli "$(shell_pane)")" = unset
}

case_replay_no_tabs() { # with no tab notes at all a replay still finishes: the winner check must not read the terminal
  local A rc
  start_typed $TAB && A=$CID || return
  command rm -f "$T/state/herdr-agent/tabs/"*
  TTY_TIMEOUT=20 tab $TAB env CMUX_AGENT_RESTORE_LAUNCH="claude:$A" "$T/bin/claude" --resume "$A" > "$T/replay.out" 2>&1
  rc=$?
  check "the replay finishes inside its timeout (status $rc, not 124) and attaches" \
    test "$rc" = 0 +++ test "$(tail -1 "$T/attaches.jsonl" | jq -r '.[2]')" = "$(pane_of "$A")"
}

case_replay_late() { # a server that answers before its panes are back: the replay waits for the conversation (41 S3)
  # After the reboot of 2026-11-25 a tab replayed in the 0.9 s between its server answering and herdr putting the
  # conversation's pane back. It looked once and refused, and the conversation ran in herdr with no tab showing it
  local A rc sp calls0 t0 t1
  start_typed $TAB && A=$CID || return
  kill "$(standin_pid "$A")"
  poll 15 '[ "$(agent_count "$A")" = 0 ]' || { bad "A's Claude outlived its kill"; return; }
  calls0=$(wc -l < "$T/calls.jsonl")
  command rm -f "$T/replay.rc"
  (TTY_TIMEOUT=40 tab $TAB env HERDR_AGENT_REPLAY_WAIT=20 CMUX_AGENT_RESTORE_LAUNCH="claude:$A" "$T/bin/claude" --resume "$A" > "$T/replay.out" 2>&1
    echo $? > "$T/replay.rc") &
  # herdr puts A back two seconds after the replay's first look, in a pane of its own
  sleep 2
  sp=$(shell_pane)
  hd pane run "$sp" "$T/standin/claude --resume $A" > /dev/null 2>&1
  poll 15 '[ "$(agent_count "$A")" = 1 ]' || bad "A never came back in a pane"
  poll 30 '[ -s "$T/replay.rc" ]'
  rc=$(cat "$T/replay.rc" 2> /dev/null)
  check "the replay waited, attached the tab to A's pane, and exited 0 (status ${rc:-none})" \
    test "$rc" = 0 +++ test "$(tail -1 "$T/attaches.jsonl" | jq -r '.[2]')" = "$(pane_of "$A")"
  check "it said it was waiting and never refused" \
    grep -qF -- "  waiting for herdr to bring it back" "$T/replay.out" +++ test "$(grep -cF -- "isn't running in herdr" "$T/replay.out")" = 0
  check "it started no Claude: the one start is herdr's stand-in, and A runs once" \
    test "$(( $(wc -l < "$T/calls.jsonl") - calls0 ))" = 1 +++ test "$(agent_count "$A")" = 1
  # one herdr never brings back: the refusal comes at the deadline, named by Claude's own title, not a command wrapper
  mkdir -p "$T/home/.claude/projects/p"
  { jq -cn '{type: "user", message: {role: "user", content: "<local-command-caveat>Caveat: The messages below were generated by the user while running local commands.</local-command-caveat>"}}'
    jq -cn --arg id "$A" '{type: "ai-title", aiTitle: "Stacked PRs for nw-0", sessionId: $id}'
  } > "$T/home/.claude/projects/p/$A.jsonl"
  kill "$(standin_pid "$A")"
  poll 15 '[ "$(agent_count "$A")" = 0 ]' || { bad "A's second Claude outlived its kill"; return; }
  t0=$(date +%s)
  TTY_TIMEOUT=30 tab $TAB env HERDR_AGENT_REPLAY_WAIT=3 CMUX_AGENT_RESTORE_LAUNCH="claude:$A" "$T/bin/claude" --resume "$A" > "$T/replay2.out" 2>&1
  rc=$?
  t1=$(date +%s)
  check "with nothing to find it refuses at its deadline, exit 1 (status $rc after $((t1 - t0)) s)" \
    test "$rc" = 1 +++ test $((t1 - t0)) -ge 3 +++ grep -qF -- "  isn't running in herdr, and cmux's restore doesn't" "$T/replay2.out"
  check "its lines name the conversation by Claude's title" \
    grep -qF -- "herdr-agent: Stacked PRs for nw-0 ($(id8 "$A"))" "$T/replay2.out" +++ test "$(grep -c 'local-command' "$T/replay2.out")" = 0
}

case_restore_late() { # the same wait through a tab note: `attach --restore` against a server whose pane isn't back yet (41 S2)
  local A rc sp calls0
  hold_tab $TAB "$T/bin/claude"
  poll 15 '[ -n "$(jq -r .id "$(tab_note $TAB)" 2> /dev/null)" ]' || { bad "the tab's note never got an id"; return; }
  A=$(last_call | jq -r .id)
  poll 15 '[ -n "$(pane_of "$A")" ]' || { bad "herdr never learned A's id"; return; }
  kill "$(standin_pid "$A")"
  poll 15 '[ "$(agent_count "$A")" = 0 ]' || { bad "A's Claude outlived its kill"; return; }
  calls0=$(wc -l < "$T/calls.jsonl")
  command rm -f "$T/restore.rc"
  (TTY_TIMEOUT=40 tab $TAB env HERDR_AGENT_REPLAY_WAIT=20 "$CAND/bin/herdr-agent" attach --restore > "$T/restore.out" 2>&1
    echo $? > "$T/restore.rc") &
  sleep 2
  sp=$(shell_pane)
  hd pane run "$sp" "$T/standin/claude --resume $A" > /dev/null 2>&1
  poll 15 '[ "$(agent_count "$A")" = 1 ]' || bad "A never came back in a pane"
  poll 30 '[ -s "$T/restore.rc" ]'
  rc=$(cat "$T/restore.rc" 2> /dev/null)
  check "the restore waited, attached the tab to A's pane, and exited 0 (status ${rc:-none})" \
    test "$rc" = 0 +++ test "$(tail -1 "$T/attaches.jsonl" | jq -r '.[2]')" = "$(pane_of "$A")"
  check "it said it was waiting and never refused" \
    grep -qF -- "  waiting for herdr to bring it back" "$T/restore.out" +++ test "$(grep -cF -- "isn't running in herdr" "$T/restore.out")" = 0
  check "it started no Claude: the one start is herdr's stand-in" test "$(( $(wc -l < "$T/calls.jsonl") - calls0 ))" = 1
}

case_replay_slow_start() { # the wait counts from the server's start, and any wait looks at least once (41 S3, review 2026-11-25)
  local A rc lock pane
  start_typed $TAB && A=$CID || return
  lane_stop_server
  # another tab holds the session's lock for 5 s, longer than this replay's 3 s wait, as a slow start after a reboot does
  lock="$T/state/herdr-agent/locks/$SESSION.lock"
  mkdir -p "${lock%/*}"
  : > "$T/locked"
  (/bin/zsh -c 'zmodload zsh/system; zsystem flock -f fd "$1" && rm -f "$2" && sleep 5' _ "$lock" "$T/locked" &)
  poll 5 '[ ! -e "$T/locked" ]' || { bad "the test never got the session's lock"; return; }
  TTY_TIMEOUT=40 tab $TAB env HERDR_AGENT_REPLAY_WAIT=3 CMUX_AGENT_RESTORE_LAUNCH="claude:$A" "$T/bin/claude" --resume "$A" > "$T/replay.out" 2>&1
  rc=$?
  poll 15 '[ -n "$(pane_of "$A")" ]'
  pane=$(pane_of "$A")
  check "after waiting 5 s on the lock, it started the server, found A and attached, exit 0 (status $rc)" \
    test "$rc" = 0 +++ test -n "$pane" +++ test "$(tail -1 "$T/attaches.jsonl" | jq -r '.[2]')" = "$pane"
  check "one copy of A" test "$(agent_count "$A")" = 1
  # a wait of 0 still looks once, and a wait that isn't a number falls back instead of stopping the launcher
  TTY_TIMEOUT=20 tab $TAB env HERDR_AGENT_REPLAY_WAIT=0 CMUX_AGENT_RESTORE_LAUNCH="claude:$A" "$T/bin/claude" --resume "$A" > "$T/replay0.out" 2>&1
  rc=$?
  check "HERDR_AGENT_REPLAY_WAIT=0 finds the running A and attaches, exit 0 (status $rc)" \
    test "$rc" = 0 +++ test "$(tail -1 "$T/attaches.jsonl" | jq -r '.[2]')" = "$pane"
  TTY_TIMEOUT=20 tab $TAB env HERDR_AGENT_REPLAY_WAIT=5s CMUX_AGENT_RESTORE_LAUNCH="claude:$A" "$T/bin/claude" --resume "$A" > "$T/replay5s.out" 2>&1
  rc=$?
  check "HERDR_AGENT_REPLAY_WAIT=5s attaches too, with no math error (status $rc)" \
    test "$rc" = 0 +++ test "$(grep -c 'bad math' "$T/replay5s.out")" = 0
}

case_wrapper_token() { # cmux's claude wrapper must keep its restore token for this launcher (P8)
  local wrapper fn control
  wrapper=$(ls /Applications/cmux*.app/Contents/Resources/bin/cmux-claude-wrapper 2> /dev/null | head -1)
  if [ -z "$wrapper" ]; then say "  skip  no cmux app here"; return; fi
  fn=$(sed -n -e '/^cmux_claude_wrapper_is_self_or_shim()/,/^}/p' -e '/^cmux_claude_wrapper_target_is_custom_path()/,/^}/p' \
    -e '/^cmux_claude_wrapper_custom_target_is_direct_absolute_claude()/,/^}/p' \
    -e '/^cmux_claude_wrapper_target_looks_like_reexec_shim()/,/^}/p' "$wrapper")
  case "$fn" in *looks_like_reexec_shim*) ;; *) say "  skip  couldn't read the shim test from $wrapper"; return ;; esac
  # in a cmux tab with a custom claude path, a re-entry shim keeps the token; any other target loses it
  shim_says() { /bin/bash -c "$fn"$'\nIN_CMUX=1 CMUX_CUSTOM_CLAUDE_PATH=$1 cmux_claude_wrapper_target_looks_like_reexec_shim "$1"' x "$1"; }
  check "the wrapper takes the claude link for a re-entry shim, so it keeps the token" shim_says "$CAND/share/herdr-agent/bin/claude"
  check "the marker is within the first 160 lines, and herdr-agent help doesn't print it" \
    test "$(sed -n '1,160p' "$CAND/bin/herdr-agent" | grep -c 'hands its restore token')" = 1 +++ \
    test "$("$CAND/bin/herdr-agent" help | grep -c 'restore token')" = 0
  control=$T/not-a-shim
  printf '#!/bin/zsh -f\nprint hello\n' > "$control"
  check "(control) a script with neither word is not one" test "$(shim_says "$control" && echo yes || echo no)" = no
}


case_notice_width() { # the running-account notice fits 58 columns even with a 16-cell label
  local A long
  long="$T/9-averyverylongaccountnamehere_example.com"
  mkdir -p "$long"
  start_typed $TAB env CLAUDE_CONFIG_DIR="$long" && A=$CID || return
  TTY_TIMEOUT=30 tab $TAB2 "$T/bin/claude" --resume "$A" > "$T/notice.out" 2>&1
  check "the notice names the long label, cut with …" grep -qF -- "  averyverylongac…; showing it here. To switch accounts," "$T/notice.out"
  check "no line of it passes 58 columns" test "$(python3 -c 'import sys; print(sum(1 for l in sys.stdin.read().split("\n") if len(l.rstrip("\r")) > 58))' < "$T/notice.out" )" = 0
}


case_accounts_prep() { # interactive `accounts` first gives each running Claude herdr-agent's resume command: one command recovers a stopped install
  local A
  hold_tab $TAB env HERDR_AGENT_TEST_NO_HOOK=1 "$T/bin/claude"
  poll 15 '[ "$(wc -l < "$T/calls.jsonl")" -ge 1 ]'
  A=$(last_call | jq -r .id)
  poll 15 '[ -n "$(pane_of "$A")" ]'
  check "(setup) herdr holds no herdr-agent command for A yet" test -z "$(saved_resume "$A" | grep herdr-agent)"
  lane CMUX_BUNDLED_CLI_PATH="$T/bin/cmux" /usr/bin/python3 "$T/ptydrive.py" --on '; or d' '\n' -- "$T/bin/herdr-agent" accounts > "$T/accounts.out" 2>&1
  poll 10 '[ -n "$(saved_resume "$A")" ]'
  check "after one accounts run herdr holds it, and the account is saved" \
    test "$(saved_resume "$A")" = "[\"herdr-agent\",\"resume\",\"claude\",\"$A\"]" +++ test -f "$(record_file "$A")"
}

case_hook_clear_unmarked() { # a Claude typed in a herdr pane, then /clear: the new conversation is born on this process's account
  local sp A N
  sp=$(shell_pane)
  hd pane run "$sp" "CLAUDE_CONFIG_DIR=$T/profileB claude" > /dev/null 2>&1
  poll 15 '[ "$(wc -l < "$T/calls.jsonl")" -ge 1 ]'
  A=$(last_call | jq -r .id)
  hooked "$A"
  check "(setup) the typed Claude has a record on profileB, from its own start" \
    test "$(jq -r .claude_config.value "$(record_file "$A")")" = "$T/profileB"
  N=$(newid)
  send_clear "$A" "$N"
  hooked "$N"
  check "the /clear's conversation has a record with the pane's account (unmarked, source clear)" \
    test "$(jq -c '[.claude_config.kind, .claude_config.value, .recorded]' "$(record_file "$N")")" = "[\"explicit\",\"$T/profileB\",\"session-start\"]"
  # a compaction keeps the conversation's id: a conversation resumed in a pane with no record must stay unrecorded
  local X
  X=$(newid)
  sp=$(shell_pane)
  hd pane run "$sp" "claude --resume $X" > /dev/null 2>&1
  hooked "$X"
  check "(setup) a resume typed in a pane writes no record" test ! -f "$(record_file "$X")"
  command rm -f "$T/hooked-$X"
  jq -cn --arg id "$X" '{session_id: $id, source: "compact"}' > "$T/next.json"
  kill -USR1 "$(standin_pid "$X")"
  hooked "$X"
  check "its compaction (unmarked, source compact) still writes no record" test ! -f "$(record_file "$X")"
}

lane_servers() {
  local pid
  for pid in $(pgrep -f -- "--session $SESSION server"); do
    # a server started by the launcher gets a clean environment, so the lane's are told by the files they hold open
    lsof -p "$pid" 2> /dev/null | grep -qF -- "$T/" && echo "$pid"
  done
}
case_parallel_restore() { # three tabs restore at once against a stopped server: one server, each tab its own pane (41 ER9)
  local A B C T3 s rc_bad=0 attached want got
  T3=$(tab_id)
  start_typed $TAB && A=$CID || return
  start_typed $TAB2 && B=$CID || return
  start_typed $T3 && C=$CID || return
  lane_stop_server
  : > "$T/attaches.jsonl"
  for s in $TAB $TAB2 $T3; do
    ( TTY_TIMEOUT=60 tab $s "$CAND/bin/herdr-agent" attach --restore > "$T/restore-$s.out" 2>&1; echo $? > "$T/rc-$s" ) &
  done
  wait
  for s in $TAB $TAB2 $T3; do [ "$(cat "$T/rc-$s" 2> /dev/null)" = 0 ] || rc_bad=1; done
  check "all three restores exit 0" test "$rc_bad" = 0
  # this lane's servers only
  check "one server runs for the session" test "$(lane_servers | wc -l | tr -d ' ')" = 1
  want=$(printf '%s %s\n' "$TAB" "$(pane_of "$A")" "$TAB2" "$(pane_of "$B")" "$T3" "$(pane_of "$C")" | sort | tr '\n' ';')
  got=$(tail -3 "$T/attaches-by-tab.jsonl" | jq -r '"\(.[0]) \(.[3])"' | sort | tr '\n' ';')
  check "each tab attached once, to its own conversation's pane" \
    test "$(wc -l < "$T/attaches.jsonl" | tr -d ' ')" = 3 +++ test "$got" = "$want"
}

case_hook_other_pane() { # the hook changes a note only when its session and pane match the reporting pane (41 ER16)
  local A B N N2 pb line note_a note_b
  start_typed $TAB && A=$CID || return
  start_typed $TAB2 && B=$CID || return
  pb=$(pane_of "$B")
  line=$(cat "$T/state/herdr-agent/panes/$SESSION.$pb")
  check "(setup) B's pane names its own tab, with a live attach" test "${line%%	*}" = "$TAB2"
  # B's panes note now names A's tab: the hook in B's pane must still leave A's note alone, because that note is for A's pane
  printf '%s\n' "$TAB	${line#*	}" > "$T/state/herdr-agent/panes/$SESSION.$pb"
  note_a=$(sha "$(tab_note $TAB)")
  note_b=$(sha "$(tab_note $TAB2)")
  N=$(newid)
  send_clear "$B" "$N"
  hooked "$N"
  check "a /clear in B's pane, its panes note naming A's tab, leaves A's note untouched" \
    test "$(sha "$(tab_note $TAB)")" = "$note_a" +++ test "$(jq -r .id "$(tab_note $TAB)")" = "$A"
  check "and B's own note, which the panes note no longer names, untouched" test "$(sha "$(tab_note $TAB2)")" = "$note_b"
  # control: with the panes note right again, the same hook does follow B's tab
  printf '%s\n' "$line" > "$T/state/herdr-agent/panes/$SESSION.$pb"
  N2=$(newid)
  send_clear "$B" "$N2"
  hooked "$N2"
  poll 5 '[ "$(jq -r .id "$(tab_note $TAB2)")" = "$N2" ]'
  check "(control) with its panes note right, B's /clear moves B's note to the new id" test "$(jq -r .id "$(tab_note $TAB2)")" = "$N2"
  # the session half: A's note claims B's pane, but in another session; the panes note names A's tab again
  local N3 claimed
  jq --arg p "$pb" '.pane = $p | .session = "rbf-other"' "$(tab_note $TAB)" > "$T/claimed" && command cp -f "$T/claimed" "$(tab_note $TAB)"
  claimed=$(sha "$(tab_note $TAB)")
  printf '%s\n' "$TAB	${line#*	}" > "$T/state/herdr-agent/panes/$SESSION.$pb"
  N3=$(newid)
  send_clear "$B" "$N3"
  hooked "$N3"
  check "a note naming B's pane in another session is left alone" test "$(sha "$(tab_note $TAB)")" = "$claimed"
}

case_hook_note_fail() { # a note rewrite that fails leaves the old note whole and Claude running (41 ER18)
  local A N0 N note before pid inode probe
  start_typed $TAB && A=$CID || return
  note=$(tab_note $TAB)
  # the rewrite is a new file renamed over the note, never a write into it: a failure mid-write can't tear the note
  inode=$(stat -f %i "$note")
  N0=$(newid)
  send_clear "$A" "$N0"
  hooked "$N0"
  poll 5 '[ "$(jq -r .id "$note")" = "$N0" ]'
  check "a /clear rewrites the note as a new file (its inode changes), not in place" \
    test "$(jq -r .id "$note")" = "$N0" +++ test "$(stat -f %i "$note")" != "$inode"
  before=$(sha "$note")
  pid=$(standin_pid "$A")
  # an immutable note makes that rename fail
  chflags uchg "$note"
  probe=$(mktemp "$T/rename-probe.XXXXXX")
  check "(setup) a rename over the note really fails" sh -c "! /bin/mv -f '$probe' '$note' 2> /dev/null"
  command rm -f "$probe"
  N=$(newid)
  send_clear "$A" "$N"
  hooked "$N"
  chflags nouchg "$note"
  check "the old note is whole: same bytes, still naming the conversation before" test "$(sha "$note")" = "$before" +++ test "$(jq -r .id "$note")" = "$N0"
  check "no half-written temporary is left beside it" test -z "$(ls -A "$T/state/herdr-agent/tabs" | grep '^\.claude\.')"
  check "Claude still runs" kill -0 "$pid"
}

case_bad_id() { # an id that isn't Claude's UUID shape reaches no note and no lookup; notes stay 0600 in 0700 (41 ER20)
  local A note before n0 bad rc
  start_typed $TAB && A=$CID || return
  note=$(tab_note $TAB)
  check "the note is 0600 in a 0700 folder" \
    test "$(stat -f %Lp "$note")" = 600 +++ test "$(stat -f %Lp "$T/state/herdr-agent/tabs")" = 700
  before=$(sha "$note")
  n0=$(ls "$T/state/herdr-agent/claude-accounts" | wc -l | tr -d ' ')
  for bad in 'xxxxxxxx-not-a-uuid' 'AAAA' '-rf' "$A x" "${A%?}" "${A}a" "$(printf '%s' "$A" | tr 'a-f' 'A-F')"; do
    send_clear "$A" "$bad"
    hooked "$bad"
  done
  poll 5 '[ -n "$(saved_resume "$A")" ]'
  check "seven malformed ids from SessionStart (wrong characters, one short, one long, upper case) left the note alone" test "$(sha "$note")" = "$before"
  check "and wrote no account record" test "$(ls "$T/state/herdr-agent/claude-accounts" | wc -l | tr -d ' ')" = "$n0"
  check "and herdr holds no resume command for any of them" \
    test "$(jq -c '[.. | objects | .agent_resume?.argv? // empty | select(.[0] == "herdr-agent" and .[3] != "'"$A"'")] | length' "$(session_json)")" = 0
  for bad in '../../x' '-rf'; do
    local t
    t=$(tab_id)
    # a dead terminal too: a note with no usable id attaches by a terminal that still lives, which uses no id
    jq --arg id "$bad" '.id = $id | .terminal_id = "t_gone"' "$note" > "$(tab_note $t)"
    TTY_TIMEOUT=30 tab $t "$CAND/bin/herdr-agent" attach --restore > "$T/restore-bad-$t.out" 2>&1
    rc=$?
    # refused before any lookup: an unreadable note, or a note naming no conversation, never "isn't running"
    check "a note naming '$bad' refuses before any lookup, exit 1" \
      test "$rc" = 1 +++ grep -qE -- "^herdr-agent: this tab's note (can't be read|names no Claude conversation)\." "$T/restore-bad-$t.out" +++ \
      sh -c "! grep -qF -- \"isn't running\" '$T/restore-bad-$t.out'"
  done
}

case_no_claude() { # a restart with no Claude conversation prints nothing and starts nothing (34 ER7)
  local sp n
  sp=$(shell_pane)
  [ -n "$sp" ] || { bad "no shell pane"; return; }
  restart_server
  poll 20 '[ -n "$(hd pane list 2> /dev/null | jq -r ".result.panes[0].pane_id // empty")" ]'
  # what a restart runs of the launcher with no Claude: cmux's replay of a plain tab runs none of it, herdr's resume has
  # no conversation to type, and the install's question finds nothing to ask
  n=$(lane "$T/bin/herdr-agent" accounts --count 2> "$T/count-err.out")
  TTY_TIMEOUT=30 lane CMUX_BUNDLED_CLI_PATH="$T/bin/cmux" /usr/bin/python3 "$T/ptydrive.py" -- "$T/bin/herdr-agent" accounts > "$T/accounts.out" 2>&1
  # herdr's resume of a saved Claude shows within its first seconds; nothing may show in the same time
  poll 5 '[ -s "$T/calls.jsonl" ]'
  check "no Claude started" test ! -s "$T/calls.jsonl"
  check "the account question counts 0 and asks nothing" \
    test "$n" = 0 +++ test ! -s "$T/count-err.out" +++ test "$(tr -d '\r' < "$T/accounts.out")" = "✓ every running Claude conversation has a saved account"
  check "no account record and no tab note were written" \
    test -z "$(ls -A "$T/state/herdr-agent/claude-accounts" 2> /dev/null)" +++ test -z "$(ls -A "$T/state/herdr-agent/tabs" 2> /dev/null)"
  check "herdr holds no resume command" test "$(jq -c '[.. | objects | .agent_resume? // empty] | length' "$(session_json)")" = 0
  check "the restored shell pane shows no line of herdr-agent's" \
    sh -c "! printf '%s' \"\$1\" | grep -q 'herdr-agent'" _ "$(pane_screen "$sp")"
  check "the server's log holds no line of herdr-agent's" sh -c "! grep -q 'herdr-agent' '$T/server.log'"
}

case_two_profiles() { # one conversation running on two accounts: `accounts` says unknown, and Enter skips it (34 ER9)
  local A sp
  hold_tab $TAB env HERDR_AGENT_TEST_NO_HOOK=1 CLAUDE_CONFIG_DIR="$T/profileB" "$T/bin/claude"
  poll 15 '[ "$(wc -l < "$T/calls.jsonl")" -ge 1 ]'
  A=$(last_call | jq -r .id)
  poll 15 '[ -n "$(pane_of "$A")" ]'
  sp=$(shell_pane)
  hd pane run "$sp" "HERDR_AGENT_TEST_NO_HOOK=1 claude --resume $A" > /dev/null 2>&1
  poll 15 '[ "$(agent_count "$A")" = 2 ]' || { bad "the second copy of A never ran"; return; }
  TTY_TIMEOUT=60 lane CMUX_BUNDLED_CLI_PATH="$T/bin/cmux" CMUX_SOCKET_PATH="$T/cmux.sock" /usr/bin/python3 "$T/ptydrive.py" \
    --on 'Enter skips' '\n' -- "$T/bin/herdr-agent" accounts > "$T/accounts.out" 2>&1
  check "A's row says 'now on unknown'" grep -qF -- "· now on unknown" "$T/accounts.out"
  check "its prompt offers Enter to skip" grep -qF -- "Enter skips; or" "$T/accounts.out"
  check "Enter saved A as skipped, so it comes back as a shell" \
    test "$(jq -c '.claude_config' "$(record_file "$A")")" = '{"kind":"unknown","reason":"skipped"}'
}

case_launch_files() { # #hrdr-29's claude-launch/ files are never touched (34 ER19)
  local A dir before
  dir="$T/state/herdr-agent/claude-launch"
  mkdir -p -m 700 "$dir"
  printf '{"version":1,"session":"old","original_terminal_id":"t_old","claude_config":{"kind":"unset"}}\n' > "$dir/old.json"
  chmod 600 "$dir/old.json"
  before=$(stat -f '%m %z %p' "$dir/old.json"; shasum "$dir/old.json")
  start_typed $TAB && A=$CID || return
  restart_server
  poll 20 '[ -n "$(pane_of "$A")" ]'
  stopped "$A"
  TTY_TIMEOUT=30 tab $TAB "$CAND/bin/herdr-agent" attach --restore > "$T/restore.out" 2>&1
  TTY_TIMEOUT=30 tab $TAB2 "$T/bin/claude" --resume "$A" > "$T/replay.out" 2>&1
  check "(setup) the tab restored and a typed resume ran" grep -q . "$T/attaches.jsonl"
  check "the file already in claude-launch/ keeps its bytes, time and mode" \
    test "$(stat -f '%m %z %p' "$dir/old.json"; shasum "$dir/old.json")" = "$before"
  # `launch` still writes its own binding (13_design-technical-system): one per typed launch, and nothing else adds one
  check "the only new file is the typed launch's binding" test "$(ls "$dir" | grep -vc '^old\.json$')" = 1
}

case_report_refused() { # herdr refusing the reported command never stops Claude, and the hook exits 0 (34 ER20)
  local A pid other
  # herdr refuses a resume command from a reporter that doesn't hold the pane: the hook reports to a shell pane no
  # Claude holds. A stand-in for herdr, used by the launcher alone, logs what herdr answered the launcher's own report
  other=$(shell_pane)
  [ -n "$other" ] || { bad "no shell pane"; return; }
  cat > "$T/herdr-logged" <<SH
#!/bin/bash
case " \$* " in *" report-agent-session "*)
  out=\$("$T/bin/herdr" "\$@" 2>&1); rc=\$?
  printf '%s\\nrc=%s\\n' "\$out" "\$rc" >> "$T/launcher-report.log"
  exit \$rc ;;
esac
exec "$T/bin/herdr" "\$@"
SH
  cat > "$T/ours-elsewhere" <<SH
#!/bin/bash
export HERDR_PANE_ID=$other HERDR_AGENT_HERDR="$T/herdr-logged"
/bin/zsh -f "$CAND/share/herdr-agent/hook-session"
echo \$? > "$T/hook-rc"
SH
  chmod 755 "$T/herdr-logged" "$T/ours-elsewhere"
  lane_export FAKE_OURS_CMD "$T/ours-elsewhere"
  hold_tab $TAB "$T/bin/claude"
  poll 15 '[ -f "$T/hook-rc" ]' || { bad "our hook never ran"; return; }
  A=$(last_call | jq -r .id)
  stopped "$A"
  check "herdr refused the launcher's own report: resume_not_accepted" grep -qF -- resume_not_accepted "$T/launcher-report.log"
  check "our hook exited 0" test "$(cat "$T/hook-rc")" = 0
  check "herdr kept no herdr-agent command for A" test -z "$(saved_resume "$A" | grep herdr-agent)"
  pid=$(standin_pid "$A")
  check "Claude went on: its Stop hook ran and it still runs" test -f "$T/stopped-$A" +++ kill -0 "$pid"
}

case_hook_old_launcher() { # after a rollback that swaps only the launchers, the SessionStart entry does nothing (34 ER22)
  local d out rc
  d=$(mktemp -d "${TMPDIR:-/tmp}/hook-old.XXXXXX")
  mkdir -p "$d/bin" "$d/share"
  command cp -R "$CAND/share/herdr-agent" "$d/share/"
  printf '#!/bin/zsh -f\nprint -ru2 -- "herdr-agent: unknown command: $1 (try: herdr-agent help)"\nexit 1\n' > "$d/bin/herdr-agent"
  chmod 755 "$d/bin/herdr-agent"
  out=$(printf '{"hook_event_name":"SessionStart","session_id":"x"}' | /bin/zsh -f "$d/share/herdr-agent/hook-session" 2>&1); rc=$?
  check "an old launcher with no hook-session: the entry exits 0 and prints nothing" test "$rc" = 0 +++ test -z "$out"
  printf '#!/bin/zsh -f\ncmd_hook_session() { :; }\nprint -r -- "ran $1"\n' > "$d/bin/herdr-agent"
  out=$(printf '{}' | /bin/zsh -f "$d/share/herdr-agent/hook-session" 2>&1)
  check "(control) a launcher that has it is run: hook-session" test "$out" = "ran hook-session"
  command rm -rf "$d"
}

# Every message the launcher can print about accounts, restores and refusals fits 58 columns (34 ER38, 41 ER29), read
# from its source, so a line no case reaches is measured too. warn and die add "herdr-agent: " (13 columns); each
# variable or command output counts 8. The lines allowed below aren't about accounts, restores or refusals, or are
# counts that measure wider here than they print
case_widths_static() {
  local over
  over=$(/usr/bin/python3 - "$CAND/bin/herdr-agent" <<'PY'
import re, sys
allowed = (
    # the switch's hint, launch files written as code, `open`'s failures
    '$1, or run without herdr', '# herdr-agent launch file', 'exec /usr/bin/env -i', 'nothing opened. For plain herdr',
    "herdr\x27s $session server didn\x27t start (log:",
    # attach --remote, ps, the attach picker, `status`, `cmux-restart`
    'usage: herdr-agent attach', 'not noting this tab', 'no running herdr session named', 'this terminal is already inside',
    'picking needs fzf', 'no pane $pane in herdr session', '  cmux ', 'cmux restart entries', "$file isn\x27t a restart-commands file",
    "can\x27t find cmux\x27s own restart list", 'added cmux restart entries',
    # counts: at most 2 digits each, so 56 columns at most
    '⚠ question stopped:', '✓ saved $c account', '⚠ $skipped skipped', '  runs in $#found herdr panes',
)
pat = re.compile(r"\b(warn|die|open_fail|print -r[un2]* --)\s+([\x22\x27])(.*?)(?<!\\)\2")
def width(text):
    t = re.sub(r'\$\((?:[^()]|\([^()]*\))*\)', 'X' * 8, text)
    t = re.sub(r'\$\{[^}]*\}', 'X' * 8, t)
    t = re.sub(r'\$[A-Za-z_#][A-Za-z0-9_]*(\[[^]]*\])?', 'X' * 8, t)
    return len(t.replace("\\\x22", "\x22"))
for n, line in enumerate(open(sys.argv[1]).read().split('\n'), 1):
    for m in pat.finditer(line):
        kind, text = m.group(1), m.group(3)
        if any(text.startswith(a) for a in allowed):
            continue
        w = width(text) + (13 if kind in ('warn', 'die', 'open_fail') else 0)
        if w > 58:
            print(f'{n}: {w}: {text}')
PY
)
  if [ -z "$over" ]; then ok "every account, restore and refusal message in the launcher fits 58 columns"; else
    bad "a message in the launcher passes 58 columns"; printf '%s\n' "$over" | sed 's/^/     /'; fi
}

# Every line the launcher printed in a case fits 58 columns (34 ER38, 41 ER29). The lane's own folder stands in for a home
# folder, so its paths count as `~`. Not measured: install-rbf.sh's own report (dry.out, install*.out; the account question
# it runs is `herdr-agent accounts`, measured in accounts.out) and bash's notice of a lane tab it killed
widths_fit() {
  local over
  over=$(/usr/bin/python3 - "$T" "$REPO" "$T"/*.out <<'PY'
import re, sys, unicodedata
t, repo, files = sys.argv[1], sys.argv[2], sys.argv[3:]
ansi = re.compile(r'\x1b\[[0-9;?]*[A-Za-z]|\x1b\][^\x07]*\x07')
def cells(s):
    return sum(2 if unicodedata.east_asian_width(c) in 'WF' else 0 if unicodedata.combining(c) else 1 for c in s)
for f in files:
    name = f.rsplit('/', 1)[-1]
    if name == 'dry.out' or name.startswith('install'):
        continue
    try:
        text = open(f, encoding='utf-8', errors='replace').read()
    except OSError:
        continue
    text = ansi.sub('', text).replace(t + '/home', '~').replace(repo, '~/src/herdr-rbf').replace(t, '~/lane')
    for line in re.split(r'\r?\n|\r', text):
        if cells(line) > 58 and not re.search(r'line \d+: +\d+ (Killed|Terminated)', line):
            print(f.rsplit('/', 1)[-1] + ': ' + line)
PY
)
  if [ -z "$over" ]; then ok "every line the launcher printed fits 58 columns"; else
    bad "a line the launcher printed passes 58 columns"; printf '%s\n' "$over" | sed 's/^/     /' | head -20; fi
}

run_case() { # run_case <function> [env=value...]: a fresh lane per case
  local fn=$1
  shift
  lane_up || exit 1
  lane_gate || { lane_down; exit 1; }
  local kv
  for kv in "$@"; do lane_export "${kv%%=*}" "${kv#*=}"; done
  "$fn"
  widths_fit
  lane_down
}

if [ "${RBF_RESTART_SOURCE_ONLY:-}" = 1 ]; then
  return 0 2> /dev/null || exit 0
fi

case $CASE in
  restart)
    for order in herdr-first ours-first; do
      say "== restart, hooks $order"
      run_case case_restart FAKE_HOOK_ORDER=$order
    done ;;
  replay) run_case case_replay ;;
  no-record) run_case case_no_record ;;
  refusals) run_case case_refusals ;;
  install-notty) run_case case_install_notty ;;
  install-tty) run_case case_install_tty ;;
  install-interrupt) run_case case_install_interrupt ;;
  full-install) run_case case_full_install ;;
  install-hook) run_case case_install_hook ;;
  note-id) run_case case_note_id ;;
  attach-restore) run_case case_attach_restore ;;
  restore-server) run_case case_restore_server ;;
  hand-attached) run_case case_hand_attached ;;
  hook-rules) run_case case_hook_rules ;;
  typed-writes) run_case case_typed_writes ;;
  replay-refusal) run_case case_replay_refusal ;;
  replay-advice) run_case case_replay_advice ;;
  install-notes) run_case case_install_notes ;;
  skipped-shell) run_case case_skipped_shell ;;
  surface) run_case case_surface ;;
  accounts-cmux) run_case case_accounts_cmux ;;
  seq) run_case case_seq ;;
  default-session) SESSION=default; run_case case_default_session ;;
  unreadable) run_case case_unreadable ;;
  replay-stopped) run_case case_replay_stopped ;;
  no-cmux-record) run_case case_no_cmux_record ;;
  wrapper-token) run_case case_wrapper_token ;;
  notice-width) run_case case_notice_width ;;
  accounts-prep) run_case case_accounts_prep ;;
  hook-clear-unmarked) run_case case_hook_clear_unmarked ;;
  replay-no-tabs) run_case case_replay_no_tabs ;;
  replay-late) run_case case_replay_late ;;
  restore-late) run_case case_restore_late ;;
  replay-slow-start) run_case case_replay_slow_start ;;
  saved-replay) run_case case_saved_replay ;;
  widths-static) case_widths_static ;;
  hook-old-launcher) case_hook_old_launcher ;;
  parallel-restore) run_case case_parallel_restore ;;
  hook-other-pane) run_case case_hook_other_pane ;;
  hook-note-fail) run_case case_hook_note_fail ;;
  bad-id) run_case case_bad_id ;;
  no-claude) run_case case_no_claude ;;
  two-profiles) run_case case_two_profiles ;;
  launch-files) run_case case_launch_files ;;
  report-refused) run_case case_report_refused ;;
  server-cmux) run_case case_server_cmux ;;
  *) say "unknown case: $CASE" >&2; exit 64 ;;
esac

if [ "$FAILS" -ne 0 ]; then
  say "FAIL $CASE: $FAILS check(s) failed"
  exit 1
fi
say "PASS $CASE"
