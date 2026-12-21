mod keychain;
mod settings;
mod vault;

use std::{
    collections::VecDeque,
    io::{BufRead, BufReader, Read, Write},
    net::{IpAddr, TcpStream, ToSocketAddrs},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    thread::sleep,
    time::{Duration, Instant},
};

use keychain::{KeyringStore, SecretStore};
use serde::Serialize;
use settings::{Settings, SettingsStore, WindowPlacement};
use vault::{Vault, VaultStatus};
use tauri::{AppHandle, Manager, RunEvent, State};

/// How many sidecar log lines the shell keeps for the status popover.
const LOG_LINES: usize = 200;

/// The sidecar's recent output. A Finder launch has no terminal, so without
/// this every startup failure would be invisible.
#[derive(Default)]
struct NodeLog(Mutex<VecDeque<String>>);

impl NodeLog {
    fn push(&self, line: String) {
        let mut lines = self.0.lock().unwrap();
        if lines.len() == LOG_LINES {
            lines.pop_front();
        }
        lines.push_back(line);
    }

    fn tail(&self, count: usize) -> Vec<String> {
        let lines = self.0.lock().unwrap();
        let skip = lines.len().saturating_sub(count);
        lines.iter().skip(skip).cloned().collect()
    }
}

/// Everything the shell knows about the node it owns. Managed before the
/// sidecar starts, so the portal can ask while it is still booting.
struct NodeState {
    /// The endpoint this launch actually uses. It can differ from the stored
    /// setting when a stale node already owns the configured port.
    endpoint: Mutex<String>,
    child: Mutex<Option<Child>>,
    error: Mutex<Option<String>>,
    starting: AtomicBool,
    log: Arc<NodeLog>,
    /// The bearer token this launch gave the sidecar, if it spawned one.
    token: Mutex<Option<String>>,
}

impl NodeState {
    fn new(endpoint: String) -> Self {
        Self {
            endpoint: Mutex::new(endpoint),
            child: Mutex::new(None),
            error: Mutex::new(None),
            starting: AtomicBool::new(false),
            log: Arc::new(NodeLog::default()),
            token: Mutex::new(None),
        }
    }

    /// The endpoint this launch talks to.
    fn endpoint(&self) -> String {
        self.endpoint.lock().unwrap().clone()
    }
}

/// A fresh bearer token for one sidecar launch: 32 random bytes in hex.
fn launch_token() -> Result<String, String> {
    let mut token = [0u8; 32];
    getrandom::fill(&mut token)
        .map_err(|error| format!("the OS random number generator failed: {error}"))?;
    Ok(hex::encode(token))
}

/// What the portal's node chip renders: which node, and whether it is up.
#[derive(Serialize)]
struct NodeStatus {
    endpoint: String,
    running: bool,
    starting: bool,
    error: Option<String>,
}

impl NodeStatus {
    fn of(state: &NodeState) -> Self {
        Self {
            endpoint: state.endpoint(),
            running: state.child.lock().unwrap().is_some(),
            starting: state.starting.load(Ordering::SeqCst),
            error: state.error.lock().unwrap().clone(),
        }
    }
}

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

/// One HTTP exchange against a node endpoint: status code and body.
///
/// The node speaks plain HTTP/1.1 with `Connection: close`, so one read to
/// EOF is the whole response; no chunked framing to decode.
fn http_exchange(
    endpoint: &str,
    method: &str,
    path: &str,
    body: Option<&str>,
    token: Option<&str>,
) -> Option<(u16, String)> {
    let (host, port) = endpoint_parts(endpoint)?;
    let mut stream = connect(endpoint, Duration::from_millis(300))?;
    stream
        .set_read_timeout(Some(Duration::from_millis(1500)))
        .ok()?;
    stream
        .set_write_timeout(Some(Duration::from_millis(1500)))
        .ok()?;
    let body = body.unwrap_or("");
    let authorization = token
        .map(|token| format!("Authorization: Bearer {token}\r\n"))
        .unwrap_or_default();
    let content = if method == "GET" && body.is_empty() {
        String::new()
    } else {
        format!(
            "Content-Type: application/json\r\nContent-Length: {}\r\n",
            body.len()
        )
    };
    let request = format!(
        "{method} {path} HTTP/1.1\r\nHost: {host}:{port}\r\n{authorization}{content}Connection: close\r\n\r\n{body}"
    );
    stream.write_all(request.as_bytes()).ok()?;
    let mut response = String::new();
    stream.read_to_string(&mut response).ok()?;
    let (head, body) = response.split_once("\r\n\r\n")?;
    let status = head
        .lines()
        .next()?
        .split_whitespace()
        .nth(1)?
        .parse::<u16>()
        .ok()?;
    Some((status, body.to_owned()))
}

