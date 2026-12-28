//! herdr-rbf: size handoff between a semantic-attached client and workspace
//! shells, and what a viewer shorter than the pane sees.

use std::sync::mpsc::Receiver;

use super::*;
use crate::api::schema::{Method, ResponseResult};
use crate::terminal::{TerminalId, TerminalRuntime};

/// The alternate screen keeps the scrollbar from taking a column.
const ALT_SCREEN: &[u8] = b"\x1b[?1049h";

/// A screen with something for every row-carrying feature.
const CONTENT: &[u8] = b"\x1b[2J\
\x1b[11;1Hneedle-hidden\
\x1b[41;1Hneedle-shown\
\x1b[71;1H\x1b]8;;https://osc.example\x1b\\LINK\x1b]8;;\x1b\\\
\x1b[72;1Hhttps://plain.example/x\
\x1b[75;1Hbottom prompt\
\x1b[73;4H";

struct Viewer {
    _control: Receiver<Vec<u8>>,
    render: Receiver<Vec<u8>>,
}

struct Pane {
    id: crate::layout::PaneId,
    public_id: String,
    tab_id: String,
    terminal_id: TerminalId,
}

/// Installs `workspace` and returns the requested panes, each with an 80x24
/// runtime on the alternate screen.
fn install(
    server: &mut HeadlessServer,
    workspace: crate::workspace::Workspace,
    panes: &[(usize, crate::layout::PaneId)],
) -> Vec<Pane> {
    let terminal_ids = panes
        .iter()
        .map(|&(_, pane_id)| workspace.terminal_id(pane_id).expect("terminal").clone())
        .collect::<Vec<_>>();
    server.app.state.workspaces = vec![workspace];
    server.app.state.ensure_test_terminals();
    server.app.state.active = Some(0);
    server.app.state.selected = 0;
    server.app.state.mode = crate::app::Mode::Terminal;
    panes
        .iter()
        .zip(terminal_ids)
        .map(|(&(tab_index, id), terminal_id)| {
            server.app.terminal_runtimes.insert(
                terminal_id.clone(),
                TerminalRuntime::test_with_screen_bytes(80, 24, ALT_SCREEN),
            );
            Pane {
                id,
                public_id: server.app.public_pane_id(0, id).expect("pane id"),
                tab_id: server.app.public_tab_id(0, tab_index).expect("tab id"),
                terminal_id,
            }
        })
        .collect()
}

fn single_pane(server: &mut HeadlessServer) -> Pane {
    let workspace = crate::workspace::Workspace::test_new("single");
    let root = workspace.tabs[0].root_pane;
    install(server, workspace, &[(0, root)]).remove(0)
}

fn two_tabs(server: &mut HeadlessServer) -> (Pane, Pane) {
    let mut workspace = crate::workspace::Workspace::test_new("two-tabs");
    let first = workspace.tabs[0].root_pane;
    let second_tab = workspace.test_add_tab(Some("second"));
    let second = workspace.tabs[second_tab].root_pane;
    let mut panes = install(server, workspace, &[(0, first), (second_tab, second)]);
    let second = panes.remove(1);
    (panes.remove(0), second)
}

fn connect(server: &mut HeadlessServer, client_id: u64, cols: u16, rows: u16) -> Viewer {
    let (writer, control, render) = test_client_writer();
    assert!(
        server.handle_server_event(ServerEvent::ClientShellConnected {
            surface_reuse: false,
            surface_delta: true,
            surface_scroll: false,
            client_id,
            surface_cols: cols,
            surface_rows: rows,
            cell_width_px: 0,
            cell_height_px: 0,
            pixel_mouse: false,
            direct_graphics: false,
            endpoint_keybindings: false,
            mouse_capture: false,
            surface_active: true,
            writer,
        })
    );
    Viewer {
        _control: control,
        render,
    }
}

