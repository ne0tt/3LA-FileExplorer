//! Interactive zsh sessions and the sockets linking them to the explorer
//! (see data/3la-follow.zsh): their chpwd hook reports "<pid>\t<$PWD>" to
//! ours, and each shell listens on its own for "<dir>\0" to cd to.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::{ErrorKind, Read, Write};
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::os::unix::io::AsRawFd;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};
use std::sync::{mpsc, Condvar, Mutex, OnceLock};
use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::fsutil;

const SHELLS: &[&str] = &["zsh"];
const PASSTHROUGH: &[&str] = &["zsh", "bash", "sh", "fish", "tmux: server", "su", "sudo", "login"];
const MAX_MSG: usize = 8192;

/// The follow socket this process bound, with its device and inode.
static OWNED: OnceLock<(PathBuf, u64, u64)> = OnceLock::new();
/// Set by `release`: from then on flashes, cd requests and commands are dropped.
static CLOSED: AtomicBool = AtomicBool::new(false);

fn read(path: String) -> String {
    fs::read(path).map(|b| String::from_utf8_lossy(&b).into_owned()).unwrap_or_default()
}

fn link(pid: i32, what: &str) -> String {
    fs::read_link(format!("/proc/{pid}/{what}"))
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_default()
}

fn comm(pid: i32) -> String {
    read(format!("/proc/{pid}/comm")).trim().to_owned()
}

fn ppid(pid: i32) -> i32 {
    // comm may hold spaces or parens; fields resume after the last ')'.
    read(format!("/proc/{pid}/stat"))
        .rsplit_once(')')
        .and_then(|(_, tail)| tail.split_whitespace().nth(1)?.parse().ok())
        .unwrap_or(0)
}

fn is_interactive(pid: i32) -> bool {
    !read(format!("/proc/{pid}/cmdline")).split('\0').skip(1).any(|a| a == "-c")
}

fn ancestors(mut pid: i32) -> Vec<i32> {
    let mut chain = Vec::new();
    while pid > 1 && chain.len() < 64 {
        pid = ppid(pid);
        chain.push(pid);
    }
    chain
}

/// hyprctl's output; empty off Hyprland or if it hangs for a second.
fn hyprctl(args: &[&str]) -> String {
    let Ok(mut child) = Command::new("hyprctl")
        .args(args)
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
    else {
        return String::new();
    };
    let Some(mut out) = child.stdout.take() else { return String::new() };
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let mut s = String::new();
        let _ = out.read_to_string(&mut s);
        let _ = tx.send(s);
    });
    let text = rx.recv_timeout(Duration::from_secs(1)).unwrap_or_default();
    let _ = child.kill();
    let _ = child.wait();
    text
}

/// Hyprland windows by pid.
fn hypr_clients() -> HashMap<i64, Value> {
    let text = hyprctl(&["clients", "-j"]);
    let mut by_pid = HashMap::new();
    if let Ok(Value::Array(clients)) = serde_json::from_str(&text) {
        for c in clients {
            by_pid.entry(c["pid"].as_i64().unwrap_or(0)).or_insert(c);
        }
    }
    by_pid
}

pub fn shell_alive(pid: i32) -> bool {
    pid > 0 && SHELLS.contains(&comm(pid).as_str())
}

pub fn shell_cwd(pid: i32) -> String {
    link(pid, "cwd")
}

/// "<terminal> <tty>" for shell `pid`, as the follow picker names it.
pub fn shell_label(pid: i32) -> String {
    list_shells()
        .as_array()
        .and_then(|a| a.iter().find(|s| s["pid"].as_i64() == Some(i64::from(pid))))
        .map(|s| format!("{} {}", s["terminal"].as_str().unwrap_or(""), s["tty"].as_str().unwrap_or("")))
        .unwrap_or_else(|| format!("zsh {pid}"))
}