fn node_healthy(endpoint: &str) -> bool {
    matches!(
        http_exchange(endpoint, "GET", "/health", None, None),
        Some((200, ref body)) if body.contains("\"status\":\"ok\"")
    )
}

/// The HTTP surface this shell was built against.
///
/// Kept in step with `drypt_rpc::API_LEVEL`; the shell does not depend on the
/// rpc crate, and a node that does not advertise this level is not reused.
const REQUIRED_API: u64 = 8;

/// What an already-running node on the configured endpoint can offer.
#[derive(Debug, PartialEq, Eq)]
enum NodeProbe {
    /// It speaks this build's contract without a token: safe to reuse.
    Compatible,
    /// It answers, but this app cannot use it; the detail says why.
    Incompatible(String),
    /// Nothing answers there.
    Unreachable,
}

/// Whether a node already on `endpoint` is one this launch can talk to.
///
/// `/health` needs no token, so a node owned by another launch still looks
/// healthy; the contract calls are what prove the token and the routes match.
fn probe_node(endpoint: &str) -> NodeProbe {
    let Some((status, health)) = http_exchange(endpoint, "GET", "/health", None, None) else {
        return NodeProbe::Unreachable;
    };
    if status != 200 {
        return NodeProbe::Incompatible(format!("/health answered {status}"));
    }
    let document = serde_json::from_str::<serde_json::Value>(&health).ok();
    let protocol = document
        .as_ref()
        .and_then(|value| value["protocol"].as_str())
        .unwrap_or("");
    if protocol != "drypt/0" {
        return NodeProbe::Incompatible(format!(
            "it speaks protocol {protocol:?}, this app needs \"drypt/0\""
        ));
    }
    let api = document
        .as_ref()
        .and_then(|value| value["api"].as_u64())
        .unwrap_or(0);
    if api < REQUIRED_API {
        return NodeProbe::Incompatible(format!(
            "it speaks API level {api}, this app needs {REQUIRED_API}"
        ));
    }
    for (path, body) in [
        ("/rpc", "{\"method\":\"status\"}"),
        ("/amm", "{\"action\":\"status\"}"),
    ] {
        match http_exchange(endpoint, "POST", path, Some(body), None) {
            Some((401, _)) => {
                return NodeProbe::Incompatible(
                    "it requires a bearer token this launch does not have".to_owned(),
                );
            }
            Some((200, _)) => {}
            Some((status, _)) => {
                return NodeProbe::Incompatible(format!("{path} answered {status}"));
            }
            None => return NodeProbe::Unreachable,
        }
    }
    NodeProbe::Compatible
}

/// The next port that can be bound, starting at `base`.
fn free_port(base: u16) -> Option<u16> {
    (0..20).find_map(|offset| {
        let port = base.checked_add(offset)?;
        std::net::TcpListener::bind(("127.0.0.1", port))
            .ok()
            .map(|listener| {
                drop(listener);
                port
            })
    })
}