/// A `herdr terminal attach` client, as cmux runs one.
fn attach(
    server: &mut HeadlessServer,
    client_id: u64,
    cols: u16,
    rows: u16,
    pane: &Pane,
) -> Viewer {
    let viewer = connect(server, client_id, cols, rows);
    let boot_id = server.client_shell_boot_id.clone();
    assert!(
        server.handle_server_event(ServerEvent::ClientShellEndpointRequest {
            client_id,
            boot_id,
            request: Box::new(api::schema::Request {
                id: "attach".into(),
                method: Method::TerminalAttach(api::schema::TerminalAttachParams {
                    terminal_id: pane.terminal_id.to_string(),
                    takeover: false,
                }),
            }),
        })
    );
    viewer
}

/// A raw `TerminalAttach` client.
fn attach_raw(
    server: &mut HeadlessServer,
    client_id: u64,
    cols: u16,
    rows: u16,
    pane: &Pane,
) -> Viewer {
    let (writer, control, render) = test_client_writer();
    server.handle_server_event(ServerEvent::ClientConnected {
        client_id,
        cols,
        rows,
        cell_width_px: 0,
        cell_height_px: 0,
        pixel_mouse: false,
        writer,
    });
    assert!(
        server.handle_server_event(ServerEvent::ClientControlTerminal {
            client_id,
            target: pane.public_id.clone(),
            takeover: false,
        })
    );
    Viewer {
        _control: control,
        render,
    }
}

async fn request(server: &mut HeadlessServer, client_id: u64, method: Method) -> ResponseResult {
    let boot_id = server.client_shell_boot_id.clone();
    server.handle_server_event(ServerEvent::ClientShellEndpointRequest {
        client_id,
        boot_id,
        request: Box::new(api::schema::Request {
            id: "request".into(),
            method,
        }),
    });
    let mut response = Vec::new();
    loop {
        let event = server.server_event_rx.recv().await.expect("response ready");
        let final_chunk = match &event {
            ServerEvent::ClientShellEndpointResponseChunkReady {
                data, final_chunk, ..
            } => {
                response.extend_from_slice(data);
                *final_chunk
            }
            _ => panic!("expected an endpoint response"),
        };
        server.handle_server_event(event);
        if final_chunk {
            break;
        }
    }
    serde_json::from_slice::<api::schema::SuccessResponse>(&response)
        .unwrap_or_else(|_| panic!("{}", String::from_utf8_lossy(&response)))
        .result
}

async fn focus_tab(server: &mut HeadlessServer, client_id: u64, pane: &Pane) {
    let method = Method::TabFocus(api::schema::TabTarget {
        tab_id: pane.tab_id.clone(),
    });
    request(server, client_id, method).await;
}

fn focus(server: &mut HeadlessServer, client_id: u64, focused: bool) {
    server.handle_server_event(ServerEvent::ClientShellFocus { client_id, focused });
}

fn pane_input(
    server: &mut HeadlessServer,
    client_id: u64,
    pane: &Pane,
    event: protocol::ClientPaneInputEvent,
) {
    server.handle_server_event(ServerEvent::ClientShellPaneInput {
        client_id,
        pane_id: pane.public_id.clone(),
        events: vec![event],
    });
}

fn type_key(server: &mut HeadlessServer, client_id: u64, pane: &Pane) {
    let key = protocol::ClientPaneInputEvent::TextCommit("a".into());
    pane_input(server, client_id, pane, key);
}

fn resize(server: &mut HeadlessServer, client_id: u64, cols: u16, rows: u16) {
    resize_with_cell_size(server, client_id, cols, rows, 0, 0);
}

fn resize_with_cell_size(
    server: &mut HeadlessServer,
    client_id: u64,
    cols: u16,
    rows: u16,
    cell_width_px: u32,
    cell_height_px: u32,
) -> bool {
    server.handle_server_event(ServerEvent::ClientShellResize {
        client_id,
        surface_cols: cols,
        surface_rows: rows,
        cell_width_px,
        cell_height_px,
        pixel_mouse: false,
    })
}

fn disconnect(server: &mut HeadlessServer, client_id: u64) {
    server.handle_server_event(ServerEvent::ClientDisconnected { client_id });
}

fn runtime<'a>(server: &'a HeadlessServer, pane: &Pane) -> &'a TerminalRuntime {
    server
        .app
        .terminal_runtimes
        .get(&pane.terminal_id)
        .expect("runtime")
}

