mod keychain;
mod settings;

use std::{
    io::{Read, Write},
    net::{IpAddr, TcpStream, ToSocketAddrs},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::Mutex,
    thread::sleep,
    time::{Duration, Instant},
};

use keychain::{KeyringStore, SecretStore};
use settings::{Settings, SettingsStore, WindowPlacement};
use tauri::{AppHandle, Manager, RunEvent, State};

/// The sidecar child the shell owns, if it spawned one.
struct NodeProcess(Mutex<Option<Child>>);

/// State shared by the shell's commands.
struct Desktop {
    settings: Mutex<SettingsStore>,
    secrets: KeyringStore,
}

/// Host and port of an http(s) endpoint, e.g. `http://127.0.0.1:8787`.
fn endpoint_parts(endpoint: &str) -> Option<(&str, u16)> {
    let rest = endpoint
        .strip_prefix("http://")
        .or_else(|| endpoint.strip_prefix("https://"))?;
    let authority = rest.split(['/', '?', '#']).next()?;
    if authority.is_empty() {
        return None;
    }
    match authority.rsplit_once(':') {
        Some((host, port)) if !host.is_empty() && port.chars().all(|c| c.is_ascii_digit()) => {
            let port = port.parse::<u16>().ok().filter(|port| *port != 0)?;
            Some((host.trim_start_matches('[').trim_end_matches(']'), port))
        }
        _ => Some((
            authority.trim_start_matches('[').trim_end_matches(']'),
            if endpoint.starts_with("https://") {
                443
            } else {
                80
            },
        )),
    }
}

/// Dials the endpoint, trying every resolved address within `timeout`.
fn connect(endpoint: &str, timeout: Duration) -> Option<TcpStream> {
    let (host, port) = endpoint_parts(endpoint)?;
    for addr in (host, port).to_socket_addrs().ok()? {
        if let Ok(stream) = TcpStream::connect_timeout(&addr, timeout) {
            return Some(stream);
        }
    }
    None
}

fn node_healthy(endpoint: &str) -> bool {
    let Some((host, port)) = endpoint_parts(endpoint) else {
        return false;
    };
    let Some(mut stream) = connect(endpoint, Duration::from_millis(200)) else {
        return false;
    };
    let _ = stream.set_read_timeout(Some(Duration::from_millis(500)));
    let request =
        format!("GET /health HTTP/1.1\r\nHost: {host}:{port}\r\nConnection: close\r\n\r\n");
    if stream.write_all(request.as_bytes()).is_err() {
        return false;
    }
    let mut response = String::new();
    let _ = stream.read_to_string(&mut response);
    response.starts_with("HTTP/1.1 200") && response.contains("\"status\":\"ok\"")
}

fn sidecar_binary(app: &AppHandle) -> Option<PathBuf> {
    if let Some(explicit) = std::env::var_os("DRYPT_SERVE_BIN") {
        return Some(explicit.into());
    }
    let exe_dir = std::env::current_exe().ok()?.parent()?.to_path_buf();
    let resource_dir = app.path().resource_dir().ok()?;
    [exe_dir.join("drypt-serve"), resource_dir.join("drypt-serve")]
        .into_iter()
        .find(|candidate| candidate.is_file())
}

/// Starts `drypt serve` for a local endpoint that is not answering yet.
///
/// A remote endpoint is never second-guessed: if it is unreachable the shell
/// reports that instead of spawning a local node on the same port.
fn start_node(app: &AppHandle, endpoint: &str) -> Result<Option<Child>, String> {
    if node_healthy(endpoint) {
        return Ok(None);
    }
    let (host, port) =
        endpoint_parts(endpoint).ok_or_else(|| format!("cannot parse node endpoint {endpoint}"))?;
    let local = host == "localhost"
        || host
            .parse::<IpAddr>()
            .map(|ip| ip.is_loopback())
            .unwrap_or(false);
    if !local {
        return Err(format!(
            "{endpoint} is unreachable and is not a local address; start that node yourself"
        ));
    }
    let binary = sidecar_binary(app)
        .ok_or("drypt sidecar not found next to the executable or in Resources")?;
    let bind = format!("127.0.0.1:{port}");
    // The app-local data directory is what makes the node's chain outlive
    // the shell; without it every launch starts from genesis.
    let data_dir = app.path().app_local_data_dir().ok().map(|dir| dir.join("node"));
    let child = Command::new(&binary)
        .args(node_args(&bind, data_dir.as_deref()))
        .stdin(Stdio::null())
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit())
        .spawn()
        .map_err(|error| format!("spawn {}: {error}", binary.display()))?;
    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline {
        if node_healthy(endpoint) {
            return Ok(Some(child));
        }
        sleep(Duration::from_millis(100));
    }
    let mut child = child;
    let _ = child.kill();
    let _ = child.wait();
    Err(format!(
        "drypt serve did not answer on {endpoint} within 5s"
    ))
}

