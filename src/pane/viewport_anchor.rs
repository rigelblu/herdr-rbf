//! herdr-rbf: what a viewer shorter than a pane's PTY sees.
//!
//! The viewer gets the rows ending at the last non-blank row, pulled up as far
//! as needed to keep a visible cursor. While the PTY is scrolled back it gets the
//! last rows of the PTY's view. A viewer that can't take the pane's size can't
//! reach the oldest rows: the PTY stops with them hidden above the window.
//!
//! The scroll numbers a viewer is sent describe its own window, so the buffer
//! rows it works out from them are the pane's. Only screen rows shift by
//! `row_offset`.

use super::{ScrollMetrics, TerminalDirtyPatch};
use crate::api::schema::{Method, PaneScrollInfo, ResponseResult, SuccessResponse};
use crate::layout::PaneId;
use crate::protocol::{ClientMousePosition, ClientPaneInputEvent};

/// A pane's visible hyperlinks, with the row offset they were placed with.
pub(crate) type ShiftedHyperlinks = (Vec<((u16, u16), String, std::sync::Arc<str>)>, u16);

/// The non-zero row offsets of one pass over a surface, in pane order.
pub(crate) type PaneRowOffsets = Vec<(PaneId, u16)>;

#[derive(Default)]
pub(crate) struct SurfaceRowOffsets {
    pub drawn: PaneRowOffsets,
    /// The cursor or link pass saw another offset, so a redraw must follow.
    pub mismatch: bool,
}

impl SurfaceRowOffsets {
    pub(crate) fn new(
        drawn: PaneRowOffsets,
        cursor: Option<(PaneId, u16)>,
        links: &PaneRowOffsets,
    ) -> Self {
        let mut offsets = Self {
            drawn,
            mismatch: false,
        };
        let cursor_differs =
            cursor.is_some_and(|(pane_id, used)| used != offsets.drawn_for(pane_id));
        offsets.mismatch = cursor_differs || *links != offsets.drawn;
        offsets
    }

    pub(crate) fn drawn_for(&self, pane_id: PaneId) -> u16 {
        row_offset_for(&self.drawn, pane_id)
    }
}

pub(crate) fn row_offset_for(row_offsets: &[(PaneId, u16)], pane_id: PaneId) -> u16 {
    row_offsets
        .iter()
        .find(|(drawn_pane, _)| *drawn_pane == pane_id)
        .map_or(0, |(_, offset)| *offset)
}

pub(crate) fn compute_viewport_row_offset(
    pty_rows: u16,
    area_height: u16,
    last_non_blank_row: Option<u16>,
    visible_cursor_y: Option<u16>,
) -> u16 {
    if area_height == 0 || pty_rows <= area_height {
        return 0;
    }
    let anchor_row = last_non_blank_row
        .unwrap_or(0)
        .max(visible_cursor_y.unwrap_or(0));
    let mut offset = anchor_row.saturating_add(1).saturating_sub(area_height);
    if let Some(cursor_y) = visible_cursor_y {
        offset = offset.min(cursor_y);
    }
    offset.min(pty_rows.saturating_sub(area_height))
}

/// Doesn't look at the content: a blank line reaching the last row would move the
/// window by zero or several rows, and leave a copy-mode cursor on the wrong one.
pub(crate) fn scrolled_row_offset(pty_rows: u16, area_height: u16) -> u16 {
    pty_rows.saturating_sub(area_height)
}

impl ScrollMetrics {
    /// A pane's scroll numbers as its viewer needs them: `max - offset` plus a
    /// screen row is the buffer row shown there.
    pub(crate) fn for_viewer(self, viewer_rows: u16, row_offset: u16) -> Self {
        let viewport_rows = usize::from(viewer_rows);
        if self.viewport_rows <= viewport_rows {
            return self;
        }
        Self {
            offset_from_bottom: self.offset_from_bottom,
            max_offset_from_bottom: self.max_offset_from_bottom + usize::from(row_offset),
            viewport_rows,
        }
    }
}

/// `edges_may_link` replaces the patch's edge flags, which describe the screen's
/// edges, with the window's.
pub(crate) fn project_dirty_patch(
    patch: &TerminalDirtyPatch,
    row_offset: u16,
    area_height: u16,
    edges_may_link: (bool, bool),
) -> TerminalDirtyPatch {
    let rows = patch
        .rows
        .iter()
        .filter_map(|(row, cells)| {
            let screen_row = row.checked_sub(row_offset)?;
            (screen_row < area_height).then(|| (screen_row, cells.clone()))
        })
        .collect();
    TerminalDirtyPatch {
        rows,
        top_edge_may_link: edges_may_link.0,
        bottom_edge_may_link: edges_may_link.1,
    }
}

