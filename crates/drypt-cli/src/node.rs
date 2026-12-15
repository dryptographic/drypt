//! `drypt node`: run the node without the app.
//!
//! `start` spawns `drypt serve` in its own process group with stdin closed and
//! stdout/stderr appended to a log, records the pid and address beside the
//! chain, and returns once `/health` answers. `stop` signals that pid,
//! `status` reports it, and `logs` tails the log.
//!
//! The pid file records what this command started; a pid that is no longer
//! alive is detected and removed rather than trusted. Like every daemon's pid
//! file it is a convenience, not proof of identity.

use std::{
    fs::{self, OpenOptions},
    io::{Read, Write},
    net::{TcpStream, ToSocketAddrs},
    path::{Path, PathBuf},
    process::{Command, ExitCode, Stdio},
    thread::sleep,
    time::{Duration, Instant},
};

use super::serve_options;

const PID_FILE: &str = "node.pid";
const ADDR_FILE: &str = "node.addr";
const LOG_FILE: &str = "node.log";
const DEFAULT_ADDR: &str = "127.0.0.1:8787";
const START_WAIT: Duration = Duration::from_secs(15);
const STOP_WAIT: Duration = Duration::from_secs(5);
const DEFAULT_LINES: usize = 40;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Action {
    Start,
    Stop,
    Status,
    Logs,
}

/// One parsed `drypt node` invocation.
#[derive(Clone, Debug, PartialEq, Eq)]
struct NodeArgs {
    action: Action,
    data_dir: PathBuf,
    /// Everything the child `drypt serve` should receive verbatim.
    passthrough: Vec<String>,
    lines: usize,
}

/// Where the headless node keeps its chain when nothing is configured.
/// `DRYPT_DATA_DIR` (the same variable `serve` honours) wins, then `~/.drypt/node`.
fn default_data_dir() -> PathBuf {
    std::env::var_os("DRYPT_DATA_DIR")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".drypt").join("node")))
        .unwrap_or_else(|| PathBuf::from("drypt-node"))
}

fn parse(args: impl Iterator<Item = String>) -> Result<NodeArgs, String> {
    let mut args = args;
    let action = match args.next().as_deref() {
        Some("start") => Action::Start,
        Some("stop") => Action::Stop,
        Some("status") => Action::Status,
        Some("logs") => Action::Logs,
        Some(other) => {
            return Err(format!(
                "unknown node command `{other}`; try start, stop, status or logs"
            ));
        }
        None => return Err("drypt node needs a command: start, stop, status or logs".to_owned()),
    };
    let mut data_dir = None;
    let mut passthrough = Vec::new();
    let mut lines = DEFAULT_LINES;
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--data-dir" => {
                data_dir = Some(PathBuf::from(
                    args.next().ok_or("--data-dir needs a path")?,
                ));
            }
            "--lines" => {
                lines = args
                    .next()
                    .ok_or("--lines needs a number")?
                    .parse()
                    .map_err(|_| "--lines needs a number".to_owned())?;
            }
            _ => passthrough.push(arg),
        }
    }
    Ok(NodeArgs {
        action,
        data_dir: data_dir.unwrap_or_else(default_data_dir),
        passthrough,
        lines,
    })
}

/// The address the child will bind, as `serve` itself would parse it.
fn addr_of(passthrough: &[String]) -> Result<String, String> {
    Ok(serve_options(passthrough.iter().cloned(), None)?.addr)
}

/// One `/health` probe. Short timeouts: this runs in a poll loop.
fn healthy(addr: &str) -> bool {
    let Ok(mut addresses) = addr.to_socket_addrs() else {
        return false;
    };
    let Some(target) = addresses.next() else {
        return false;
    };
    let Ok(mut stream) = TcpStream::connect_timeout(&target, Duration::from_millis(300)) else {
        return false;
    };
    let _ = stream.set_read_timeout(Some(Duration::from_millis(800)));
    let _ = stream.set_write_timeout(Some(Duration::from_millis(800)));
    if stream
        .write_all(b"GET /health HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n")
        .is_err()
    {
        return false;
    }
    let mut response = String::new();
    if stream.read_to_string(&mut response).is_err() {
        return false;
    }
    response
        .lines()
        .next()
        .map(|line| line.contains(" 200 "))
        .unwrap_or(false)
        && response.contains("\"status\":\"ok\"")
}