pub fn list_shells() -> Value {
    let clients = hypr_clients();
    let home = fsutil::home().to_string_lossy().into_owned();
    let mut shells = Vec::new();
    for e in fs::read_dir("/proc").into_iter().flatten().flatten() {
        let Some(pid) = e.file_name().to_str().and_then(|n| n.parse::<i32>().ok()) else { continue };
        if !shell_alive(pid) || !is_interactive(pid) {
            continue;
        }
        let stdin = link(pid, "fd/0");
        let Some(tty) = stdin.strip_prefix("/dev/").filter(|t| t.starts_with("pts/")) else { continue };
        let chain = ancestors(pid);
        let client = chain.iter().find_map(|p| clients.get(&i64::from(*p)));
        let terminal = client
            .and_then(|c| c["class"].as_str())
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .or_else(|| chain.iter().map(|&p| comm(p)).find(|c| !PASSTHROUGH.contains(&c.as_str())))
            .unwrap_or_else(|| "terminal".into());
        let workspace = match client.map(|c| &c["workspace"]["name"]) {
            Some(Value::String(s)) => s.clone(),
            Some(v) if !v.is_null() => v.to_string(),
            _ => String::new(),
        };
        let cwd = shell_cwd(pid);
        let cwd_display = match cwd.strip_prefix(&home) {
            Some(rest) if rest.is_empty() || rest.starts_with('/') => format!("~{rest}"),
            _ => cwd.clone(),
        };
        shells.push(json!({
            "pid": pid,
            "tty": tty,
            "cwd": cwd,
            "cwdDisplay": cwd_display,
            "terminal": terminal,
            "title": client.and_then(|c| c["title"].as_str()).unwrap_or(""),
            "workspace": workspace,
            "address": client.and_then(|c| c["address"].as_str()).unwrap_or(""),
            "twoWay": shell_socket(pid).exists(),
        }));
    }
    shells.sort_by(|a, b| {
        (a["terminal"].as_str(), a["tty"].as_str()).cmp(&(b["terminal"].as_str(), b["tty"].as_str()))
    });
    Value::Array(shells)
}

fn runtime_dir() -> PathBuf {
    // Must match the hook's ${XDG_RUNTIME_DIR:-/tmp}.
    std::env::var_os("XDG_RUNTIME_DIR")
        .filter(|d| !d.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| "/tmp".into())
}

fn socket_path() -> PathBuf {
    runtime_dir().join("3la-fileexplorer.sock")
}

fn shell_socket(pid: i32) -> PathBuf {
    runtime_dir().join(format!("3la-shell-{pid}.sock"))
}

/// Binds the follow socket, reclaiming a stale one; None while another
/// window is listening on it.
pub fn bind() -> Option<UnixListener> {
    let path = socket_path();
    let listener = match UnixListener::bind(&path) {
        Ok(l) => l,
        Err(e) if e.kind() == ErrorKind::AddrInUse => {
            if UnixStream::connect(&path).is_ok() {
                return None;
            }
            fs::remove_file(&path).ok()?;
            UnixListener::bind(&path).ok()?
        }
        Err(_) => return None,
    };
    let _ = fs::set_permissions(&path, fs::Permissions::from_mode(0o600));
    if let Ok(m) = fs::symlink_metadata(&path) {
        let _ = OWNED.set((path, m.dev(), m.ino()));
    }
    Some(listener)
}

/// Exit cleanup, run once: stops serving and drops the link and any queued
/// cd, restores every border `flash_window` lit, and removes the follow
/// socket if it is still the one this process bound (a newer window may
/// have reclaimed the path).
pub fn release() {
    if CLOSED.swap(true, Ordering::SeqCst) {
        return;
    }
    LINKED.store(0, Ordering::Relaxed);
    *OUTBOX.0.lock().unwrap() = None;
    if let Some((path, dev, ino)) = OWNED.get() {
        if fs::symlink_metadata(path).is_ok_and(|m| m.dev() == *dev && m.ino() == *ino) {
            let _ = fs::remove_file(path);
        }
    }
    let lit = LIT.lock().unwrap().take().unwrap_or_default();
    for address in lit {
        set_inactive_border(&address, RESTORE);
    }
    let _ = fs::remove_file(lit_file(std::process::id()));
}

/// Lists the windows a process has lit, so a crash or SIGKILL (which skip
/// `release`) can be undone by the next start.
fn lit_file(pid: u32) -> PathBuf {
    runtime_dir().join(format!("3la-lit-{pid}"))
}

fn save_lit(lit: &HashSet<String>) {
    let file = lit_file(std::process::id());
    if lit.is_empty() {
        let _ = fs::remove_file(file);
    } else {
        let list: Vec<&str> = lit.iter().map(String::as_str).collect();
        let _ = fs::write(file, list.join("\n"));
    }
}

