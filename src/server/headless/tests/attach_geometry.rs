use std::sync::mpsc::Receiver;

use super::*;
use crate::api::schema::{Method, ResponseResult};
use crate::terminal::{TerminalId, TerminalRuntime};

/// The alternate screen keeps the scrollbar from taking a column.
const ALT_SCREEN: &[u8] = b"\x1b[?1049h";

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
    let response = request_raw(server, client_id, method).await;
    serde_json::from_slice::<api::schema::SuccessResponse>(&response)
        .unwrap_or_else(|_| panic!("{}", String::from_utf8_lossy(&response)))
        .result
}

async fn request_raw(server: &mut HeadlessServer, client_id: u64, method: Method) -> Vec<u8> {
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
    response
}

fn api_request(server: &mut HeadlessServer, method: Method) {
    let (respond_to, _response_rx) = std::sync::mpsc::channel();
    server.handle_api_request_with_shutdown_check(api::ApiRequestMessage {
        request: api::schema::Request {
            id: "cli".into(),
            method,
        },
        respond_to,
        response_write_complete: None,
    });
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
    let tab_id = other.tab_id.clone();
    let public_focus = Method::TabFocus(api::schema::TabTarget { tab_id });
    api_request(&mut server, public_focus);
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
            anchor: point(pressed_row(&server, shorter, &pane, 46), 0),
            cursor: point(pressed_row(&server, shorter, &pane, 46), 12),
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
        cursor: point(pressed_row(&server, 9, &pane, 46), 0),
        motion: api::schema::PaneCopyMotion::LineEnd,
        content_revision: None,
    });
    let ResponseResult::PaneCopyMotion { cursor, .. } = request(&mut server, 9, line_end).await
    else {
        panic!("copy motion");
    };
    assert_eq!((cursor.row, cursor.col), (74, 12));

    reanchor(&mut server);
    let above_window = Method::PaneCopyMotion(api::schema::PaneCopyMotionParams {
        pane_id: pane.public_id.clone(),
        cursor: point(pressed_row(&server, 9, &pane, 0), 0),
        motion: api::schema::PaneCopyMotion::PreviousParagraph,
        content_revision: None,
    });
    let ResponseResult::PaneCopyMotion { cursor, .. } = request(&mut server, 9, above_window).await
    else {
        panic!("copy motion");
    };
    assert_eq!(cursor.row, 27, "the blank row just above the window");

    for (direction, expected_current) in [
        (api::schema::PaneCopySearchDirection::Forward, Some(1)),
        (api::schema::PaneCopySearchDirection::Backward, Some(0)),
    ] {
        reanchor(&mut server);
        let search = Method::PaneCopySearch(api::schema::PaneCopySearchParams {
            pane_id: pane.public_id.clone(),
            query: "needle".into(),
            direction,
            cursor: point(pressed_row(&server, 9, &pane, 0), 0),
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
            [10, 40],
            "the match above the window counts too"
        );
        assert_eq!(current, expected_current, "{direction:?}");
    }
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

fn numbered_history() -> Vec<u8> {
    (0..200)
        .map(|line| format!("line {line:03}\r\n"))
        .chain(["$ ".to_owned()])
        .collect::<String>()
        .into_bytes()
}

fn use_primary_screen(server: &mut HeadlessServer, pane: &Pane) {
    server.app.terminal_runtimes.insert(
        pane.terminal_id.clone(),
        TerminalRuntime::test_with_scrollback_bytes(80, 24, 1_000_000, &numbered_history()),
    );
}

fn surface_pane(server: &HeadlessServer, client_id: u64, pane: &Pane) -> protocol::PaneSurfacePane {
    committed(server, client_id)
        .panes
        .into_iter()
        .find(|shown| shown.pane_id == pane.public_id)
        .expect("pane on the surface")
}

/// The scroll numbers a client has for `pane`, as `src/client/shell` reads them.
fn client_metrics(
    server: &HeadlessServer,
    client_id: u64,
    pane: &Pane,
) -> crate::pane::ScrollMetrics {
    let scroll = surface_pane(server, client_id, pane)
        .scroll
        .expect("scroll numbers");
    crate::pane::ScrollMetrics {
        offset_from_bottom: scroll.offset_from_bottom as usize,
        max_offset_from_bottom: scroll.max_offset_from_bottom as usize,
        viewport_rows: scroll.viewport_rows as usize,
    }
}

fn pressed_row(server: &HeadlessServer, client_id: u64, pane: &Pane, screen_row: u16) -> u32 {
    let metrics = client_metrics(server, client_id, pane);
    crate::selection::absolute_row_for_viewport(screen_row, Some(metrics))
}

fn shown_row(server: &HeadlessServer, client_id: u64, screen_row: u16) -> String {
    let frame = committed(server, client_id).frame;
    row_text(&frame, screen_row)
        .chars()
        .take(8)
        .collect::<String>()
}

async fn read_rows(
    server: &mut HeadlessServer,
    client_id: u64,
    pane: &Pane,
    (start, end): (u32, u32),
) -> String {
    let point = |row, col| api::schema::PaneTextPoint { row, col };
    let read = Method::PaneSelectionRead(api::schema::PaneSelectionReadParams {
        pane_id: pane.public_id.clone(),
        anchor: point(start, 0),
        cursor: point(end, 7),
        content_revision: None,
    });
    let ResponseResult::PaneSelection { text, .. } = request(server, client_id, read).await else {
        panic!("selection");
    };
    text
}

#[tokio::test]
async fn drag_started_on_a_shifted_view_copies_the_pressed_rows_after_the_claim() {
    let mut server = test_headless_server();
    let pane = single_pane(&mut server);
    use_primary_screen(&mut server, &pane);
    let cmux = attach(&mut server, 7, 147, 75, &pane);
    let phone = connect(&mut server, 8, 52, 47);
    flush(&mut server, &[&cmux, &phone]);
    assert_eq!(row_offset(&server, 8, &pane), 28);

    let pressed_text = shown_row(&server, 8, 40);
    let anchor = pressed_row(&server, 8, &pane, 40);
    let press = Method::PaneFocus(api::schema::PaneTarget {
        pane_id: pane.public_id.clone(),
    });
    request(&mut server, 8, press).await;
    assert_eq!(size(&server, &pane).0, 47, "the press claims the tab");
    flush(&mut server, &[&cmux, &phone]);
    assert_eq!(row_offset(&server, 8, &pane), 0);

    let released_text = shown_row(&server, 8, 42);
    let cursor = pressed_row(&server, 8, &pane, 42);
    let text = read_rows(&mut server, 8, &pane, (anchor, cursor)).await;
    let lines = text.lines().collect::<Vec<_>>();
    assert_eq!(
        (lines.first().copied(), lines.last().copied(), lines.len()),
        (Some(&*pressed_text), Some(&*released_text), 3)
    );
    shutdown_test_runtimes(&mut server);
}

#[tokio::test]
async fn copy_mode_started_on_a_shifted_view_keeps_its_row_after_the_claim() {
    let mut server = test_headless_server();
    let pane = single_pane(&mut server);
    use_primary_screen(&mut server, &pane);
    let cmux = attach(&mut server, 7, 147, 75, &pane);
    let phone = connect(&mut server, 8, 52, 47);
    flush(&mut server, &[&cmux, &phone]);
    assert_eq!(row_offset(&server, 8, &pane), 28);

    let entered_text = shown_row(&server, 8, 40);
    let row = pressed_row(&server, 8, &pane, 40);
    let line_end = Method::PaneCopyMotion(api::schema::PaneCopyMotionParams {
        pane_id: pane.public_id.clone(),
        cursor: api::schema::PaneTextPoint { row, col: 0 },
        motion: api::schema::PaneCopyMotion::LineEnd,
        content_revision: None,
    });
    let ResponseResult::PaneCopyMotion { cursor, .. } = request(&mut server, 8, line_end).await
    else {
        panic!("copy motion");
    };
    assert_eq!(size(&server, &pane).0, 47, "the motion claims the tab");
    flush(&mut server, &[&cmux, &phone]);

    let text = read_rows(&mut server, 8, &pane, (cursor.row, cursor.row)).await;
    assert_eq!(text, entered_text);
    shutdown_test_runtimes(&mut server);
}

#[tokio::test]
async fn drag_survives_the_view_moving_under_a_raw_attach() {
    let mut server = test_headless_server();
    let pane = single_pane(&mut server);
    use_primary_screen(&mut server, &pane);
    let raw = attach_raw(&mut server, 7, 147, 75, &pane);
    let phone = connect(&mut server, 8, 52, 47);
    // The prompt is above the last row, so the view can still move down.
    write(&server, &pane, b"\x1b[60;1H\x1b[J$ ");
    flush(&mut server, &[&raw, &phone]);
    assert_eq!(row_offset(&server, 8, &pane), 13);

    let pressed_text = shown_row(&server, 8, 10);
    let anchor = pressed_row(&server, 8, &pane, 10);
    write(&server, &pane, b"\x1b[70;1Hmore output");
    flush(&mut server, &[&raw, &phone]);
    assert_eq!(size(&server, &pane).0, 75);
    assert_eq!(row_offset(&server, 8, &pane), 23);

    let text = read_rows(&mut server, 8, &pane, (anchor, anchor)).await;
    assert_eq!(text, pressed_text);
    shutdown_test_runtimes(&mut server);
}

fn wheel(server: &mut HeadlessServer, client_id: u64, pane: &Pane, up: bool) {
    let event = protocol::ClientPaneInputEvent::Mouse {
        kind: if up {
            protocol::ClientMouseKind::ScrollUp
        } else {
            protocol::ClientMouseKind::ScrollDown
        },
        position: protocol::ClientMousePosition::Cell { column: 2, row: 10 },
        geometry: None,
        modifiers: 0,
        lines: 1,
    };
    pane_input(server, client_id, pane, event);
}

async fn scroll_reply(
    server: &mut HeadlessServer,
    client_id: u64,
    pane: &Pane,
    lines: u64,
) -> api::schema::PaneScrollInfo {
    let scroll = Method::PaneScroll(api::schema::PaneScrollParams {
        pane_id: pane.public_id.clone(),
        offset_from_bottom: lines,
    });
    let ResponseResult::PaneInfo { pane } = request(server, client_id, scroll).await else {
        panic!("pane info");
    };
    pane.scroll.expect("scroll numbers")
}

async fn scroll_to(server: &mut HeadlessServer, client_id: u64, pane: &Pane, lines: u64) -> u64 {
    scroll_reply(server, client_id, pane, lines)
        .await
        .offset_from_bottom
}

fn window_top(server: &HeadlessServer, client_id: u64, pane: &Pane) -> u32 {
    let top = pressed_row(server, client_id, pane, 0);
    assert_eq!(shown_row(server, client_id, 0), format!("line {top:03}"));
    top
}

#[tokio::test]
async fn shorter_viewer_scrolls_one_row_per_line_until_the_pty_stops() {
    // 32 rows is a phone with its keyboard open: more rows hidden than shown.
    for viewer_rows in [47, 32] {
        let mut server = test_headless_server();
        let pane = single_pane(&mut server);
        use_primary_screen(&mut server, &pane);
        let raw = attach_raw(&mut server, 7, 147, 75, &pane);
        let phone = connect(&mut server, 8, 52, viewer_rows);
        let viewers = [&raw, &phone];
        flush(&mut server, &viewers);
        let live = 201 - u32::from(viewer_rows);
        assert_eq!(window_top(&server, 8, &pane), live);
        let oldest = 75 - u32::from(viewer_rows);

        for top in (live - 3..live).rev() {
            wheel(&mut server, 8, &pane, true);
            flush(&mut server, &viewers);
            assert_eq!(window_top(&server, 8, &pane), top);
        }
        scroll_to(&mut server, 8, &pane, u64::from(live) - 50).await;
        for top in (oldest..50).rev() {
            wheel(&mut server, 8, &pane, true);
            flush(&mut server, &viewers);
            assert_eq!(window_top(&server, 8, &pane), top);
        }
        wheel(&mut server, 8, &pane, true);
        flush(&mut server, &viewers);
        assert_eq!(window_top(&server, 8, &pane), oldest);
        for top in oldest + 1..=50 {
            wheel(&mut server, 8, &pane, false);
            flush(&mut server, &viewers);
            assert_eq!(window_top(&server, 8, &pane), top);
        }

        for lines in [1, 90, u64::from(live) - 5, u64::MAX, 3, 0] {
            let landed = scroll_to(&mut server, 8, &pane, lines).await;
            assert_eq!(landed, lines.min(u64::from(live - oldest)));
            flush(&mut server, &viewers);
            assert_eq!(u64::from(live - window_top(&server, 8, &pane)), landed);
            let metrics = client_metrics(&server, 8, &pane);
            assert_eq!(metrics.offset_from_bottom as u64, landed);
            assert_eq!(metrics.max_offset_from_bottom, live as usize);
        }
        shutdown_test_runtimes(&mut server);
    }
}

#[tokio::test]
async fn output_does_not_move_a_scrolled_shorter_view() {
    let mut server = test_headless_server();
    let pane = single_pane(&mut server);
    use_primary_screen(&mut server, &pane);
    let raw = attach_raw(&mut server, 7, 147, 75, &pane);
    let phone = connect(&mut server, 8, 52, 47);
    flush(&mut server, &[&raw, &phone]);
    for lines in [1, 60, 150] {
        scroll_to(&mut server, 8, &pane, lines).await;
        flush(&mut server, &[&raw, &phone]);
        let top = window_top(&server, 8, &pane);
        write(&server, &pane, b"\r\nmore\r\noutput");
        flush(&mut server, &[&raw, &phone]);
        assert_eq!(window_top(&server, 8, &pane), top, "{lines}");
        scroll_to(&mut server, 8, &pane, 0).await;
    }
    shutdown_test_runtimes(&mut server);
}

#[tokio::test]
async fn scrolling_a_shifted_view_keeps_its_rows_through_the_claim() {
    for lines in [1, 60, 125, 140, 154] {
        let mut server = test_headless_server();
        let pane = single_pane(&mut server);
        use_primary_screen(&mut server, &pane);
        let cmux = attach(&mut server, 7, 147, 75, &pane);
        let phone = connect(&mut server, 8, 52, 47);
        flush(&mut server, &[&cmux, &phone]);
        let live = window_top(&server, 8, &pane);
        let landed = scroll_to(&mut server, 8, &pane, lines).await;
        assert_eq!(landed, lines);
        assert_eq!(size(&server, &pane).0, 47, "scrolling claims the tab");
        flush(&mut server, &[&cmux, &phone]);
        assert_eq!(u64::from(live - window_top(&server, 8, &pane)), lines);
        shutdown_test_runtimes(&mut server);
    }
}

#[tokio::test]
async fn a_view_with_blank_rows_below_it_is_live_until_it_scrolls() {
    let mut server = test_headless_server();
    let pane = single_pane(&mut server);
    use_primary_screen(&mut server, &pane);
    let raw = attach_raw(&mut server, 7, 147, 75, &pane);
    let phone = connect(&mut server, 8, 52, 47);
    let viewers = [&raw, &phone];
    // A cleared screen with a prompt at the top, under 126 rows of history.
    write(&server, &pane, b"\x1b[H\x1b[Jline 126");
    flush(&mut server, &viewers);
    assert_eq!(row_offset(&server, 8, &pane), 0);
    let metrics = client_metrics(&server, 8, &pane);
    assert_eq!(metrics.offset_from_bottom, 0);
    assert_eq!(metrics.max_offset_from_bottom, 126);
    assert!(committed(&server, 8)
        .frame
        .cursor
        .is_some_and(|cursor| cursor.visible));

    for lines in (1..=3).chain(100..=126) {
        assert_eq!(scroll_to(&mut server, 8, &pane, lines).await, lines);
        flush(&mut server, &viewers);
        // The last 47 of the PTY's 75 rows, blank ones included.
        let top = pressed_row(&server, 8, &pane, 0);
        assert_eq!(u64::from(top), 126 - lines + 28);
        let text = read_rows(&mut server, 8, &pane, (top, top)).await;
        assert_eq!(text.trim_end(), shown_row(&server, 8, 0).trim_end());
    }
    shutdown_test_runtimes(&mut server);
}

#[tokio::test]
async fn shorter_viewer_follows_a_taller_one() {
    let mut server = test_headless_server();
    let pane = single_pane(&mut server);
    use_primary_screen(&mut server, &pane);
    let raw = attach_raw(&mut server, 7, 147, 75, &pane);
    let desktop = connect(&mut server, 9, 147, 75);
    let phone = connect(&mut server, 8, 52, 47);
    let viewers = [&raw, &desktop, &phone];
    flush(&mut server, &viewers);

    assert_eq!(scroll_to(&mut server, 9, &pane, 126).await, 126);
    flush(&mut server, &viewers);
    assert_eq!(window_top(&server, 9, &pane), 0);
    assert_eq!(window_top(&server, 8, &pane), 28);

    wheel(&mut server, 8, &pane, true);
    flush(&mut server, &viewers);
    assert_eq!(window_top(&server, 9, &pane), 0);
    assert_eq!(window_top(&server, 8, &pane), 28);

    scroll_to(&mut server, 9, &pane, 0).await;
    flush(&mut server, &viewers);
    assert_eq!(window_top(&server, 8, &pane), 154);
    shutdown_test_runtimes(&mut server);
}

#[tokio::test]
async fn a_shorter_view_of_an_alternate_screen_has_nothing_to_scroll() {
    let mut server = test_headless_server();
    let pane = single_pane(&mut server);
    let raw = attach_raw(&mut server, 7, 80, 75, &pane);
    let phone = connect(&mut server, 8, 52, 47);
    let viewers = [&raw, &phone];
    write(&server, &pane, CONTENT);
    flush(&mut server, &viewers);
    let metrics = client_metrics(&server, 8, &pane);
    assert_eq!(metrics.offset_from_bottom, 0);
    assert_eq!(metrics.max_offset_from_bottom, 28);
    assert_eq!(surface_pane(&server, 8, &pane).scrollbar_rect, None);

    assert_eq!(scroll_to(&mut server, 8, &pane, 100).await, 0);
    flush(&mut server, &viewers);
    assert_eq!(row_text(&committed(&server, 8).frame, 46), "bottom prompt");
    shutdown_test_runtimes(&mut server);
}

#[tokio::test]
async fn link_requests_check_the_scroll_offset_the_viewer_was_shown() {
    let mut server = test_headless_server();
    let pane = single_pane(&mut server);
    // The oldest row the phone can reach.
    let history = String::from_utf8(numbered_history())
        .expect("history")
        .replace("line 028", "https://plain.example/x");
    server.app.terminal_runtimes.insert(
        pane.terminal_id.clone(),
        TerminalRuntime::test_with_scrollback_bytes(80, 24, 1_000_000, history.as_bytes()),
    );
    let raw = attach_raw(&mut server, 7, 147, 75, &pane);
    let phone = connect(&mut server, 8, 52, 47);
    flush(&mut server, &[&raw, &phone]);
    scroll_to(&mut server, 8, &pane, u64::MAX).await;
    flush(&mut server, &[&raw, &phone]);

    let shown = client_metrics(&server, 8, &pane).offset_from_bottom as u64;
    let resolve = |offset| {
        Method::PaneLinkResolve(api::schema::PaneLinkActivateParams {
            pane_id: pane.public_id.clone(),
            viewport_row: 0,
            col: 0,
            content_revision: None,
            offset_from_bottom: Some(offset),
        })
    };
    let ResponseResult::PaneLinkResolved { regions } =
        request(&mut server, 8, resolve(shown)).await
    else {
        panic!("link regions");
    };
    assert_eq!(
        regions.iter().map(|region| region.row).collect::<Vec<_>>(),
        [0]
    );
    let stale = request_raw(&mut server, 8, resolve(shown - 1)).await;
    let stale = serde_json::from_slice::<api::schema::ErrorResponse>(&stale).expect("rejection");
    assert_eq!(stale.error.code, "stale_content");
    shutdown_test_runtimes(&mut server);
}

#[tokio::test]
async fn retained_patches_carry_the_same_scroll_numbers_as_a_full_redraw() {
    let mut server = test_headless_server();
    let pane = single_pane(&mut server);
    use_primary_screen(&mut server, &pane);
    let raw = attach_raw(&mut server, 7, 147, 75, &pane);
    let phone = connect(&mut server, 8, 52, 47);
    flush(&mut server, &[&raw, &phone]);
    server.clients.get_mut(&7).expect("raw").writer = None;

    write(&server, &pane, b"\x1b[74;1Hstream\x1b[75;3H");
    assert!(server.render_retained_pane_surface_and_stream(&HashSet::from([pane.id])));
    let retained = committed(&server, 8);
    server
        .clients
        .get_mut(&8)
        .expect("phone")
        .request_recompute();
    flush(&mut server, &[&phone]);
    let full = committed(&server, 8);
    assert_eq!(retained.panes, full.panes);
    assert_eq!(retained.frame.cells, full.frame.cells);
    assert_eq!(
        client_metrics(&server, 8, &pane).max_offset_from_bottom,
        154
    );
    shutdown_test_runtimes(&mut server);
}

#[tokio::test]
async fn a_scrolled_view_returns_to_live_when_its_history_goes_away() {
    for (name, leaves_history) in [
        ("alternate screen", b"\x1b[?1049h\x1b[H".as_slice()),
        ("cleared history", b"\x1b[3J\x1b[2J\x1b[H".as_slice()),
    ] {
        let mut server = test_headless_server();
        let pane = single_pane(&mut server);
        use_primary_screen(&mut server, &pane);
        let raw = attach_raw(&mut server, 7, 147, 75, &pane);
        let phone = connect(&mut server, 8, 52, 47);
        flush(&mut server, &[&raw, &phone]);
        scroll_to(&mut server, 8, &pane, 60).await;
        flush(&mut server, &[&raw, &phone]);

        write(&server, &pane, leaves_history);
        write(&server, &pane, b"first row");
        flush(&mut server, &[&raw, &phone]);
        assert_eq!(shown_row(&server, 8, 0), "first ro", "{name}");
        let metrics = client_metrics(&server, 8, &pane);
        assert_eq!(metrics.offset_from_bottom, 0, "{name}");
        shutdown_test_runtimes(&mut server);
    }
}

#[tokio::test]
async fn retained_patches_ask_for_a_row_offset_only_when_the_pane_is_taller() {
    for (viewer_rows, expected_reads) in [(75, 0), (47, 1)] {
        let mut server = test_headless_server();
        let pane = single_pane(&mut server);
        let cmux = attach(&mut server, 7, 80, 75, &pane);
        let other = connect(&mut server, 8, 80, viewer_rows);
        write(&server, &pane, b"\x1b[75;1Hfooter\x1b[73;1H");
        flush(&mut server, &[&cmux, &other]);

        write(&server, &pane, b"stream");
        let reads_before = runtime(&server, &pane).test_row_offset_reads();
        assert!(server.render_retained_pane_surface_and_stream(&HashSet::from([pane.id])));
        assert_eq!(
            runtime(&server, &pane).test_row_offset_reads() - reads_before,
            expected_reads,
            "{viewer_rows}"
        );
        shutdown_test_runtimes(&mut server);
    }
}

#[tokio::test]
async fn zooming_a_sibling_gives_the_hidden_attached_pane_its_size_back() {
    let mut server = test_headless_server();
    let mut workspace = crate::workspace::Workspace::test_new("zoom");
    let first = workspace.tabs[0].root_pane;
    let sibling = workspace.test_split(ratatui::layout::Direction::Horizontal);
    let panes = install(&mut server, workspace, &[(0, first), (0, sibling)]);
    let [first, sibling] = panes.as_slice() else {
        panic!("two panes");
    };
    let _cmux = attach(&mut server, 7, 147, 75, first);
    let _phone = connect(&mut server, 8, 52, 47);
    let zoom = |mode| {
        Method::PaneZoom(api::schema::PaneZoomParams {
            pane_id: Some(sibling.public_id.clone()),
            mode,
        })
    };
    let focus_pane = |pane: &Pane| {
        Method::PaneFocus(api::schema::PaneTarget {
            pane_id: pane.public_id.clone(),
        })
    };
    let assert_restored = |server: &HeadlessServer, change: &str| {
        assert_eq!(size(server, first), (75, 147), "{change}");
        assert!(locked(server, first), "{change}");
    };
    let assert_claimed = |server: &HeadlessServer, change: &str| {
        assert!(size(server, first).1 <= 52, "{change}");
        assert!(!locked(server, first), "{change}");
    };

    focus_tab(&mut server, 8, first).await;
    assert_claimed(&server, "tab focus");
    request(&mut server, 8, zoom(api::schema::PaneZoomMode::On)).await;
    assert_restored(&server, "zoom");
    type_key(&mut server, 8, sibling);
    assert_restored(&server, "typing in the zoomed pane");

    // Focus moves the zoom with it.
    request(&mut server, 8, focus_pane(first)).await;
    assert_claimed(&server, "zoomed onto the attached pane");
    request(&mut server, 8, focus_pane(sibling)).await;
    assert_restored(&server, "zoomed off the attached pane");

    request(&mut server, 8, zoom(api::schema::PaneZoomMode::Off)).await;
    assert_claimed(&server, "unzoom");
    api_request(&mut server, zoom(api::schema::PaneZoomMode::On));
    assert_restored(&server, "herdr pane zoom");
    shutdown_test_runtimes(&mut server);
}

#[tokio::test]
async fn shell_output_scrolls_a_shorter_view_through_patches() {
    let mut server = test_headless_server();
    let pane = single_pane(&mut server);
    use_primary_screen(&mut server, &pane);
    let raw = attach_raw(&mut server, 7, 80, 75, &pane);
    let phone = connect(&mut server, 8, 52, 47);
    flush(&mut server, &[&raw, &phone]);
    server.clients.get_mut(&7).expect("raw").writer = None;
    for line in 0..3 {
        write(&server, &pane, format!("output {line}\r\n$ ").as_bytes());
        assert!(
            server.render_retained_pane_surface_and_stream(&HashSet::from([pane.id])),
            "{line}"
        );
        drain(&[&phone]);
        assert_eq!(row_offset(&server, 8, &pane), 28);
    }
    assert_eq!(shown_row(&server, 8, 45), "$ output");
    shutdown_test_runtimes(&mut server);
}

#[tokio::test]
async fn links_wrapping_over_a_window_edge_follow_their_hidden_rows() {
    let filled = |start: &str, cols: usize| format!("{start}{}", "a".repeat(cols - start.len()));
    let url = "https://example.com/";
    let other_url = "https://changed.com/";
    // (name, PTY row the text starts on, text, cursor row, edit, linked after)
    let cases = [
        (
            "target above",
            28,
            filled(url, 90),
            73,
            format!("\x1b[28;1H{other_url}"),
            true,
        ),
        (
            "cleared above",
            28,
            filled(url, 90),
            73,
            "\x1b[28;1H\x1b[2K".into(),
            false,
        ),
        (
            "two rows above",
            27,
            filled(url, 170),
            73,
            format!("\x1b[27;1H{other_url}"),
            true,
        ),
        (
            "cleared two rows above",
            27,
            filled(url, 170),
            73,
            "\x1b[27;1H\x1b[2K".into(),
            false,
        ),
        (
            "appears above",
            28,
            filled("", 90),
            73,
            format!("\x1b[28;1H{url}"),
            true,
        ),
        (
            "target below",
            52,
            filled(url, 90),
            6,
            "\x1b[53;1Hbbb".into(),
            true,
        ),
        (
            "cleared below",
            52,
            filled(url, 90),
            6,
            "\x1b[53;1H\x1b[2K".into(),
            true,
        ),
    ];
    for (name, start_row, text, cursor_row, edit, linked_after) in cases {
        let mut server = test_headless_server();
        let pane = single_pane(&mut server);
        let raw = attach_raw(&mut server, 7, 80, 75, &pane);
        let phone = connect(&mut server, 8, 52, 47);
        let park = format!("\x1b[{cursor_row};1H");
        write(
            &server,
            &pane,
            format!("\x1b[{start_row};1H{text}\x1b[75;1Hfooter{park}").as_bytes(),
        );
        flush(&mut server, &[&raw, &phone]);
        server.clients.get_mut(&7).expect("raw").writer = None;
        let edge_row = if cursor_row == 73 { 0 } else { 46 };
        let edge_link = |server: &HeadlessServer| {
            link_at(&committed(server, 8).frame, 0, edge_row).map(str::to_owned)
        };
        let before = edge_link(&server);

        write(&server, &pane, format!("{edit}{park}").as_bytes());
        if !server.render_retained_pane_surface_and_stream(&HashSet::from([pane.id])) {
            server.render_and_stream();
        }
        drain(&[&phone]);
        let shown = edge_link(&server);
        server
            .clients
            .get_mut(&8)
            .expect("phone")
            .request_recompute();
        flush(&mut server, &[&phone]);
        assert_eq!(shown, edge_link(&server), "{name}");
        assert_ne!(shown, before, "{name}");
        assert_eq!(shown.is_some(), linked_after, "{name}");
        shutdown_test_runtimes(&mut server);
    }
}

/// (image id, screen row, rows shown), sorted.
fn shown_images(server: &HeadlessServer, client_id: u64) -> Vec<(u32, u16, u32)> {
    let mut images = committed(server, client_id)
        .graphics
        .placements
        .iter()
        .map(|placement| {
            let protocol::SurfaceGraphicsSource::Terminal { image_id, .. } =
                &placement.asset.source
            else {
                panic!("terminal image");
            };
            (*image_id, placement.y, placement.rows)
        })
        .collect::<Vec<_>>();
    images.sort_unstable();
    images
}

#[tokio::test]
async fn images_sit_on_the_rows_a_shorter_view_shows() {
    let mut server = test_headless_server();
    let pane = single_pane(&mut server);
    let cmux = attach(&mut server, 7, 52, 47, &pane);
    let desktop = connect(&mut server, 8, 80, 75);
    focus(&mut server, 8, true);
    let phone = connect(&mut server, 9, 52, 47);
    let viewers = [&cmux, &desktop, &phone];
    for (client_id, cols, rows) in [(7, 52, 47), (8, 80, 75), (9, 52, 47)] {
        resize_with_cell_size(&mut server, client_id, cols, rows, 10, 20);
    }
    assert_eq!(size(&server, &pane), (75, 80));

    // Four rows tall, one pixel per row.
    let image = |id: u32, row: u16| {
        format!(
            "\x1b[{row};1H\x1b_Ga=T,C=1,f=32,t=d,i={id},s=1,v=4,c=1,r=4,q=2;/wAA//8AAP//AAD//wAA/w==\x1b\\"
        )
    };
    let footer = "\x1b[75;1Hfooter\x1b[73;1H";
    // Hidden, cut by the window's top edge, and below the viewer's height.
    let screen = [image(1, 11), image(2, 27), image(3, 61), footer.into()].concat();
    write(&server, &pane, screen.as_bytes());
    flush(&mut server, &viewers);
    assert_eq!(
        shown_images(&server, 8),
        [(1, 10, 4), (2, 26, 4), (3, 60, 4)]
    );
    for shorter in [7, 9] {
        assert_eq!(row_offset(&server, shorter, &pane), 28, "{shorter}");
        assert_eq!(
            shown_images(&server, shorter),
            [(2, 0, 2), (3, 32, 4)],
            "{shorter}"
        );
    }

    write(
        &server,
        &pane,
        [image(4, 66), footer.into()].concat().as_bytes(),
    );
    assert!(server.render_retained_pane_surface_and_stream(&HashSet::from([pane.id])));
    for shorter in [7, 9] {
        assert_eq!(
            shown_images(&server, shorter),
            [(2, 0, 2), (3, 32, 4), (4, 37, 4)],
            "{shorter}"
        );
    }
    shutdown_test_runtimes(&mut server);
}

#[tokio::test]
async fn detaching_from_a_popup_restores_it_while_its_tab_is_off_screen() {
    let mut server = test_headless_server();
    let (pane, other) = two_tabs(&mut server);
    let _shell = connect(&mut server, 8, 80, 24);
    focus_tab(&mut server, 8, &pane).await;
    let popup_runtime = TerminalRuntime::test_with_screen_bytes(40, 12, b"popup");
    let (_, popup_id) = server.app.install_test_popup_runtime(popup_runtime);
    server.popup_owner_tab_id = Some(pane.tab_id.clone());
    server.apply_shell_tab_geometry(8, false);
    let popup_size = |server: &HeadlessServer| {
        let popup = server.app.terminal_runtimes.get(&popup_id);
        popup.expect("popup").current_size()
    };
    let shell_size = popup_size(&server);

    let (writer, _control, _render) = test_client_writer();
    server.handle_server_event(ServerEvent::ClientConnected {
        client_id: 7,
        cols: 147,
        rows: 75,
        cell_width_px: 0,
        cell_height_px: 0,
        pixel_mouse: false,
        writer,
    });
    server.handle_server_event(ServerEvent::ClientAttachTerminal {
        client_id: 7,
        terminal_id: popup_id.to_string(),
        takeover: false,
    });
    assert_eq!(popup_size(&server), (75, 147));
    assert!(server.focus_shell_client_on_tab(8, &other.tab_id));
    disconnect(&mut server, 7);
    assert_eq!(popup_size(&server), shell_size);
    shutdown_test_runtimes(&mut server);
}

#[tokio::test]
async fn a_release_under_a_popup_lands_on_the_row_that_was_pressed() {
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

    let left = protocol::ClientMouseButton::Left;
    for (kind, report) in [
        (protocol::ClientMouseKind::Down(left), "\x1b[<0;3;39M"),
        (protocol::ClientMouseKind::Up(left), "\x1b[<0;3;39m"),
    ] {
        let event = protocol::ClientPaneInputEvent::Mouse {
            kind,
            position: protocol::ClientMousePosition::Cell { column: 2, row: 10 },
            geometry: None,
            modifiers: 0,
            lines: 0,
        };
        pane_input(&mut server, 8, &pane, event);
        assert_eq!(input.try_recv().expect("mouse report"), report.as_bytes());
        let popup_runtime = TerminalRuntime::test_with_screen_bytes(40, 12, b"popup");
        server.app.install_test_popup_runtime(popup_runtime);
        server.popup_owner_tab_id = Some(pane.tab_id.clone());
    }
    shutdown_test_runtimes(&mut server);
}

#[tokio::test]
async fn activating_a_surface_claims_the_size_unless_another_client_on_the_tab_has_focus() {
    let mut server = test_headless_server();
    let pane = single_pane(&mut server);
    let _cmux = attach(&mut server, 7, 147, 75, &pane);
    let _phone = connect(&mut server, 8, 52, 47);
    for (cmux_focused, expected) in [(true, (75, 147)), (false, (47, 52))] {
        server.set_client_shell_surface_active(8, false);
        focus(&mut server, 7, cmux_focused);
        assert_eq!(size(&server, &pane), (75, 147), "{cmux_focused}");
        server.set_client_shell_surface_active(8, true);
        assert_eq!(size(&server, &pane), expected, "{cmux_focused}");
        assert_eq!(locked(&server, &pane), cmux_focused);
    }
    shutdown_test_runtimes(&mut server);
}

#[tokio::test]
async fn a_page_key_moves_a_shorter_view_by_its_own_height() {
    for viewer_rows in [47, 32] {
        let mut server = test_headless_server();
        let pane = single_pane(&mut server);
        use_primary_screen(&mut server, &pane);
        let raw = attach_raw(&mut server, 7, 147, 75, &pane);
        let phone = connect(&mut server, 8, 52, viewer_rows);
        let viewers = [&raw, &phone];
        flush(&mut server, &viewers);
        let page = u32::from(viewer_rows);
        let live = window_top(&server, 8, &pane);
        assert_eq!(live, 201 - page);

        use protocol::ClientKeyCode::{PageDown, PageUp};
        for (code, expected_top) in [
            (PageUp, live - page),
            (PageUp, live - 2 * page),
            (PageDown, live - page),
            (PageDown, live),
        ] {
            let key = client_page_key(
                code,
                crossterm::event::KeyModifiers::empty(),
                protocol::ClientKeyKind::Press,
            );
            pane_input(&mut server, 8, &pane, key);
            flush(&mut server, &viewers);
            assert_eq!(window_top(&server, 8, &pane), expected_top);
        }

        resize_with_cell_size(&mut server, 8, 52, viewer_rows, 10, 20);
        let state = &server.clients[&8].render_state;
        assert!(state.last_pane_surface().is_none());
        let page_up = client_page_key(
            PageUp,
            crossterm::event::KeyModifiers::empty(),
            protocol::ClientKeyKind::Press,
        );
        pane_input(&mut server, 8, &pane, page_up);
        flush(&mut server, &viewers);
        assert_eq!(window_top(&server, 8, &pane), live - page);
        shutdown_test_runtimes(&mut server);
    }
}

/// The real client shell, wired to the server under test as client 8.
struct ShellHost {
    state: crate::client::ClientShellState,
    viewer: Viewer,
    frame: Option<FrameData>,
    surface_cols: usize,
    copied: Option<String>,
}

impl ShellHost {
    const SIZE: (u16, u16) = (120, 50);

    fn connect(server: &mut HeadlessServer) -> Self {
        let config =
            crate::client::ClientShellConfig::from_config(&crate::config::Config::default());
        let mut state = crate::client::ClientShellState::new(config);
        let surface = state.surface_size(Self::SIZE.0, Self::SIZE.1);
        let viewer = connect(server, 8, surface.cols, surface.rows);
        state.set_snapshot(client_shell_snapshot(&viewer._control));
        state.set_endpoint_methods(Some(vec![
            "pane.scroll".into(),
            "pane.selection.read".into(),
        ]));
        let mut host = Self {
            state,
            viewer,
            frame: None,
            surface_cols: usize::from(surface.cols),
            copied: None,
        };
        host.redraw(server);
        host
    }

    fn redraw(&mut self, server: &mut HeadlessServer) {
        flush(server, &[&self.viewer]);
        self.state.set_pane_surface(committed(server, 8));
        let composed = self.state.compose(Self::SIZE.0, Self::SIZE.1);
        self.frame = composed.map(|composed| composed.frame);
    }

    async fn input(&mut self, server: &mut HeadlessServer, event: crate::raw_input::RawInputEvent) {
        let mut actions = self.state.handle_raw_events(vec![event]).actions;
        while !actions.is_empty() {
            let mut next = Vec::new();
            for action in actions {
                let crate::client::ClientShellAction::Endpoint {
                    boot_id,
                    request: sent,
                    ..
                } = action
                else {
                    continue;
                };
                let result = request(server, 8, sent.method).await;
                if let ResponseResult::PaneSelection { text, .. } = &result {
                    self.copied = Some(text.trim_end().to_owned());
                }
                let followed = self
                    .state
                    .handle_endpoint_result(&boot_id, &sent.id, Ok(result));
                next.extend(followed.1);
            }
            actions = next;
        }
        self.redraw(server);
    }

    async fn key(&mut self, server: &mut HeadlessServer, code: crossterm::event::KeyCode) {
        let modifiers = crossterm::event::KeyModifiers::empty();
        let key = crate::input::TerminalKey::new(code, modifiers);
        self.input(server, crate::raw_input::RawInputEvent::Key(key))
            .await;
    }

    async fn enter_copy_mode(&mut self, server: &mut HeadlessServer) {
        let prefix = crate::input::TerminalKey::new(
            crossterm::event::KeyCode::Char('b'),
            crossterm::event::KeyModifiers::CONTROL,
        );
        self.input(server, crate::raw_input::RawInputEvent::Key(prefix))
            .await;
        self.key(server, crossterm::event::KeyCode::Char('[')).await;
    }

    /// The numbered line under the copy-mode cursor, the only bold cell in the
    /// pane. The mode bar covers the last row, so a cursor there isn't seen.
    fn cursor_line(&self) -> Option<u32> {
        let frame = self.frame.as_ref().expect("composed frame");
        let bold = ratatui::style::Modifier::BOLD.bits();
        let row = (0..frame.height - 1).find(|&y| {
            let end = usize::from(y + 1) * usize::from(frame.width);
            let pane_cells = &frame.cells[end - self.surface_cols..end];
            pane_cells.iter().any(|cell| cell.modifier & bold != 0)
        })?;
        let text = row_text(frame, row);
        let (_, number) = text.split_once("line ")?;
        number[..3].parse().ok()
    }
}

#[tokio::test]
async fn copy_mode_and_the_scrollbar_stay_in_step_with_a_shorter_view() {
    let mut server = test_headless_server();
    let pane = single_pane(&mut server);
    use_primary_screen(&mut server, &pane);
    let raw = attach_raw(&mut server, 7, 147, 75, &pane);
    flush(&mut server, &[&raw]);
    server.clients.get_mut(&7).expect("raw").writer = None;
    let mut host = ShellHost::connect(&mut server);
    assert!(row_offset(&server, 8, &pane) > 0);
    let live = window_top(&server, 8, &pane);
    let viewer_rows = u32::from(surface_pane(&server, 8, &pane).inner_rect.height);

    use crossterm::event::KeyCode;
    let oldest = 75 - viewer_rows;
    host.enter_copy_mode(&mut server).await;
    for line in (oldest..200).rev() {
        host.key(&mut server, KeyCode::Char('k')).await;
        assert_eq!(host.cursor_line(), Some(line));
    }
    assert_eq!(window_top(&server, 8, &pane), oldest);
    for line in oldest + 1..200 {
        host.key(&mut server, KeyCode::Char('j')).await;
        let last_row = window_top(&server, 8, &pane) + viewer_rows - 1;
        assert_eq!(host.cursor_line().unwrap_or(last_row), line);
    }
    for (key, top) in [('g', oldest), ('G', live), ('g', oldest), ('q', live)] {
        host.key(&mut server, KeyCode::Char(key)).await;
        assert_eq!(window_top(&server, 8, &pane), top, "{key}");
    }

    let shown = surface_pane(&server, 8, &pane);
    let surface = committed(&server, 8).frame;
    let track = shown.scrollbar_rect.expect("scrollbar");
    // The surface sits at the bottom right of the host.
    let (left, top) = (
        ShellHost::SIZE.0 - surface.width,
        ShellHost::SIZE.1 - surface.height,
    );
    let mouse = |kind, row| {
        crate::raw_input::RawInputEvent::Mouse(crossterm::event::MouseEvent {
            kind,
            column: left + track.x,
            row: top + track.y + row,
            modifiers: crossterm::event::KeyModifiers::empty(),
        })
    };
    use crossterm::event::{MouseButton::Left, MouseEventKind};
    let last = track.height - 1;
    host.input(&mut server, mouse(MouseEventKind::Down(Left), last))
        .await;
    let mut previous = live;
    for row in (0..last).rev() {
        host.input(&mut server, mouse(MouseEventKind::Drag(Left), row))
            .await;
        let window = window_top(&server, 8, &pane);
        assert!(window <= previous, "{row}: {window} after {previous}");
        let offset = client_metrics(&server, 8, &pane).offset_from_bottom;
        assert_eq!(live - window, offset as u32, "{row}");
        previous = window;
    }
    assert_eq!(previous, oldest);
    host.input(&mut server, mouse(MouseEventKind::Drag(Left), last))
        .await;
    assert_eq!(window_top(&server, 8, &pane), live);
    shutdown_test_runtimes(&mut server);
}

#[tokio::test]
async fn a_wheel_on_a_fresh_shell_does_not_hide_a_later_full_screen_program() {
    // A raw attach keeps the size; a semantic one gives it up and takes it back.
    for raw in [true, false] {
        let mut server = test_headless_server();
        let pane = single_pane(&mut server);
        server.app.terminal_runtimes.insert(
            pane.terminal_id.clone(),
            TerminalRuntime::test_with_screen_bytes(80, 24, b"$ "),
        );
        let cmux = if raw {
            attach_raw(&mut server, 7, 147, 75, &pane)
        } else {
            attach(&mut server, 7, 147, 75, &pane)
        };
        let phone = connect(&mut server, 8, 52, 47);
        flush(&mut server, &[&cmux, &phone]);
        for _ in 0..3 {
            wheel(&mut server, 8, &pane, true);
        }
        assert_eq!(size(&server, &pane).0, if raw { 75 } else { 47 });
        if !raw {
            focus(&mut server, 7, true);
        }

        let program = b"\x1b[?1049h\x1b[2J\x1b[75;1Hbottom prompt\x1b[73;1H";
        write(&server, &pane, program);
        flush(&mut server, &[&cmux, &phone]);
        assert_eq!(size(&server, &pane).0, 75);
        assert_eq!(row_offset(&server, 8, &pane), 28, "raw: {raw}");
        let last_row = row_text(&committed(&server, 8).frame, 46);
        assert_eq!(last_row, "bottom prompt", "raw: {raw}");
        shutdown_test_runtimes(&mut server);
    }
}

#[tokio::test]
async fn the_first_line_of_history_moves_a_shorter_view_by_one_line() {
    let mut server = test_headless_server();
    let pane = single_pane(&mut server);
    server.app.terminal_runtimes.insert(
        pane.terminal_id.clone(),
        TerminalRuntime::test_with_scrollback_bytes(80, 24, 1_000_000, b""),
    );
    let raw = attach_raw(&mut server, 7, 80, 75, &pane);
    let phone = connect(&mut server, 8, 52, 47);
    let screen = (0..75)
        .map(|line| format!("line {line:03}"))
        .collect::<Vec<_>>()
        .join("\r\n");
    write(&server, &pane, screen.as_bytes());
    flush(&mut server, &[&raw, &phone]);
    assert_eq!(window_top(&server, 8, &pane), 28);
    assert_eq!(surface_pane(&server, 8, &pane).scrollbar_rect, None);
    server.clients.get_mut(&7).expect("raw").writer = None;
    write(&server, &pane, b"\rline 074");
    assert!(server.render_retained_pane_surface_and_stream(&HashSet::from([pane.id])));
    assert_eq!(surface_pane(&server, 8, &pane).scrollbar_rect, None);

    for _ in 0..9 {
        wheel(&mut server, 8, &pane, true);
    }
    flush(&mut server, &[&raw, &phone]);
    assert_eq!(window_top(&server, 8, &pane), 28);

    write(&server, &pane, b"\r\nline 075");
    flush(&mut server, &[&raw, &phone]);
    assert_eq!(window_top(&server, 8, &pane), 29);
    shutdown_test_runtimes(&mut server);
}

#[tokio::test]
async fn a_scroll_reply_describes_the_pane_after_the_claim() {
    for alternate_screen in [true, false] {
        let mut server = test_headless_server();
        let pane = single_pane(&mut server);
        if !alternate_screen {
            use_primary_screen(&mut server, &pane);
        }
        let cmux = attach(&mut server, 7, 147, 75, &pane);
        let phone = connect(&mut server, 8, 52, 47);
        if alternate_screen {
            write(&server, &pane, CONTENT);
        }
        flush(&mut server, &[&cmux, &phone]);
        assert_eq!(row_offset(&server, 8, &pane), 28);

        let reply = scroll_reply(&mut server, 8, &pane, 10).await;
        assert_eq!(size(&server, &pane).0, 47, "scrolling claims the tab");
        flush(&mut server, &[&cmux, &phone]);
        let shown = client_metrics(&server, 8, &pane);
        assert_eq!(
            (
                reply.offset_from_bottom as usize,
                reply.max_offset_from_bottom as usize,
                reply.viewport_rows as usize,
            ),
            (
                shown.offset_from_bottom,
                shown.max_offset_from_bottom,
                shown.viewport_rows,
            ),
            "alternate screen: {alternate_screen}"
        );
        shutdown_test_runtimes(&mut server);
    }
}

#[tokio::test]
async fn a_link_request_for_a_pane_the_client_was_not_shown_is_stale() {
    let mut server = test_headless_server();
    let pane = single_pane(&mut server);
    let raw = attach_raw(&mut server, 7, 147, 75, &pane);
    let phone = connect(&mut server, 8, 52, 47);
    write(&server, &pane, CONTENT);
    // The PTY row the phone's row 43 would name if it weren't shifted.
    write(
        &server,
        &pane,
        b"\x1b[44;1Hhttps://wrong.example/x\x1b[73;4H",
    );
    flush(&mut server, &[&raw, &phone]);
    let params = api::schema::PaneLinkActivateParams {
        pane_id: pane.public_id.clone(),
        viewport_row: 43,
        col: 0,
        content_revision: None,
        offset_from_bottom: Some(0),
    };
    let ResponseResult::PaneLinkActivated { url, .. } =
        request(&mut server, 8, Method::PaneLinkActivate(params.clone())).await
    else {
        panic!("link activation");
    };
    assert_eq!(url.as_deref(), Some("https://plain.example/x"));

    for method in [Method::PaneLinkActivate, Method::PaneLinkResolve] {
        resize_with_cell_size(&mut server, 8, 52, 47, 10, 20);
        let shown = server.clients[&8].render_state.last_pane_surface();
        assert!(shown.is_none());
        let stale = request_raw(&mut server, 8, method(params.clone())).await;
        let stale = serde_json::from_slice::<api::schema::ErrorResponse>(&stale)
            .unwrap_or_else(|_| panic!("{}", String::from_utf8_lossy(&stale)));
        assert_eq!(stale.error.code, "stale_content");
        flush(&mut server, &[&raw, &phone]);
    }
    shutdown_test_runtimes(&mut server);

    // The phone grows to the pane's height between the frame it clicked on and
    // the click, so nothing is hidden any more when the click arrives.
    for other_surface in [false, true] {
        let mut server = test_headless_server();
        let pane = single_pane(&mut server);
        let raw = attach_raw(&mut server, 7, 80, 47, &pane);
        let phone = connect(&mut server, 8, 52, 32);
        let screen =
            b"\x1b[31;1Hhttps://wrong.example/x\x1b[46;1Hhttps://real.example/x\x1b[47;1H$ ";
        write(&server, &pane, screen);
        flush(&mut server, &[&raw, &phone]);
        assert_eq!(row_offset(&server, 8, &pane), 15);
        let frame = committed(&server, 8);
        assert_eq!(link_at(&frame.frame, 0, 30), Some("https://real.example/x"));

        resize(&mut server, 8, 52, 47);
        if other_surface {
            let mut other_pane = frame;
            other_pane.panes[0].pane_id = "another pane".into();
            let state = &mut server.clients.get_mut(&8).expect("phone").render_state;
            let prepared = state.prepare_pane_surface(other_pane).expect("surface");
            state.commit_sent_frame(prepared);
        }
        let click = api::schema::PaneLinkActivateParams {
            pane_id: pane.public_id.clone(),
            viewport_row: 30,
            ..params.clone()
        };
        let stale = request_raw(&mut server, 8, Method::PaneLinkActivate(click)).await;
        let stale = serde_json::from_slice::<api::schema::ErrorResponse>(&stale)
            .unwrap_or_else(|_| panic!("{}", String::from_utf8_lossy(&stale)));
        assert_eq!(stale.error.code, "stale_content", "{other_surface}");
        shutdown_test_runtimes(&mut server);
    }
}

#[tokio::test]
async fn copy_mode_stays_on_its_line_over_history_with_blank_lines() {
    let mut server = test_headless_server();
    let pane = single_pane(&mut server);
    let history = (0..200)
        .map(|line| match line % 3 {
            0 => "\r\n".to_owned(),
            _ => format!("line {line:03}\r\n"),
        })
        .collect::<String>();
    server.app.terminal_runtimes.insert(
        pane.terminal_id.clone(),
        TerminalRuntime::test_with_scrollback_bytes(80, 24, 1_000_000, history.as_bytes()),
    );
    let raw = attach_raw(&mut server, 7, 147, 75, &pane);
    flush(&mut server, &[&raw]);
    server.clients.get_mut(&7).expect("raw").writer = None;
    let mut host = ShellHost::connect(&mut server);
    host.enter_copy_mode(&mut server).await;
    for line in (100..200).rev() {
        host.key(&mut server, crossterm::event::KeyCode::Char('k'))
            .await;
        let expected = (line % 3 != 0).then_some(line);
        assert_eq!(host.cursor_line(), expected, "{line}");
    }
    shutdown_test_runtimes(&mut server);
}

#[tokio::test]
async fn the_first_scroll_of_a_passive_phone_reaches_the_oldest_row() {
    use crossterm::event::{KeyCode, KeyModifiers, MouseButton::Left, MouseEventKind};
    for first in ["copy", "move", "scrollbar"] {
        let mut server = test_headless_server();
        let pane = single_pane(&mut server);
        use_primary_screen(&mut server, &pane);
        let cmux = attach(&mut server, 7, 147, 75, &pane);
        flush(&mut server, &[&cmux]);
        server.clients.get_mut(&7).expect("cmux").writer = None;
        let mut host = ShellHost::connect(&mut server);
        assert_eq!(size(&server, &pane), (75, 147));
        assert!(row_offset(&server, 8, &pane) > 0);

        if first == "scrollbar" {
            let shown = surface_pane(&server, 8, &pane);
            let surface = committed(&server, 8).frame;
            let track = shown.scrollbar_rect.expect("scrollbar");
            let column = ShellHost::SIZE.0 - surface.width + track.x;
            let top = ShellHost::SIZE.1 - surface.height + track.y;
            for (kind, row) in [
                (MouseEventKind::Down(Left), top + track.height - 1),
                (MouseEventKind::Drag(Left), top),
            ] {
                let mouse = crossterm::event::MouseEvent {
                    kind,
                    column,
                    row,
                    modifiers: KeyModifiers::empty(),
                };
                host.input(&mut server, crate::raw_input::RawInputEvent::Mouse(mouse))
                    .await;
            }
            assert_eq!(window_top(&server, 8, &pane), 0);
            shutdown_test_runtimes(&mut server);
            continue;
        }

        host.enter_copy_mode(&mut server).await;
        host.key(&mut server, KeyCode::Char('g')).await;
        if first == "copy" {
            let drawn = host.cursor_line().map(|line| format!("line {line:03}"));
            host.key(&mut server, KeyCode::Char('V')).await;
            host.key(&mut server, KeyCode::Char('y')).await;
            assert_eq!(host.copied, drawn, "the copied line is the drawn one");
            assert_eq!(host.copied.as_deref(), Some("line 000"));
        } else {
            host.key(&mut server, KeyCode::Char('j')).await;
            assert_eq!(host.cursor_line(), Some(1));
            assert_eq!(window_top(&server, 8, &pane), 0);
        }
        shutdown_test_runtimes(&mut server);
    }
}

#[tokio::test]
async fn a_scroll_refused_during_shutdown_does_not_claim_the_size() {
    let mut server = test_headless_server();
    let pane = single_pane(&mut server);
    use_primary_screen(&mut server, &pane);
    let cmux = attach(&mut server, 7, 147, 75, &pane);
    let phone = connect(&mut server, 8, 52, 47);
    flush(&mut server, &[&cmux, &phone]);
    server.shutting_down = true;
    let scroll = Method::PaneScroll(api::schema::PaneScrollParams {
        pane_id: pane.public_id.clone(),
        offset_from_bottom: 10,
    });
    let refused = request_raw(&mut server, 8, scroll).await;
    let refused = serde_json::from_slice::<api::schema::ErrorResponse>(&refused).expect("refusal");
    assert_eq!(refused.error.code, "server_unavailable");
    assert_eq!(size(&server, &pane), (75, 147));
    assert!(locked(&server, &pane));
    shutdown_test_runtimes(&mut server);
}