fn read_text(path: &Path) -> Option<String> {
    fs::read_to_string(path)
        .ok()
        .map(|text| text.trim().to_owned())
        .filter(|text| !text.is_empty())
}

fn read_pid(data_dir: &Path) -> Option<u32> {
    read_text(&data_dir.join(PID_FILE))?.parse().ok()
}

fn read_addr(data_dir: &Path) -> Option<String> {
    read_text(&data_dir.join(ADDR_FILE))
}

/// Writes through a temporary file so a crash never leaves half a pid.
fn write_atomic(path: &Path, text: &str) -> Result<(), String> {
    let temporary = path.with_extension("tmp");
    fs::write(&temporary, text).map_err(|error| format!("write {}: {error}", temporary.display()))?;
    fs::rename(&temporary, path).map_err(|error| format!("rename to {}: {error}", path.display()))
}

/// What a pid answers when asked whether it exists.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Process {
    Alive,
    Gone,
}

/// `kill(pid, 0)` distinguishes the three real answers: the signal is allowed
/// (alive), it is refused with EPERM (alive, but another user's), or the pid
/// does not exist (gone). Treating EPERM as gone would delete a live node's
/// pid file and then start a second one over the same chain.
#[cfg(unix)]
fn probe(pid: u32) -> Process {
    // `kill(0, ..)` asks about the caller's process group, not a process.
    if pid == 0 || pid > i32::MAX as u32 {
        return Process::Gone;
    }
    if unsafe { libc::kill(pid as libc::pid_t, 0) } == 0 {
        return Process::Alive;
    }
    match std::io::Error::last_os_error().raw_os_error() {
        Some(libc::EPERM) => Process::Alive,
        _ => Process::Gone,
    }
}

#[cfg(not(unix))]
fn probe(_pid: u32) -> Process {
    Process::Gone
}

fn alive(pid: u32) -> bool {
    probe(pid) == Process::Alive
}

#[cfg(unix)]
fn signal(pid: u32, name: &str) -> Result<(), String> {
    let signal = match name {
        "TERM" => libc::SIGTERM,
        "KILL" => libc::SIGKILL,
        other => return Err(format!("unsupported signal {other}")),
    };
    if unsafe { libc::kill(pid as libc::pid_t, signal) } == 0 {
        Ok(())
    } else {
        Err(format!(
            "could not signal pid {pid}: {}",
            std::io::Error::last_os_error()
        ))
    }
}

#[cfg(not(unix))]
fn signal(_pid: u32, _name: &str) -> Result<(), String> {
    Err("drypt node needs a unix system".to_owned())
}

/// The last `lines` lines of a file, reading at most the last 64 KiB: a node
/// that runs for months must not make `logs` load its whole history.
fn tail(path: &Path, lines: usize) -> Result<Vec<String>, String> {
    use std::io::{Seek, SeekFrom};

    const WINDOW: u64 = 64 * 1024;
    let mut file = fs::File::open(path).map_err(|error| format!("read {}: {error}", path.display()))?;
    let len = file
        .metadata()
        .map_err(|error| format!("read {}: {error}", path.display()))?
        .len();
    let start = len.saturating_sub(WINDOW);
    file.seek(SeekFrom::Start(start))
        .map_err(|error| format!("read {}: {error}", path.display()))?;
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes)
        .map_err(|error| format!("read {}: {error}", path.display()))?;
    let text = String::from_utf8_lossy(&bytes);
    // A tail that starts mid-file can start mid-line (or mid-character): drop
    // the first partial line unless the window began at byte 0.
    let text = if start > 0 { text.split_once('\n').map(|(_, rest)| rest).unwrap_or("") } else { &text };
    let all: Vec<&str> = text.lines().collect();
    let skip = all.len().saturating_sub(lines);
    Ok(all[skip..].iter().map(|line| (*line).to_owned()).collect())
}