/// (rows, cols)
fn size(server: &HeadlessServer, pane: &Pane) -> (u16, u16) {
    runtime(server, pane).current_size()
}

fn locked(server: &HeadlessServer, pane: &Pane) -> bool {
    server
        .app
        .state
        .direct_attach_resize_locks
        .contains(&pane.terminal_id)
}

fn write(server: &HeadlessServer, pane: &Pane, bytes: &[u8]) {
    runtime(server, pane).test_process_pty_bytes(bytes);
}

fn drain(viewers: &[&Viewer]) {
    for viewer in viewers {
        while viewer.render.try_recv().is_ok() {}
    }
}

fn flush(server: &mut HeadlessServer, viewers: &[&Viewer]) {
    drain(viewers);
    server.render_and_stream();
    drain(viewers);
}

fn committed(server: &HeadlessServer, client_id: u64) -> protocol::PaneSurfaceFrame {
    server.clients[&client_id]
        .render_state
        .last_pane_surface()
        .expect("committed surface")
        .clone()
}

fn row_offset(server: &HeadlessServer, client_id: u64, pane: &Pane) -> u16 {
    server.clients[&client_id]
        .render_state
        .pane_row_offset(&pane.public_id)
}

fn row_text(frame: &FrameData, y: u16) -> String {
    let width = usize::from(frame.width);
    let start = usize::from(y) * width;
    frame.cells[start..start + width]
        .iter()
        .map(|cell| cell.symbol.as_str())
        .collect::<String>()
        .trim_end()
        .to_owned()
}

fn link_at(frame: &FrameData, x: u16, y: u16) -> Option<&str> {
    let cell = &frame.cells[usize::from(y) * usize::from(frame.width) + usize::from(x)];
    let index = usize::try_from(cell.hyperlink?).ok()?;
    frame.hyperlinks.get(index).map(String::as_str)
}

#[tokio::test]
async fn semantic_attach_yields_and_reclaims_geometry() {
    let mut server = test_headless_server();
    let pane = single_pane(&mut server);
    let cmux = attach(&mut server, 7, 147, 75, &pane);
    assert_eq!(size(&server, &pane), (75, 147));
    assert!(locked(&server, &pane));

    let phone = connect(&mut server, 8, 52, 47);
    assert_eq!(size(&server, &pane), (75, 147), "connecting doesn't claim");

    focus_tab(&mut server, 8, &pane).await;
    assert_eq!(size(&server, &pane), (47, 52));
    assert!(!locked(&server, &pane));

    focus(&mut server, 7, true);
    assert_eq!(size(&server, &pane), (75, 147));
    assert!(locked(&server, &pane));

    // The phone is still the tab's controller, and must yield the lock again.
    type_key(&mut server, 8, &pane);
    assert_eq!(size(&server, &pane), (47, 52));

    type_key(&mut server, 7, &pane);
    assert_eq!(size(&server, &pane), (75, 147));
    flush(&mut server, &[&cmux, &phone]);
    type_key(&mut server, 7, &pane);
    assert!(server
        .clients
        .values()
        .all(|client| !client.render_state.requires_recompute()));

    // Keyboard open on the phone.
    resize(&mut server, 8, 52, 32);
    assert_eq!(size(&server, &pane), (32, 52));
    assert!(!locked(&server, &pane));

    // A same-size resize probe from cmux repaints cmux itself without stealing
    // foreground ownership, tab geometry, or the PTY's pixel size from the phone.
    flush(&mut server, &[&cmux, &phone]);
    let pixel_before = server
        .app
        .terminal_runtimes
        .get(&pane.terminal_id)
        .unwrap()
        .pixel_size();
    let fg_before = server.foreground_client_id;
    assert!(resize_with_cell_size(&mut server, 7, 147, 75, 10, 20));
    assert_eq!(size(&server, &pane), (32, 52));
    assert!(!locked(&server, &pane));
    assert_eq!(server.foreground_client_id, fg_before);
    assert!(server
        .clients
        .get(&7)
        .unwrap()
        .render_state
        .last_pane_surface()
        .is_none());
    assert_eq!(
        server
            .app
            .terminal_runtimes
            .get(&pane.terminal_id)
            .unwrap()
            .pixel_size(),
        pixel_before
    );

    // An actual cmux resize reclaims size and lock, and a subsequent same-size
    // cell-size update forwards the new pixel dimensions to the locked PTY.
    resize(&mut server, 7, 148, 75);
    assert_eq!(size(&server, &pane), (75, 148));
    assert!(locked(&server, &pane));
    assert!(resize_with_cell_size(&mut server, 7, 148, 75, 12, 24));
    assert_eq!(size(&server, &pane), (75, 148));
    assert!(locked(&server, &pane));
    assert_eq!(
        server
            .app
            .terminal_runtimes
            .get(&pane.terminal_id)
            .unwrap()
            .pixel_size(),
        Some((148 * 12, 75 * 24))
    );

    resize(&mut server, 8, 52, 47);
    assert_eq!(size(&server, &pane), (47, 52));
    assert!(!locked(&server, &pane));

    shutdown_test_runtimes(&mut server);
}

