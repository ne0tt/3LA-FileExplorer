//! Block device listing (lsblk) and unlock / mount / eject through udisksctl.

use std::fs;
use std::io::Write;
use std::path::Path;
use std::process::{Command, Output, Stdio};
use std::time::Duration;

use zeroize::Zeroizing;

pub const LUKS: &str = "crypto_LUKS";

/// Main.qml titles its dialog by this prefix.
const DISCONNECTED: &str = "The drive disconnected. Unplug it, check the cable, then plug it in again.";

#[derive(serde::Deserialize)]
struct Lsblk {
    blockdevices: Vec<BlockDev>,
}

#[derive(serde::Deserialize, Clone)]
pub struct BlockDev {
    pub path: String,
    pub label: Option<String>,
    pub size: Option<u64>,
    pub fstype: Option<String>,
    pub mountpoint: Option<String>,
    #[serde(rename = "type")]
    pub kind: String,
    pub rm: Option<bool>,
    pub hotplug: Option<bool>,
    pub model: Option<String>,
    pub tran: Option<String>,
    #[serde(default)]
    pub children: Vec<BlockDev>,
}

impl BlockDev {
    pub fn is_luks(&self) -> bool {
        self.fstype.as_deref() == Some(LUKS)
    }

    /// Whether this disk can be unplugged. HOTPLUG is 0 for USB drives on
    /// ports the firmware marks as fixed, so the transport counts too.
    pub fn is_removable(&self) -> bool {
        self.rm.unwrap_or(false) || self.hotplug.unwrap_or(false) || self.tran.as_deref() == Some("usb")
    }

    /// An unlocked device whose drive has gone: lsblk lists it with no parent.
    /// udisks treats it as a system device and would ask for an admin password.
    pub fn is_orphan(&self) -> bool {
        self.kind == "crypt"
    }

    fn mounted(&self) -> bool {
        self.mountpoint.as_deref().is_some_and(|m| !m.is_empty())
    }

    fn find(&self, path: &str) -> Option<&BlockDev> {
        if self.path == path {
            return Some(self);
        }
        self.children.iter().find_map(|c| c.find(path))
    }

    /// The LUKS container whose unlocked device is `path`.
    fn container_of(&self, path: &str) -> Option<&BlockDev> {
        if self.is_luks() && self.children.iter().any(|c| c.path == path) {
            return Some(self);
        }
        self.children.iter().find_map(|c| c.container_of(path))
    }

    /// Everything on this device that is mounted, or unlocked but not mounted.
    fn in_use(&self, out: &mut Vec<String>) {
        if self.mounted() {
            out.push(self.mountpoint.clone().unwrap_or_default());
        } else if self.is_luks() && !self.children.is_empty() && !self.children.iter().any(BlockDev::mounted) {
            out.push(format!("{} (unlocked)", self.path));
        }
        for c in &self.children {
            c.in_use(out);
        }
    }
}

pub fn disks() -> Vec<BlockDev> {
    Command::new("lsblk")
        .args(["-J", "-b", "-o", "NAME,PATH,LABEL,SIZE,FSTYPE,MOUNTPOINT,TYPE,RM,HOTPLUG,MODEL,TRAN"])
        .output()
        .ok()
        .and_then(|o| serde_json::from_slice::<Lsblk>(&o.stdout).ok())
        .map(|l| l.blockdevices)
        .unwrap_or_default()
}

fn find(path: &str) -> Option<BlockDev> {
    disks().iter().find_map(|d| d.find(path)).cloned()
}

fn mount_point(dev: &str) -> Option<String> {
    find(dev).filter(BlockDev::mounted).and_then(|d| d.mountpoint)
}

/// Whether `dev` is on a drive that is attached and still answering, given the
/// kernel's state for a disk ("running", "offline", ...).
fn connected(all: &[BlockDev], dev: &str, state: impl Fn(&str) -> Option<String>) -> bool {
    all.iter()
        .find(|d| d.find(dev).is_some())
        .is_some_and(|d| !d.is_orphan() && state(&d.path).is_none_or(|s| s.trim() != "offline"))
}

fn disk_state(disk: &str) -> Option<String> {
    let name = disk.strip_prefix("/dev/")?;
    fs::read_to_string(format!("/sys/block/{name}/device/state")).ok()
}

