use super::*;

fn rect_fits_frame(rect: protocol::SurfaceRect, frame: &FrameData) -> bool {
    rect.x.saturating_add(rect.width) <= frame.width
        && rect.y.saturating_add(rect.height) <= frame.height
}

fn patch_intersects_hyperlinks(
    frame: &FrameData,
    area: protocol::SurfaceRect,
    patch: &crate::pane::TerminalDirtyPatch,
) -> bool {
    if frame.hyperlinks.is_empty() || !rect_fits_frame(area, frame) {
        return false;
    }
    patch
        .rows
        .iter()
        .filter(|(local_y, _)| *local_y < area.height)
        .any(|(local_y, _)| row_holds_hyperlink(frame, area, *local_y))
}

fn row_holds_hyperlink(frame: &FrameData, area: protocol::SurfaceRect, local_y: u16) -> bool {
    let start = usize::from(area.y + local_y) * usize::from(frame.width) + usize::from(area.x);
    let end = start + usize::from(area.width);
    end > frame.cells.len()
        || frame.cells[start..end]
            .iter()
            .any(|cell| cell.hyperlink.is_some())
}

/// The edge flags cover the text as it is now; a link already shown on the edge
/// row may have lost its hidden part.
fn hidden_rows_may_change_links(
    frame: &FrameData,
    area: protocol::SurfaceRect,
    (above_changed, below_changed): (bool, bool),
    (top_edge_may_link, bottom_edge_may_link): (bool, bool),
) -> bool {
    let last_row = area.height.saturating_sub(1);
    (above_changed && (top_edge_may_link || row_holds_hyperlink(frame, area, 0)))
        || (below_changed && (bottom_edge_may_link || row_holds_hyperlink(frame, area, last_row)))
}

/// Whether a patch could add, change, or remove an inferred web link.
///
/// The retained frame cannot answer this from link metadata alone: typing a
/// URL into text that had no link leaves nothing marked to compare against.
/// So treat any dirty row as risky when a scheme sits in the run of text it
/// could belong to, before or after the patch. That run extends over every row
/// boundary where the last cell of one row and the first of the next both hold
/// text, which is a superset of the real soft wraps. A false positive costs one
/// complete render; a false negative would leave a stale or missing target.
fn patch_may_change_web_links(
    frame: &FrameData,
    area: protocol::SurfaceRect,
    patch: &crate::pane::TerminalDirtyPatch,
) -> bool {
    if !rect_fits_frame(area, frame) {
        return false;
    }
    let width = usize::from(area.width);
    let height = usize::from(area.height);
    let frame_rows = (0..height)
        .map(|y| {
            let start = usize::from(area.y) * usize::from(frame.width)
                + y * usize::from(frame.width)
                + usize::from(area.x);
            frame.cells.get(start..start + width)
        })
        .collect::<Vec<_>>();
    let mut dirty = Vec::with_capacity(patch.rows.len());
    let mut patched_rows = frame_rows.clone();
    for (local_y, cells) in &patch.rows {
        let y = usize::from(*local_y);
        if y >= height {
            continue;
        }
        let Some(cells) = cells.get(..width) else {
            return true;
        };
        patched_rows[y] = Some(cells);
        dirty.push(y);
    }
    dirty.sort_unstable();
    dirty.dedup();
    let edges = (patch.top_edge_may_link, patch.bottom_edge_may_link);
    rows_hold_web_scheme_near(&frame_rows, &dirty, edges)
        || rows_hold_web_scheme_near(&patched_rows, &dirty, edges)
}

fn rows_hold_web_scheme_near(
    rows: &[Option<&[protocol::CellData]>],
    dirty: &[usize],
    (top_edge_may_link, bottom_edge_may_link): (bool, bool),
) -> bool {
    let mut checked_through = 0;
    for &y in dirty {
        if y < checked_through {
            continue;
        }
        let mut first = y;
        while first > 0 && rows_join(rows, first - 1) {
            first -= 1;
        }
        let mut last = y;
        while last + 1 < rows.len() && rows_join(rows, last) {
            last += 1;
        }
        checked_through = last + 1;
        let reaches_edge =
            (first == 0 && top_edge_may_link) || (last + 1 == rows.len() && bottom_edge_may_link);
        let mut text = Vec::new();
        for row in &rows[first..=last] {
            let Some(row) = row else {
                return true;
            };
            text.extend(row.iter().flat_map(|cell| cell.symbol.bytes()));
        }
        if text.windows(7).any(|w| w == b"http://") || text.windows(8).any(|w| w == b"https://") {
            return true;
        }
        // A run that touches the top or bottom row may be one token with text
        // outside the viewport, where a scheme can hide. Only the source knows.
        if reaches_edge && text.iter().any(|b| !b.is_ascii_whitespace()) {
            return true;
        }
    }
    false
}