#[tokio::test]
async fn semantic_attach_restores_on_shell_leave() {
    let mut server = test_headless_server();
    let (pane, other) = two_tabs(&mut server);
    // cmux connects first, so it has the lowest client id.
    let _cmux = attach(&mut server, 7, 147, 75, &pane);
    let _phone = connect(&mut server, 8, 52, 47);
    let assert_restored = |server: &HeadlessServer, departure: &str| {
        assert_eq!(size(server, &pane), (75, 147), "{departure}");
        assert!(locked(server, &pane), "{departure}");
    };
    let assert_claimed = |server: &HeadlessServer| {
        assert_eq!(size(server, &pane), (47, 52));
        assert!(!locked(server, &pane));
    };

    // Switching tabs.
    focus_tab(&mut server, 8, &pane).await;
    assert_claimed(&server);
    focus_tab(&mut server, 8, &other).await;
    assert_restored(&server, "tab switch");

    // `herdr tab focus`.
    focus_tab(&mut server, 8, &pane).await;
    assert_claimed(&server);
    let (respond_to, _response_rx) = std::sync::mpsc::channel();
    server.handle_api_request_with_shutdown_check(api::ApiRequestMessage {
        request: api::schema::Request {
            id: "cli".into(),
            method: Method::TabFocus(api::schema::TabTarget {
                tab_id: other.tab_id.clone(),
            }),
        },
        respond_to,
        response_write_complete: None,
    });
    assert_restored(&server, "public tab focus");

    // The phone's own worktree request finishing moves it.
    focus_tab(&mut server, 8, &pane).await;
    assert_claimed(&server);
    let client = server.clients.get_mut(&8).expect("phone");
    client.shell_endpoint_command_in_flight = true;
    client.shell_endpoint_command_surface_revision = Some(client.shell_projection_revision);
    client.shell_deferred_navigation_response = Some(Vec::new());
    let response = serde_json::json!({
        "id": "worktree",
        "result": { "type": "worktree_opened", "tab": { "tab_id": other.tab_id } }
    });
    let boot_id = server.client_shell_boot_id.clone();
    server.handle_server_event(ServerEvent::ClientShellEndpointResponseChunkReady {
        client_id: 8,
        boot_id,
        request_id: "worktree".into(),
        final_chunk: true,
        data: serde_json::to_vec(&response).expect("response"),
    });
    assert_restored(&server, "worktree response");

    // Deactivating the surface.
    focus_tab(&mut server, 8, &pane).await;
    assert_claimed(&server);
    let other_before_deactivate = size(&server, &other);
    server.set_client_shell_surface_active(8, false);
    assert_restored(&server, "surface inactive");
    assert_eq!(
        size(&server, &other),
        other_before_deactivate,
        "lone cmux must not resize unrelated tabs on surface deactivation"
    );
    server.set_client_shell_surface_active(8, true);
    assert_claimed(&server);

    // Losing focus keeps the phone's size.
    focus(&mut server, 8, true);
    focus(&mut server, 8, false);
    assert_claimed(&server);

    let other_before_disconnect = size(&server, &other);
    disconnect(&mut server, 8);
    assert_restored(&server, "disconnect");
    assert_eq!(
        size(&server, &other),
        other_before_disconnect,
        "lone cmux must not resize unrelated tabs on disconnect"
    );

    // A second workspace shell keeps the tab through every departure.
    let _phone = connect(&mut server, 9, 52, 47);
    focus_tab(&mut server, 9, &pane).await;
    let _desktop = connect(&mut server, 10, 100, 40);
    focus(&mut server, 10, true);
    let assert_desktop = |server: &HeadlessServer, departure: &str| {
        assert_eq!(size(server, &pane), (40, 100), "{departure}");
        assert!(!locked(server, &pane), "{departure}");
        assert_eq!(
            server.tab_geometry_controllers.get(&pane.tab_id),
            Some(&10),
            "{departure}"
        );
    };
    focus_tab(&mut server, 9, &pane).await;
    assert_claimed(&server);
    focus_tab(&mut server, 9, &other).await;
    assert_desktop(&server, "tab switch");
    focus_tab(&mut server, 9, &pane).await;
    assert_claimed(&server);
    server.set_client_shell_surface_active(9, false);
    assert_desktop(&server, "surface inactive");
    server.set_client_shell_surface_active(9, true);
    focus_tab(&mut server, 9, &pane).await;
    assert_claimed(&server);
    disconnect(&mut server, 9);
    assert_desktop(&server, "disconnect");
    disconnect(&mut server, 10);
    assert_restored(&server, "last shell gone");

    // Closing a tab that lands on the attached one claims it at once.
    let _phone = connect(&mut server, 11, 52, 47);
    focus_tab(&mut server, 11, &other).await;
    assert_restored(&server, "phone on another tab");
    let close = Method::TabClose(api::schema::TabTarget {
        tab_id: other.tab_id.clone(),
    });
    request(&mut server, 11, close).await;
    assert_claimed(&server);

    // The attached client leaving gives the phone its size back.
    focus(&mut server, 7, true);
    assert_restored(&server, "cmux focus");
    disconnect(&mut server, 7);
    assert_eq!(size(&server, &pane), (47, 52));
    assert!(!locked(&server, &pane));
    assert!(server.terminal_attach_owners.is_empty());

    shutdown_test_runtimes(&mut server);
}

