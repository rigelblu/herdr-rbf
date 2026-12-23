//! Holds a program's first "blocked" report for a short wait, so a program that
//! says it's blocked only while it starts raises no alert.

use std::time::{Duration, Instant};

use tokio::sync::mpsc;

use super::terminal::{PaneTerminal, ProgramStatusReport};
use crate::detect::{Agent, AgentState};
use crate::events::AppEvent;
use crate::layout::PaneId;

const LAUNCH_BLOCK_WAIT: Duration = Duration::from_secs(2);
const SIGN_IN_LIMIT: Duration = Duration::from_secs(60);

#[derive(Default)]
pub(super) struct LaunchBlock {
    /// How many more reads with reports count as a program's first.
    starting_reads: u8,
    held: Option<Held>,
}

#[derive(Clone, Copy)]
struct Held {
    report: ProgramStatusReport,
    waiting_since: Instant,
}

impl Held {
    fn may_be_agy_signing_in(&self, now: Instant) -> bool {
        let (since, status) = self.report;
        let agent = status.and_then(|status| status.agent);
        agent.is_none_or(|agent| agent == Agent::Antigravity)
            && now.saturating_duration_since(since) < SIGN_IN_LIMIT
    }

    fn is_due(&self, now: Instant) -> bool {
        now.saturating_duration_since(self.waiting_since) >= LAUNCH_BLOCK_WAIT
            || now.saturating_duration_since(self.report.0) >= SIGN_IN_LIMIT
    }
}

impl LaunchBlock {
    /// A program asks whether its reports are read when it starts.
    pub(super) fn program_asked(
        &mut self,
        read_has_reports: bool,
        latest: &mut Option<ProgramStatusReport>,
    ) {
        // The query and the reports of one read lose their order, so reports in
        // the query's own read may be the previous program's.
        self.starting_reads = if read_has_reports { 2 } else { 1 };
        if self.held.take().is_some() {
            *latest = None;
        }
    }

    pub(super) fn holds(
        &mut self,
        report: ProgramStatusReport,
        previous: Option<ProgramStatusReport>,
    ) -> bool {
        let (_, status) = report;
        let blocked = status.is_some_and(|status| status.state == AgentState::Blocked);
        let first = self.starting_reads > 0 || previous.is_none_or(|(_, status)| status.is_none());
        match &mut self.held {
            Some(held) if blocked => held.report.1 = status,
            None if blocked && first => {
                self.held = Some(Held {
                    report,
                    waiting_since: report.0,
                });
            }
            _ => {
                self.held = None;
                if self.starting_reads == 1 {
                    self.starting_reads = 0;
                }
                return false;
            }
        }
        true
    }

    pub(super) fn read_queued(&mut self) {
        self.starting_reads = self.starting_reads.saturating_sub(1);
    }

    pub(super) fn shell_returned(&mut self) {
        self.held = None;
    }

    /// Keep waiting after the sign-in line leaves: agy can clear it before taking the
    /// report back.
    fn saw_signing_in(&mut self, seen: Held, now: Instant) {
        if let Some(held) = &mut self.held {
            if held.report == seen.report {
                held.waiting_since = held.waiting_since.max(now);
            }
        }
    }

    fn release(
        &mut self,
        due: ProgramStatusReport,
        shell_idle: bool,
        checked_at: Instant,
        latest: &mut Option<ProgramStatusReport>,
    ) -> Option<ProgramStatusReport> {
        if self.held.is_none_or(|held| held.report != due) {
            return None;
        }
        if shell_idle {
            // A report newer than the check may come from a program the check didn't see.
            if latest.is_none_or(|(at, _)| at <= checked_at) {
                self.held = None;
                *latest = None;
            }
            return None;
        }
        self.held = None;
        self.starting_reads = 0;
        Some(due)
    }
}