pub(crate) fn changes_hidden_rows(
    patch: &TerminalDirtyPatch,
    row_offset: u16,
    area_height: u16,
) -> (bool, bool) {
    let window_end = row_offset.saturating_add(area_height);
    let mut rows = patch.rows.iter().map(|(row, _)| *row);
    let above = rows.clone().any(|row| row < row_offset);
    let below = rows.any(|row| row >= window_end);
    (above, below)
}

/// Add a method only if it is answered while it is handled, because the
/// response is read once.
pub(crate) fn request_window_pane_id(method: &Method) -> Option<&str> {
    match method {
        Method::PaneLinkResolve(params) | Method::PaneLinkActivate(params) => Some(&params.pane_id),
        Method::PaneScroll(params) => Some(&params.pane_id),
        _ => None,
    }
}

/// `shown_rows` is the row offset and height the viewer was last shown. A pane
/// that has shrunk to the viewer since then has no hidden rows to skip.
///
/// Call after `downgrade_ineligible_pixel_mouse` (`src/server/pane_input.rs`):
/// only `Cell` positions shift, and a shifted viewer's pixel events become cells
/// there.
pub(crate) fn shift_mouse_rows(
    events: &mut [ClientPaneInputEvent],
    shown_rows: Option<(u16, u16)>,
    pty_rows: u16,
) {
    let Some((row_offset, _)) = shown_rows.filter(|(_, viewer_rows)| pty_rows > *viewer_rows)
    else {
        return;
    };
    for event in events {
        if let ClientPaneInputEvent::Mouse {
            position: ClientMousePosition::Cell { row, .. },
            ..
        } = event
        {
            *row = row.saturating_add(row_offset);
        }
    }
}

/// `scroll` is asked for a pane's numbers only when the response carries some.
pub(crate) fn shift_response(
    response: String,
    row_offset: u16,
    viewer_rows: u16,
    scroll: impl FnOnce(&str) -> Option<PaneScrollInfo>,
) -> String {
    let Ok(mut success) = serde_json::from_str::<SuccessResponse>(&response) else {
        return response;
    };
    match &mut success.result {
        ResponseResult::PaneLinkResolved { regions } => {
            let window = row_offset..row_offset.saturating_add(viewer_rows);
            regions.retain(|region| window.contains(&region.row));
            for region in regions {
                region.row -= row_offset;
            }
        }
        ResponseResult::PaneInfo { pane } => pane.scroll = scroll(&pane.pane_id),
        _ => return response,
    }
    serde_json::to_string(&success).unwrap_or(response)
}

#[cfg(test)]
mod tests {
    use super::compute_viewport_row_offset as offset;

    #[test]
    fn agy_idle_anchors_to_its_footer() {
        assert_eq!(offset(75, 47, Some(74), Some(72)), 28);
    }

    #[test]
    fn streaming_output_with_a_hidden_cursor_anchors_to_the_last_row() {
        assert_eq!(offset(75, 47, Some(74), None), 28);
    }

    #[test]
    fn a_fresh_shell_stays_at_the_top() {
        assert_eq!(offset(75, 47, Some(2), Some(2)), 0);
    }

    #[test]
    fn a_visible_cursor_near_the_top_stays_on_screen() {
        assert_eq!(offset(75, 47, Some(74), Some(10)), 10);
    }

    #[test]
    fn a_blank_screen_stays_at_the_top() {
        assert_eq!(offset(75, 47, None, None), 0);
    }

    #[test]
    fn matched_and_taller_viewers_are_not_shifted() {
        assert_eq!(offset(47, 47, Some(46), Some(46)), 0);
        assert_eq!(offset(47, 75, Some(46), Some(46)), 0);
        assert_eq!(offset(75, 0, Some(74), Some(72)), 0);
    }

    #[test]
    fn a_cursor_below_the_last_written_row_stays_on_screen() {
        assert_eq!(offset(75, 47, Some(2), Some(60)), 14);
    }

    #[test]
    fn project_dirty_patch_moves_rows_into_the_window_and_takes_its_edges() {
        let patch = crate::pane::TerminalDirtyPatch {
            rows: vec![(0, Vec::new()), (10, Vec::new()), (50, Vec::new())],
            top_edge_may_link: true,
            bottom_edge_may_link: false,
        };
        let window = super::project_dirty_patch(&patch, 5, 40, (false, true));
        assert_eq!(window.rows, vec![(5, Vec::new())]);
        assert!(!window.top_edge_may_link);
        assert!(window.bottom_edge_may_link);

        for ((row_offset, area_height), hidden) in [
            ((5, 40), (true, true)),
            ((5, 46), (true, false)),
            ((0, 50), (false, true)),
            ((0, 51), (false, false)),
        ] {
            assert_eq!(
                super::changes_hidden_rows(&patch, row_offset, area_height),
                hidden
            );
        }
    }
}
