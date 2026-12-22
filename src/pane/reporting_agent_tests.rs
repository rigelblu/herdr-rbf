//! An agent that reports its own status is still tracked by its process, in a real pane.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use tokio::sync::{mpsc, Notify};

use super::{
    launch_block, AgentDetection, DetectionAuthority, PaneLaunchEnv, PaneRuntime, PaneTerminal,
};
use crate::app::{App, AppPolicy};
use crate::detect::{Agent, AgentState};
use crate::events::AppEvent;
use crate::handoff_runtime::HandoffProgramStatus;
use crate::layout::PaneId;
use crate::render_signal::RenderSignal;
use crate::terminal::{TerminalId, TerminalRuntime, TerminalState};
use crate::workspace::Workspace;

const PATIENCE: Duration = Duration::from_secs(15);
const CTRL_Z: &[u8] = &[0x1a];

#[derive(Debug, Clone, Copy)]
enum DetectionLoop {
    Spawned,
    Handoff,
}

const LOOPS: [DetectionLoop; 2] = [DetectionLoop::Spawned, DetectionLoop::Handoff];

#[derive(Debug, PartialEq, Eq)]
enum Seen {
    Detected(Agent),
    Exited(Agent),
    ShellReturned,
}

struct Directory(PathBuf);

impl Directory {
    fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let directory = Self(std::env::temp_dir().join(format!(
            "herdr-reporting-agent-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        )));
        std::fs::create_dir_all(&directory.0).unwrap();
        std::os::unix::fs::symlink("/bin/sleep", directory.0.join("claude")).unwrap();
        // The trailing command keeps the shell from replacing itself with the agent.
        std::fs::write(directory.0.join("wrapper.sh"), "./claude 60\necho done\n").unwrap();
        // Long enough for the first looks at the launcher to find no agent.
        std::fs::write(
            directory.0.join("slow.sh"),
            "/bin/sleep 2\n./claude 60\necho done\n",
        )
        .unwrap();
        let past_window = super::PROCESS_ACQUISITION_WINDOW + Duration::from_secs(1);
        std::fs::write(
            directory.0.join("slower.sh"),
            format!(
                "/bin/sleep {}\n./claude 60\necho done\n",
                past_window.as_secs()
            ),
        )
        .unwrap();
        directory
    }
}

impl Drop for Directory {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

struct Pane {
    runtime: PaneRuntime,
    events: mpsc::Receiver<AppEvent>,
    // The handoff loop has its own channel; the PTY reader keeps this one.
    _reader_events: Option<mpsc::Receiver<AppEvent>>,
    shell: u32,
    _directory: Directory,
}

impl Pane {
    async fn start(detection_loop: DetectionLoop) -> Self {
        let directory = Directory::new();
        let (sender, receiver) = mpsc::channel(256);
        let argv = [
            "/usr/bin/env",
            "ENV=/dev/null",
            "HISTFILE=/dev/null",
            "/bin/sh",
            "-i",
        ]
        .map(String::from);
        let mut runtime = PaneRuntime::spawn_argv_command(
            PaneId::from_raw(42),
            24,
            80,
            directory.0.clone(),
            &argv,
            &PaneLaunchEnv::default(),
            AgentDetection::Enabled,
            0,
            crate::terminal_theme::TerminalTheme::default(),
            None,
            sender,
            Arc::new(Notify::new()),
            Arc::new(RenderSignal::new()),
        )
        .unwrap();
        let (events, reader_events) = match detection_loop {
            DetectionLoop::Spawned => (receiver, None),
            DetectionLoop::Handoff => (runtime.test_start_basic_detection(), Some(receiver)),
        };
        let shell = runtime.child_pid().unwrap();
        let pane = Self {
            runtime,
            events,
            _reader_events: reader_events,
            shell,
            _directory: directory,
        };
        pane.shell_is_idle().await;
        pane.detection_has_looked().await;
        pane
    }

    /// A command that is starting as detection first looks can stay unseen for good.
    async fn detection_has_looked(&self) {
        // A look takes this flag, and probes before it yields.
        let flag = &self.runtime.left_program_authority;
        flag.store(true, Ordering::Release);
        wait_until("detection has looked", || !flag.load(Ordering::Acquire)).await;
    }

    /// What `TerminalRuntime::sync_detection_authority` sets for a terminal.
    fn set_authority(&self, authority: DetectionAuthority) {
        self.runtime
            .set_self_reported_agent_active(authority == DetectionAuthority::Program);
        self.runtime.set_detection_authority(authority);
    }

    fn send(&self, bytes: &[u8]) {
        self.runtime
            .try_send_bytes(Bytes::copy_from_slice(bytes))
            .unwrap();
    }

    fn foreground_job(&self) -> Option<u32> {
        crate::detect::foreground_process_group_id(self.shell).filter(|group| *group != self.shell)
    }

    async fn shell_is_idle(&self) {
        wait_until("the shell is idle", || {
            crate::detect::pane_shell_is_idle(self.shell)
        })
        .await;
    }

    async fn run(&self, command: &str) -> u32 {
        self.send(format!("{command}\n").as_bytes());
        wait_until("the command runs", || self.foreground_job().is_some()).await;
        self.foreground_job().unwrap()
    }

    async fn run_agent(&mut self, command: &str) -> u32 {
        let group = self.run(command).await;
        // Until then an idle shell may still be reported.
        while self.next(PATIENCE).await.expect("the agent is detected")
            != Seen::Detected(Agent::Claude)
        {}
        group
    }

    /// The next event, past the announcement that may follow the end of reporting.
    async fn next_after_leaving(&mut self) -> Option<Seen> {
        match self.next(PATIENCE).await {
            Some(Seen::Detected(Agent::Claude)) => self.next(PATIENCE).await,
            seen => seen,
        }
    }

    async fn next(&mut self, within: Duration) -> Option<Seen> {
        let deadline = tokio::time::Instant::now() + within;
        loop {
            let event = tokio::time::timeout_at(deadline, self.events.recv())
                .await
                .ok()??;
            match event {
                AppEvent::AgentProcessDetected { agent, .. } => return Some(Seen::Detected(agent)),
                AppEvent::StateChanged {
                    agent: Some(agent),
                    process_exited: true,
                    ..
                } => return Some(Seen::Exited(agent)),
                AppEvent::ReportedAgentShellReturned { .. } => return Some(Seen::ShellReturned),
                _ => {}
            }
        }
    }
}

fn report(runtime: &PaneRuntime, state: &str) {
    let (sender, _receiver) = mpsc::channel(4);
    let bytes = format!("\x1b]7501;state={state}\x07");
    let result = runtime
        .terminal
        .process_pty_bytes(runtime.pane_id, 0, bytes.as_bytes(), &sender);
    runtime
        .terminal
        .queue_program_status_reports(result.program_status_reports);
}

async fn wait_until(what: &str, ready: impl Fn() -> bool) {
    tokio::time::timeout(PATIENCE, async {
        while !ready() {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .unwrap_or_else(|_| panic!("timed out waiting until {what}"));
}

fn kill_job(group: u32) {
    unsafe {
        libc::kill(-(group as libc::pid_t), libc::SIGKILL);
    }
}

#[tokio::test]
async fn killed_agent_reports_its_exit_while_it_reports() {
    for detection_loop in LOOPS {
        let mut pane = Pane::start(detection_loop).await;
        pane.set_authority(DetectionAuthority::Program);
        let group = pane.run_agent("./claude 60").await;

        kill_job(group);

        assert_eq!(
            pane.next(PATIENCE).await,
            Some(Seen::Exited(Agent::Claude)),
            "{detection_loop:?}"
        );
    }
}

#[tokio::test]
async fn agent_killed_as_it_stops_reporting_reports_its_exit() {
    for detection_loop in LOOPS {
        for authority in [DetectionAuthority::Process, DetectionAuthority::Hook] {
            let mut pane = Pane::start(detection_loop).await;
            pane.set_authority(DetectionAuthority::Program);
            let group = pane.run_agent("./claude 60").await;

            pane.set_authority(authority);
            kill_job(group);

            assert_eq!(
                pane.next_after_leaving().await,
                Some(Seen::Exited(Agent::Claude)),
                "{detection_loop:?} {}",
                authority as u8
            );
        }
    }
}

#[tokio::test]
async fn agent_that_reports_before_it_is_identified_is_still_tracked() {
    for detection_loop in LOOPS {
        let mut pane = Pane::start(detection_loop).await;
        // A pane's shell has been looked at long before anyone types in it.
        tokio::time::sleep(Duration::from_secs(1)).await;
        let group = pane.run("/bin/sh slow.sh").await;
        pane.set_authority(DetectionAuthority::Program);
        assert_eq!(
            pane.next(PATIENCE).await,
            Some(Seen::Detected(Agent::Claude)),
            "{detection_loop:?}"
        );

        pane.set_authority(DetectionAuthority::Process);
        kill_job(group);

        assert_eq!(
            pane.next_after_leaving().await,
            Some(Seen::Exited(Agent::Claude)),
            "{detection_loop:?}"
        );
    }
}

#[tokio::test]
async fn running_agent_is_announced_again_once_it_stops_reporting() {
    for detection_loop in LOOPS {
        for authority in [DetectionAuthority::Process, DetectionAuthority::Hook] {
            let mut pane = Pane::start(detection_loop).await;
            pane.set_authority(DetectionAuthority::Program);
            let group = pane.run_agent("./claude 60").await;
            assert_eq!(pane.next(Duration::from_secs(1)).await, None);

            pane.set_authority(authority);

            let case = format!("{detection_loop:?} {}", authority as u8);
            assert_eq!(
                pane.next(PATIENCE).await,
                Some(Seen::Detected(Agent::Claude)),
                "{case}"
            );
            assert_eq!(pane.next(Duration::from_secs(2)).await, None, "{case}");
            kill_job(group);
        }
    }
}

#[tokio::test]
async fn agent_that_ends_as_its_hooks_take_over_after_a_clear_reports_its_exit() {
    for detection_loop in LOOPS {
        let mut pane = Pane::start(detection_loop).await;
        report(&pane.runtime, "working");
        pane.set_authority(DetectionAuthority::Program);
        let group = pane.run_agent("./claude 60").await;

        report(&pane.runtime, "clear");
        pane.set_authority(DetectionAuthority::Process);
        assert_eq!(
            pane.next(PATIENCE).await,
            Some(Seen::Detected(Agent::Claude)),
            "{detection_loop:?}"
        );
        pane.set_authority(DetectionAuthority::Hook);
        kill_job(group);
        // Not `Pane::shell_is_idle`, which yields: detection must not run before the agent is
        // gone.
        let deadline = Instant::now() + PATIENCE;
        while !crate::detect::pane_shell_is_idle(pane.shell) {
            assert!(Instant::now() < deadline, "the shell is idle");
            std::thread::sleep(Duration::from_millis(5));
        }

        assert_eq!(
            pane.next(PATIENCE).await,
            Some(Seen::Exited(Agent::Claude)),
            "{detection_loop:?}"
        );
    }
}

#[tokio::test]
async fn hooks_taking_over_after_a_clear_leave_detection_running() {
    let runtime = PaneRuntime::test_with_screen_bytes(80, 24, b"");
    let reset = runtime.agent_detection_reset_notify_for_test();
    let is_reset = || async {
        tokio::time::timeout(Duration::from_millis(20), reset.notified())
            .await
            .is_ok()
    };
    let report_then_clear = || {
        report(&runtime, "working");
        runtime.set_detection_authority(DetectionAuthority::Program);
        report(&runtime, "clear");
        runtime.set_detection_authority(DetectionAuthority::Process);
        runtime.accept_reported_shell_return(Instant::now());
    };

    report_then_clear();
    runtime.set_detection_authority(DetectionAuthority::Hook);
    assert!(!is_reset().await);

    // A report that never got the pane's authority leaves the reset in place.
    runtime.set_detection_authority(DetectionAuthority::Process);
    report(&runtime, "blocked");
    runtime.set_detection_authority(DetectionAuthority::Hook);
    assert!(is_reset().await);

    report_then_clear();
    runtime.reset_agent_detection();
    assert!(is_reset().await);
    runtime.set_detection_authority(DetectionAuthority::Hook);
    assert!(is_reset().await);
}

async fn report_and_detect(pane: &mut Pane) {
    wait_until("the agent runs", || {
        crate::detect::foreground_job(pane.shell)
            .is_some_and(|job| crate::detect::identify_agent_process_in_job(&job).is_some())
    })
    .await;
    pane.set_authority(DetectionAuthority::Program);
    assert_eq!(
        pane.next(PATIENCE).await,
        Some(Seen::Detected(Agent::Claude))
    );
}

#[tokio::test]
async fn agent_started_before_detection_first_looked_is_found_once_it_reports() {
    for detection_loop in LOOPS {
        let mut pane = Pane::start(detection_loop).await;
        let group = pane.run("/bin/sh slow.sh").await;
        // Detection's next look is its first, and finds only the launcher.
        pane.runtime.reset_agent_detection();

        report_and_detect(&mut pane).await;

        kill_job(group);
    }
}

#[tokio::test]
async fn agent_that_outlasts_the_acquisition_window_is_found_once_it_reports() {
    // The window has a fixed length, so one loop pays for the wait.
    let mut pane = Pane::start(DetectionLoop::Spawned).await;
    let group = pane.run("/bin/sh slower.sh").await;

    report_and_detect(&mut pane).await;

    kill_job(group);
}

fn app_with_pane() -> (App, PaneId, TerminalId, Arc<PaneTerminal>, Arc<AtomicBool>) {
    let (_api_sender, api_receiver) = mpsc::unbounded_channel();
    let mut app = App::new(
        &crate::config::Config::default(),
        AppPolicy::TEST,
        None,
        api_receiver,
        crate::api::EventHub::default(),
    );
    app.state.workspaces = vec![Workspace::test_new("reporting")];
    app.state.ensure_test_terminals();
    let workspace = &app.state.workspaces[0];
    let pane_id = workspace.tabs[0].root_pane;
    let terminal_id = workspace.tabs[0].panes[&pane_id]
        .attached_terminal_id
        .clone();
    let runtime = PaneRuntime::test_with_screen_bytes(80, 24, b"");
    let terminal = runtime.terminal.clone();
    let checks_shell = runtime.self_reported_agent_active.clone();
    app.terminal_runtimes.insert(
        terminal_id.clone(),
        TerminalRuntime::test_from_pane_runtime(runtime),
    );
    app.handle_internal_event(AppEvent::AgentProcessDetected {
        pane_id,
        agent: Agent::Claude,
        observed_at: Instant::now(),
    });
    (app, pane_id, terminal_id, terminal, checks_shell)
}

fn writes(terminal: &PaneTerminal, status: &str) {
    let (sender, _receiver) = mpsc::channel(4);
    let bytes = format!("\x1b]7501;{status}\x07");
    let result = terminal.process_pty_bytes(PaneId::from_raw(1), 0, bytes.as_bytes(), &sender);
    terminal.queue_program_status_reports(result.program_status_reports);
}

fn deliver(app: &mut App, pane_id: PaneId, terminal: &PaneTerminal) -> usize {
    let reports = terminal.take_program_status_reports();
    let count = reports.len();
    for (observed_at, status) in reports {
        app.handle_internal_event(AppEvent::ProgramStatusChanged {
            pane_id,
            status,
            observed_at,
        });
    }
    count
}

fn claude_exits(app: &mut App, pane_id: PaneId, observed_at: Instant) {
    app.handle_internal_event(AppEvent::StateChanged {
        pane_id,
        agent: Some(Agent::Claude),
        state: AgentState::Idle,
        visible_blocker: false,
        visible_working: false,
        process_exited: true,
        observed_at,
    });
}

#[tokio::test]
async fn relaunched_agents_identical_first_report_is_applied_after_a_kill() {
    let (mut app, pane_id, terminal_id, terminal, _) = app_with_pane();
    writes(&terminal, "state=idle");
    deliver(&mut app, pane_id, &terminal);
    claude_exits(&mut app, pane_id, Instant::now());
    assert!(!app.state.terminals[&terminal_id].program_status_active());

    writes(&terminal, "state=idle");

    assert_eq!(deliver(&mut app, pane_id, &terminal), 1);
    assert!(app.state.terminals[&terminal_id].program_status_active());
}

#[tokio::test]
async fn exit_keeps_a_report_that_arrived_after_it() {
    let (mut app, pane_id, _, terminal, _) = app_with_pane();
    writes(&terminal, "state=idle");
    deliver(&mut app, pane_id, &terminal);
    let exit_seen = Instant::now();
    std::thread::sleep(Duration::from_millis(1));
    writes(&terminal, "state=working");
    let newer = terminal.latest_program_status_report();

    claude_exits(&mut app, pane_id, exit_seen);

    assert_eq!(terminal.latest_program_status_report(), newer);
}

#[tokio::test]
async fn exit_beside_a_live_reporter_leaves_its_last_report_alone() {
    let (mut app, pane_id, terminal_id, terminal, _) = app_with_pane();
    writes(&terminal, "state=working:app=pi");
    deliver(&mut app, pane_id, &terminal);
    let latest = terminal.latest_program_status_report();

    claude_exits(&mut app, pane_id, Instant::now());

    assert!(app.state.terminals[&terminal_id].program_status_active());
    assert_eq!(terminal.latest_program_status_report(), latest);
}

#[tokio::test]
async fn report_cleared_before_detection_looks_again_still_announces_the_agent() {
    for detection_loop in LOOPS {
        let mut pane = Pane::start(detection_loop).await;
        let group = pane.run_agent("./claude 60").await;

        // Nothing yields between the two, so detection never sees the report.
        pane.set_authority(DetectionAuthority::Program);
        pane.set_authority(DetectionAuthority::Process);

        assert_eq!(
            pane.next(PATIENCE).await,
            Some(Seen::Detected(Agent::Claude)),
            "{detection_loop:?}"
        );
        kill_job(group);
    }
}

fn restored(agent: Option<&str>) -> TerminalState {
    let mut terminal = TerminalState::new(TerminalId::alloc(), "/tmp".into());
    terminal.restore_handoff_program_status(HandoffProgramStatus {
        state: AgentState::Working,
        agent: agent.map(str::to_owned),
        fallback_agent_label: None,
    });
    terminal
}

#[tokio::test]
async fn handoff_loop_leaves_a_restored_known_agents_status_at_an_idle_shell() {
    for (agent, returns) in [(Some("claude"), false), (None, true)] {
        let mut pane = Pane::start(DetectionLoop::Handoff).await;
        pane.runtime
            .set_self_reported_agent_active(restored(agent).self_reported_agent_active());
        pane.runtime
            .set_detection_authority(DetectionAuthority::Program);

        pane.run("/bin/sleep 2").await;
        pane.shell_is_idle().await;

        assert_eq!(
            pane.next(Duration::from_secs(3)).await,
            returns.then_some(Seen::ShellReturned),
            "{agent:?}"
        );
    }
}

#[tokio::test]
async fn identical_first_report_after_a_handoff_has_the_shell_checked_again() {
    let (mut app, pane_id, terminal_id, terminal, checks_shell) = app_with_pane();
    app.state
        .terminals
        .get_mut(&terminal_id)
        .unwrap()
        .restore_handoff_program_status(HandoffProgramStatus {
            state: AgentState::Working,
            agent: Some("claude".into()),
            fallback_agent_label: None,
        });

    writes(&terminal, "state=working:app=claude");
    deliver(&mut app, pane_id, &terminal);

    assert!(checks_shell.load(Ordering::Acquire));
}

#[tokio::test]
async fn leaving_reports_and_coming_back_between_two_looks_announces_nothing() {
    for detection_loop in LOOPS {
        let mut pane = Pane::start(detection_loop).await;
        let group = pane.run_agent("./claude 60").await;
        pane.set_authority(DetectionAuthority::Program);
        tokio::time::sleep(Duration::from_millis(700)).await;

        // Nothing yields between the two, so detection sees neither.
        pane.set_authority(DetectionAuthority::Process);
        pane.set_authority(DetectionAuthority::Program);

        assert_eq!(
            pane.next(Duration::from_secs(2)).await,
            None,
            "{detection_loop:?}"
        );
        kill_job(group);
    }
}

#[tokio::test]
async fn exit_without_a_report_leaves_a_new_programs_held_blocked_report() {
    let (mut app, pane_id, _, terminal, _) = app_with_pane();
    writes(&terminal, "state=blocked");
    assert_eq!(deliver(&mut app, pane_id, &terminal), 0);

    claude_exits(&mut app, pane_id, Instant::now());

    let (sender, mut receiver) = mpsc::channel(4);
    let waited = Instant::now() + Duration::from_secs(10);
    launch_block::pass_on_launch_block(&terminal, 0, waited, &sender, pane_id).await;
    assert!(matches!(
        receiver.try_recv(),
        Ok(AppEvent::ProgramStatusChanged {
            status: Some(status),
            ..
        }) if status.state == AgentState::Blocked
    ));
}

async fn suspended_agent_is_still_tracked_while_it_reports(
    detection_loop: DetectionLoop,
    command: &str,
) {
    let case = format!("{detection_loop:?} {command}");
    let mut pane = Pane::start(detection_loop).await;
    let group = pane.run(command).await;
    // Detection's first look may find the wrapper alone; reporting has it look again.
    report_and_detect(&mut pane).await;
    tokio::time::sleep(Duration::from_millis(500)).await;

    pane.send(CTRL_Z);
    pane.shell_is_idle().await;
    assert_eq!(pane.next(Duration::from_secs(3)).await, None, "{case}");

    pane.send(b"fg\n");
    wait_until("the agent is in front again", || {
        pane.foreground_job() == Some(group)
    })
    .await;
    assert_eq!(pane.next(Duration::from_secs(2)).await, None, "{case}");

    pane.send(CTRL_Z);
    pane.shell_is_idle().await;
    assert_eq!(pane.next(Duration::from_secs(2)).await, None, "{case}");
    kill_job(group);
    assert_eq!(
        pane.next(PATIENCE).await,
        Some(Seen::Exited(Agent::Claude)),
        "{case}"
    );
}

#[tokio::test]
async fn spawned_loop_tracks_a_suspended_agent() {
    suspended_agent_is_still_tracked_while_it_reports(DetectionLoop::Spawned, "./claude 60").await;
}

#[tokio::test]
async fn spawned_loop_tracks_a_suspended_wrapped_agent() {
    let command = "/bin/sh wrapper.sh";
    suspended_agent_is_still_tracked_while_it_reports(DetectionLoop::Spawned, command).await;
}

#[tokio::test]
async fn handoff_loop_tracks_a_suspended_agent() {
    suspended_agent_is_still_tracked_while_it_reports(DetectionLoop::Handoff, "./claude 60").await;
}

#[tokio::test]
async fn handoff_loop_tracks_a_suspended_wrapped_agent() {
    let command = "/bin/sh wrapper.sh";
    suspended_agent_is_still_tracked_while_it_reports(DetectionLoop::Handoff, command).await;
}

#[tokio::test]
async fn reporter_that_ended_leaves_a_later_hook_takeover_its_reset() {
    for detection_loop in LOOPS {
        let mut pane = Pane::start(detection_loop).await;
        report(&pane.runtime, "working");
        pane.set_authority(DetectionAuthority::Program);
        report(&pane.runtime, "clear");
        pane.set_authority(DetectionAuthority::Process);
        wait_until("detection sees nobody", || {
            !pane
                .runtime
                .program_left_for_process
                .load(Ordering::Acquire)
        })
        .await;
        // Stopped, so the loop doesn't take the reset before the test can see it.
        let detection = pane.runtime.detect_handle.take().unwrap();
        detection.abort();
        wait_until("detection stops", || detection.is_finished()).await;

        let reset = pane.runtime.agent_detection_reset_notify_for_test();
        pane.set_authority(DetectionAuthority::Hook);

        assert!(
            tokio::time::timeout(Duration::from_millis(20), reset.notified())
                .await
                .is_ok(),
            "{detection_loop:?}"
        );
    }
}

#[tokio::test]
async fn running_agent_is_announced_only_once_its_reports_have_ended() {
    for detection_loop in LOOPS {
        let mut pane = Pane::start(detection_loop).await;
        let group = pane.run_agent("./claude 60").await;
        pane.set_authority(DetectionAuthority::Program);

        // Halfway through leaving `Program`: the flag is up, the authority not yet stored.
        pane.runtime
            .left_program_authority
            .store(true, Ordering::Release);
        assert_eq!(
            pane.next(Duration::from_secs(2)).await,
            None,
            "{detection_loop:?}"
        );

        pane.runtime
            .detection_authority
            .store(DetectionAuthority::Process as u8, Ordering::Release);
        assert_eq!(
            pane.next(PATIENCE).await,
            Some(Seen::Detected(Agent::Claude)),
            "{detection_loop:?}"
        );
        kill_job(group);
    }
}

#[tokio::test]
async fn program_herdr_cannot_identify_is_still_seen_to_return_to_the_shell() {
    for detection_loop in LOOPS {
        let mut pane = Pane::start(detection_loop).await;
        pane.run("/bin/sleep 4").await;

        pane.set_authority(DetectionAuthority::Program);

        assert_eq!(pane.next(Duration::from_secs(2)).await, None);
        assert_eq!(
            pane.next(PATIENCE).await,
            Some(Seen::ShellReturned),
            "{detection_loop:?}"
        );
    }
}