/// Passes on a report that has waited long enough, unless its program is gone.
pub(super) async fn pass_on_launch_block(
    terminal: &PaneTerminal,
    pid: u32,
    now: Instant,
    state_events: &mpsc::Sender<AppEvent>,
    pane_id: PaneId,
) {
    let Some(held) = terminal.with_launch_block(|block, _| block.held) else {
        return;
    };
    if held.may_be_agy_signing_in(now)
        && crate::detect::agy_is_signing_in(&terminal.detection_text())
    {
        terminal.with_launch_block(|block, _| block.saw_signing_in(held, now));
        return;
    }
    if !held.is_due(now) {
        return;
    }
    let due = held.report;
    let shell_idle = pid != 0
        && tokio::task::spawn_blocking(move || crate::detect::pane_shell_is_idle(pid))
            .await
            .unwrap_or(false);
    let released =
        terminal.with_launch_block(|block, latest| block.release(due, shell_idle, now, latest));
    if let Some((observed_at, status)) = released {
        let _ = state_events
            .send(AppEvent::ProgramStatusChanged {
                pane_id,
                status,
                observed_at,
            })
            .await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::detect::ProgramStatus;
    use crate::pane::terminal::GhosttyPaneTerminal;

    const QUERY: &[u8] = b"\x1b]7501;?\x07";
    const BLOCKED: &[u8] = b"\x1b]7501;state=blocked\x07";
    const WORKING: &[u8] = b"\x1b]7501;state=working\x07";
    const IDLE: &[u8] = b"\x1b]7501;state=idle\x07";
    const CLEAR: &[u8] = b"\x1b]7501;state=clear\x07";

    fn status(state: AgentState) -> Option<ProgramStatus> {
        Some(ProgramStatus { state, agent: None })
    }

    fn new_pane() -> PaneTerminal {
        let (tx, _rx) = mpsc::channel(4);
        let terminal = crate::ghostty::Terminal::new(20, 5, 0).unwrap();
        PaneTerminal::new(GhosttyPaneTerminal::new(terminal, tx).unwrap())
    }

    fn read(pane: &PaneTerminal, bytes: &[u8]) {
        let (tx, _rx) = mpsc::channel(4);
        let result = pane.process_pty_bytes(PaneId::from_raw(1), 0, bytes, &tx);
        pane.queue_program_status_reports(result.program_status_reports);
    }

    fn queued(pane: &PaneTerminal) -> Vec<Option<ProgramStatus>> {
        pane.take_program_status_reports()
            .into_iter()
            .map(|(_, status)| status)
            .collect()
    }

    fn latest(pane: &PaneTerminal) -> Option<ProgramStatusReport> {
        pane.with_launch_block(|_, latest| *latest)
    }

    fn reported_at(pane: &PaneTerminal) -> Instant {
        latest(pane).expect("no report").0
    }

    async fn pass(pane: &PaneTerminal, pid: u32, now: Instant) -> Vec<ProgramStatusReport> {
        let (events, mut receiver) = mpsc::channel(4);
        pass_on_launch_block(pane, pid, now, &events, PaneId::from_raw(1)).await;
        let mut passed = Vec::new();
        while let Ok(event) = receiver.try_recv() {
            if let AppEvent::ProgramStatusChanged {
                status,
                observed_at,
                ..
            } = event
            {
                passed.push((observed_at, status));
            }
        }
        passed
    }

    #[tokio::test]
    async fn blocked_then_idle_within_the_wait_gives_only_idle() {
        let pane = new_pane();
        read(&pane, BLOCKED);
        let held_at = reported_at(&pane);
        read(&pane, IDLE);

        assert_eq!(queued(&pane), [status(AgentState::Idle)]);
        assert!(pass(&pane, 0, held_at + LAUNCH_BLOCK_WAIT).await.is_empty());
    }

    #[tokio::test]
    async fn blocked_alone_comes_out_once_after_the_wait_with_its_own_time() {
        let pane = new_pane();
        read(&pane, BLOCKED);
        let held_at = reported_at(&pane);
        assert!(queued(&pane).is_empty());

        let early = held_at + LAUNCH_BLOCK_WAIT - Duration::from_millis(1);
        assert!(pass(&pane, 0, early).await.is_empty());
        let due = held_at + LAUNCH_BLOCK_WAIT;
        assert_eq!(
            pass(&pane, 0, due).await,
            [(held_at, status(AgentState::Blocked))]
        );
        assert!(pass(&pane, 0, due).await.is_empty());
        assert!(queued(&pane).is_empty());
    }

    #[tokio::test]
    async fn blocked_waits_while_agy_signs_in_and_two_seconds_more() {
        for blocked in [BLOCKED, b"\x1b]7501;state=blocked:app=agy\x07".as_slice()] {
            let pane = new_pane();
            read(&pane, "\u{28fe} Signing in...".as_bytes());
            read(&pane, blocked);
            let report = latest(&pane).unwrap();
            let last_seen = report.0 + 5 * LAUNCH_BLOCK_WAIT;
            assert!(pass(&pane, 0, last_seen).await.is_empty());

            read(&pane, b"\x1b[2J\x1b[HSelect login method");
            let early = last_seen + LAUNCH_BLOCK_WAIT - Duration::from_millis(1);
            assert!(pass(&pane, 0, early).await.is_empty());
            let due = last_seen + LAUNCH_BLOCK_WAIT;
            assert_eq!(pass(&pane, 0, due).await, [report]);
        }
    }

    #[tokio::test]
    async fn blocked_comes_out_when_signing_in_takes_too_long() {
        let pane = new_pane();
        read(&pane, "\u{28fe} Signing in...".as_bytes());
        read(&pane, BLOCKED);
        let held_at = reported_at(&pane);
        let early = held_at + SIGN_IN_LIMIT - Duration::from_millis(1);
        assert!(pass(&pane, 0, early).await.is_empty());

        assert_eq!(
            pass(&pane, 0, held_at + SIGN_IN_LIMIT).await,
            [(held_at, status(AgentState::Blocked))]
        );
    }

    #[tokio::test]
    async fn an_old_sign_in_line_or_another_agent_waits_two_seconds() {
        let left_behind = "\u{28fe} Signing in...\r\n$ agy".as_bytes();
        let last_line = "\u{28fe} Signing in...".as_bytes();
        for (screen, blocked) in [
            (left_behind, BLOCKED),
            (last_line, b"\x1b]7501;state=blocked:app=pi\x07".as_slice()),
        ] {
            let pane = new_pane();
            read(&pane, screen);
            read(&pane, blocked);
            let due = reported_at(&pane) + LAUNCH_BLOCK_WAIT;
            assert_eq!(pass(&pane, 0, due).await.len(), 1);
        }
    }

    #[tokio::test]
    async fn a_sign_in_seen_for_one_report_does_not_move_the_next_ones_wait() {
        let pane = new_pane();
        read(&pane, BLOCKED);
        let first = pane.with_launch_block(|block, _| block.held.unwrap());
        read(&pane, IDLE);
        read(&pane, CLEAR);
        tokio::time::sleep(Duration::from_millis(10)).await;
        read(&pane, BLOCKED);
        let due = reported_at(&pane) + LAUNCH_BLOCK_WAIT;
        pane.with_launch_block(|block, _| block.saw_signing_in(first, due));

        assert_eq!(pass(&pane, 0, due).await.len(), 1);
    }

    #[test]
    fn working_then_blocked_gives_both_at_once() {
        let pane = new_pane();
        read(&pane, WORKING);
        read(&pane, BLOCKED);

        assert_eq!(
            queued(&pane),
            [status(AgentState::Working), status(AgentState::Blocked)]
        );
    }

    #[tokio::test]
    async fn second_blocked_keeps_the_first_time_and_takes_the_newest_name() {
        let pane = new_pane();
        read(&pane, b"\x1b]7501;state=blocked:app=claude-code\x07");
        let held_at = reported_at(&pane);
        tokio::time::sleep(Duration::from_millis(10)).await;
        read(&pane, b"\x1b]7501;state=blocked:app=pi\x07");
        assert!(queued(&pane).is_empty());

        let passed = pass(&pane, 0, held_at + LAUNCH_BLOCK_WAIT).await;
        assert_eq!(
            passed,
            [(
                held_at,
                Some(ProgramStatus {
                    state: AgentState::Blocked,
                    agent: Some(Agent::Pi)
                })
            )]
        );
        let later = held_at + 2 * LAUNCH_BLOCK_WAIT;
        assert!(pass(&pane, 0, later).await.is_empty());
    }

    #[tokio::test]
    async fn blocked_then_clear_gives_only_the_clear() {
        let pane = new_pane();
        read(&pane, BLOCKED);
        let held_at = reported_at(&pane);
        read(&pane, CLEAR);

        assert_eq!(queued(&pane), [None]);
        assert!(pass(&pane, 0, held_at + LAUNCH_BLOCK_WAIT).await.is_empty());
    }

    #[tokio::test]
    async fn blocked_after_clear_waits_and_leaves_the_queued_clear_alone() {
        let pane = new_pane();
        read(&pane, WORKING);
        assert_eq!(queued(&pane), [status(AgentState::Working)]);
        read(&pane, CLEAR);
        read(&pane, BLOCKED);
        let held_at = reported_at(&pane);
        read(&pane, BLOCKED);

        assert_eq!(queued(&pane), [None]);
        let passed = pass(&pane, 0, held_at + LAUNCH_BLOCK_WAIT).await;
        assert_eq!(passed, [(held_at, status(AgentState::Blocked))]);
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn blocked_from_a_killed_program_is_dropped_once_the_shell_is_idle() {
        use portable_pty::{native_pty_system, CommandBuilder, PtySize};
        use std::io::{Read, Write};

        async fn wait_until(what: &str, ready: impl Fn() -> bool) {
            let deadline = Instant::now() + Duration::from_secs(60);
            while !ready() {
                assert!(Instant::now() < deadline, "timed out waiting until {what}");
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        }

        let pair = native_pty_system()
            .openpty(PtySize {
                rows: 24,
                cols: 80,
                pixel_width: 0,
                pixel_height: 0,
            })
            .unwrap();
        let mut cmd = CommandBuilder::new("/bin/sh");
        cmd.arg("-i");
        cmd.env("ENV", "/dev/null");
        let mut shell = pair.slave.spawn_command(cmd).unwrap();
        let pid = shell.process_id().unwrap();
        let mut reader = pair.master.try_clone_reader().unwrap();
        std::thread::spawn(move || {
            let mut buffer = [0u8; 1024];
            while matches!(reader.read(&mut buffer), Ok(read) if read > 0) {}
        });
        let mut writer = pair.master.take_writer().unwrap();

        wait_until("the shell is idle", || {
            crate::detect::pane_shell_is_idle(pid)
        })
        .await;
        writer.write_all(b"sleep 60\n").unwrap();
        let foreground = || crate::detect::foreground_process_group_id(pid);
        wait_until("the program runs", || {
            foreground().is_some_and(|group| group != pid)
        })
        .await;

        let running = new_pane();
        read(&running, BLOCKED);
        let held_at = reported_at(&running);
        assert!(queued(&running).is_empty());
        let passed = pass(&running, pid, held_at + LAUNCH_BLOCK_WAIT).await;
        assert_eq!(passed, [(held_at, status(AgentState::Blocked))]);

        let pane = new_pane();
        read(&pane, BLOCKED);
        let held_at = reported_at(&pane);
        let program = foreground().unwrap();
        assert_ne!(program, pid);
        // SAFETY: signals only the process group this test's shell just started.
        unsafe {
            libc::kill(-(program as libc::pid_t), libc::SIGKILL);
        }
        wait_until("the shell is idle again", || {
            crate::detect::pane_shell_is_idle(pid)
        })
        .await;

        assert!(pass(&pane, pid, held_at + LAUNCH_BLOCK_WAIT)
            .await
            .is_empty());
        assert!(queued(&pane).is_empty());
        assert_eq!(latest(&pane), None);

        read(&pane, BLOCKED);
        assert!(queued(&pane).is_empty(), "the next report counts as first");

        shell.kill().ok();
        shell.wait().ok();
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn blocked_from_a_running_program_is_let_out_by_the_panes_own_loop() {
        let (events, mut receiver) = mpsc::channel(64);
        let argv = [
            "/bin/sh",
            "-c",
            "printf '\\033]7501;state=blocked\\007'; sleep 60; :",
        ]
        .map(String::from);
        let _runtime = crate::pane::PaneRuntime::spawn_argv_command(
            PaneId::from_raw(1),
            24,
            80,
            std::env::temp_dir(),
            &argv,
            &crate::pane::PaneLaunchEnv::default(),
            crate::pane::AgentDetection::Enabled,
            0,
            crate::terminal_theme::TerminalTheme::default(),
            None,
            events,
            std::sync::Arc::new(tokio::sync::Notify::new()),
            std::sync::Arc::new(crate::render_signal::RenderSignal::new()),
        )
        .unwrap();

        let (status_passed, waited) = tokio::time::timeout(Duration::from_secs(60), async {
            while let Some(event) = receiver.recv().await {
                if let AppEvent::ProgramStatusChanged {
                    status,
                    observed_at,
                    ..
                } = event
                {
                    return (status, observed_at.elapsed());
                }
            }
            panic!("the event channel closed before the held report came out");
        })
        .await
        .expect("the held report never came out");

        assert_eq!(status_passed, status(AgentState::Blocked));
        assert!(waited >= LAUNCH_BLOCK_WAIT, "came out after {waited:?}");
    }

    #[test]
    fn blocked_after_a_query_is_held_even_when_the_last_program_was_idle() {
        let apart: &[&[u8]] = &[IDLE, QUERY, BLOCKED];
        let together = [IDLE, QUERY, BLOCKED].concat();
        let in_one: &[&[u8]] = &[&together];
        let idle_and_query = [IDLE, QUERY].concat();
        let in_two: &[&[u8]] = &[&idle_and_query, BLOCKED];

        for reads in [apart, in_one, in_two] {
            let pane = new_pane();
            for bytes in reads {
                read(&pane, bytes);
            }
            assert!(
                !queued(&pane).contains(&status(AgentState::Blocked)),
                "not held for {reads:?}"
            );
            assert_eq!(latest(&pane).unwrap().1, status(AgentState::Blocked));
        }

        let pane = new_pane();
        for bytes in [IDLE, QUERY, WORKING, BLOCKED] {
            read(&pane, bytes);
        }
        assert_eq!(queued(&pane).last(), Some(&status(AgentState::Blocked)));
    }

    #[tokio::test]
    async fn query_drops_the_held_report_and_the_next_one_waits_on_its_own_time() {
        let pane = new_pane();
        read(&pane, BLOCKED);
        let first_at = reported_at(&pane);
        read(&pane, QUERY);

        assert_eq!(latest(&pane), None);
        #[cfg(unix)]
        assert_eq!(pane.latest_program_status_report(), None);
        assert!(pass(&pane, 0, first_at + LAUNCH_BLOCK_WAIT)
            .await
            .is_empty());

        tokio::time::sleep(Duration::from_millis(10)).await;
        read(&pane, BLOCKED);
        let second_at = reported_at(&pane);
        assert!(queued(&pane).is_empty());
        assert!(pass(&pane, 0, first_at + LAUNCH_BLOCK_WAIT)
            .await
            .is_empty());
        let passed = pass(&pane, 0, second_at + LAUNCH_BLOCK_WAIT).await;
        assert_eq!(passed, [(second_at, status(AgentState::Blocked))]);
    }

    #[test]
    fn report_newer_than_an_idle_shell_check_stays_held_for_the_next_one() {
        let blocked = status(AgentState::Blocked);
        let first = (Instant::now(), blocked);
        let mut block = LaunchBlock::default();
        assert!(block.holds(first, None));
        let checked_at = first.0 + LAUNCH_BLOCK_WAIT;
        let held = block.held.filter(|held| held.is_due(checked_at)).unwrap();
        let due = held.report;

        let newer = (checked_at + Duration::from_millis(1), blocked);
        assert!(block.holds(newer, Some(first)));
        let mut latest = Some(newer);

        assert_eq!(block.release(due, true, checked_at, &mut latest), None);
        assert_eq!(latest, Some(newer));
        let next_check = checked_at + Duration::from_millis(300);
        let held = block.held.expect("no longer held");
        assert!(held.is_due(next_check));
        let due = held.report;
        assert_eq!(
            block.release(due, false, next_check, &mut latest),
            Some(first)
        );
    }

    #[tokio::test]
    async fn blocked_after_the_first_one_is_let_out_does_not_wait_again() {
        let pane = new_pane();
        read(&pane, &[QUERY, BLOCKED].concat());
        let held_at = reported_at(&pane);
        assert!(queued(&pane).is_empty());
        let due = held_at + LAUNCH_BLOCK_WAIT;
        assert_eq!(
            pass(&pane, 0, due).await,
            [(held_at, status(AgentState::Blocked))]
        );

        read(&pane, BLOCKED);
        assert!(queued(&pane).is_empty());
        let later = reported_at(&pane) + LAUNCH_BLOCK_WAIT;
        assert!(pass(&pane, 0, later).await.is_empty());

        read(&pane, &[WORKING, BLOCKED].concat());
        assert_eq!(
            queued(&pane),
            [status(AgentState::Working), status(AgentState::Blocked)]
        );
    }

    #[test]
    fn blocked_after_the_first_report_since_a_query_goes_at_once() {
        let pane = new_pane();
        read(&pane, QUERY);
        read(&pane, &[WORKING, BLOCKED].concat());

        assert_eq!(
            queued(&pane),
            [status(AgentState::Working), status(AgentState::Blocked)]
        );
    }

    #[tokio::test]
    async fn accepted_shell_return_drops_the_held_report() {
        let pane = new_pane();
        read(&pane, BLOCKED);
        let held_at = reported_at(&pane);
        assert!(queued(&pane).is_empty());

        assert!(pane.accept_reported_shell_return(Instant::now()));

        assert!(pass(&pane, 0, held_at + LAUNCH_BLOCK_WAIT).await.is_empty());
    }

    #[cfg(unix)]
    #[test]
    fn held_report_is_handed_off_as_blocked() {
        let pane = new_pane();
        read(&pane, BLOCKED);

        let handed_off = pane.latest_program_status_report().unwrap();
        assert_eq!(handed_off.1, status(AgentState::Blocked));
        assert!(queued(&pane).is_empty());
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn blocked_after_a_handoff_is_let_out_once_by_the_handoff_loop() {
        use std::sync::atomic::Ordering;

        let (mut runtime, _input) = crate::pane::PaneRuntime::test_with_channel(80, 24);
        runtime.detection_authority.store(
            crate::pane::DetectionAuthority::Program as u8,
            Ordering::Release,
        );
        runtime
            .self_reported_agent_active
            .store(true, Ordering::Release);
        let mut events = runtime.test_start_basic_detection();

        read(&runtime.terminal, BLOCKED);
        let held_at = reported_at(&runtime.terminal);
        let event = tokio::time::timeout(Duration::from_secs(60), events.recv())
            .await
            .expect("the held report never came out");
        let waited = held_at.elapsed();

        assert!(
            matches!(
                event,
                Some(AppEvent::ProgramStatusChanged { status: passed, observed_at, .. })
                    if passed == status(AgentState::Blocked) && observed_at == held_at
            ),
            "unexpected event"
        );
        assert!(waited >= LAUNCH_BLOCK_WAIT, "came out after {waited:?}");
        assert!(
            tokio::time::timeout(Duration::from_secs(1), events.recv())
                .await
                .is_err(),
            "came out twice"
        );
    }
}
