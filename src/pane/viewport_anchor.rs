//! herdr-rbf: what a viewer shorter than a pane's PTY sees.
//!
//! The viewer gets the rows ending at the last non-blank row, pulled up as far
//! as needed to keep a visible cursor. Everything the viewer sends back or is
//! sent in row numbers shifts by the same `row_offset`.

use std::borrow::Cow;

use super::TerminalDirtyPatch;
use crate::api::schema::{Method, PaneSelectionReadParams, ResponseResult, SuccessResponse};
use crate::layout::PaneId;
use crate::protocol::{ClientMousePosition, ClientPaneInputEvent};

/// A pane's visible hyperlinks, with the row offset they were placed with.
pub(crate) type ShiftedHyperlinks = (Vec<((u16, u16), String, std::sync::Arc<str>)>, u16);

/// The non-zero row offsets of one pass over a surface, in pane order.
pub(crate) type PaneRowOffsets = Vec<(PaneId, u16)>;

/// The row offsets one full render used.
#[derive(Default)]
pub(crate) struct SurfaceRowOffsets {
    /// What the pane cells were drawn with.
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
        let cursor_differs = cursor.is_some_and(|(pane_id, used)| {
            let drawn_offset = drawn
                .iter()
                .find(|(drawn_pane, _)| *drawn_pane == pane_id)
                .map_or(0, |(_, offset)| *offset);
            used != drawn_offset
        });
        let mismatch = cursor_differs || *links != drawn;
        Self { drawn, mismatch }
    }
}

/// Rows to skip at the top of a `pty_rows` screen shown in `area_height` rows.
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

/// A dirty patch in PTY rows, seen through a window starting at `row_offset`.
pub(crate) fn project_dirty_patch(
    patch: &TerminalDirtyPatch,
    row_offset: u16,
    area_height: u16,
    pty_rows: u16,
) -> Cow<'_, TerminalDirtyPatch> {
    let hides_rows_below = row_offset.saturating_add(area_height) < pty_rows;
    if row_offset == 0 && !hides_rows_below {
        return Cow::Borrowed(patch);
    }
    let rows = patch
        .rows
        .iter()
        .filter_map(|(row, cells)| {
            let screen_row = row.checked_sub(row_offset)?;
            (screen_row < area_height).then(|| (screen_row, cells.clone()))
        })
        .collect();
    // A window edge inside the screen can cut a wrapped link, like a screen edge.
    Cow::Owned(TerminalDirtyPatch {
        rows,
        top_edge_may_link: patch.top_edge_may_link || row_offset > 0,
        bottom_edge_may_link: patch.bottom_edge_may_link || hides_rows_below,
    })
}

/// The pane whose viewer-relative rows a client request carries.
pub(crate) fn request_row_pane_id(method: &Method) -> Option<&str> {
    match method {
        Method::PaneSelectionRead(params) | Method::PaneSelectionReadJoined(params) => {
            Some(&params.pane_id)
        }
        Method::PaneLinkResolve(params) | Method::PaneLinkActivate(params) => Some(&params.pane_id),
        Method::PaneCopyMotion(params) => Some(&params.pane_id),
        Method::PaneCopySearch(params) => Some(&params.pane_id),
        Method::CommandInvoke(params) => params
            .selection
            .as_ref()
            .map(|selection| selection.pane_id.as_str()),
        _ => None,
    }
}

/// Moves a request's rows from the viewer's window to the pane's screen.
pub(crate) fn shift_request_rows(method: &mut Method, row_offset: u16) {
    let wide = u32::from(row_offset);
    let shift_selection = |params: &mut PaneSelectionReadParams| {
        params.anchor.row = params.anchor.row.saturating_add(wide);
        params.cursor.row = params.cursor.row.saturating_add(wide);
    };
    match method {
        Method::PaneSelectionRead(params) | Method::PaneSelectionReadJoined(params) => {
            shift_selection(params);
        }
        Method::PaneLinkResolve(params) | Method::PaneLinkActivate(params) => {
            params.viewport_row = params.viewport_row.saturating_add(row_offset);
        }
        Method::PaneCopyMotion(params) => {
            params.cursor.row = params.cursor.row.saturating_add(wide);
        }
        Method::PaneCopySearch(params) => {
            params.cursor.row = params.cursor.row.saturating_add(wide);
            if let Some(previous) = params.previous.as_mut() {
                previous.start.row = previous.start.row.saturating_add(wide);
                previous.end.row = previous.end.row.saturating_add(wide);
            }
        }
        Method::CommandInvoke(params) => {
            if let Some(selection) = params.selection.as_mut() {
                shift_selection(selection);
            }
        }
        _ => {}
    }
}