#[tokio::test]
async fn semantic_attach_geometry_isolation() {
    let mut server = test_headless_server();
    let mut workspace = crate::workspace::Workspace::test_new("isolation");
    let first = workspace.tabs[0].root_pane;
    let sibling = workspace.test_split(ratatui::layout::Direction::Horizontal);
    let second_tab = workspace.test_add_tab(Some("second"));
    let elsewhere = workspace.tabs[second_tab].root_pane;
    let panes = install(
        &mut server,
        workspace,
        &[(0, first), (0, sibling), (second_tab, elsewhere)],
    );
    let [first, sibling, elsewhere] = panes.as_slice() else {
        panic!("three panes");
    };
    let _first_cmux = attach(&mut server, 7, 147, 75, first);
    let _second_cmux = attach(&mut server, 8, 147, 75, elsewhere);

    let _phone = connect(&mut server, 9, 52, 47);
    focus_tab(&mut server, 9, first).await;
    assert_ne!(size(&server, first), (75, 147));
    assert!(!locked(&server, first));
    assert_eq!(size(&server, elsewhere), (75, 147));
    assert!(locked(&server, elsewhere));
    let sibling_on_phone = size(&server, sibling);
    assert!(sibling_on_phone.1 < 52, "{sibling_on_phone:?}");

    focus(&mut server, 7, true);
    assert_eq!(size(&server, first), (75, 147));
    assert_eq!(size(&server, sibling), sibling_on_phone);
    assert!(!locked(&server, sibling));
    assert_eq!(size(&server, elsewhere), (75, 147));

    // Re-claiming on phone then disconnecting restores only the attached pane.
    type_key(&mut server, 9, first);
    assert_ne!(size(&server, first), (75, 147));
    assert!(!locked(&server, first));
    disconnect(&mut server, 9);
    assert_eq!(size(&server, first), (75, 147));
    assert!(locked(&server, first));
    assert_eq!(size(&server, sibling), sibling_on_phone);
    assert!(!locked(&server, sibling));
    assert_eq!(size(&server, elsewhere), (75, 147));

    shutdown_test_runtimes(&mut server);
}