/// Row `y` and the next may be one soft-wrapped token.
fn rows_join(rows: &[Option<&[protocol::CellData]>], y: usize) -> bool {
    let holds_text = |cell: Option<&protocol::CellData>| {
        cell.is_none_or(|cell| cell.symbol.is_empty() || !cell.symbol.trim().is_empty())
    };
    match (rows[y], rows[y + 1]) {
        (Some(upper), Some(lower)) => holds_text(upper.last()) && holds_text(lower.first()),
        _ => true,
    }
}

fn patch_row_changed(frame: &FrameData, row: &protocol::PaneSurfacePatchRow) -> Option<bool> {
    if row.y >= frame.height
        || row.x.saturating_add(u16::try_from(row.cells.len()).ok()?) > frame.width
    {
        return None;
    }
    let start = usize::from(row.y) * usize::from(frame.width) + usize::from(row.x);
    let end = start + row.cells.len();
    if end > frame.cells.len() {
        return None;
    }
    Some(frame.cells[start..end] != row.cells)
}

fn changed_rows(
    frame: &FrameData,
    area: protocol::SurfaceRect,
    patch: &crate::pane::TerminalDirtyPatch,
) -> Option<Vec<protocol::PaneSurfacePatchRow>> {
    if !rect_fits_frame(area, frame) {
        return None;
    }
    let mut rows = Vec::new();
    for (local_y, cells) in &patch.rows {
        if *local_y >= area.height {
            continue;
        }
        let width = usize::from(area.width);
        if cells.len() < width {
            return None;
        }
        let y = area.y + *local_y;
        let frame_start = usize::from(y) * usize::from(frame.width) + usize::from(area.x);
        let frame_end = frame_start.checked_add(width)?;
        let existing = frame.cells.get(frame_start..frame_end)?;
        let desired = &cells[..width];
        let mut offset = 0;
        while offset < width {
            if existing[offset] == desired[offset] {
                offset += 1;
                continue;
            }
            let start = offset;
            offset += 1;
            while offset < width && existing[offset] != desired[offset] {
                offset += 1;
            }
            // Include the following cell so a wide-to-narrow (or
            // narrow-to-wide) transition repaints content covered by the old
            // grapheme width even when that logical neighbor is unchanged.
            let end = offset.saturating_add(1).min(width);
            rows.push(protocol::PaneSurfacePatchRow {
                x: area.x.checked_add(u16::try_from(start).ok()?)?,
                y,
                cells: desired[start..end].to_vec(),
            });
            offset = end;
        }
    }
    Some(rows)
}

fn retained_scrollbar_patch(
    app: &app::App,
    frame: &FrameData,
    pane: &mut protocol::PaneSurfacePane,
    alternate_screen_active: bool,
    metrics: Option<crate::pane::ScrollMetrics>,
) -> Option<Vec<protocol::PaneSurfacePatchRow>> {
    let next_rect = metrics
        .filter(|metrics| metrics.max_offset_from_bottom > 0)
        .filter(|_| app.state.pane_scrollbars && !alternate_screen_active)
        .and_then(|_| {
            let rect = protocol::SurfaceRect {
                x: pane.inner_rect.x.checked_add(pane.inner_rect.width)?,
                y: pane.inner_rect.y,
                width: 1,
                height: pane.inner_rect.height,
            };
            (rect_fits_frame(rect, frame)
                && rect.x >= pane.rect.x
                && rect.x < pane.rect.x.saturating_add(pane.rect.width))
            .then_some(rect)
        });
    let patch_rect = next_rect.or(pane.scrollbar_rect);
    pane.scrollbar_rect = next_rect;
    let Some(rect) = patch_rect else {
        return Some(Vec::new());
    };

    let track = Rect::new(0, 0, 1, rect.height);
    let mut buffer = ratatui::buffer::Buffer::empty(track);
    if let (Some(metrics), Some(_)) = (metrics, next_rect) {
        crate::ui::render_pane_scrollbar_buffer(
            &mut buffer,
            metrics,
            track,
            &app.state.palette,
            pane.focused,
        );
    }
    let cells = buffer
        .content
        .iter()
        .map(protocol::CellData::from_ratatui_cell)
        .collect::<Vec<_>>();
    let mut rows = Vec::new();
    for (offset, cell) in cells.into_iter().enumerate() {
        let row = protocol::PaneSurfacePatchRow {
            x: rect.x,
            y: rect.y.checked_add(u16::try_from(offset).ok()?)?,
            cells: vec![cell],
        };
        if patch_row_changed(frame, &row)? {
            rows.push(row);
        }
    }
    Some(rows)
}