/// Restores borders left lit by 3LA processes that are gone.
pub fn recover_borders() {
    let uid = own_uid();
    for e in fs::read_dir(runtime_dir()).into_iter().flatten().flatten() {
        let name = e.file_name();
        let Some(pid) = name.to_str().and_then(|n| n.strip_prefix("3la-lit-")).and_then(|p| p.parse::<u32>().ok()) else {
            continue;
        };
        if Path::new(&format!("/proc/{pid}")).exists() || !e.metadata().is_ok_and(|m| m.uid() == uid) {
            continue;
        }
        for address in read(e.path().to_string_lossy().into_owned()).lines().filter(|a| valid_address(a)) {
            set_inactive_border(address, RESTORE);
        }
        let _ = fs::remove_file(e.path());
    }
}

/// Windows whose border `flash_window` is drawing in the active colour.
static LIT: Mutex<Option<HashSet<String>>> = Mutex::new(None);

/// What Hyprland 0.57 accepts for "no override": colour props can't be
/// unset, so this stores an empty gradient, which border drawing ignores.
const RESTORE: &str = "-1";

fn is_hex(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_hexdigit())
}

fn valid_address(a: &str) -> bool {
    a.strip_prefix("0x").is_some_and(is_hex)
}

/// The window's active border colour as `0xAARRGGBB`.
fn active_border(address: &str) -> Option<String> {
    let out = hyprctl(&["getprop", &format!("address:{address}"), "active_border_color"]);
    let first = out.split_whitespace().next()?;
    (first.len() == 8 && is_hex(first)).then(|| format!("0x{first}"))
}

/// Both values are checked hex, so nothing else reaches the Lua string.
fn set_inactive_border(address: &str, value: &str) {
    let lua = format!(
        "hl.dsp.window.set_prop({{ window = \"address:{address}\", prop = \"inactive_border_color\", value = \"{value}\" }})"
    );
    hyprctl(&["dispatch", &lua]);
}

/// Draws Hyprland window `address` with its active border colour while it is
/// unfocused (`on`), or restores it. Calls run in order on one thread, so a
/// restore never overtakes the flash it undoes.
pub fn flash_window(address: String, on: bool) {
    static TX: OnceLock<mpsc::Sender<(String, bool)>> = OnceLock::new();
    let tx = TX.get_or_init(|| {
        let (tx, rx) = mpsc::channel::<(String, bool)>();
        std::thread::spawn(move || {
            for (address, on) in rx {
                let address = if address.is_empty() { own_address() } else { address };
                if !valid_address(&address) {
                    continue;
                }
                let value = if on { active_border(&address) } else { Some(RESTORE.to_owned()) };
                let Some(value) = value else { continue };
                // Held across the call so `release` can't restore in between,
                // and checked under it so nothing is lit after `release`.
                let mut lit = LIT.lock().unwrap();
                if CLOSED.load(Ordering::SeqCst) {
                    continue;
                }
                set_inactive_border(&address, &value);
                let lit = lit.get_or_insert_with(HashSet::new);
                if on {
                    lit.insert(address);
                } else {
                    lit.remove(&address);
                }
                save_lit(lit);
            }
        });
        tx
    });
    if (address.is_empty() || valid_address(&address)) && !CLOSED.load(Ordering::SeqCst) {
        let _ = tx.send((address, on));
    }
}

/// This process's Hyprland window ("" if it has none).
fn own_address() -> String {
    hypr_clients()
        .get(&i64::from(std::process::id()))
        .and_then(|c| c["address"].as_str())
        .unwrap_or("")
        .to_owned()
}

/// `flash_window` for this process's own window, looked up on the flash thread.
pub fn flash_own_window(on: bool) {
    flash_window(String::new(), on);
}

fn peer(s: &UnixStream) -> Option<libc::ucred> {
    let mut cred: libc::ucred = unsafe { std::mem::zeroed() };
    let mut len = std::mem::size_of::<libc::ucred>() as libc::socklen_t;
    let r = unsafe {
        libc::getsockopt(
            s.as_raw_fd(),
            libc::SOL_SOCKET,
            libc::SO_PEERCRED,
            (&mut cred as *mut libc::ucred).cast(),
            &mut len,
        )
    };
    (r == 0).then_some(cred)
}

