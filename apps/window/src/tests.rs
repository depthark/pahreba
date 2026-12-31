//! What the page may ask of this program: nothing. Checked against the real configuration.

use tauri::{
    WebviewUrl, WebviewWindowBuilder,
    test::{INVOKE_KEY, get_ipc_response, mock_builder},
    webview::InvokeRequest,
};

use crate::{menu::label, notify};

const COMMANDS: &[&str] = &[
    "plugin:window|close",
    "plugin:window|set_title",
    "plugin:window|set_badge_count",
    "plugin:webview|create_webview_window",
    "plugin:webview|set_webview_zoom",
    "plugin:app|version",
    "plugin:event|listen",
    "plugin:event|emit",
    "plugin:menu|new",
    "plugin:tray|new",
    "plugin:image|from_path",
    "plugin:path|resolve_directory",
    "plugin:resources|close",
    "plugin:window-state|save_window_state",
    "plugin:shell|execute",
    "open",
];

#[test]
fn no_command_is_allowed_to_the_page() {
    let app = mock_builder().plugin(tauri_plugin_window_state::Builder::new().build()).build(crate::context()).unwrap();
    let page = "http://127.0.0.1:4600/".parse().unwrap();
    let window = WebviewWindowBuilder::new(&app, "main", WebviewUrl::External(page)).build().unwrap();
    for origin in ["http://127.0.0.1:4600/", "pahreba-page://localhost/problem", "tauri://localhost/"] {
        for command in COMMANDS {
            let answer = get_ipc_response(
                &window,
                InvokeRequest {
                    cmd: (*command).to_owned(),
                    callback: tauri::ipc::CallbackFn(0),
                    error: tauri::ipc::CallbackFn(1),
                    url: origin.parse().unwrap(),
                    body: tauri::ipc::InvokeBody::default(),
                    headers: Default::default(),
                    invoke_key: INVOKE_KEY.to_owned(),
                },
            );
            let refusal = answer.map(|_| ()).expect_err(command).to_string();
            let no = refusal.contains("not allowed") || refusal.contains("not found");
            assert!(no, "{command} from {origin}: {refusal}");
        }
    }
}

#[test]
fn the_configuration_grants_nothing() {
    let config: serde_json::Value = serde_json::from_str(include_str!("../tauri.conf.json")).unwrap();
    assert_eq!(config["app"]["security"]["capabilities"], serde_json::json!([]));
    assert_eq!(config["app"]["withGlobalTauri"], false);
    assert!(!std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("capabilities").exists());
}

#[test]
fn names_keep_their_signs_in_menus_and_notifications() {
    assert_eq!(label("a & b"), "a && b");
    assert_eq!(notify::plain("<a href=x>&"), "&lt;a href=x&gt;&amp;");
}