struct RowOffsetChanged;

fn retained_cursor(
    app: &app::App,
    panes: &[protocol::PaneSurfacePane],
    render_state: &crate::server::render_stream::ClientRenderState,
) -> Result<Option<protocol::CursorState>, RowOffsetChanged> {
    let Some(pane) = panes.iter().find(|pane| pane.focused) else {
        return Ok(None);
    };
    let Some((workspace_index, pane_id)) = app.parse_pane_id(&pane.pane_id) else {
        return Ok(None);
    };
    if !app.state.pane_exposes_host_cursor(workspace_index, pane_id) {
        return Ok(None);
    }
    let Some(runtime) =
        app.state
            .runtime_for_pane_in_workspace(&app.terminal_runtimes, workspace_index, pane_id)
    else {
        return Ok(None);
    };
    if runtime.synchronized_output_active() {
        return Ok(None);
    }
    let area = Rect::new(
        pane.inner_rect.x,
        pane.inner_rect.y,
        pane.inner_rect.width,
        pane.inner_rect.height,
    );
    let (cursor, row_offset) = runtime.cursor_state_with_row_offset(area, true);
    if row_offset != render_state.pane_row_offset(&pane.pane_id) {
        return Err(RowOffsetChanged);
    }
    Ok(cursor.map(|cursor| protocol::CursorState {
        x: cursor.x,
        y: cursor.y,
        visible: cursor.visible && !crate::ui::pane_is_scrolled_back(runtime),
        shape: cursor.shape,
    }))
}

struct RetainedRecipient<'a> {
    client_id: u64,
    surface: &'a protocol::PaneSurfaceFrame,
}

struct CollectedPanePatch {
    pane_id: String,
    workspace_index: usize,
    runtime_pane_id: crate::layout::PaneId,
    pty_rows: u16,
    patch: crate::pane::TerminalDirtyPatch,
    content_revision: u64,
    scroll_metrics: Option<crate::pane::ScrollMetrics>,
    mouse_reporting: bool,
    sgr_pixel_mouse: bool,
    alternate_screen_active: bool,
    graphics_may_have_placements: bool,
}

struct RetainedRecipientUpdate {
    client_id: u64,
    patch: protocol::PaneSurfacePatch,
    graphics: Option<(
        protocol::PaneSurfaceFrame,
        crate::kitty_graphics::surface::DeliveryCache,
        crate::kitty_graphics::surface::SourceFiles,
    )>,
}

fn has_synchronized_pane(app: &app::App, surface: &protocol::PaneSurfaceFrame) -> bool {
    surface.panes.iter().any(|pane| {
        app.parse_pane_id(&pane.pane_id)
            .and_then(|(workspace_index, pane_id)| {
                app.state.runtime_for_pane_in_workspace(
                    &app.terminal_runtimes,
                    workspace_index,
                    pane_id,
                )
            })
            .is_some_and(|runtime| runtime.synchronized_output_active())
    })
}