fn own_uid() -> libc::uid_t {
    unsafe { libc::getuid() }
}

/// Reads to EOF (a cd report) or to the first newline of a "!" command,
/// whose sender waits for a reply, within an overall deadline so a slow
/// sender can't hold the listener.
fn read_msg(mut s: &UnixStream) -> Option<String> {
    let deadline = Instant::now() + Duration::from_millis(500);
    let mut buf = Vec::new();
    let mut chunk = [0u8; 1024];
    loop {
        let left = deadline.checked_duration_since(Instant::now()).filter(|d| !d.is_zero())?;
        s.set_read_timeout(Some(left)).ok()?;
        match s.read(&mut chunk) {
            Ok(0) => return String::from_utf8(buf).ok(),
            Ok(n) if buf.len() + n <= MAX_MSG => {
                buf.extend_from_slice(&chunk[..n]);
                if buf.starts_with(b"!") && buf.contains(&b'\n') {
                    return String::from_utf8(buf).ok();
                }
            }
            _ => return None,
        }
    }
}

fn parse_msg(msg: &str) -> Option<(i32, PathBuf)> {
    let (pid, path) = msg.split_once('\t')?;
    let pid = pid.parse::<i32>().ok().filter(|p| *p > 0)?;
    let path = Path::new(path.trim_end_matches('\n'));
    path.is_absolute().then(|| (pid, path.to_path_buf()))
}

/// What a shell's `3LA-FE`, or another program (`Open`), asks for.
#[derive(Debug, PartialEq, Eq)]
pub enum Request {
    Link,
    Unlink,
    View(i32),
    /// Show this folder in the active tab.
    Open(PathBuf),
}

fn parse_request(msg: &str) -> Option<Request> {
    match msg.strip_prefix('!')?.trim_end_matches('\n') {
        "link" => Some(Request::Link),
        "unlink" => Some(Request::Unlink),
        v => {
            if let Some(dir) = v.strip_prefix("open ") {
                let ok = dir.starts_with('/') && !dir.contains('\n');
                return ok.then(|| Request::Open(dir.into()));
            }
            match v.strip_prefix("view ")? {
                m @ ("0" | "1" | "2") => m.parse().ok().map(Request::View),
                _ => None,
            }
        }
    }
}

/// The shell the owning window follows two-way (0 for none), mirrored from
/// QML so `--unlink` can be answered here.
static LINKED: AtomicI32 = AtomicI32::new(0);

pub fn set_linked(pid: i32) {
    LINKED.store(pid, Ordering::Relaxed);
}

/// Hands each reported directory that exists to `on_cd`, and each command
/// to `on_request` after answering it, with the pid of the process that
/// actually connected (the claimed one is not trusted); never returns.
pub fn serve(listener: UnixListener, on_cd: impl Fn(i32, String), on_request: impl Fn(i32, Request)) {
    let uid = own_uid();
    for mut stream in listener.incoming().flatten() {
        if CLOSED.load(Ordering::SeqCst) {
            continue;
        }
        let Some(cred) = peer(&stream).filter(|c| c.uid == uid) else { continue };
        let Some(msg) = read_msg(&stream) else { continue };
        if msg.starts_with('!') {
            let req = parse_request(&msg);
            // LINKED changes here as well as from QML, so a request sent right
            // after another is answered against the state it will leave.
            let reply = match &req {
                None => "unknown command",
                Some(Request::Unlink) if LINKED.compare_exchange(cred.pid, 0, Ordering::Relaxed, Ordering::Relaxed).is_err() => {
                    "this shell isn't linked"
                }
                Some(Request::Open(dir)) if !dir.is_dir() => "not a folder",
                Some(Request::Link) => {
                    LINKED.store(cred.pid, Ordering::Relaxed);
                    "ok"
                }
                Some(_) => "ok",
            };
            let _ = stream.set_write_timeout(Some(Duration::from_millis(500)));
            let _ = stream.write_all(format!("{reply}\n").as_bytes());
            drop(stream);
            if let Some(req) = req.filter(|_| reply == "ok") {
                on_request(cred.pid, req);
            }
        } else if let Some((_, dir)) = parse_msg(&msg).filter(|(_, d)| d.is_dir()) {
            on_cd(cred.pid, dir.to_string_lossy().into_owned());
        }
    }
}

