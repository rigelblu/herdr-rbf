//! herdr-rbf: who sizes a terminal attached through a client shell
//! (`herdr terminal attach`).
//!
//! The attached client owns the attachment the whole time. Its resize lock is
//! released while a workspace shell is using the tab, and taken back when the
//! attached client is used again or no workspace shell views the tab any more.
//! Raw `TerminalAttach` clients keep their lock until they disconnect.

use super::*;
use crate::terminal::TerminalId;
use crate::ui::TabSurfaceTarget;

impl HeadlessServer {
    /// The client attached to `terminal_id` through a client shell.
    pub(super) fn is_semantic_attach_owner(&self, terminal_id: &str) -> Option<u64> {
        let client_id = *self.terminal_attach_owners.get(terminal_id)?;
        let client = self.clients.get(&client_id)?;
        (matches!(client.mode, ClientConnectionMode::ClientShell)
            && client.attached_terminal_id() == Some(terminal_id))
        .then_some(client_id)
    }

    /// The semantic-attached terminals a viewer of `target` sees that are locked.
    fn locked_semantic_terminals(&self, target: TabSurfaceTarget) -> Vec<TerminalId> {
        if self.app.state.direct_attach_resize_locks.is_empty() {
            return Vec::new();
        }
        let Some(tab) = self
            .app
            .state
            .workspaces
            .get(target.workspace_index)
            .and_then(|workspace| workspace.tabs.get(target.tab_index))
        else {
            return Vec::new();
        };
        let pane_ids = if tab.zoomed {
            vec![tab.layout.focused()]
        } else {
            tab.layout.pane_ids()
        };
        pane_ids
            .iter()
            .filter_map(|pane_id| tab.panes.get(pane_id))
            .map(|pane| &pane.attached_terminal_id)
            .filter(|terminal_id| {
                self.app
                    .state
                    .direct_attach_resize_locks
                    .contains(*terminal_id)
                    && self
                        .is_semantic_attach_owner(terminal_id.as_str())
                        .is_some()
            })
            .cloned()
            .collect()
    }

    pub(super) fn tab_has_semantic_attach_lock(&self, target: TabSurfaceTarget) -> bool {
        !self.locked_semantic_terminals(target).is_empty()
    }

    /// Lets the tab's semantic-attached terminals be resized with the tab.
    pub(super) fn release_semantic_attach_locks_for_tab(
        &mut self,
        target: TabSurfaceTarget,
    ) -> bool {
        let released = self.locked_semantic_terminals(target);
        for terminal_id in &released {
            self.app
                .state
                .direct_attach_resize_locks
                .remove(terminal_id);
            debug!(terminal_id = %terminal_id, "semantic attach yielded its resize lock");
        }
        !released.is_empty()
    }

    /// Gives an attached client its terminal's size back. Returns false, without
    /// asking for a redraw, when it already has it.
    pub(super) fn reclaim_semantic_attach_geometry(&mut self, client_id: u64) -> bool {
        let Some(client) = self.clients.get(&client_id) else {
            return false;
        };
        let Some(terminal_id) = client.attached_terminal_id() else {
            return false;
        };
        if self.is_semantic_attach_owner(terminal_id) != Some(client_id) {
            return false;
        }
        let (cols, rows) = client.terminal_size;
        let cell_size = client.cell_size;
        let Some(terminal_id) = self.terminal_id_by_string(terminal_id) else {
            return false;
        };
        let old_size = self
            .app
            .terminal_runtimes
            .get(&terminal_id)
            .map(crate::terminal::TerminalRuntime::current_size);
        if old_size == Some((rows, cols))
            && self
                .app
                .state
                .direct_attach_resize_locks
                .contains(&terminal_id)
        {
            // Nothing to redraw; a changed cell pixel size still reaches the PTY.
            if let Some(runtime) = self.app.terminal_runtimes.get(&terminal_id) {
                runtime.resize(rows, cols, cell_size.width_px, cell_size.height_px);
            }
            return false;
        }
        debug!(
            client_id,
            terminal_id = %terminal_id,
            ?old_size,
            new_size = ?(rows, cols),
            "semantic attach reclaimed its terminal size"
        );
        self.app
            .state
            .direct_attach_resize_locks
            .insert(terminal_id.clone());
        self.resize_attached_terminal(&terminal_id, rows, cols, cell_size);
        self.finish_shell_tab_geometry_change(false);
        true
    }

    /// Forward an updated host cell pixel size to a semantic-attached terminal
    /// when this client currently holds its resize lock, without reclaiming an
    /// unlocked terminal from an active workspace shell.
    pub(super) fn sync_locked_semantic_attach_cell_size(&self, client_id: u64) {
        let Some(client) = self.clients.get(&client_id) else {
            return;
        };
        let Some(terminal_id) = client.attached_terminal_id() else {
            return;
        };
        if self.is_semantic_attach_owner(terminal_id) != Some(client_id) {
            return;
        }
        let Some(terminal_id) = self.terminal_id_by_string(terminal_id) else {
            return;
        };
        if !self
            .app
            .state
            .direct_attach_resize_locks
            .contains(&terminal_id)
        {
            return;
        }
        let (cols, rows) = client.terminal_size;
        let cell_size = client.cell_size;
        if let Some(runtime) = self.app.terminal_runtimes.get(&terminal_id) {
            runtime.resize(rows, cols, cell_size.width_px, cell_size.height_px);
        }
    }

    /// Whether an active workspace shell has the tab of `terminal_id` on screen.
    fn workspace_shell_views_terminal(&self, terminal_id: &str) -> bool {
        let Ok(target) = self.app.resolve_terminal_target(terminal_id) else {
            return false;
        };
        let Some(tab_id) = self.app.public_tab_id(target.ws_idx, target.tab_idx) else {
            return false;
        };
        self.clients.iter().any(|(&client_id, client)| {
            client.attached_terminal_id().is_none()
                && client.is_active_shell_client()
                && client.writer.is_some()
                && self.shell_tab_id_for_client(client_id).as_deref() == Some(tab_id.as_str())
        })
    }

    /// Call after anything that moves, deactivates, or removes a workspace shell.
    pub(super) fn restore_unviewed_semantic_attach_geometry(&mut self) -> bool {
        let mut unviewed = self
            .clients
            .iter()
            .filter_map(|(&client_id, client)| {
                let terminal_id = client.attached_terminal_id()?;
                let locked = self
                    .app
                    .state
                    .direct_attach_resize_locks
                    .iter()
                    .any(|locked| locked.as_str() == terminal_id);
                (!locked && !self.workspace_shell_views_terminal(terminal_id)).then_some(client_id)
            })
            .collect::<Vec<_>>();
        unviewed.sort_unstable();
        let mut restored = false;
        for client_id in unviewed {
            restored |= self.reclaim_semantic_attach_geometry(client_id);
        }
        restored
    }

    /// Hands vacated tabs to remaining workspace shells, then restores any
    /// semantic-attached terminals whose tab no active workspace shell views.
    pub(super) fn reapply_shell_and_semantic_attach_geometry(
        &mut self,
        start_pending_agent_resumes: bool,
    ) -> bool {
        let reapplied = self.reapply_controlled_shell_tab_geometry(start_pending_agent_resumes);
        let restored = self.restore_unviewed_semantic_attach_geometry();
        reapplied | restored
    }
}