fn is_connected(dev: &str) -> bool {
    connected(&disks(), dev, disk_state)
}

/// Encrypted USB drives never need an admin password, so being asked for one
/// means the drive dropped off: fail instead. Each prompt the user closes or
/// mistypes counts towards locking their account (pam_faillock).
fn needs_no_auth(all: &[BlockDev], dev: &str) -> bool {
    all.iter().any(|d| {
        d.tran.as_deref() == Some("usb")
            && (d.container_of(dev).is_some() || d.find(dev).is_some_and(BlockDev::is_luks))
    })
}

fn udisksctl(args: &[&str], no_auth: bool) -> Command {
    let mut c = Command::new("udisksctl");
    c.args(args).env("LC_ALL", "C");
    if no_auth {
        c.arg("--no-user-interaction");
    }
    c
}

fn check(out: std::io::Result<Output>) -> Result<(), String> {
    match out {
        Ok(o) if o.status.success() => Ok(()),
        Ok(o) => Err(String::from_utf8_lossy(&o.stderr).trim().to_string()),
        Err(e) => Err(e.to_string()),
    }
}

/// Mounts `dev` and returns its mount point. An automounter may get there
/// first, so "already mounted" counts as success.
pub fn mount(dev: &str) -> Result<String, String> {
    if let Some(mp) = mount_point(dev) {
        return Ok(mp);
    }
    let all = disks();
    if !connected(&all, dev, disk_state) {
        return Err(DISCONNECTED.into());
    }
    let res = check(udisksctl(&["mount", "-b", dev], needs_no_auth(&all, dev)).output());
    match (mount_point(dev), res) {
        (Some(mp), _) => Ok(mp),
        (None, Err(_)) if !is_connected(dev) => Err(DISCONNECTED.into()),
        (None, Err(e)) => Err(e),
        (None, Ok(())) => Err(format!("{dev} was mounted but its mount point was not found")),
    }
}

#[derive(Debug)]
pub enum UnlockError {
    WrongPassword,
    Other(String),
}

/// cryptsetup reports a passphrase that opens no key slot as EPERM.
fn unlock_error(msg: String) -> UnlockError {
    if msg.contains("Failed to activate device: Operation not permitted") || msg.contains("Incorrect passphrase") {
        UnlockError::WrongPassword
    } else {
        UnlockError::Other(msg)
    }
}

/// Unlocks the LUKS device `dev` and mounts what is inside. The password is
/// piped to udisksctl, so it never shows up in argv or on disk.
pub fn unlock_and_mount(dev: &str, password: &Zeroizing<String>) -> Result<String, UnlockError> {
    let opened = || find(dev).and_then(|d| d.children.first().map(|c| c.path.clone()));
    if opened().is_none() {
        let all = disks();
        if !connected(&all, dev, disk_state) {
            return Err(UnlockError::Other(DISCONNECTED.into()));
        }
        let mut child = udisksctl(&["unlock", "-b", dev, "--key-file", "/dev/stdin"], needs_no_auth(&all, dev))
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| UnlockError::Other(e.to_string()))?;
        // A write error means udisksctl already exited; its stderr says why.
        if let Some(mut pipe) = child.stdin.take() {
            let _ = pipe.write_all(password.as_bytes());
        }
        let res = check(child.wait_with_output());
        if let (Err(e), None) = (res, opened()) {
            return Err(if is_connected(dev) { unlock_error(e) } else { UnlockError::Other(DISCONNECTED.into()) });
        }
    }
    let clear = opened().ok_or_else(|| UnlockError::Other(format!("{dev} was unlocked but its contents were not found")))?;
    mount(&clear).map_err(UnlockError::Other)
}

/// Names up to four processes that keep `mount` busy: working directory, root,
/// program or open file on it. Other users' processes can't be seen.
fn holders(mount: &Path) -> String {
    let on_mount = |link: &Path| fs::read_link(link).is_ok_and(|t| t.starts_with(mount));
    let mut found = Vec::new();
    for p in fs::read_dir("/proc").into_iter().flatten().flatten().map(|e| e.path()) {
        let Some(pid) = p.file_name().and_then(|n| n.to_str()).filter(|n| n.parse::<u32>().is_ok()) else { continue };
        let mut fds = fs::read_dir(p.join("fd")).into_iter().flatten().flatten();
        if ["cwd", "root", "exe"].iter().any(|l| on_mount(&p.join(l))) || fds.any(|f| on_mount(&f.path())) {
            let name = fs::read_to_string(p.join("comm")).unwrap_or_default();
            found.push(format!("{} ({pid})", name.trim()));
        }
    }
    let more = if found.len() > 4 { ", ..." } else { "" };
    found.truncate(4);
    found.join(", ") + more
}