fn start(data_dir: &Path, passthrough: &[String]) -> Result<String, String> {
    fs::create_dir_all(data_dir)
        .map_err(|error| format!("create {}: {error}", data_dir.display()))?;
    let addr = addr_of(passthrough)?;
    if let Some(pid) = read_pid(data_dir) {
        if alive(pid) {
            return Ok(format!("already running · pid {pid} · http://{addr}"));
        }
        // The process is gone; its pid may already belong to something else.
        let _ = fs::remove_file(data_dir.join(PID_FILE));
    }
    if healthy(&addr) {
        return Ok(format!(
            "a node already answers at http://{addr}; it was not started by `drypt node`"
        ));
    }
    let exe = std::env::current_exe().map_err(|error| format!("current executable: {error}"))?;
    let log_path = data_dir.join(LOG_FILE);
    let log = OpenOptions::new()
        .create(true)
        .append(true)
        .open(&log_path)
        .map_err(|error| format!("open {}: {error}", log_path.display()))?;
    let stdout = log
        .try_clone()
        .map_err(|error| format!("clone log handle: {error}"))?;
    let mut command = Command::new(&exe);
    command
        .arg("serve")
        .args(passthrough)
        .arg("--data-dir")
        .arg(data_dir)
        .stdin(Stdio::null())
        .stdout(Stdio::from(stdout))
        .stderr(Stdio::from(log));
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        // Its own process group: Ctrl-C or a closed terminal does not reach it.
        command.process_group(0);
    }
    let mut child = command
        .spawn()
        .map_err(|error| format!("spawn {}: {error}", exe.display()))?;
    let pid = child.id();
    write_atomic(&data_dir.join(PID_FILE), &format!("{pid}\n"))?;
    write_atomic(&data_dir.join(ADDR_FILE), &format!("{addr}\n"))?;

    let deadline = Instant::now() + START_WAIT;
    while Instant::now() < deadline {
        if healthy(&addr) {
            match child.try_wait() {
                Ok(None) => {
                    return Ok(format!(
                        "running · pid {pid} · http://{addr}\ndata  {}\nlog   {}",
                        data_dir.display(),
                        log_path.display()
                    ));
                }
                _ => {
                    let _ = fs::remove_file(data_dir.join(PID_FILE));
                    return Ok(format!(
                        "a node already answers at http://{addr}; the spawned process exited"
                    ));
                }
            }
        }
        if let Ok(Some(status)) = child.try_wait() {
            let _ = fs::remove_file(data_dir.join(PID_FILE));
            let recent = tail(&log_path, 12).unwrap_or_default().join("\n");
            return Err(format!(
                "the node exited ({status}) before answering; log tail:\n{recent}"
            ));
        }
        sleep(Duration::from_millis(100));
    }
    let _ = child.kill();
    let _ = child.wait();
    let _ = fs::remove_file(data_dir.join(PID_FILE));
    Err(format!(
        "the node did not answer http://{addr}/health within {}s; see {}",
        START_WAIT.as_secs(),
        log_path.display()
    ))
}

fn stop(data_dir: &Path) -> Result<String, String> {
    let Some(pid) = read_pid(data_dir) else {
        return Ok("no node is running under `drypt node`".to_owned());
    };
    if !alive(pid) {
        let _ = fs::remove_file(data_dir.join(PID_FILE));
        return Ok(format!("pid {pid} is gone; stale pid file removed"));
    }
    signal(pid, "TERM")?;
    let deadline = Instant::now() + STOP_WAIT;
    while Instant::now() < deadline && alive(pid) {
        sleep(Duration::from_millis(100));
    }
    if alive(pid) {
        signal(pid, "KILL")?;
    }
    let _ = fs::remove_file(data_dir.join(PID_FILE));
    Ok(format!("stopped · pid {pid}"))
}

fn status(data_dir: &Path) -> ExitCode {
    match read_pid(data_dir).filter(|pid| alive(*pid)) {
        Some(pid) => {
            let addr = read_addr(data_dir).unwrap_or_else(|| DEFAULT_ADDR.to_owned());
            println!("node    running · pid {pid}");
            println!("addr    http://{addr}");
            println!(
                "health  {}",
                if healthy(&addr) { "ok" } else { "not answering" }
            );
            println!("data    {}", data_dir.display());
            ExitCode::SUCCESS
        }
        None => {
            let _ = fs::remove_file(data_dir.join(PID_FILE));
            println!("node    stopped");
            println!("data    {}", data_dir.display());
            ExitCode::from(3)
        }
    }
}