#[tokio::test]
async fn raw_terminal_attach_keeps_lock_while_shell_anchors_bottom() {
    let mut server = test_headless_server();
    let pane = single_pane(&mut server);
    let raw = attach_raw(&mut server, 7, 147, 75, &pane);
    assert_eq!(size(&server, &pane), (75, 147));

    let phone = connect(&mut server, 8, 52, 47);
    write(&server, &pane, b"\x1b[75;1Hbottom row");
    focus(&mut server, 8, true);
    type_key(&mut server, 8, &pane);
    assert_eq!(size(&server, &pane), (75, 147));
    assert!(locked(&server, &pane));

    flush(&mut server, &[&raw, &phone]);
    assert_eq!(row_offset(&server, 8, &pane), 28);
    assert_eq!(row_text(&committed(&server, 8).frame, 46), "bottom row");

    shutdown_test_runtimes(&mut server);
}

#[tokio::test]
async fn passive_shorter_viewport_anchors_render_cursor_and_links() {
    let mut server = test_headless_server();
    let pane = single_pane(&mut server);
    // cmux is shorter than the pane while a taller desktop shell sizes it.
    let cmux = attach(&mut server, 7, 52, 47, &pane);
    let desktop = connect(&mut server, 8, 80, 75);
    focus(&mut server, 8, true);
    assert_eq!(size(&server, &pane), (75, 80));
    let phone = connect(&mut server, 9, 52, 47);
    let viewers = [&cmux, &desktop, &phone];
    write(&server, &pane, CONTENT);
    flush(&mut server, &viewers);

    for shorter in [7, 9] {
        assert_eq!(row_offset(&server, shorter, &pane), 28, "{shorter}");
    }
    assert_eq!(row_offset(&server, 8, &pane), 0);
    let frame = committed(&server, 9).frame;
    assert_eq!(row_text(&frame, 46), "bottom prompt");
    let cursor = frame.cursor.clone().expect("cursor");
    assert_eq!((cursor.x, cursor.y), (3, 44));
    assert_eq!(link_at(&frame, 0, 42), Some("https://osc.example"));
    assert_eq!(link_at(&frame, 0, 43), Some("https://plain.example/x"));

    let point = |row, col| api::schema::PaneTextPoint { row, col };
    for shorter in [9, 7] {
        let read = Method::PaneSelectionRead(api::schema::PaneSelectionReadParams {
            pane_id: pane.public_id.clone(),
            anchor: point(46, 0),
            cursor: point(46, 12),
            content_revision: None,
        });
        let ResponseResult::PaneSelection { text, .. } = request(&mut server, shorter, read).await
        else {
            panic!("selection");
        };
        assert_eq!(text, "bottom prompt", "{shorter}");
    }

    // The phone's other requests claim the size, so the desktop takes it back
    // and the phone is anchored again before each one.
    let link = api::schema::PaneLinkActivateParams {
        pane_id: pane.public_id.clone(),
        viewport_row: 43,
        col: 0,
        content_revision: None,
        offset_from_bottom: None,
    };
    let reanchor = |server: &mut HeadlessServer| {
        type_key(server, 8, &pane);
        write(server, &pane, CONTENT);
        flush(server, &viewers);
        assert_eq!(row_offset(server, 9, &pane), 28);
    };

    reanchor(&mut server);
    let resolve = Method::PaneLinkResolve(link.clone());
    let ResponseResult::PaneLinkResolved { regions } = request(&mut server, 9, resolve).await
    else {
        panic!("link regions");
    };
    assert_eq!(
        regions.iter().map(|region| region.row).collect::<Vec<_>>(),
        [43]
    );

    reanchor(&mut server);
    let activate = Method::PaneLinkActivate(link);
    let ResponseResult::PaneLinkActivated { url, .. } = request(&mut server, 9, activate).await
    else {
        panic!("link activation");
    };
    assert_eq!(url.as_deref(), Some("https://plain.example/x"));

    reanchor(&mut server);
    let line_end = Method::PaneCopyMotion(api::schema::PaneCopyMotionParams {
        pane_id: pane.public_id.clone(),
        cursor: point(46, 0),
        motion: api::schema::PaneCopyMotion::LineEnd,
        content_revision: None,
    });
    let ResponseResult::PaneCopyMotion { cursor, .. } = request(&mut server, 9, line_end).await
    else {
        panic!("copy motion");
    };
    assert_eq!((cursor.row, cursor.col), (46, 12));

    reanchor(&mut server);
    let above_window = Method::PaneCopyMotion(api::schema::PaneCopyMotionParams {
        pane_id: pane.public_id.clone(),
        cursor: point(0, 0),
        motion: api::schema::PaneCopyMotion::PreviousParagraph,
        content_revision: None,
    });
    let ResponseResult::PaneCopyMotion { cursor, .. } = request(&mut server, 9, above_window).await
    else {
        panic!("copy motion");
    };
    assert_eq!(cursor.row, 0);

    for (direction, expected_current) in [
        (api::schema::PaneCopySearchDirection::Forward, Some(0)),
        (api::schema::PaneCopySearchDirection::Backward, None),
    ] {
        reanchor(&mut server);
        let search = Method::PaneCopySearch(api::schema::PaneCopySearchParams {
            pane_id: pane.public_id.clone(),
            query: "needle".into(),
            direction,
            cursor: point(0, 0),
            content_revision: runtime(&server, &pane).content_seq(),
            previous: None,
        });
        let ResponseResult::PaneCopySearch {
            matches, current, ..
        } = request(&mut server, 9, search).await
        else {
            panic!("copy search");
        };
        assert_eq!(
            matches
                .iter()
                .map(|found| found.start.row)
                .collect::<Vec<_>>(),
            [12],
            "the match on row 10 is above the window"
        );
        assert_eq!(current, expected_current, "{direction:?}");
    }

    // A custom command needs a configured plugin to run end to end, so its
    // selection is checked where the rows are shifted.
    let mut invoke = Method::CommandInvoke(api::schema::CommandInvokeParams {
        command_id: "command".into(),
        workspace_id: None,
        tab_id: None,
        pane_id: Some(pane.public_id.clone()),
        selection: Some(api::schema::PaneSelectionReadParams {
            pane_id: pane.public_id.clone(),
            anchor: point(46, 0),
            cursor: point(46, 12),
            content_revision: None,
        }),
    });
    assert_eq!(
        crate::pane::viewport_anchor::request_row_pane_id(&invoke),
        Some(pane.public_id.as_str())
    );
    crate::pane::viewport_anchor::shift_request_rows(&mut invoke, 28);
    let Method::CommandInvoke(invoke) = invoke else {
        panic!("command");
    };
    let selection = invoke.selection.expect("selection");
    assert_eq!((selection.anchor.row, selection.cursor.row), (74, 74));
    shutdown_test_runtimes(&mut server);

    // A fresh shell stays at the top.
    let mut server = test_headless_server();
    let pane = single_pane(&mut server);
    let raw = attach_raw(&mut server, 7, 80, 75, &pane);
    let phone = connect(&mut server, 8, 52, 47);
    write(&server, &pane, b"\x1b[3;1Hfresh prompt");
    flush(&mut server, &[&raw, &phone]);
    assert_eq!(row_offset(&server, 8, &pane), 0);
    assert_eq!(row_text(&committed(&server, 8).frame, 2), "fresh prompt");
    shutdown_test_runtimes(&mut server);

    // A click on a pane that keeps its size lands on the row under it.
    let mut server = test_headless_server();
    let pane = single_pane(&mut server);
    let (mouse_runtime, mut input) = TerminalRuntime::test_with_channel_and_scrollback_bytes(
        80,
        24,
        0,
        b"\x1b[?1049h\x1b[?1000h\x1b[?1006h",
        16,
    );
    server
        .app
        .terminal_runtimes
        .insert(pane.terminal_id.clone(), mouse_runtime);
    let raw = attach_raw(&mut server, 7, 80, 75, &pane);
    let phone = connect(&mut server, 8, 52, 47);
    write(&server, &pane, b"\x1b[75;1Hbottom");
    flush(&mut server, &[&raw, &phone]);
    assert_eq!(row_offset(&server, 8, &pane), 28);
    while input.try_recv().is_ok() {}
    pane_input(
        &mut server,
        8,
        &pane,
        protocol::ClientPaneInputEvent::Mouse {
            kind: protocol::ClientMouseKind::Down(protocol::ClientMouseButton::Left),
            position: protocol::ClientMousePosition::Cell { column: 2, row: 10 },
            geometry: None,
            modifiers: 0,
            lines: 0,
        },
    );
    assert_eq!(
        input.try_recv().expect("mouse report"),
        Bytes::from_static(b"\x1b[<0;3;39M")
    );
    shutdown_test_runtimes(&mut server);
}