/// Moves cell mouse events from the viewer's window to the pane's screen.
/// Relies on `downgrade_ineligible_pixel_mouse` in `src/server/headless.rs`
/// having downgraded mismatched pixel events first.
pub(crate) fn shift_mouse_rows(events: &mut [ClientPaneInputEvent], row_offset: u16) {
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

/// Whether the response to this request carries rows to shift back.
pub(crate) fn response_has_rows(method: &Method) -> bool {
    matches!(
        method,
        Method::PaneLinkResolve(_) | Method::PaneCopyMotion(_) | Method::PaneCopySearch(_)
    )
}

/// Moves a response's rows back into the viewer's window. Anything that isn't a
/// success response with rows comes back unchanged.
pub(crate) fn unshift_response_rows(response: String, row_offset: u16, area_height: u16) -> String {
    let Ok(mut success) = serde_json::from_str::<SuccessResponse>(&response) else {
        return response;
    };
    let wide = u32::from(row_offset);
    match &mut success.result {
        ResponseResult::PaneLinkResolved { regions } => {
            let window = row_offset..row_offset.saturating_add(area_height);
            regions.retain(|region| window.contains(&region.row));
            for region in regions {
                region.row -= row_offset;
            }
        }
        ResponseResult::PaneCopyMotion { cursor, .. } => {
            cursor.row = cursor.row.saturating_sub(wide);
        }
        ResponseResult::PaneCopySearch {
            matches,
            total,
            current,
            current_global,
            ..
        } => {
            let untruncated = matches.len() as u64 == *total;
            let dropped_before_current = current
                .and_then(|index| usize::try_from(index).ok())
                .map(|index| {
                    matches
                        .iter()
                        .take(index)
                        .filter(|earlier| earlier.start.row < wide)
                        .count()
                })
                .unwrap_or(0);
            let current_match = current.and_then(|index| {
                let index = usize::try_from(index).ok()?;
                let found = matches.get(index)?;
                (found.start.row >= wide).then(|| {
                    matches[..index]
                        .iter()
                        .filter(|earlier| earlier.start.row >= wide)
                        .count()
                })
            });
            let before_len = matches.len();
            matches.retain(|found| found.start.row >= wide);
            let dropped = before_len - matches.len();
            if untruncated {
                *total = total.saturating_sub(dropped as u64);
            }
            for found in matches {
                found.start.row -= wide;
                found.end.row = found.end.row.saturating_sub(wide);
            }
            *current = current_match.and_then(|index| u32::try_from(index).ok());
            if current.is_none() {
                *current_global = None;
            } else if untruncated {
                *current_global =
                    current_global.map(|idx| idx.saturating_sub(dropped_before_current as u64));
            }
        }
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
    fn project_dirty_patch_preserves_fast_path_and_edge_flags() {
        use std::borrow::Cow;
        let patch = crate::pane::TerminalDirtyPatch {
            rows: vec![(0, Vec::new()), (10, Vec::new()), (50, Vec::new())],
            top_edge_may_link: false,
            bottom_edge_may_link: false,
        };
        assert!(matches!(
            super::project_dirty_patch(&patch, 0, 75, 75),
            Cow::Borrowed(_)
        ));
        let top_window = super::project_dirty_patch(&patch, 0, 47, 75);
        assert_eq!(top_window.rows.len(), 2);
        assert!(!top_window.top_edge_may_link);
        assert!(top_window.bottom_edge_may_link);

        let bottom_window = super::project_dirty_patch(&patch, 28, 47, 75);
        assert_eq!(
            bottom_window
                .rows
                .iter()
                .map(|(row, _)| *row)
                .collect::<Vec<_>>(),
            vec![22]
        );
        assert!(bottom_window.top_edge_may_link);
        assert!(!bottom_window.bottom_edge_may_link);
    }
}