/// Picks the endpoint for this launch before the portal reads it.
///
/// A node already on the configured port is reused only when it is compatible
/// and needs no token we do not have. Otherwise the bundled sidecar moves to a
/// free port nearby: the alternative is an app that says ONLINE while every
/// screen fails. The stored setting is never rewritten.
fn resolve_endpoint(configured: &str) -> (String, Vec<String>) {
    if !node_healthy(configured) {
        return (configured.to_owned(), Vec::new());
    }
    match probe_node(configured) {
        NodeProbe::Compatible | NodeProbe::Unreachable => (configured.to_owned(), Vec::new()),
        NodeProbe::Incompatible(reason) => {
            let Some((host, port)) = endpoint_parts(configured) else {
                return (configured.to_owned(), Vec::new());
            };
            let local = host == "localhost"
                || host
                    .parse::<IpAddr>()
                    .map(|ip| ip.is_loopback())
                    .unwrap_or(false);
            if !local {
                return (
                    configured.to_owned(),
                    vec![format!("[shell] {configured}: {reason}")],
                );
            }
            match free_port(port) {
                Some(free) => {
                    let endpoint = format!("http://{host}:{free}");
                    (
                        endpoint.clone(),
                        vec![format!(
                            "[shell] {configured}: {reason}; the bundled node will use {endpoint}"
                        )],
                    )
                }
                None => (
                    configured.to_owned(),
                    vec![format!(
                        "[shell] {configured}: {reason}; no free port nearby"
                    )],
                ),
            }
        }
    }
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
/// reports that instead of spawning a local node on the same port. The
/// failure is stored on the state as well as returned, because the portal,
/// not a terminal, is where the user finds out.
fn start_node(app: &AppHandle, state: &NodeState) -> Result<(), String> {
    if state.starting.swap(true, Ordering::SeqCst) {
        return Ok(());
    }
    run_start(app, state)
}

/// One startup attempt, with `starting` already claimed by the caller.
fn run_start(app: &AppHandle, state: &NodeState) -> Result<(), String> {
    let outcome = start_node_inner(app, state);
    state.starting.store(false, Ordering::SeqCst);
    match &outcome {
        Ok(()) => *state.error.lock().unwrap() = None,
        Err(error) => {
            eprintln!("drypt: {error}");
            *state.error.lock().unwrap() = Some(error.clone());
        }
    }
    outcome
}

fn start_node_inner(app: &AppHandle, state: &NodeState) -> Result<(), String> {
    let endpoint = state.endpoint();
    if node_healthy(&endpoint) {
        match probe_node(&endpoint) {
            NodeProbe::Compatible | NodeProbe::Unreachable => return Ok(()),
            NodeProbe::Incompatible(reason) => {
                return Err(format!("{endpoint}: {reason}"));
            }
        }
    }
    // A child that exited is cleared so this attempt can respawn it; one that
    // is still alive is left alone and the chip reports whether it answers.
    let exited = {
        let mut slot = state.child.lock().unwrap();
        match slot.as_mut().map(|child| child.try_wait()) {
            Some(Ok(Some(status))) => {
                *slot = None;
                Some(status.to_string())
            }
            Some(_) => return Ok(()),
            None => None,
        }
    };
    if let Some(status) = exited {
        state.log.push(format!("[shell] drypt serve exited: {status}"));
        // The child that held the token is gone; a respawn gets a new one.
        *state.token.lock().unwrap() = None;
    }
    let (host, port) = endpoint_parts(&endpoint)
        .ok_or_else(|| format!("cannot parse node endpoint {endpoint}"))?;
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
    let token = launch_token()?;
    let mut child = Command::new(&binary)
        .args(node_args(&bind, data_dir.as_deref()))
        .env("DRYPT_SERVE_TOKEN", &token)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| format!("spawn {}: {error}", binary.display()))?;
    if let Some(stdout) = child.stdout.take() {
        pump(stdout, Arc::clone(&state.log), "out");
    }
    if let Some(stderr) = child.stderr.take() {
        pump(stderr, Arc::clone(&state.log), "err");
    }
    let deadline = Instant::now() + Duration::from_secs(15);
    while Instant::now() < deadline {
        if node_healthy(&endpoint) {
            match child.try_wait() {
                // The child we spawned is the node answering: it owns the token.
                Ok(None) => {
                    *state.child.lock().unwrap() = Some(child);
                    *state.token.lock().unwrap() = Some(token);
                }
                // Something else already serves the port and our child exited;
                // the portal talks to that node, so no token is stored.
                _ => state
                    .log
                    .push("[shell] the endpoint was already served; the spawned node exited".to_owned()),
            }
            return Ok(());
        }
        sleep(Duration::from_millis(100));
    }
    let _ = child.kill();
    let _ = child.wait();
    Err(format!("drypt serve did not answer on {endpoint} within 15s"))
}