/// The sidecar's arguments: the bind address plus, when available, the data
/// directory the node persists its chain in.
fn node_args(bind: &str, data_dir: Option<&Path>) -> Vec<String> {
    let mut args = vec!["serve".to_owned(), bind.to_owned()];
    if let Some(dir) = data_dir {
        args.push("--data-dir".to_owned());
        args.push(dir.display().to_string());
    }
    args
}

fn reap(state: &NodeProcess) {
    if let Some(mut child) = state.0.lock().unwrap().take() {
        let _ = child.kill();
        let _ = child.wait();
    }
}

/// Restores a saved placement only when it still lands on a connected
/// monitor, and only for sizes above the window's minimum.
fn restore_placement(window: &tauri::WebviewWindow, placement: WindowPlacement) {
    if placement.width < 640 || placement.height < 480 {
        return;
    }
    let position = tauri::PhysicalPosition::new(placement.x, placement.y);
    let on_screen = window
        .available_monitors()
        .map(|monitors| {
            monitors.iter().any(|monitor| {
                let origin = monitor.position();
                let size = monitor.size();
                position.x >= origin.x
                    && position.y >= origin.y
                    && position.x < origin.x + size.width as i32
                    && position.y < origin.y + size.height as i32
            })
        })
        .unwrap_or(false);
    if !on_screen {
        return;
    }
    let _ = window.set_size(tauri::PhysicalSize::new(
        placement.width,
        placement.height,
    ));
    let _ = window.set_position(position);
}

/// Saves the current window geometry before the app exits.
fn save_placement(app: &AppHandle) {
    let Some(window) = app.get_webview_window("main") else {
        return;
    };
    let Some(desktop) = app.try_state::<Desktop>() else {
        return;
    };
    let (Ok(position), Ok(size)) = (window.outer_position(), window.outer_size()) else {
        return;
    };
    let placement = WindowPlacement {
        x: position.x,
        y: position.y,
        width: size.width,
        height: size.height,
    };
    let saved = {
        let mut store = desktop.settings.lock().unwrap();
        store.set_window(placement)
    };
    if let Err(error) = saved {
        eprintln!("drypt: could not save window placement: {error}");
    }
}

#[tauri::command]
fn settings_get(desktop: State<'_, Desktop>) -> Settings {
    desktop.settings.lock().unwrap().get().clone()
}

#[tauri::command]
fn settings_set_node_endpoint(
    desktop: State<'_, Desktop>,
    endpoint: String,
) -> Result<Settings, String> {
    let mut store = desktop.settings.lock().unwrap();
    store
        .set_node_endpoint(&endpoint)
        .map_err(|error| error.to_string())?;
    Ok(store.get().clone())
}

#[tauri::command]
fn secret_set(desktop: State<'_, Desktop>, name: String, secret: String) -> Result<(), String> {
    desktop
        .secrets
        .set(&name, &secret)
        .map_err(|error| error.to_string())
}

#[tauri::command]
fn secret_get(desktop: State<'_, Desktop>, name: String) -> Result<Option<String>, String> {
    desktop
        .secrets
        .get(&name)
        .map_err(|error| error.to_string())
}

#[tauri::command]
fn secret_delete(desktop: State<'_, Desktop>, name: String) -> Result<(), String> {
    desktop
        .secrets
        .delete(&name)
        .map_err(|error| error.to_string())
}