/// The newest directory waiting to be sent to a shell; None once sent.
static OUTBOX: (Mutex<Option<(i32, String)>>, Condvar) = (Mutex::new(None), Condvar::new());

/// Asks shell `pid` to cd to `dir` (pid 0 cancels a pending request). A
/// busy shell accepts only at its next prompt, so requests coalesce and
/// the newest wins.
pub fn cd_shell(pid: i32, dir: String) {
    static SENDER: OnceLock<()> = OnceLock::new();
    SENDER.get_or_init(|| {
        std::thread::spawn(send_loop);
    });
    if CLOSED.load(Ordering::SeqCst) {
        return;
    }
    *OUTBOX.0.lock().unwrap() = (pid > 0).then_some((pid, dir));
    OUTBOX.1.notify_one();
}

fn send_loop() {
    let uid = own_uid();
    loop {
        let pid = {
            let mut slot = OUTBOX.0.lock().unwrap();
            while slot.is_none() {
                slot = OUTBOX.1.wait(slot).unwrap();
            }
            slot.as_ref().map_or(0, |(p, _)| *p)
        };
        let path = shell_socket(pid);
        // Blocks while the shell is busy and its backlog is full.
        let conn = fs::metadata(&path)
            .ok()
            .filter(|m| m.uid() == uid)
            .and_then(|_| UnixStream::connect(&path).ok())
            .filter(|s| peer(s).is_some_and(|c| c.uid == uid && c.pid == pid));
        let mut slot = OUTBOX.0.lock().unwrap();
        let Some(mut conn) = conn else {
            // No two-way hook in that shell: drop the request.
            if slot.as_ref().is_some_and(|(p, _)| *p == pid) {
                *slot = None;
            }
            continue;
        };
        // Send whatever is newest now, not what was queued at connect time.
        match slot.take() {
            // After `release` a late request is dropped, not put back.
            Some(_) if CLOSED.load(Ordering::SeqCst) => {}
            Some((p, dir)) if p == pid => {
                drop(slot);
                let _ = conn.set_write_timeout(Some(Duration::from_secs(1)));
                let _ = conn.write_all(format!("{dir}\0").as_bytes());
            }
            other => *slot = other,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{parse_msg, parse_request, valid_address, Request};
    use std::path::PathBuf;

    #[test]
    fn messages() {
        assert_eq!(parse_msg("42\t/etc"), Some((42, PathBuf::from("/etc"))));
        assert_eq!(parse_msg("42\t/a b \n"), Some((42, PathBuf::from("/a b "))));
        assert_eq!(parse_msg("42\t/x\ty"), Some((42, PathBuf::from("/x\ty"))));
        assert_eq!(parse_msg("42\trelative"), None);
        assert_eq!(parse_msg("x\t/etc"), None);
        assert_eq!(parse_msg("0\t/etc"), None);
        assert_eq!(parse_msg("/etc"), None);
        assert_eq!(parse_msg(""), None);
    }

    #[test]
    fn requests() {
        assert_eq!(parse_request("!link\n"), Some(Request::Link));
        assert_eq!(parse_request("!unlink\n"), Some(Request::Unlink));
        assert_eq!(parse_request("!view 2\n"), Some(Request::View(2)));
        assert_eq!(parse_request("!view 3\n"), None);
        assert_eq!(parse_request("!view -1\n"), None);
        assert_eq!(parse_request("!open /a \"b\" 'c' \n"), Some(Request::Open("/a \"b\" 'c' ".into())));
        assert_eq!(parse_request("!open relative\n"), None);
        assert_eq!(parse_request("!open trash:///\n"), None);
        assert_eq!(parse_request("!open /a\nb\n"), None);
        assert_eq!(parse_request("!rm -rf\n"), None);
        assert_eq!(parse_request("link\n"), None);
    }

    #[test]
    fn window_addresses() {
        assert!(valid_address("0x560105a64830"));
        assert!(!valid_address("0x"));
        assert!(!valid_address("560105a64830"));
        assert!(!valid_address("0x56\" })os.exit()--"));
        assert!(!valid_address(""));
    }
}
