use std::time::Instant;

use super::{FullLifecycleHookSuppressionReason, TerminalState, TerminalStateMutation};
use crate::detect::Agent;

impl TerminalState {
    /// Not just `detected_agent`: that stays empty while a program reports its own status.
    pub(super) fn running_agent(&self) -> Option<Agent> {
        if self.program_status_active() {
            self.effective_known_agent()
        } else {
            self.detected_agent
        }
    }

    pub(super) fn forget_exited_agent(
        &mut self,
        exited: Agent,
        now: Instant,
    ) -> TerminalStateMutation {
        let previous_agent_label = self.effective_agent_label().map(str::to_string);
        let previous_known_agent = self.effective_known_agent();
        let previous_state = self.state;
        let previous_presentation = self.effective_presentation_for_state_at(previous_state, now);
        let previous_session = self.current_session_identity_for_persistence();
        let gone = |label: &str| crate::detect::parse_agent_label(label) == Some(exited);
        let hooked = self
            .hook_authority
            .take_if(|authority| gone(&authority.agent_label))
            .map(|hook| (hook.source, hook.agent_label, hook.session_ref));
        let persisted = self
            .persisted_agent_session
            .take_if(|session| gone(&session.agent))
            .map(|session| (session.source, session.agent, Some(session.session_ref)));
        if self
            .reported_resume
            .as_ref()
            .is_some_and(|resume| gone(&resume.agent))
        {
            self.set_reported_resume(None);
        }
        if let Some((source, agent_label, session_ref)) =
            hooked.or(persisted).filter(|(source, agent_label, _)| {
                crate::agent_resume::is_official_agent_source(source, agent_label)
            })
        {
            self.hook_report_sequences.remove(&source);
            self.suppress_full_lifecycle_hook_report_with_session_ref(
                source,
                agent_label,
                session_ref,
                FullLifecycleHookSuppressionReason::ProcessExit,
                now,
            );
        }
        TerminalStateMutation {
            effective_state_change: self.recompute_effective_state(
                previous_agent_label,
                previous_known_agent,
                previous_state,
                previous_presentation,
                now,
            ),
            session_ref_changed: previous_session
                != self.current_session_identity_for_persistence(),
            agent_released: false,
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::time::{Duration, Instant};

    use super::TerminalState;
    use crate::agent_resume::{
        normalize_session_start_source, session_ref_from_report, AgentSessionRef,
        PersistedAgentSession, ReportedAgentResume,
    };
    use crate::app::state::AppState;
    use crate::detect::{Agent, AgentState, ProgramStatus};
    use crate::events::AppEvent;
    use crate::layout::PaneId;
    use crate::terminal::state::TerminalStateMutation;
    use crate::terminal::TerminalId;

    #[derive(Debug, Clone, Copy)]
    struct Reporter {
        agent: Agent,
        source: &'static str,
        label: &'static str,
    }

    const CLAUDE: Reporter = Reporter {
        agent: Agent::Claude,
        source: "herdr:claude",
        label: "claude",
    };
    const AGY: Reporter = Reporter {
        agent: Agent::Antigravity,
        source: "herdr:antigravity_cli",
        label: "agy",
    };
    const PI: Reporter = Reporter {
        agent: Agent::Pi,
        source: "herdr:pi",
        label: "pi",
    };
    const CODEX: Reporter = Reporter {
        agent: Agent::Codex,
        source: "herdr:codex",
        label: "codex",
    };

    fn session(reporter: Reporter, id: &str) -> AgentSessionRef {
        // Pi's integration names its session by file, the others by id.
        let path = (reporter.agent == Agent::Pi)
            .then(|| std::env::temp_dir().join(id).display().to_string());
        session_ref_from_report(reporter.source, reporter.label, Some(id.into()), path).unwrap()
    }

    fn argv(reporter: Reporter, id: &str) -> Vec<String> {
        vec![
            reporter.label.into(),
            "--resume".into(),
            session(reporter, id).value,
        ]
    }

    fn next_seq() -> u64 {
        static SEQ: AtomicU64 = AtomicU64::new(1);
        SEQ.fetch_add(1, Ordering::Relaxed)
    }

    fn new_terminal() -> TerminalState {
        TerminalState::new(TerminalId::alloc(), "/tmp".into())
    }

    fn report_status(terminal: &mut TerminalState, agent: Option<Agent>) {
        let status = ProgramStatus {
            state: AgentState::Working,
            agent,
        };
        terminal.set_program_status_at(Some(status), Instant::now());
    }

    fn reporting(reporter: Reporter) -> TerminalState {
        let mut terminal = new_terminal();
        terminal.set_detected_state(Some(reporter.agent), AgentState::Idle);
        report_status(&mut terminal, Some(reporter.agent));
        terminal
    }

    /// The resume command that comes with a report, kept or refused as the API does it.
    fn report_resume(
        terminal: &mut TerminalState,
        reporter: Reporter,
        id: &str,
        newer: bool,
        seq: u64,
    ) -> bool {
        terminal.reconcile_reported_resume();
        if !newer
            || !terminal.session_ref_is_current(&session(reporter, id))
            || !terminal.can_record_reported_resume(reporter.source, reporter.label)
        {
            return false;
        }
        terminal.record_reported_resume(
            reporter.source,
            reporter.label,
            Some(seq),
            argv(reporter, id),
        );
        terminal.reconcile_reported_resume();
        resume(terminal) == Some(argv(reporter, id))
    }

    /// `pane.report_agent_session`; true when its resume command was kept.
    fn report_session(
        terminal: &mut TerminalState,
        reporter: Reporter,
        id: &str,
        start: Option<&str>,
    ) -> bool {
        let seq = next_seq();
        let newer = terminal.hook_report_is_newer(reporter.source, Some(seq));
        terminal.set_agent_session_ref_for_session_start(
            reporter.source.into(),
            reporter.label.into(),
            Some(session(reporter, id)),
            Some(seq),
            normalize_session_start_source(start.map(str::to_owned)),
        );
        report_resume(terminal, reporter, id, newer, seq)
    }

    /// `pane.report_agent`; true when its resume command was kept.
    fn report_state(terminal: &mut TerminalState, reporter: Reporter, id: &str) -> bool {
        let seq = next_seq();
        let newer = terminal.hook_report_is_newer(reporter.source, Some(seq));
        terminal.set_hook_authority_with_session_ref(
            reporter.source.into(),
            reporter.label.into(),
            AgentState::Idle,
            None,
            Some(session(reporter, id)),
            Some(seq),
        );
        report_resume(terminal, reporter, id, newer, seq)
    }

    /// The session a snapshot would save.
    fn saved(terminal: &TerminalState) -> Option<String> {
        terminal
            .current_session_identity_for_persistence()
            .map(|(_, _, _, value)| value)
    }

    fn resume(terminal: &TerminalState) -> Option<Vec<String>> {
        terminal.reported_resume().map(|resume| resume.argv.clone())
    }

    /// The reports each integration sends when a session starts.
    fn start_session(terminal: &mut TerminalState, reporter: Reporter, id: &str) -> bool {
        match reporter.agent {
            Agent::Pi => {
                report_session(terminal, reporter, id, Some("startup"));
                report_state(terminal, reporter, id)
            }
            Agent::Antigravity => report_session(terminal, reporter, id, None),
            _ => report_session(terminal, reporter, id, Some("startup")),
        }
    }

    fn assert_session(terminal: &TerminalState, reporter: Reporter, id: &str) {
        assert_eq!(saved(terminal), Some(session(reporter, id).value));
        assert_eq!(resume(terminal), Some(argv(reporter, id)));
    }

    #[test]
    fn resume_command_is_kept_and_replaced_after_a_clear() {
        for reporter in [CLAUDE, CODEX] {
            let mut terminal = reporting(reporter);

            assert!(report_session(
                &mut terminal,
                reporter,
                "a",
                Some("startup")
            ));
            assert_session(&terminal, reporter, "a");
            assert!(report_session(&mut terminal, reporter, "b", Some("clear")));
            assert_session(&terminal, reporter, "b");
        }
    }

    #[test]
    fn claude_resume_command_is_kept_when_status_came_before_detection() {
        let mut terminal = new_terminal();
        report_status(&mut terminal, Some(Agent::Claude));

        assert!(report_session(&mut terminal, CLAUDE, "a", Some("startup")));
        assert_session(&terminal, CLAUDE, "a");
    }

    #[test]
    fn agy_second_conversation_replaces_the_first() {
        let mut terminal = reporting(AGY);

        assert!(report_session(&mut terminal, AGY, "a", None));
        assert_session(&terminal, AGY, "a");
        assert!(report_session(&mut terminal, AGY, "b", None));
        assert_session(&terminal, AGY, "b");
    }

    #[test]
    fn pi_session_is_saved_and_replaced_by_a_new_one() {
        let mut terminal = reporting(PI);

        report_session(&mut terminal, PI, "a", Some("startup"));
        assert!(report_state(&mut terminal, PI, "a"));
        assert_session(&terminal, PI, "a");
        report_session(&mut terminal, PI, "b", Some("new"));
        assert!(report_state(&mut terminal, PI, "b"));
        assert_session(&terminal, PI, "b");
    }

    #[test]
    fn other_agents_are_refused_while_claude_reports() {
        for other in [CODEX, PI] {
            for claude_has_session in [false, true] {
                let mut terminal = reporting(CLAUDE);
                if claude_has_session {
                    assert!(start_session(&mut terminal, CLAUDE, "a"));
                }
                let before = (saved(&terminal), resume(&terminal));

                assert!(!start_session(&mut terminal, other, "x"), "{other:?}");
                assert!(!terminal.can_record_reported_resume(other.source, other.label));
                assert_eq!((saved(&terminal), resume(&terminal)), before, "{other:?}");
            }
        }
    }

    #[test]
    fn program_that_names_no_agent_keeps_the_detected_agents_resume_command() {
        let mut terminal = new_terminal();
        terminal.set_detected_state(Some(Agent::Claude), AgentState::Idle);
        report_status(&mut terminal, None);

        assert!(report_session(&mut terminal, CLAUDE, "a", Some("startup")));
        assert_session(&terminal, CLAUDE, "a");
    }

    #[test]
    fn killing_a_reporting_agent_forgets_its_session_and_resume_command() {
        for reporter in [CLAUDE, AGY, PI, CODEX] {
            let mut terminal = reporting(reporter);
            assert!(start_session(&mut terminal, reporter, "a"), "{reporter:?}");
            assert_session(&terminal, reporter, "a");

            terminal.clear_program_status_on_exit(Instant::now());
            terminal.reconcile_reported_resume();

            assert_eq!(saved(&terminal), None, "{reporter:?}");
            assert_eq!(resume(&terminal), None, "{reporter:?}");
            assert!(
                !terminal.record_reported_resume(
                    reporter.source,
                    reporter.label,
                    Some(next_seq()),
                    argv(reporter, "a"),
                ),
                "{reporter:?}"
            );
        }
    }

    fn clear_status(terminal: &mut TerminalState, at: Instant) -> TerminalStateMutation {
        let mutation = terminal.set_program_status_at(None, at).unwrap();
        terminal.reconcile_reported_resume();
        mutation
    }

    fn process_detected(terminal: &mut TerminalState, reporter: Reporter) -> TerminalStateMutation {
        let mutation = terminal.set_detected_agent_process_at(reporter.agent, Instant::now());
        terminal.reconcile_reported_resume();
        mutation
    }

    fn process_exits(terminal: &mut TerminalState, reporter: Reporter) {
        terminal.set_detected_state_with_screen_signals_at(
            Some(reporter.agent),
            AgentState::Idle,
            false,
            false,
            false,
            true,
            Instant::now(),
        );
        terminal.reconcile_reported_resume();
    }

    fn restore_resume(terminal: &mut TerminalState, reporter: Reporter, id: &str) {
        terminal.restore_reported_resume(ReportedAgentResume {
            source: reporter.source.into(),
            agent: reporter.label.into(),
            argv: argv(reporter, id),
        });
        terminal.reconcile_reported_resume();
    }

    fn assert_forgotten(terminal: &TerminalState, reporter: Reporter) {
        assert_eq!(saved(terminal), None, "{reporter:?}");
        assert_eq!(resume(terminal), None, "{reporter:?}");
        assert_eq!(terminal.agent_name, None, "{reporter:?}");
    }

    #[test]
    fn process_exit_after_a_clear_forgets_the_session() {
        for reporter in [CLAUDE, PI, CODEX] {
            // The exit can be seen before detection announces the agent again.
            for announced_again in [true, false] {
                let mut terminal = reporting(reporter);
                assert!(start_session(&mut terminal, reporter, "a"), "{reporter:?}");
                terminal.set_agent_name("worker".into());

                clear_status(&mut terminal, Instant::now());
                if announced_again {
                    process_detected(&mut terminal, reporter);
                    assert_session(&terminal, reporter, "a");
                }
                process_exits(&mut terminal, reporter);

                assert_forgotten(&terminal, reporter);
            }
        }
    }

    #[test]
    fn pi_conversation_reported_before_detection_is_saved_once_it_reports() {
        let mut terminal = new_terminal();
        assert!(!start_session(&mut terminal, PI, "a"));
        report_status(&mut terminal, Some(Agent::Pi));
        assert_eq!(saved(&terminal), None);

        assert!(process_detected(&mut terminal, PI).session_ref_changed);
        assert_eq!(saved(&terminal), Some(session(PI, "a").value));

        assert!(!process_detected(&mut terminal, PI).session_ref_changed);
        assert_eq!(saved(&terminal), Some(session(PI, "a").value));
    }

    #[test]
    fn detecting_a_reporting_pi_again_lets_no_older_session_back_in() {
        let mut terminal = reporting(PI);
        assert!(start_session(&mut terminal, PI, "a"));
        clear_status(&mut terminal, Instant::now());
        process_detected(&mut terminal, PI);
        process_exits(&mut terminal, PI);
        let late_seq = next_seq();

        start_session(&mut terminal, PI, "b");
        report_status(&mut terminal, Some(Agent::Pi));
        process_detected(&mut terminal, PI);
        assert_eq!(saved(&terminal), Some(session(PI, "b").value));
        process_detected(&mut terminal, PI);

        for late in ["a", "older"] {
            terminal.set_agent_session_ref_for_session_start(
                PI.source.into(),
                PI.label.into(),
                Some(session(PI, late)),
                Some(late_seq),
                normalize_session_start_source(Some("new".into())),
            );
            assert_eq!(saved(&terminal), Some(session(PI, "b").value), "{late}");
        }
    }

    #[test]
    fn exit_forgets_the_session_of_a_program_that_names_no_agent() {
        let (mut app, pane_id, terminal_id) = app_reporting(CLAUDE);
        app.handle_app_event(AppEvent::ProgramStatusChanged {
            pane_id,
            status: Some(ProgramStatus {
                state: AgentState::Idle,
                agent: None,
            }),
            observed_at: Instant::now(),
        });

        screen_state(&mut app, pane_id, Agent::Claude, true);

        assert_forgotten(&app.terminals[&terminal_id], CLAUDE);
    }

    #[test]
    fn reporting_claude_takes_the_pane_over_from_another_agents_session() {
        let mut terminal = reporting(CLAUDE);
        terminal.persisted_agent_session = Some(PersistedAgentSession {
            source: CODEX.source.into(),
            agent: CODEX.label.into(),
            session_ref: session(CODEX, "old"),
        });

        assert!(report_session(&mut terminal, CLAUDE, "a", Some("startup")));
        assert_session(&terminal, CLAUDE, "a");
    }

    #[test]
    fn releasing_a_reporting_agents_hooks_keeps_its_name() {
        let mut terminal = reporting(CLAUDE);
        assert!(report_session(&mut terminal, CLAUDE, "a", Some("startup")));
        terminal.set_agent_name("worker".into());

        let mutation = terminal
            .release_agent_with_mutation(CLAUDE.source, CLAUDE.label, Some(next_seq()))
            .unwrap();

        assert!(!mutation.agent_released);
        assert_eq!(terminal.agent_name.as_deref(), Some("worker"));
    }

    #[test]
    fn another_agents_resume_command_is_dropped_while_claude_reports() {
        let mut terminal = reporting(CLAUDE);

        restore_resume(&mut terminal, CODEX, "c");

        assert_eq!(resume(&terminal), None);
    }

    fn app_reporting(reporter: Reporter) -> (AppState, PaneId, TerminalId) {
        let mut app = AppState::test_with_adversarial_identity_state();
        let workspace = &app.workspaces[0];
        let pane_id = workspace.tabs[workspace.active_tab].root_pane;
        let terminal_id = workspace.panes[&pane_id].attached_terminal_id.clone();
        app.handle_app_event(AppEvent::AgentProcessDetected {
            pane_id,
            agent: reporter.agent,
            observed_at: Instant::now(),
        });
        app.handle_app_event(AppEvent::ProgramStatusChanged {
            pane_id,
            status: Some(ProgramStatus {
                state: AgentState::Working,
                agent: Some(reporter.agent),
            }),
            observed_at: Instant::now(),
        });
        app.handle_app_event(AppEvent::AgentSessionReported {
            pane_id,
            source: reporter.source.into(),
            agent_label: reporter.label.into(),
            seq: Some(next_seq()),
            session_ref: Some(session(reporter, "a")),
            session_start_source: Some("startup".into()),
        });
        if reporter.agent == Agent::Pi {
            app.handle_app_event(AppEvent::HookStateReported {
                pane_id,
                source: reporter.source.into(),
                agent_label: reporter.label.into(),
                state: AgentState::Working,
                message: None,
                seq: Some(next_seq()),
                session_ref: Some(session(reporter, "a")),
            });
        }
        app.handle_app_event(AppEvent::AgentResumeReported {
            pane_id,
            source: reporter.source.into(),
            agent_label: reporter.label.into(),
            seq: Some(next_seq()),
            argv: argv(reporter, "a"),
        });
        let terminal = app.terminals.get_mut(&terminal_id).unwrap();
        terminal.set_agent_name("worker".into());
        assert_session(terminal, reporter, "a");
        (app, pane_id, terminal_id)
    }

    fn screen_state(app: &mut AppState, pane_id: PaneId, agent: Agent, process_exited: bool) {
        app.handle_app_event(AppEvent::StateChanged {
            pane_id,
            agent: Some(agent),
            state: AgentState::Idle,
            visible_blocker: false,
            visible_working: false,
            process_exited,
            observed_at: Instant::now(),
        });
    }

    #[test]
    fn exit_without_a_clear_ends_the_report_and_forgets_the_agent() {
        for reporter in [CLAUDE, PI, CODEX] {
            let (mut app, pane_id, terminal_id) = app_reporting(reporter);

            screen_state(&mut app, pane_id, reporter.agent, false);
            let terminal = &app.terminals[&terminal_id];
            assert!(terminal.program_status_active(), "{reporter:?}");
            assert_eq!(terminal.state, AgentState::Working, "{reporter:?}");
            assert_session(terminal, reporter, "a");

            screen_state(&mut app, pane_id, reporter.agent, true);
            let terminal = &app.terminals[&terminal_id];
            assert!(!terminal.program_status_active(), "{reporter:?}");
            assert_forgotten(terminal, reporter);

            app.handle_app_event(AppEvent::ProgramStatusChanged {
                pane_id,
                status: None,
                observed_at: Instant::now(),
            });
            let terminal = &app.terminals[&terminal_id];
            assert!(!terminal.program_status_active(), "{reporter:?}");
            assert_forgotten(terminal, reporter);
            app.assert_invariants_for_test();
        }
    }

    #[test]
    fn an_agent_that_ends_beside_a_reporting_one_takes_only_its_own_conversation() {
        for (exited, reporter, after_report) in [
            (CLAUDE, PI, false),
            (CLAUDE, PI, true),
            (PI, CLAUDE, false),
            (PI, CLAUDE, true),
        ] {
            let mut terminal = reporting(exited);
            assert!(start_session(&mut terminal, exited, "a"), "{exited:?}");
            terminal.set_agent_name("worker".into());
            report_status(&mut terminal, Some(reporter.agent));
            let reported_at = terminal.program_status_observed_at.unwrap();
            let exit_seen = if after_report {
                reported_at + Duration::from_millis(1)
            } else {
                reported_at - Duration::from_millis(1)
            };

            let mutation = terminal.set_detected_state_with_screen_signals_at(
                Some(exited.agent),
                AgentState::Idle,
                false,
                false,
                false,
                true,
                exit_seen,
            );

            assert!(!mutation.agent_released, "{exited:?}");
            assert!(mutation.session_ref_changed, "{exited:?}");
            assert_eq!(terminal.effective_agent_label(), Some(reporter.label));
            assert_eq!(terminal.state, AgentState::Working, "{exited:?}");
            assert_eq!(terminal.agent_name.as_deref(), Some("worker"), "{exited:?}");
            assert_eq!(saved(&terminal), None, "{exited:?}");
            assert_eq!(resume(&terminal), None, "{exited:?}");
            assert!(terminal.hook_authority.is_none(), "{exited:?}");
        }
    }

    #[test]
    fn detecting_a_reporting_pi_leaves_a_hook_clear_in_place() {
        let mut terminal = new_terminal();
        terminal.persisted_agent_session = Some(PersistedAgentSession {
            source: PI.source.into(),
            agent: PI.label.into(),
            session_ref: session(PI, "a"),
        });
        terminal.release_agent_with_mutation(PI.source, PI.label, Some(next_seq()));
        start_session(&mut terminal, PI, "b");
        report_status(&mut terminal, Some(Agent::Pi));
        assert!(terminal.suppressed_full_lifecycle_hook_reports[PI.source]
            .replacement_session_ref
            .is_some());

        process_detected(&mut terminal, PI);

        assert!(terminal
            .suppressed_full_lifecycle_hook_reports
            .contains_key(PI.source));
    }

    #[test]
    fn detection_seen_before_an_exit_releases_no_waiting_conversation() {
        let mut terminal = new_terminal();
        start_session(&mut terminal, PI, "a");
        report_status(&mut terminal, Some(Agent::Pi));
        let exited_at = terminal.suppressed_full_lifecycle_hook_reports[PI.source].observed_at;

        terminal.set_detected_agent_process_at(Agent::Pi, exited_at - Duration::from_millis(1));
        assert_eq!(saved(&terminal), None);

        terminal.set_detected_agent_process_at(Agent::Pi, exited_at + Duration::from_millis(1));
        assert_eq!(saved(&terminal), Some(session(PI, "a").value));
    }
}