fn logs(data_dir: &Path, lines: usize) -> Result<(), String> {
    let path = data_dir.join(LOG_FILE);
    let recent = tail(&path, lines)?;
    if recent.is_empty() {
        println!("{} is empty", path.display());
    }
    for line in recent {
        println!("{line}");
    }
    Ok(())
}

/// Runs one `drypt node` invocation. `status` is the only command whose exit
/// code carries meaning: 0 running, 3 stopped.
pub fn run(args: impl Iterator<Item = String>) -> Result<ExitCode, String> {
    let parsed = parse(args)?;
    match parsed.action {
        Action::Start => {
            println!("{}", start(&parsed.data_dir, &parsed.passthrough)?);
            Ok(ExitCode::SUCCESS)
        }
        Action::Stop => {
            println!("{}", stop(&parsed.data_dir)?);
            Ok(ExitCode::SUCCESS)
        }
        Action::Status => Ok(status(&parsed.data_dir)),
        Action::Logs => {
            logs(&parsed.data_dir, parsed.lines)?;
            Ok(ExitCode::SUCCESS)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("drypt-node-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("temp dir");
        dir
    }

    #[test]
    fn start_keeps_the_serve_flags_and_takes_the_data_dir() {
        let parsed = parse(
            [
                "start",
                "--data-dir",
                "/tmp/chain",
                "127.0.0.1:9000",
                "--chain-id",
                "testnet",
            ]
            .into_iter()
            .map(str::to_owned),
        )
        .expect("parse");
        assert_eq!(parsed.action, Action::Start);
        assert_eq!(parsed.data_dir, PathBuf::from("/tmp/chain"));
        assert_eq!(
            parsed.passthrough,
            vec![
                "127.0.0.1:9000".to_owned(),
                "--chain-id".to_owned(),
                "testnet".to_owned()
            ]
        );
        assert_eq!(addr_of(&parsed.passthrough).expect("addr"), "127.0.0.1:9000");
    }

    #[test]
    fn an_unknown_node_command_is_refused() {
        let error = parse(["frobnicate"].into_iter().map(str::to_owned)).expect_err("refused");
        assert!(error.contains("unknown node command"), "{error}");
    }

    #[test]
    fn tail_keeps_only_the_newest_lines() {
        let dir = temp_dir("tail");
        let path = dir.join(LOG_FILE);
        fs::write(&path, "one\ntwo\nthree\nfour\n").unwrap();
        assert_eq!(tail(&path, 2).unwrap(), vec!["three", "four"]);
        assert_eq!(tail(&path, 99).unwrap().len(), 4);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn the_current_process_is_alive_and_pid_zero_is_not_a_process() {
        assert!(alive(std::process::id()));
        assert_eq!(probe(0), Process::Gone);
    }

    #[test]
    fn stop_signals_a_recorded_process_or_keeps_its_pid() {
        let dir = temp_dir("stop");
        let mut child = Command::new("sleep").arg("1").spawn().expect("spawn sleep");
        let pid = child.id();
        write_atomic(&dir.join(PID_FILE), &format!("{pid}\n")).unwrap();
        match stop(&dir) {
            Ok(answer) => {
                assert!(answer.contains(&pid.to_string()), "{answer}");
                assert!(read_pid(&dir).is_none());
            }
            Err(error) => {
                // Some sandboxes deny kill(2) even to a child. The pid file
                // must then survive: forgetting a live process is how a second
                // node ends up opened over the same chain.
                assert!(error.contains("Operation not permitted"), "{error}");
                assert_eq!(read_pid(&dir), Some(pid));
            }
        }
        let _ = child.kill();
        let _ = child.wait();
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_stale_pid_is_removed_without_signalling_anything() {
        let dir = temp_dir("stale");
        // No process has pid 0; the file is stale by construction.
        write_atomic(&dir.join(PID_FILE), "0\n").unwrap();
        let answer = stop(&dir).expect("stop");
        assert!(answer.contains("stale"), "{answer}");
        assert!(read_pid(&dir).is_none());
        fs::remove_dir_all(&dir).unwrap();
    }
}