/// Copies a sidecar stream into the log ring until it closes.
fn pump(reader: impl Read + Send + 'static, log: Arc<NodeLog>, stream: &'static str) {
    std::thread::spawn(move || {
        for line in BufReader::new(reader).lines() {
            match line {
                Ok(line) => log.push(format!("[{stream}] {line}")),
                Err(_) => break,
            }
        }
    });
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

/// Stops the sidecar this launch started and drops its token.
///
/// A node the shell did not spawn: an operator's `drypt serve`, another app
/// instance: has no handle to kill, so it is reported instead of being
/// silently left alone. Stopping is also what quitting does.
fn stop_node(state: &NodeState) -> Result<(), String> {
    let mut slot = state.child.lock().unwrap();
    let Some(mut child) = slot.take() else {
        return Err("this node was not started by the app".to_owned());
    };
    let _ = child.kill();
    let _ = child.wait();
    drop(slot);
    *state.token.lock().unwrap() = None;
    *state.error.lock().unwrap() = None;
    Ok(())
}

fn reap(state: &NodeState) {
    let _ = stop_node(state);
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
fn settings_get(desktop: State<'_, Desktop>, node: State<'_, NodeState>) -> Settings {
    let mut settings = desktop.settings.lock().unwrap().get().clone();
    // The portal must talk to the node this launch actually uses, which can
    // be a different port than the stored setting when one was occupied.
    settings.node_endpoint = node.endpoint();
    settings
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

/// Rejects secret names the webview must not address.
///
/// The `vault.` namespace belongs to the shell: the page seals and opens its
/// custody document through `vault_seal`/`vault_open` and can erase the key
/// only through `vault_forget`, never read it. A generic secret command that
/// accepted `vault.master` would hand the page the key that protects every
/// note.
fn check_secret_name(name: &str) -> Result<(), String> {
    if name.starts_with("vault.") {
        return Err(format!("{name:?} is managed by the shell, not the page"));
    }
    Ok(())
}

#[tauri::command]
fn secret_set(desktop: State<'_, Desktop>, name: String, secret: String) -> Result<(), String> {
    check_secret_name(&name)?;
    desktop
        .secrets
        .set(&name, &secret)
        .map_err(|error| error.to_string())
}

#[tauri::command]
fn secret_get(desktop: State<'_, Desktop>, name: String) -> Result<Option<String>, String> {
    check_secret_name(&name)?;
    desktop
        .secrets
        .get(&name)
        .map_err(|error| error.to_string())
}

#[tauri::command]
fn secret_delete(desktop: State<'_, Desktop>, name: String) -> Result<(), String> {
    check_secret_name(&name)?;
    desktop
        .secrets
        .delete(&name)
        .map_err(|error| error.to_string())
}

/// The node the chip in the portal header talks about.
#[tauri::command]
fn node_status(node: State<'_, NodeState>) -> NodeStatus {
    NodeStatus::of(&node)
}

/// The sidecar's recent output, newest last.
#[tauri::command]
fn node_log(node: State<'_, NodeState>, lines: Option<usize>) -> Vec<String> {
    node.log.tail(lines.unwrap_or(40).min(LOG_LINES))
}

/// The bearer token this launch gave the sidecar, so the portal can send it.
/// `None` when the node was already running or is remote.
#[tauri::command]
fn node_token(node: State<'_, NodeState>) -> Option<String> {
    node.token.lock().unwrap().clone()
}

/// Re-attempts startup without blocking the caller: the portal polls
/// `node_status` while the attempt runs on its own thread.
#[tauri::command]
fn node_start(app: AppHandle, node: State<'_, NodeState>) -> Result<(), String> {
    // Claimed here, not on the worker thread, so the chip flips to
    // "connecting" before this command returns.
    if node.starting.swap(true, Ordering::SeqCst) {
        return Ok(());
    }
    let handle = app.clone();
    std::thread::spawn(move || {
        let node = handle.state::<NodeState>();
        let _ = run_start(&handle, &node);
    });
    Ok(())
}

/// Takes down the sidecar this launch started. The endpoint setting stays:
/// the next Start (or launch) uses it again.
#[tauri::command]
fn node_stop(node: State<'_, NodeState>) -> Result<(), String> {
    stop_node(&node)
}

/// Whether the vault has a master key at rest, and whether this session
/// holds it. The key itself is never returned.
#[tauri::command]
fn vault_status(vault: State<'_, Vault<KeyringStore>>) -> Result<VaultStatus, String> {
    vault.status().map_err(|error| error.to_string())
}

/// Creates the master key on first run and leaves the vault unlocked.
#[tauri::command]
fn vault_init(vault: State<'_, Vault<KeyringStore>>) -> Result<VaultStatus, String> {
    vault.init().map_err(|error| error.to_string())
}

/// Reads the master key from the keychain into this session.
#[tauri::command]
fn vault_unlock(vault: State<'_, Vault<KeyringStore>>) -> Result<VaultStatus, String> {
    vault.unlock().map_err(|error| error.to_string())
}

/// Drops the session key; the keychain copy stays.
#[tauri::command]
fn vault_lock(vault: State<'_, Vault<KeyringStore>>) -> Result<VaultStatus, String> {
    vault.lock().map_err(|error| error.to_string())
}

/// Seals the portal's custody document with the master key.
#[tauri::command]
fn vault_seal(vault: State<'_, Vault<KeyringStore>>, plaintext: String) -> Result<String, String> {
    vault.seal(&plaintext).map_err(|error| error.to_string())
}

/// Opens a document sealed by `vault_seal`.
#[tauri::command]
fn vault_open(vault: State<'_, Vault<KeyringStore>>, sealed: String) -> Result<String, String> {
    vault.open(&sealed).map_err(|error| error.to_string())
}

/// Erases the master key: the stored vault becomes unrecoverable. The portal
/// arms this behind its own confirmation; the key itself never crosses the IPC.
#[tauri::command]
fn vault_forget(vault: State<'_, Vault<KeyringStore>>) -> Result<VaultStatus, String> {
    vault.forget().map_err(|error| error.to_string())
}

/// Opens the webview inspector. Devtools are a debug-build affordance only:
/// the release bundle does not compile them in, so a shipped vault cannot be
/// driven from a console.
#[tauri::command]
fn open_devtools(window: tauri::WebviewWindow) {
    #[cfg(debug_assertions)]
    window.open_devtools();
    #[cfg(not(debug_assertions))]
    let _ = window;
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
            node_status,
            node_log,
            node_start,
            node_stop,
            node_token,
            vault_status,
            vault_init,
            vault_unlock,
            vault_lock,
            vault_seal,
            vault_open,
            vault_forget,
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
                // Opt-in, so a normal launch stays quiet. Release builds do
                // not compile devtools in at all.
                #[cfg(debug_assertions)]
                if std::env::var_os("DRYPT_DEVTOOLS").is_some() {
                    window.open_devtools();
                }
            }

            // Managed before the node starts, so `node_status` can answer
            // while the sidecar is still booting. The endpoint is resolved
            // first: the portal reads it as soon as it boots.
            let (endpoint, node_log) = resolve_endpoint(&current.node_endpoint);
            let node = NodeState::new(endpoint);
            for line in node_log {
                node.log.push(line);
            }
            app.manage(node);
            app.manage(Vault::new(KeyringStore::new()));
            app.manage(Desktop {
                settings: Mutex::new(store),
                secrets: KeyringStore::new(),
            });
            // Startup waits up to 15s for the node; on the UI thread that
            // would be a frozen first frame, so it runs beside the window.
            let handle = app.handle().clone();
            std::thread::spawn(move || {
                let node = handle.state::<NodeState>();
                let _ = start_node(&handle, &node);
            });
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("failed to build the drypt desktop shell")
        .run(|app, event| {
            if let RunEvent::Exit = event {
                reap(&app.state::<NodeState>());
                save_placement(app);
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Reads one HTTP request head from a fake node's stream. The client may
    /// write the head in pieces, so a single read can be partial; read until
    /// the blank line that ends the head (bounded, so a stuck client cannot
    /// hang the test).
    fn read_request(stream: &mut TcpStream) -> String {
        let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
        let mut head = Vec::new();
        let mut byte = [0u8; 1];
        while head.len() < 8192 {
            match stream.read(&mut byte) {
                Ok(1) => {
                    head.push(byte[0]);
                    if head.ends_with(b"\r\n\r\n") || head.ends_with(b"\n\n") {
                        break;
                    }
                }
                _ => break,
            }
        }
        String::from_utf8_lossy(&head).into_owned()
    }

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
        let child = Command::new("sleep").arg("1").spawn().expect("spawn sleep");
        let pid = child.id();
        let state = NodeState::new("http://127.0.0.1:8787".to_owned());
        *state.child.lock().unwrap() = Some(child);
        reap(&state);
        assert!(state.child.lock().unwrap().is_none());
        let alive = Command::new("kill")
            .args(["-0", &pid.to_string()])
            .status()
            .map(|status| status.success())
            .unwrap_or(false);
        assert!(!alive, "child {pid} survived reap");
    }

    #[test]
    fn stop_kills_the_child_and_drops_its_token() {
        // One second, not thirty: a sandbox that denies signals makes `wait`
        // run to the child's natural exit, and the assertions do not need it.
        let child = Command::new("sleep").arg("1").spawn().expect("spawn sleep");
        let pid = child.id();
        let state = NodeState::new("http://127.0.0.1:8787".to_owned());
        *state.child.lock().unwrap() = Some(child);
        *state.token.lock().unwrap() = Some("a token".to_owned());
        stop_node(&state).expect("stop");
        assert!(state.child.lock().unwrap().is_none());
        assert!(state.token.lock().unwrap().is_none());
        let alive = Command::new("kill")
            .args(["-0", &pid.to_string()])
            .status()
            .map(|status| status.success())
            .unwrap_or(false);
        assert!(!alive, "child {pid} survived stop_node");
    }

    #[test]
    fn stop_refuses_a_node_it_did_not_start() {
        let state = NodeState::new("http://127.0.0.1:8787".to_owned());
        let error = stop_node(&state).expect_err("nothing to stop");
        assert!(error.contains("not started by the app"), "{error}");
    }

    #[test]
    fn a_launch_token_is_32_random_bytes_of_hex() {
        let first = launch_token().expect("token");
        let second = launch_token().expect("token");
        assert_eq!(first.len(), 64);
        assert!(first.chars().all(|c| c.is_ascii_hexdigit()));
        assert_ne!(first, second);
    }

    #[test]
    fn the_log_ring_keeps_the_newest_lines() {
        let log = NodeLog::default();
        for index in 0..LOG_LINES + 5 {
            log.push(format!("line {index}"));
        }
        assert_eq!(log.tail(100_000).len(), LOG_LINES);
        assert_eq!(
            log.tail(2),
            vec![
                format!("line {}", LOG_LINES + 3),
                format!("line {}", LOG_LINES + 4),
            ]
        );
    }

    #[test]
    fn the_shell_csp_is_strict() {
        let config = std::fs::read_to_string(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tauri.conf.json"
        ))
        .expect("tauri.conf.json");
        let parsed: serde_json::Value = serde_json::from_str(&config).expect("valid JSON");
        let csp = parsed["app"]["security"]["csp"]
            .as_str()
            .expect("a CSP is configured, not null");
        for directive in [
            "default-src 'self'",
            "object-src 'none'",
            "base-uri 'none'",
            "frame-ancestors 'none'",
        ] {
            assert!(csp.contains(directive), "missing {directive}: {csp}");
        }
        // The wasm bundle needs wasm-unsafe-eval; full unsafe-eval is not acceptable.
        assert!(csp.contains("'wasm-unsafe-eval'"), "{csp}");
        assert!(!csp.contains("'unsafe-eval'"), "unsafe-eval is not acceptable: {csp}");
    }

    #[test]
    fn the_tauri_global_is_not_injected() {
        // The portal reads `__TAURI_INTERNALS__` through its own typed bridge
        // (portal/src/desktop.ts); the convenience global would only widen the
        // page's surface.
        let config = std::fs::read_to_string(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tauri.conf.json"
        ))
        .expect("tauri.conf.json");
        let parsed: serde_json::Value = serde_json::from_str(&config).expect("valid JSON");
        assert_eq!(parsed["app"]["withGlobalTauri"], serde_json::Value::Bool(false));
    }

    #[test]
    fn free_port_skips_a_bound_port() {
        let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let busy = listener.local_addr().unwrap().port();
        assert_ne!(free_port(busy), Some(busy));
    }

    #[test]
    fn an_unreachable_endpoint_is_kept() {
        let (endpoint, log) = resolve_endpoint("http://127.0.0.1:1");
        assert_eq!(endpoint, "http://127.0.0.1:1");
        assert!(log.is_empty());
    }

    #[test]
    fn a_compatible_node_is_reused() {
        // A fake node that serves the four requests a probe makes: /health
        // twice, then /rpc and /amm.
        let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = std::thread::spawn(move || {
            listener.set_nonblocking(true).unwrap();
            let deadline = Instant::now() + Duration::from_secs(5);
            let mut served = 0;
            while served < 4 && Instant::now() < deadline {
                match listener.accept() {
                    Ok((mut stream, _)) => {
                        // On macOS an accepted socket inherits the listener's
                        // non-blocking mode: make it blocking before reading.
                        let _ = stream.set_nonblocking(false);
                        let request = read_request(&mut stream);
                        let body = if request.starts_with("GET /health") {
                            format!(
                                "{{\"status\":\"ok\",\"protocol\":\"drypt/0\",\"api\":{REQUIRED_API}}}"
                            )
                        } else {
                            "{}".to_owned()
                        };
                        let response = format!(
                            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                            body.len()
                        );
                        let _ = stream.write_all(response.as_bytes());
                        served += 1;
                    }
                    Err(_) => std::thread::sleep(Duration::from_millis(5)),
                }
            }
        });
        let endpoint = format!("http://127.0.0.1:{port}");
        let (resolved, log) = resolve_endpoint(&endpoint);
        server.join().unwrap();
        assert_eq!(resolved, endpoint);
        assert!(log.is_empty());
    }

    #[test]
    fn an_incompatible_protocol_is_not_reused() {
        // A node advertising a protocol other than drypt/0 is refused at the
        // health check, before any contract call. The listener stays bound
        // until the resolve finishes so the original port is never seen free.
        let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        let stop = Arc::new(AtomicBool::new(false));
        let server_stop = Arc::clone(&stop);
        let server = std::thread::spawn(move || {
            listener.set_nonblocking(true).unwrap();
            let deadline = Instant::now() + Duration::from_secs(5);
            while !server_stop.load(Ordering::SeqCst) && Instant::now() < deadline {
                match listener.accept() {
                    Ok((mut stream, _)) => {
                        // On macOS an accepted socket inherits the listener's
                        // non-blocking mode: make it blocking before reading.
                        let _ = stream.set_nonblocking(false);
                        let request = read_request(&mut stream);
                        let body = if request.starts_with("GET /health") {
                            format!(
                                "{{\"status\":\"ok\",\"protocol\":\"drypt/9\",\"api\":{REQUIRED_API}}}"
                            )
                        } else {
                            "{}".to_owned()
                        };
                        let response = format!(
                            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                            body.len()
                        );
                        let _ = stream.write_all(response.as_bytes());
                    }
                    Err(_) => std::thread::sleep(Duration::from_millis(5)),
                }
            }
        });
        let endpoint = format!("http://127.0.0.1:{port}");
        let (resolved, log) = resolve_endpoint(&endpoint);
        stop.store(true, Ordering::SeqCst);
        server.join().unwrap();
        assert_ne!(
            resolved, endpoint,
            "an incompatible node is not reused: the bundled node moves to a free port"
        );
        assert!(resolved.starts_with("http://127.0.0.1:"), "{resolved}");
        assert!(
            log.iter().any(|line| line.contains("drypt/9")),
            "the log names the protocol it saw: {log:?}"
        );
    }

    #[test]
    fn node_status_reports_the_endpoint_and_flags() {
        let state = NodeState::new("http://127.0.0.1:8787".to_owned());
        let status = NodeStatus::of(&state);
        assert_eq!(status.endpoint, "http://127.0.0.1:8787");
        assert!(!status.running);
        assert!(!status.starting);
        assert!(status.error.is_none());
        state.starting.store(true, Ordering::SeqCst);
        *state.error.lock().unwrap() = Some("boom".to_owned());
        let status = NodeStatus::of(&state);
        assert!(status.starting);
        assert_eq!(status.error.as_deref(), Some("boom"));
    }
}