impl HeadlessServer {
    /// Applies terminal dirty rows to the committed origin-relative pane surface.
    /// Any presentation or geometry uncertainty falls back to the complete renderer.
    pub(super) fn render_retained_pane_surface_and_stream(
        &mut self,
        pty_sources: &HashSet<crate::layout::PaneId>,
    ) -> bool {
        crate::render_prof::event("retained_surface.attempt");
        let started = crate::render_prof::timer();
        macro_rules! fallback {
            ($reason:literal) => {{
                crate::render_prof::event(concat!("retained_surface.fallback.", $reason));
                crate::render_prof::duration_since("retained_surface.total", started);
                return false;
            }};
        }
        macro_rules! success {
            ($reason:literal) => {{
                crate::render_prof::event("retained_surface.success");
                crate::render_prof::event(concat!("retained_surface.success.", $reason));
                crate::render_prof::duration_since("retained_surface.total", started);
                return true;
            }};
        }

        if pty_sources.is_empty()
            || self.app.full_redraw_pending
            || self.app.state.popup_pane.is_some()
            || self.app.state.reveal_hidden_cursor_for_cjk_ime
        {
            fallback!("unsafe_state");
        }
        let mut targets = render_targets(&self.clients, self.foreground_client_id);
        targets.retain(|(client_id, _, _, _, mode)| {
            !matches!(mode, ClientConnectionMode::ClientShell)
                || self
                    .clients
                    .get(client_id)
                    .is_some_and(|client| client.shell_surface_active)
        });
        if targets.is_empty() {
            success!("no_active_surface");
        }
        if targets
            .iter()
            .any(|target| !matches!(target.4, ClientConnectionMode::ClientShell))
        {
            fallback!("non_shell_target");
        }

        let mut recipients = Vec::with_capacity(targets.len());
        for (client_id, (cols, rows), _, _, _) in &targets {
            let Some(client) = self.clients.get(client_id) else {
                fallback!("client_missing");
            };
            if client.deferred_render() != DeferredRender::None {
                crate::render_prof::event("retained_surface.recipient_deferred");
                continue;
            }
            if client.render_state.requires_recompute() {
                fallback!("recompute_pending");
            }
            let Some(surface) = client.render_state.last_pane_surface() else {
                fallback!("no_baseline");
            };
            if surface.boot_id != self.client_shell_boot_id
                || surface.projection_revision != client.shell_projection_revision
                || surface.frame.width != *cols
                || surface.frame.height != *rows
                || surface.popup.is_some()
                || !surface.graphics.assets.is_empty()
                || !surface.frame.graphics.is_empty()
            {
                fallback!("baseline_mismatch");
            }
            if has_synchronized_pane(&self.app, surface) {
                fallback!("synchronized_visible");
            }
            recipients.push(RetainedRecipient {
                client_id: *client_id,
                surface,
            });
        }
        if recipients.is_empty() {
            success!("all_recipients_deferred");
        }

        let mut collected = Vec::with_capacity(pty_sources.len());
        for source in pty_sources {
            let mut public_pane_id = None;
            let mut width = 0u16;
            let mut height = 0u16;
            for recipient in &recipients {
                let Some(pane) = recipient.surface.panes.iter().find(|pane| {
                    self.app
                        .parse_pane_id(&pane.pane_id)
                        .is_some_and(|(_, pane_id)| pane_id == *source)
                }) else {
                    continue;
                };
                public_pane_id.get_or_insert_with(|| pane.pane_id.clone());
                width = width.max(pane.inner_rect.width);
                height = height.max(pane.inner_rect.height);
            }
            let Some(public_pane_id) = public_pane_id else {
                continue;
            };
            let Some((workspace_index, pane_id)) = self.app.parse_pane_id(&public_pane_id) else {
                fallback!("pane_missing");
            };
            let Some(runtime) = self.app.state.runtime_for_pane_in_workspace(
                &self.app.terminal_runtimes,
                workspace_index,
                pane_id,
            ) else {
                fallback!("runtime_missing");
            };
            // A shorter viewer is shown rows below its own height.
            let pty_rows = runtime.current_size().0;
            let height = height.max(pty_rows);
            let Some(snapshot) = runtime.collect_dirty_patch_snapshot(width, height) else {
                fallback!("terminal_snapshot");
            };
            let patch = match snapshot.patch {
                crate::pane::TerminalDirtyPatchOutcome::Clean => {
                    crate::render_prof::event("retained_surface.pane_clean");
                    crate::pane::TerminalDirtyPatch::default()
                }
                crate::pane::TerminalDirtyPatchOutcome::Patch(patch) => patch,
                crate::pane::TerminalDirtyPatchOutcome::Fallback => {
                    fallback!("terminal_patch");
                }
            };
            collected.push(CollectedPanePatch {
                pane_id: public_pane_id,
                workspace_index,
                runtime_pane_id: pane_id,
                pty_rows,
                patch,
                content_revision: snapshot.content_revision,
                scroll_metrics: snapshot.scroll_metrics,
                mouse_reporting: snapshot.mouse_reporting,
                sgr_pixel_mouse: snapshot.sgr_pixel_mouse,
                alternate_screen_active: snapshot.alternate_screen_active,
                graphics_may_have_placements: snapshot.graphics_may_have_placements,
            });
        }

        let mut updates = Vec::with_capacity(recipients.len());
        for recipient in &recipients {
            let client_id = recipient.client_id;
            let surface = recipient.surface;
            let Some(render_state) = self.clients.get(&client_id).map(|c| &c.render_state) else {
                fallback!("client_missing");
            };
            let mut panes = surface.panes.clone();
            let projection_revision = surface.projection_revision;
            let base_surface_revision = surface.surface_revision;
            let mut changed_panes = Vec::with_capacity(collected.len());
            let mut patch_rows = Vec::new();
            let mut metadata_changed = false;
            let mut refresh_graphics = !surface.graphics.placements.is_empty()
                || !surface.graphics.retained_assets.is_empty();
            for collected_pane in &collected {
                let Some(pane) = panes
                    .iter_mut()
                    .find(|pane| pane.pane_id == collected_pane.pane_id)
                else {
                    continue;
                };
                // Alternate-screen transitions change whether the pane reserves
                // a scrollbar gutter. Recompute layout and resize the runtime
                // through the complete renderer before retaining further rows.
                if pane.alternate_screen_active != collected_pane.alternate_screen_active {
                    fallback!("alternate_screen_geometry");
                }
                let taller_runtime = if collected_pane.pty_rows > pane.inner_rect.height {
                    let Some(runtime) = self.app.state.runtime_for_pane_in_workspace(
                        &self.app.terminal_runtimes,
                        collected_pane.workspace_index,
                        collected_pane.runtime_pane_id,
                    ) else {
                        fallback!("runtime_missing");
                    };
                    Some(runtime)
                } else {
                    None
                };
                let row_offset = taller_runtime.map_or(0, |runtime| {
                    runtime.viewport_row_offset(pane.inner_rect.height)
                });
                if row_offset != render_state.pane_row_offset(&pane.pane_id) {
                    fallback!("viewport_offset_changed");
                }
                let mut patch = std::borrow::Cow::Borrowed(&collected_pane.patch);
                if let Some(runtime) = taller_runtime.filter(|_| !patch.rows.is_empty()) {
                    use crate::pane::viewport_anchor::{changes_hidden_rows, project_dirty_patch};
                    let viewer_rows = pane.inner_rect.height;
                    let edges_may_link = runtime.window_edges_may_link(row_offset, viewer_rows);
                    if hidden_rows_may_change_links(
                        &surface.frame,
                        pane.inner_rect,
                        changes_hidden_rows(&patch, row_offset, viewer_rows),
                        edges_may_link,
                    ) {
                        fallback!("web_link");
                    }
                    patch = std::borrow::Cow::Owned(project_dirty_patch(
                        &patch,
                        row_offset,
                        viewer_rows,
                        edges_may_link,
                    ));
                }
                if patch_intersects_hyperlinks(&surface.frame, pane.inner_rect, &patch) {
                    fallback!("hyperlink");
                }
                if patch_may_change_web_links(&surface.frame, pane.inner_rect, &patch) {
                    fallback!("web_link");
                }
                refresh_graphics |= collected_pane.graphics_may_have_placements;
                let previous_pane = pane.clone();
                let Some(rows) = changed_rows(&surface.frame, pane.inner_rect, &patch) else {
                    fallback!("invalid_patch");
                };
                patch_rows.extend(rows);
                let scroll_metrics = collected_pane
                    .scroll_metrics
                    .map(|metrics| metrics.for_viewer(pane.inner_rect.height, row_offset));
                let can_scroll = collected_pane
                    .scroll_metrics
                    .is_some_and(|metrics| metrics.max_offset_from_bottom > 0);
                let Some(scrollbar_rows) = retained_scrollbar_patch(
                    &self.app,
                    &surface.frame,
                    pane,
                    collected_pane.alternate_screen_active,
                    scroll_metrics.filter(|_| can_scroll),
                ) else {
                    fallback!("scrollbar_patch");
                };
                patch_rows.extend(scrollbar_rows);
                pane.content_revision = collected_pane.content_revision;
                pane.mouse_reporting = collected_pane.mouse_reporting;
                pane.sgr_pixel_mouse = collected_pane.sgr_pixel_mouse;
                pane.alternate_screen_active = collected_pane.alternate_screen_active;
                pane.scroll = scroll_metrics.map(|metrics| protocol::PaneSurfaceScrollMetrics {
                    offset_from_bottom: metrics.offset_from_bottom as u64,
                    max_offset_from_bottom: metrics.max_offset_from_bottom as u64,
                    viewport_rows: metrics.viewport_rows as u64,
                });
                metadata_changed |= *pane != previous_pane;
                changed_panes.push(pane.clone());
            }

            let Ok(cursor) = retained_cursor(&self.app, &panes, render_state) else {
                fallback!("viewport_offset_changed");
            };
            let cursor_changed = cursor != surface.frame.cursor;
            let patch = protocol::PaneSurfacePatch {
                boot_id: self.client_shell_boot_id.clone(),
                projection_revision,
                base_surface_revision,
                surface_revision: 0,
                rows: patch_rows,
                panes: changed_panes,
                cursor,
            };
            let mut graphics_changed = false;
            let graphics = if refresh_graphics {
                let Some(target) = self.shell_target_for_client(client_id) else {
                    fallback!("graphics_target");
                };
                let client = &self.clients[&client_id];
                let row_offsets = panes
                    .iter()
                    .filter_map(|pane| {
                        let row_offset = render_state.pane_row_offset(&pane.pane_id);
                        if row_offset == 0 {
                            return None;
                        }
                        let (_, pane_id) = self.app.parse_pane_id(&pane.pane_id)?;
                        Some((pane_id, row_offset))
                    })
                    .collect::<Vec<_>>();
                let Some((graphics, delivery, sources)) =
                    crate::server::client_shell_graphics::collect_retained(
                        &self.app,
                        &panes,
                        target,
                        &row_offsets,
                        client.cell_size,
                        &client.shell_graphics_delivery,
                        client_id,
                    )
                else {
                    fallback!("graphics_geometry");
                };
                graphics_changed = graphics != surface.graphics;
                Some((graphics, delivery, sources))
            } else {
                None
            };
            if patch.rows.is_empty() && !cursor_changed && !metadata_changed && !graphics_changed {
                continue;
            }
            let graphics = graphics.map(|(graphics, delivery, sources)| {
                let mut next_surface = surface.clone();
                crate::server::render_stream::apply_pane_surface_patch(&mut next_surface, &patch);
                next_surface.graphics = graphics;
                (next_surface, delivery, sources)
            });
            updates.push(RetainedRecipientUpdate {
                client_id,
                patch,
                graphics,
            });
        }
        if updates.is_empty() {
            success!("unchanged");
        }
        if recipients
            .iter()
            .any(|recipient| has_synchronized_pane(&self.app, recipient.surface))
        {
            fallback!("synchronized_during_patch");
        }

        let mut sent = 0u64;
        let mut deferred = 0u64;
        let mut disconnected = Vec::new();
        for update in updates {
            let RetainedRecipientUpdate {
                client_id,
                patch,
                mut graphics,
            } = update;
            if graphics.as_ref().is_some_and(|(surface, _, _)| {
                self.defer_changed_native_geometry(client_id, &surface.graphics)
            }) {
                deferred += 1;
                continue;
            }
            let native_upload = graphics.as_mut().and_then(|(surface, delivery, sources)| {
                self.prepare_native_scene(client_id, &mut surface.graphics, delivery, sources)
            });
            let Some(client) = self.clients.get_mut(&client_id) else {
                continue;
            };
            let Some(writer) = client.writer.as_ref().cloned() else {
                client.defer_full_render();
                deferred += 1;
                continue;
            };
            // The published row patch cannot carry images. Reuse the retained text/layout
            // in a graphics-capable surface message rather than invoking the full renderer.
            let (prepared, graphics_delivery) = if let Some((surface, delivery, _)) = graphics {
                // Same cells as the committed surface, so the same offsets.
                let row_offsets = client.render_state.pane_row_offsets();
                (
                    client.render_state.prepare_pane_surface_with_file(
                        surface,
                        native_upload.is_some(),
                        row_offsets,
                    ),
                    Some(delivery),
                )
            } else {
                (client.render_state.prepare_pane_surface_patch(patch), None)
            };
            let Some(prepared) = prepared else {
                client.defer_full_render();
                deferred += 1;
                continue;
            };
            let max_frame_size = if graphics_delivery.is_some() {
                MAX_GRAPHICS_FRAME_SIZE
            } else {
                protocol::MAX_FRAME_SIZE
            };
            let mut serialized =
                match Self::frame_server_message_with_max(prepared.message(), max_frame_size) {
                    Ok(serialized) => serialized,
                    Err(error) => {
                        warn!(
                            client_id,
                            %error,
                            "failed to serialize retained pane surface patch"
                        );
                        // A delta may own an encoded graphics payload that cannot be
                        // trimmed in place. Force the bounded full-surface recovery path.
                        client.render_state.request_repaint();
                        client.defer_full_render();
                        deferred += 1;
                        continue;
                    }
                };
            if let Some((_, message)) = &native_upload {
                let Ok(file_frame) =
                    Self::frame_server_message_with_max(message, MAX_GRAPHICS_FRAME_SIZE)
                else {
                    client.defer_full_render();
                    deferred += 1;
                    continue;
                };
                serialized.extend_from_slice(&file_frame);
            }
            crate::render_prof::counter("retained_surface.bytes", serialized.len() as u64);
            let send = if native_upload.is_some() || self.native_graphics.is_pending(client_id) {
                writer.render.send_ordered(serialized)
            } else {
                writer.render.try_send(serialized)
            };
            match send {
                Ok(()) => {
                    if let Some((graphics, inline_assets)) = prepared.queued_surface_graphics() {
                        self.native_graphics
                            .commit_scene(client_id, graphics, inline_assets);
                    }
                    if let Some((pending, _)) = native_upload {
                        self.native_graphics.commit(client_id, pending);
                    }
                    let graphics_pending = graphics_delivery
                        .as_ref()
                        .is_some_and(crate::kitty_graphics::surface::DeliveryCache::has_pending);
                    if let Some(delivery) = graphics_delivery {
                        client.shell_graphics_delivery = delivery;
                    }
                    if graphics_pending {
                        client.defer_full_render();
                    } else {
                        client.clear_deferred_render();
                    }
                    client.render_state.commit_sent_frame(prepared);
                    sent += 1;
                }
                Err(std::sync::mpsc::TrySendError::Full(_)) => {
                    client.defer_full_render();
                    deferred += 1;
                }
                Err(std::sync::mpsc::TrySendError::Disconnected(_)) => {
                    disconnected.push(client_id);
                }
            }
        }
        for client_id in disconnected {
            self.remove_client_and_resize_if_needed(client_id);
        }
        crate::render_prof::counter("retained_surface.recipients.sent", sent);
        crate::render_prof::counter("retained_surface.recipients.deferred", deferred);
        if sent > 0 {
            success!("sent");
        }
        success!("recovery_queued");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cell(symbol: &str) -> protocol::CellData {
        protocol::CellData {
            symbol: symbol.to_owned(),
            fg: 0,
            bg: 0,
            modifier: 0,
            skip: false,
            hyperlink: None,
        }
    }

    #[test]
    fn retained_rows_send_only_changed_cell_spans() {
        let frame = FrameData {
            width: 6,
            height: 2,
            cells: vec![cell(" "); 12],
            cursor: None,
            hyperlinks: Vec::new(),
            graphics: Vec::new(),
        };
        let patch = crate::pane::TerminalDirtyPatch {
            rows: vec![(0, vec![cell(" "), cell("x"), cell("y"), cell(" ")])],
            ..Default::default()
        };

        let rows = changed_rows(
            &frame,
            protocol::SurfaceRect {
                x: 1,
                y: 1,
                width: 4,
                height: 1,
            },
            &patch,
        )
        .expect("valid patch");

        assert_eq!(
            rows,
            vec![protocol::PaneSurfacePatchRow {
                x: 2,
                y: 1,
                cells: vec![cell("x"), cell("y"), cell(" ")],
            }]
        );
        assert_eq!(frame.cells, vec![cell(" "); 12], "planning must not commit");
    }

    #[test]
    fn retained_rows_include_the_cell_after_a_width_transition() {
        let frame = FrameData {
            width: 3,
            height: 1,
            cells: vec![cell("界"), cell("z"), cell("q")],
            cursor: None,
            hyperlinks: Vec::new(),
            graphics: Vec::new(),
        };
        let patch = crate::pane::TerminalDirtyPatch {
            rows: vec![(0, vec![cell("x"), cell("z"), cell("q")])],
            ..Default::default()
        };

        let rows = changed_rows(
            &frame,
            protocol::SurfaceRect {
                x: 0,
                y: 0,
                width: 3,
                height: 1,
            },
            &patch,
        )
        .expect("valid patch");

        assert_eq!(
            rows,
            vec![protocol::PaneSurfacePatchRow {
                x: 0,
                y: 0,
                cells: vec![cell("x"), cell("z")],
            }]
        );
    }

    #[test]
    fn retained_rows_omit_unchanged_full_dirty_rows() {
        let frame = FrameData {
            width: 4,
            height: 2,
            cells: vec![cell(" "); 8],
            cursor: None,
            hyperlinks: Vec::new(),
            graphics: Vec::new(),
        };
        let patch = crate::pane::TerminalDirtyPatch {
            rows: vec![(0, vec![cell(" "); 4]), (1, vec![cell(" "); 4])],
            ..Default::default()
        };

        let rows = changed_rows(
            &frame,
            protocol::SurfaceRect {
                x: 0,
                y: 0,
                width: 4,
                height: 2,
            },
            &patch,
        )
        .expect("valid patch");

        assert!(rows.is_empty());
    }

    fn frame_of(width: u16, rows: &[&str]) -> FrameData {
        let cells = rows
            .iter()
            .flat_map(|row| {
                assert_eq!(row.chars().count(), usize::from(width), "{row:?}");
                row.chars().map(|ch| cell(&ch.to_string()))
            })
            .collect();
        FrameData {
            width,
            height: rows.len() as u16,
            cells,
            cursor: None,
            hyperlinks: Vec::new(),
            graphics: Vec::new(),
        }
    }

    fn patch_of(rows: &[(u16, &str)]) -> crate::pane::TerminalDirtyPatch {
        crate::pane::TerminalDirtyPatch {
            rows: rows
                .iter()
                .map(|(y, row)| (*y, row.chars().map(|ch| cell(&ch.to_string())).collect()))
                .collect(),
            ..Default::default()
        }
    }

    fn area(x: u16, y: u16, width: u16, height: u16) -> protocol::SurfaceRect {
        protocol::SurfaceRect {
            x,
            y,
            width,
            height,
        }
    }

    #[test]
    fn hrdr25_incremental_guard_flags_a_scheme_arriving_in_a_dirty_row() {
        let frame = frame_of(10, &["plain     ", "text      ", "          "]);
        let patch = patch_of(&[(1, "http://a/b")]);
        assert!(patch_may_change_web_links(
            &frame,
            area(0, 0, 10, 3),
            &patch
        ));
    }

    #[test]
    fn hrdr25_incremental_guard_flags_a_scheme_leaving_a_dirty_row() {
        let frame = frame_of(10, &["plain     ", "https://a/", "          "]);
        let patch = patch_of(&[(1, "plain text")]);
        assert!(patch_may_change_web_links(
            &frame,
            area(0, 0, 10, 3),
            &patch
        ));
    }

    #[test]
    fn hrdr25_incremental_guard_ignores_prose_and_text_that_cannot_join() {
        let frame = frame_of(10, &["https://a/", "          ", "word      "]);
        let patch = patch_of(&[(2, "other     ")]);
        assert!(!patch_may_change_web_links(
            &frame,
            area(0, 0, 10, 3),
            &patch
        ));
        assert!(!patch_may_change_web_links(
            &frame,
            area(0, 0, 10, 3),
            &patch_of(&[])
        ));
    }

    #[test]
    fn hrdr25_incremental_guard_follows_text_across_row_boundaries() {
        let wrapped = frame_of(10, &["abcd http:", "//x       "]);
        let patch = patch_of(&[(1, "//y       ")]);
        assert!(patch_may_change_web_links(
            &wrapped,
            area(0, 0, 10, 2),
            &patch
        ));

        // The patched row alone holds no scheme; the one above does and joins it.
        let patch = patch_of(&[(0, "abcd http:")]);
        assert!(patch_may_change_web_links(
            &wrapped,
            area(0, 0, 10, 2),
            &patch
        ));

        let split = frame_of(10, &["abcd http:", " //x      "]);
        let patch = patch_of(&[(1, " //y      ")]);
        assert!(!patch_may_change_web_links(
            &split,
            area(0, 0, 10, 2),
            &patch
        ));
    }

    #[test]
    fn hrdr25_incremental_guard_reads_only_the_pane_area() {
        let frame = frame_of(12, &["            ", "https://zz  ", "ab http://xy"]);
        let pane = area(2, 1, 8, 2);
        // Columns 2..10 of the first row read "tps://zz": no scheme in the pane.
        assert!(!patch_may_change_web_links(
            &frame,
            pane,
            &patch_of(&[(0, "tps://zz")])
        ));
        assert!(patch_may_change_web_links(
            &frame,
            pane,
            &patch_of(&[(1, " http://")])
        ));
    }

    #[test]
    fn hrdr25_incremental_guard_flags_tokens_that_continue_past_a_viewport_edge() {
        // Full rows join into one run that reaches the top row. Blanking the
        // first cell of row 1 can make the visible prefix eligible when its
        // scheme sits above the viewport, which no visible text can show.
        let frame = frame_of(10, &["aaaaaaaaaa", "aaaaaaaaaa", "aaaaaaaaaa"]);
        let mut patch = patch_of(&[(1, " aaaaaaaaa")]);
        assert!(!patch_may_change_web_links(
            &frame,
            area(0, 0, 10, 3),
            &patch
        ));
        patch.top_edge_may_link = true;
        assert!(patch_may_change_web_links(
            &frame,
            area(0, 0, 10, 3),
            &patch
        ));

        // The same holds at the bottom edge, where text may wrap onward below.
        let mut patch = patch_of(&[(1, "aaaaaaaaa ")]);
        patch.bottom_edge_may_link = true;
        assert!(patch_may_change_web_links(
            &frame,
            area(0, 0, 10, 3),
            &patch
        ));

        // Blank rows at the edge carry no token.
        let blank = frame_of(10, &["          ", "          ", "          "]);
        let mut patch = patch_of(&[(0, "          ")]);
        patch.top_edge_may_link = true;
        assert!(!patch_may_change_web_links(
            &blank,
            area(0, 0, 10, 3),
            &patch
        ));
    }
}