fn is_busy(error: &str) -> bool {
    error.contains("DeviceBusy") || error.contains("target is busy")
}

/// Never forced. Retried once when busy: a tab or linked terminal may still be
/// leaving the drive.
fn unmount(dev: &str, mount: &str, name: &str, no_auth: bool) -> Result<(), String> {
    let attempt = || check(udisksctl(&["unmount", "-b", dev], no_auth).output());
    let res = match attempt() {
        Err(e) if is_busy(&e) => {
            std::thread::sleep(Duration::from_millis(600));
            attempt()
        }
        res => res,
    };
    res.map_err(|e| {
        if !is_busy(&e) {
            return e;
        }
        let users = holders(Path::new(mount));
        let users = if users.is_empty() { String::new() } else { format!("\nIn use by: {users}") };
        format!("{name} is busy and still mounted. Close any files or terminals using it, then try again.{users}")
    })
}

/// Unmounts `dev`, locks it if it is encrypted and, with `eject`, powers the
/// drive off. Stops at the first failure. Returns the message to show.
pub fn release(dev: &str, name: &str, eject: bool) -> Result<String, String> {
    let all = disks();
    let Some((disk, node)) = all.iter().find_map(|d| d.find(dev).map(|n| (d, n))) else {
        return Err(DISCONNECTED.into());
    };
    if disk.is_orphan() {
        return Err(DISCONNECTED.into());
    }
    let no_auth = needs_no_auth(&all, dev);
    if let Some(mp) = node.mountpoint.as_deref().filter(|m| !m.is_empty()) {
        unmount(dev, mp, name, no_auth)?;
    }
    let container = disk.container_of(dev);
    if let Some(c) = container {
        check(udisksctl(&["lock", "-b", &c.path], no_auth).output())
            .map_err(|e| format!("{name} was unmounted but is still unlocked.\n{e}"))?;
    }
    let done = if container.is_some() { "unmounted and locked" } else { "unmounted" };
    if !eject {
        return Ok(format!("{name} {done}"));
    }

    let mut busy = Vec::new();
    if let Some(d) = find(&disk.path) {
        d.in_use(&mut busy);
    }
    if !busy.is_empty() {
        return Err(format!("{name} was {done}, but the drive is still in use, so it was not powered off:\n{}", busy.join("\n")));
    }
    match check(udisksctl(&["power-off", "-b", &disk.path], no_auth).output()) {
        Ok(()) => Ok(format!("Safe to remove {name}")),
        // Card slots and optical drives can't be powered off.
        Err(_) if disk.tran.as_deref() != Some("usb") => Ok(format!("{name} {done}")),
        Err(e) => Err(format!("{name} was {done}, but the drive could not be powered off.\n{e}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn disk(json: &str) -> BlockDev {
        serde_json::from_str(json).unwrap()
    }

    fn encrypted(mountpoint: &str) -> BlockDev {
        disk(&format!(
            r#"{{"path":"/dev/sdz","type":"disk","children":[
                {{"path":"/dev/sdz1","type":"part","fstype":"crypto_LUKS","children":[
                    {{"path":"/dev/mapper/v","type":"crypt","fstype":"ext4","mountpoint":{mountpoint}}}]}},
                {{"path":"/dev/sdz2","type":"part","fstype":"ext4","mountpoint":null}}]}}"#
        ))
    }

    #[test]
    fn finds_the_container() {
        let d = encrypted("null");
        assert_eq!(d.container_of("/dev/mapper/v").unwrap().path, "/dev/sdz1");
        assert!(d.container_of("/dev/sdz2").is_none());
    }

    #[test]
    fn dropped_drives_are_disconnected() {
        let state = |s: &'static str| move |_: &str| Some(s.to_string());
        let orphan = [disk(r#"{"path":"/dev/mapper/v","type":"crypt","fstype":"ext4"}"#)];
        assert!(!connected(&orphan, "/dev/mapper/v", |_| None));
        let all = [encrypted("null")];
        assert!(connected(&all, "/dev/mapper/v", state("running\n")));
        assert!(connected(&all, "/dev/mapper/v", |_| None));
        assert!(!connected(&all, "/dev/mapper/v", state("offline\n")));
        assert!(!connected(&all, "/dev/gone", |_| None));
    }

    #[test]
    fn only_encrypted_usb_drives_skip_auth() {
        let mut d = encrypted("null");
        assert!(!needs_no_auth(&[d.clone()], "/dev/mapper/v"));
        d.tran = Some("usb".into());
        let all = [d];
        assert!(needs_no_auth(&all, "/dev/mapper/v"));
        assert!(needs_no_auth(&all, "/dev/sdz1"));
        assert!(!needs_no_auth(&all, "/dev/sdz2"));
    }

    #[test]
    fn usb_disks_are_removable() {
        let d = |tran, hotplug| {
            disk(&format!(r#"{{"path":"/dev/sdz","type":"disk","rm":false,"hotplug":{hotplug},"tran":"{tran}"}}"#))
        };
        assert!(d("usb", false).is_removable());
        assert!(d("sata", true).is_removable());
        assert!(!d("nvme", false).is_removable());
    }

    #[test]
    fn lists_what_is_in_use() {
        let used = |d: BlockDev| {
            let mut v = Vec::new();
            d.in_use(&mut v);
            v
        };
        assert_eq!(used(encrypted(r#""/run/v""#)), ["/run/v"]);
        assert_eq!(used(encrypted("null")), ["/dev/sdz1 (unlocked)"]);
        assert!(used(disk(r#"{"path":"/dev/sdz","type":"disk","fstype":"crypto_LUKS"}"#)).is_empty());
    }

    #[test]
    fn names_what_keeps_a_mount_busy() {
        let dir = std::env::temp_dir().join(format!("3la-holders-{}", std::process::id()));
        fs::create_dir_all(dir.join("sub")).unwrap();
        assert_eq!(holders(&dir), "");
        let mut child = Command::new("sleep").arg("30").current_dir(dir.join("sub")).spawn().unwrap();
        let found = holders(&dir);
        // A name that only starts the same is another folder.
        let other = holders(&dir.with_extension("x"));
        child.kill().unwrap();
        child.wait().unwrap();
        fs::remove_dir_all(&dir).unwrap();
        assert_eq!(found, format!("sleep ({})", child.id()));
        assert_eq!(other, "");
    }

    /// End-to-end against a throwaway LUKS image attached to a loop device:
    /// `LUKS_TEST_DEV=/dev/loopN LUKS_TEST_PW=... cargo test -- --ignored luks_cycle`
    #[test]
    #[ignore]
    fn luks_cycle() {
        let dev = std::env::var("LUKS_TEST_DEV").unwrap();
        assert!(dev.starts_with("/dev/loop"), "refusing to touch {dev}");
        let pw = Zeroizing::new(std::env::var("LUKS_TEST_PW").unwrap());

        let wrong = unlock_and_mount(&dev, &Zeroizing::new("definitely wrong".into()));
        assert!(matches!(wrong, Err(UnlockError::WrongPassword)), "{wrong:?}");

        let mp = unlock_and_mount(&dev, &pw).unwrap();
        assert_eq!(unlock_and_mount(&dev, &pw).unwrap(), mp);
        let clear = find(&dev).unwrap().children[0].path.clone();

        let file = std::fs::File::open(&mp).unwrap();
        assert!(release(&clear, "test", false).is_err());
        assert_eq!(mount_point(&clear).as_deref(), Some(mp.as_str()));
        drop(file);

        assert_eq!(release(&clear, "test", false).unwrap(), "test unmounted and locked");
        assert!(find(&dev).unwrap().children.is_empty());

        unlock_and_mount(&dev, &pw).unwrap();
        release(&clear_path(&dev), "test", true).unwrap();
        assert!(find(&dev).is_none_or(|d| d.children.is_empty()));
    }

    fn clear_path(dev: &str) -> String {
        find(dev).unwrap().children[0].path.clone()
    }
}