#[tokio::test]
async fn retained_surface_patches_and_falls_back_with_row_offset() {
    // A steady offset patches in screen rows, with the taller client deferred.
    let mut server = test_headless_server();
    let pane = single_pane(&mut server);
    let cmux = attach(&mut server, 7, 80, 75, &pane);
    let phone = connect(&mut server, 8, 52, 47);
    write(&server, &pane, b"\x1b[75;1Hfooter\x1b[73;1H");
    flush(&mut server, &[&cmux, &phone]);
    assert_eq!(row_offset(&server, 8, &pane), 28);
    server
        .clients
        .get_mut(&7)
        .expect("cmux")
        .defer_full_render();

    write(&server, &pane, b"\x1b[74;1Hstream\x1b[73;1H");
    assert!(server.render_retained_pane_surface_and_stream(&HashSet::from([pane.id])));
    let ServerMessage::PaneSurfacePatch(patch) =
        read_server_message(phone.render.try_recv().expect("patch"))
    else {
        panic!("expected a retained patch");
    };
    assert!(patch.rows.iter().any(|row| {
        row.y == 45
            && row
                .cells
                .iter()
                .map(|cell| cell.symbol.as_str())
                .collect::<String>()
                .starts_with("stream")
    }));
    assert_eq!(patch.cursor.expect("cursor").y, 44);
    shutdown_test_runtimes(&mut server);

    // An offset that moves needs a full surface.
    let mut server = test_headless_server();
    let pane = single_pane(&mut server);
    let cmux = attach(&mut server, 7, 80, 75, &pane);
    let phone = connect(&mut server, 3, 52, 47);
    write(&server, &pane, b"\x1b[46;1Hline");
    flush(&mut server, &[&cmux, &phone]);
    assert_eq!(row_offset(&server, 3, &pane), 0);
    // Moving the cursor alone shifts row_offset 0 -> 5 with no edge text,
    // so only `viewport_offset_changed` triggers the fallback.
    write(&server, &pane, b"\x1b[52;1H");
    assert!(!server.render_retained_pane_surface_and_stream(&HashSet::from([pane.id])));
    flush(&mut server, &[&cmux, &phone]);
    assert_eq!(row_offset(&server, 3, &pane), 5);

    // Output landing mid-draw: the cells' offset is committed, and the redraw
    // request outlives the commit. Only the phone renders, so it takes the hook.
    server.clients.get_mut(&7).expect("cmux").writer = None;
    drain(&[&phone]);
    runtime(&server, &pane).test_set_render_hook(|terminal| terminal.write(b"\x1b[60;1Hlate"));
    let _ = server.app.render_dirty.take();
    server.render_and_stream();
    assert_eq!(row_offset(&server, 3, &pane), 13);
    assert!(server.clients[&3].render_state.requires_recompute());
    assert!(server.app.render_dirty.is_pending());
    shutdown_test_runtimes(&mut server);
}