/// Opens the webview inspector. The shell is built with the `devtools`
/// feature so this works in release too, not only in debug builds.
#[tauri::command]
fn open_devtools(window: tauri::WebviewWindow) {
    window.open_devtools();
}

#[tauri::command]
fn window_minimize(window: tauri::WebviewWindow) -> Result<(), String> {
    window.minimize().map_err(|error| error.to_string())
}

/// Maximizes or restores, returning the new maximized state.
#[tauri::command]
fn window_toggle_maximize(window: tauri::WebviewWindow) -> Result<bool, String> {
    let maximized = window.is_maximized().map_err(|error| error.to_string())?;
    if maximized {
        window.unmaximize()
    } else {
        window.maximize()
    }
    .map_err(|error| error.to_string())?;
    Ok(!maximized)
}

#[tauri::command]
fn window_close(window: tauri::WebviewWindow) -> Result<(), String> {
    window.close().map_err(|error| error.to_string())
}

fn main() {
    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![
            settings_get,
            settings_set_node_endpoint,
            secret_set,
            secret_get,
            secret_delete,
            open_devtools,
            window_minimize,
            window_toggle_maximize,
            window_close
        ])
        .setup(|app| {
            let path = app
                .path()
                .app_local_data_dir()
                .map(|dir| dir.join("settings.json"))
                .unwrap_or_else(|_| PathBuf::from("settings.json"));
            let store = SettingsStore::open(&path).unwrap_or_else(|error| {
                eprintln!("drypt: settings: {error}");
                SettingsStore::from_defaults(path)
            });
            let current = store.get().clone();

            if let Some(window) = app.get_webview_window("main") {
                if let Some(placement) = current.window {
                    restore_placement(&window, placement);
                }
                // Opt-in, so a normal launch stays quiet.
                if std::env::var_os("DRYPT_DEVTOOLS").is_some() {
                    window.open_devtools();
                }
            }

            let node = match start_node(app.handle(), &current.node_endpoint) {
                Ok(child) => child,
                Err(error) => {
                    eprintln!("drypt: {error}");
                    None
                }
            };
            app.manage(NodeProcess(Mutex::new(node)));
            app.manage(Desktop {
                settings: Mutex::new(store),
                secrets: KeyringStore::new(),
            });
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("failed to build the Drypt desktop shell")
        .run(|app, event| {
            if let RunEvent::Exit = event {
                reap(&app.state::<NodeProcess>());
                save_placement(app);
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn endpoints_split_into_host_and_port() {
        assert_eq!(
            endpoint_parts("http://127.0.0.1:8787"),
            Some(("127.0.0.1", 8787))
        );
        assert_eq!(endpoint_parts("https://example.com"), Some(("example.com", 443)));
        assert_eq!(endpoint_parts("http://example.com"), Some(("example.com", 80)));
        assert_eq!(endpoint_parts("http://[::1]:9000"), Some(("::1", 9000)));
        assert_eq!(endpoint_parts("https://node/drypt"), Some(("node", 443)));
        assert_eq!(endpoint_parts("ftp://node"), None);
        assert_eq!(endpoint_parts("http://node:0"), None);
        assert_eq!(endpoint_parts("http://node:"), None);
    }

    #[test]
    fn node_args_carry_the_data_dir() {
        assert_eq!(
            node_args("127.0.0.1:8787", None),
            vec!["serve".to_owned(), "127.0.0.1:8787".to_owned()]
        );
        assert_eq!(
            node_args("127.0.0.1:8787", Some(Path::new("/tmp/drypt"))),
            vec![
                "serve".to_owned(),
                "127.0.0.1:8787".to_owned(),
                "--data-dir".to_owned(),
                "/tmp/drypt".to_owned(),
            ]
        );
    }

    #[test]
    fn reap_stops_a_spawned_child() {
        let child = Command::new("sleep").arg("5").spawn().expect("spawn sleep");
        let pid = child.id();
        let state = NodeProcess(Mutex::new(Some(child)));
        reap(&state);
        assert!(state.0.lock().unwrap().is_none());
        let alive = Command::new("kill")
            .args(["-0", &pid.to_string()])
            .status()
            .map(|status| status.success())
            .unwrap_or(false);
        assert!(!alive, "child {pid} survived reap");
    }
}
