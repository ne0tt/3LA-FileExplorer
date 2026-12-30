use std::fs::{self, File, OpenOptions, Permissions};
use std::io::{self, BufReader, Read, Write};
use std::os::unix::fs::{symlink, OpenOptionsExt, PermissionsExt};
use std::os::unix::process::CommandExt;
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use backhand::{FilesystemReader, InnerNode};
use md5::{Digest, Md5};

use crate::{apps, fsutil};

const SUFFIX: &str = ".appimage";
/// Cap on a .desktop file or icon read from an image.
const MAX_READ: u64 = 16 << 20;
/// A failure within this long of starting is reported as "failed to start".
const START_WINDOW: Duration = Duration::from_secs(10);

/// Name without its ".AppImage" suffix, or None.
pub fn stem(name: &str) -> Option<&str> {
    let cut = name.len().checked_sub(SUFFIX.len()).filter(|&n| n > 0)?;
    name.get(cut..)?.eq_ignore_ascii_case(SUFFIX).then(|| &name[..cut])
}

/// An ELF carrying the type 2 AppImage magic ("AI\x02" at byte 8).
pub fn is_appimage(p: &Path) -> bool {
    let mut h = [0u8; 11];
    // Opening a FIFO would block; only regular files qualify.
    fs::metadata(p).is_ok_and(|m| m.is_file())
        && File::open(p).and_then(|mut f| f.read_exact(&mut h)).is_ok()
        && h.starts_with(b"\x7fELF")
        && h[8..] == *b"AI\x02"
}

pub fn make_executable(p: &Path) -> io::Result<()> {
    let mode = fs::metadata(p)?.permissions().mode();
    fs::set_permissions(p, Permissions::from_mode(mode | (mode & 0o444) >> 2))
}

/// Starts the AppImage from its own folder in a new process group. A
/// non-zero exit soon after starting reaches `on_error` with its stderr.
pub fn run(p: &Path, on_error: impl FnOnce(String) + Send + 'static) -> Result<(), String> {
    let mut child = Command::new(p)
        .current_dir(p.parent().unwrap_or(Path::new("/")))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .process_group(0)
        .spawn()
        .map_err(|e| e.to_string())?;
    let started = Instant::now();
    // stderr is drained before waiting: a chatty app would block on a full pipe.
    std::thread::spawn(move || {
        let mut head = Vec::new();
        if let Some(mut e) = child.stderr.take() {
            let _ = (&mut e).take(4096).read_to_end(&mut head);
            let _ = io::copy(&mut e, &mut io::sink());
        }
        let Ok(status) = child.wait() else { return };
        if !status.success() && started.elapsed() < START_WINDOW {
            let msg = String::from_utf8_lossy(&head).trim().to_owned();
            on_error(if msg.is_empty() { format!("AppImage failed to start ({status})") } else { msg });
        }
    });
    Ok(())
}

/// The squashfs follows the ELF runtime, which ends with its section headers.
fn squashfs_offset(f: &mut File) -> io::Result<u64> {
    let mut h = [0u8; 64];
    f.read_exact(&mut h)?;
    let le = h[5] == 1;
    let num = |at: usize, len: usize| {
        let b = &h[at..at + len];
        let fold = |a: u64, x: &u8| a << 8 | u64::from(*x);
        if le { b.iter().rev().fold(0, fold) } else { b.iter().fold(0, fold) }
    };
    let (shoff, entsize, count) = match h[4] {
        1 => (num(0x20, 4), num(0x2e, 2), num(0x30, 2)),
        2 => (num(0x28, 8), num(0x3a, 2), num(0x3c, 2)),
        _ => return Err(io::Error::new(io::ErrorKind::InvalidData, "unknown ELF class")),
    };
    Ok(shoff.saturating_add(entsize * count))
}

fn open(p: &Path) -> Result<FilesystemReader<'static>, String> {
    if !is_appimage(p) {
        return Err("not a type 2 AppImage".into());
    }
    let mut f = File::open(p).map_err(|e| e.to_string())?;
    let offset = squashfs_offset(&mut f).map_err(|e| e.to_string())?;
    FilesystemReader::from_reader_with_offset(BufReader::new(f), offset).map_err(|e| e.to_string())
}

/// `full` below the image root; None for the root or anything stepping outside it.
fn relative(full: &Path) -> Option<PathBuf> {
    let mut out = PathBuf::new();
    for c in full.components() {
        match c {
            Component::RootDir | Component::CurDir => {}
            Component::Normal(n) => out.push(n),
            _ => return None,
        }
    }
    (!out.as_os_str().is_empty()).then_some(out)
}

/// Unpacks the image into the existing folder `dest`. `tick(entry, done, total)`
/// gets uncompressed bytes written and returns false to cancel, which yields
/// Err(""). Symlinks are made last, so no write can pass through one, and
/// set-id bits are dropped.
pub fn extract(p: &Path, dest: &Path, mut tick: impl FnMut(&Path, u64, u64) -> bool) -> Result<(), String> {
    let image = open(p)?;
    let total = image
        .files()
        .map(|n| match &n.inner {
            InnerNode::File(f) => f.file_len() as u64,
            _ => 0,
        })
        .sum();
    let (mut done, mut dirs, mut links) = (0, Vec::new(), Vec::new());
    let mut buf = vec![0; 1 << 20];
    for node in image.files() {
        let Some(rel) = relative(&node.fullpath) else { continue };
        let target = dest.join(&rel);
        let mode = u32::from(node.header.permissions) & 0o777;
        let at = |e: io::Error| format!("{}: {e}", rel.display());
        match &node.inner {
            InnerNode::Dir(_) => {
                fs::create_dir_all(&target).map_err(at)?;
                dirs.push((target, mode));
            }
            InnerNode::File(file) => {
                if !tick(&rel, done, total) {
                    return Err(String::new());
                }
                if let Some(parent) = target.parent() {
                    fs::create_dir_all(parent).map_err(at)?;
                }
                let mut out = OpenOptions::new()
                    .write(true)
                    .create_new(true)
                    .mode(0o600)
                    .open(&target)
                    .map_err(at)?;
                let mut r = image.file(file).reader();
                loop {
                    let n = r.read(&mut buf).map_err(at)?;
                    if n == 0 {
                        break;
                    }
                    out.write_all(&buf[..n]).map_err(at)?;
                    done += n as u64;
                    if !tick(&rel, done, total) {
                        return Err(String::new());
                    }
                }
                fs::set_permissions(&target, Permissions::from_mode(mode)).map_err(at)?;
            }
            InnerNode::Symlink(s) => links.push((rel, target, s.link.clone())),
            _ => {}
        }
    }
    for (rel, target, link) in links {
        symlink(&link, &target).map_err(|e| format!("{}: {e}", rel.display()))?;
    }
    // Deepest first, so a read-only folder is locked only after its contents.
    for (dir, mode) in dirs.iter().rev() {
        let _ = fs::set_permissions(dir, Permissions::from_mode(*mode));
    }
    Ok(())
}

/// `link` (found at `at`) as an absolute path inside the image.
fn resolve(at: &Path, link: &Path) -> PathBuf {
    let joined = at.parent().unwrap_or(Path::new("/")).join(link);
    let mut out = PathBuf::from("/");
    for c in joined.components() {
        match c {
            Component::Normal(n) => out.push(n),
            Component::ParentDir => {
                out.pop();
            }
            _ => {}
        }
    }
    out
}

/// Contents of `path` in the image, following symlinks within it.
fn read_file(image: &FilesystemReader, path: &Path) -> Option<Vec<u8>> {
    let mut path = path.to_path_buf();
    for _ in 0..8 {
        let node = image.files().find(|n| n.fullpath == path)?;
        match &node.inner {
            InnerNode::File(f) => {
                let mut v = Vec::new();
                image.file(f).reader().take(MAX_READ).read_to_end(&mut v).ok()?;
                return Some(v);
            }
            InnerNode::Symlink(s) => path = resolve(&path, &s.link),
            _ => return None,
        }
    }
    None
}

fn data_home() -> PathBuf {
    dirs::data_dir().unwrap_or_else(|| fsutil::home().join(".local/share"))
}

fn apps_dir() -> PathBuf {
    data_home().join("applications")
}

fn icons_dir() -> PathBuf {
    data_home().join("icons/hicolor")
}

/// Per-file id, as AppImageLauncher names its entries: md5 of the file URI.
fn key(p: &Path) -> String {
    let p = fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
    format!("{:x}", Md5::digest(fsutil::path_to_uri(&p.to_string_lossy())))
}

fn entries(dir: &Path, prefix: &str) -> Vec<PathBuf> {
    let Ok(rd) = fs::read_dir(dir) else { return Vec::new() };
    rd.flatten()
        .filter(|d| d.file_name().to_string_lossy().starts_with(prefix))
        .map(|d| d.path())
        .collect()
}

pub fn is_integrated(p: &Path) -> bool {
    !entries(&apps_dir(), &format!("appimagekit_{}-", key(p))).is_empty()
}

/// Adds a launcher entry, with the bundled icon, that runs `p` where it lies.
pub fn integrate(p: &Path) -> Result<(), String> {
    let image = open(p)?;
    let (name, text) = image
        .files()
        .filter(|n| n.fullpath.parent() == Some(Path::new("/")))
        .filter_map(|n| n.fullpath.file_name()?.to_str().filter(|s| s.ends_with(".desktop")))
        .find_map(|name| {
            let data = read_file(&image, &Path::new("/").join(name))?;
            Some((name.to_owned(), String::from_utf8(data).ok()?))
        })
        .ok_or("the AppImage has no .desktop file")?;
    unintegrate(p)?;
    let key = key(p);
    let icon = desktop_value(&text, "Icon").and_then(|i| install_icon(&image, i, &key));
    let dir = apps_dir();
    let file = dir.join(format!("appimagekit_{key}-{name}"));
    fs::create_dir_all(&dir)
        .and_then(|()| fs::write(&file, rewrite(&text, p, &key, icon.as_deref())))
        .map_err(|e| format!("{}: {e}", file.display()))?;
    refresh();
    Ok(())
}

/// Removes what `integrate` added for `p`.
pub fn unintegrate(p: &Path) -> Result<(), String> {
    let key = key(p);
    let mut files = entries(&apps_dir(), &format!("appimagekit_{key}-"));
    if let Ok(rd) = fs::read_dir(icons_dir()) {
        for d in rd.flatten() {
            files.extend(entries(&d.path().join("apps"), &format!("appimagekit_{key}_")));
        }
    }
    let changed = !files.is_empty();
    for f in files {
        fs::remove_file(&f).map_err(|e| format!("{}: {e}", f.display()))?;
    }
    if changed {
        refresh();
    }
    Ok(())
}

fn refresh() {
    if !apps::which("update-desktop-database") {
        return;
    }
    let child = Command::new("update-desktop-database")
        .arg(apps_dir())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
    if let Ok(c) = child {
        apps::reap(c, |_| {});
    }
}

fn desktop_value<'a>(text: &'a str, key: &str) -> Option<&'a str> {
    let mut in_entry = false;
    for line in text.lines().map(str::trim) {
        if line.starts_with('[') {
            in_entry = line == "[Desktop Entry]";
        } else if let Some((k, v)) = line.split_once('=').filter(|_| in_entry) {
            if k.trim() == key {
                return Some(v.trim()).filter(|v| !v.is_empty());
            }
        }
    }
    None
}

/// Copies the image's icon for `icon` (an Icon= value) into the user's
/// hicolor theme; returns the installed file.
fn install_icon(image: &FilesystemReader, icon: &str, key: &str) -> Option<PathBuf> {
    let name = Path::new(icon).file_stem()?.to_str()?;
    let mut sized: Vec<(u32, PathBuf)> = image
        .files()
        .filter_map(|n| {
            let rest = n.fullpath.to_str()?.strip_prefix("/usr/share/icons/hicolor/")?;
            let (size, file) = rest.split_once('/')?;
            let px = size.split_once('x')?.0.parse().ok()?;
            (file == format!("apps/{name}.png")).then(|| (px, n.fullpath.clone()))
        })
        .collect();
    sized.sort_by(|a, b| b.0.cmp(&a.0));
    let candidates = [
        format!("/{name}.svg"),
        format!("/{name}.png"),
        format!("/usr/share/icons/hicolor/scalable/apps/{name}.svg"),
    ];
    let candidates = candidates
        .iter()
        .map(PathBuf::from)
        .chain(sized.into_iter().map(|(_, p)| p))
        .chain([PathBuf::from("/.DirIcon")]);
    for c in candidates {
        let Some(data) = read_file(image, &c) else { continue };
        let Some((size, ext)) = icon_kind(&data) else { continue };
        let dir = icons_dir().join(size).join("apps");
        let file = dir.join(format!("appimagekit_{key}_{name}.{ext}"));
        if fs::create_dir_all(&dir).and_then(|()| fs::write(&file, &data)).is_ok() {
            return Some(file);
        }
    }
    None
}

/// (hicolor size folder, extension) for PNG or SVG data.
fn icon_kind(data: &[u8]) -> Option<(String, &'static str)> {
    if data.starts_with(b"\x89PNG\r\n\x1a\n") && data.len() >= 24 {
        let w = u32::from_be_bytes(data[16..20].try_into().ok()?);
        let h = u32::from_be_bytes(data[20..24].try_into().ok()?);
        return Some((format!("{w}x{h}"), "png"));
    }
    let head = String::from_utf8_lossy(&data[..data.len().min(64 << 10)]);
    head.contains("<svg").then(|| ("scalable".to_owned(), "svg"))
}

/// The image's .desktop file, pointed at `p` and the installed icon.
fn rewrite(text: &str, p: &Path, key: &str, icon: Option<&Path>) -> String {
    let program = exec_program(p);
    let mut out = String::new();
    let mut in_entry = false;
    for line in text.lines() {
        let t = line.trim();
        if t.starts_with('[') {
            in_entry = t == "[Desktop Entry]";
            out.push_str(line);
            out.push('\n');
            if in_entry {
                out.push_str(&format!("TryExec={}\n", p.to_string_lossy().replace('\\', "\\\\")));
                out.push_str(&format!("X-AppImage-Identifier={key}\n"));
                if let Some(i) = icon {
                    out.push_str(&format!("Icon={}\n", i.display()));
                }
            }
            continue;
        }
        match t.split_once('=').map(|(k, v)| (k.trim(), v)) {
            Some(("Exec", v)) => {
                out.push_str("Exec=");
                out.push_str(&swap_program(v, &program));
                out.push('\n');
            }
            Some(("TryExec" | "X-AppImage-Identifier" | "DBusActivatable", _)) if in_entry => {}
            Some(("Icon", _)) if in_entry && icon.is_some() => {}
            _ => {
                out.push_str(line);
                out.push('\n');
            }
        }
    }
    out
}

/// `p` as an Exec program: quoted when needed, then escaped for the key file.
fn exec_program(p: &Path) -> String {
    let s = p.to_string_lossy();
    let reserved = |c: char| c.is_whitespace() || "\"'\\><~|&;$*?#()`".contains(c);
    let arg = if s.contains(reserved) {
        let mut q = String::from('"');
        for c in s.chars() {
            if "\"`$\\".contains(c) {
                q.push('\\');
            }
            q.push(c);
        }
        q.push('"');
        q
    } else {
        s.into_owned()
    };
    arg.replace('\\', "\\\\").replace('%', "%%")
}

/// An Exec value with its program replaced by `program`.
fn swap_program(value: &str, program: &str) -> String {
    let v = value.trim_start();
    let rest = match v.strip_prefix('"') {
        Some(q) => q.find('"').map_or("", |i| &q[i + 1..]),
        None => v.find(char::is_whitespace).map_or("", |i| &v[i..]),
    };
    format!("{program}{rest}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stems() {
        assert_eq!(stem("Obsidian-1.5.AppImage"), Some("Obsidian-1.5"));
        assert_eq!(stem("x.appimage"), Some("x"));
        assert_eq!(stem(".AppImage"), None);
        assert_eq!(stem("notes.txt"), None);
        assert_eq!(stem("é"), None);
    }

    #[test]
    fn programs() {
        assert_eq!(swap_program("AppRun %U", "/a/b"), "/a/b %U");
        assert_eq!(swap_program("\"my app\" --x %f", "/a"), "/a --x %f");
        assert_eq!(swap_program("obsidian", "/a"), "/a");
        assert_eq!(exec_program(Path::new("/opt/x.AppImage")), "/opt/x.AppImage");
        assert_eq!(exec_program(Path::new("/my apps/$x 100%")), r#""/my apps/\\$x 100%%""#);
    }

    /// A fake runtime (ELF header whose section table ends at byte 64) + squashfs.
    fn fixture(dir: &Path) -> PathBuf {
        use backhand::{FilesystemWriter, NodeHeader};
        let mut elf = [0u8; 64];
        elf[..4].copy_from_slice(b"\x7fELF");
        (elf[4], elf[5]) = (2, 1);
        elf[8..11].copy_from_slice(b"AI\x02");
        elf[0x28] = 64;
        let mut png = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR".to_vec();
        png.extend([0, 0, 0, 64, 0, 0, 0, 64]);
        let desktop = b"[Desktop Entry]\nType=Application\nName=Demo\nExec=demo %U\nIcon=demo\nTryExec=demo\n";
        let h = |mode| NodeHeader::new(mode, 0, 0, 0);
        let mut w = FilesystemWriter::default();
        w.push_file(&desktop[..], "demo.desktop", h(0o644)).unwrap();
        w.push_file(&png[..], "demo.png", h(0o644)).unwrap();
        w.push_symlink("demo.png", ".DirIcon", h(0o777)).unwrap();
        w.push_dir_all("usr/bin", h(0o755)).unwrap();
        w.push_file(&b"#!/bin/sh\n"[..], "usr/bin/demo", h(0o4755)).unwrap();
        w.push_symlink("/etc", "usr/escape", h(0o777)).unwrap();
        let p = dir.join("Demo.AppImage");
        let mut f = File::create(&p).unwrap();
        f.write_all(&elf).unwrap();
        w.write_with_offset(&mut f, 64).unwrap();
        p
    }

    #[test]
    fn extracts() {
        let dir = std::env::temp_dir().join(format!("3la-appimage-{}", std::process::id()));
        fs::create_dir_all(dir.join("out")).unwrap();
        let p = fixture(&dir);
        assert!(is_appimage(&p));
        extract(&p, &dir.join("out"), |_, _, _| true).unwrap();
        let out = dir.join("out");
        assert_eq!(fs::read(out.join("usr/bin/demo")).unwrap(), b"#!/bin/sh\n");
        assert_eq!(fs::metadata(out.join("usr/bin/demo")).unwrap().permissions().mode() & 0o7777, 0o755);
        assert_eq!(fs::read_link(out.join("usr/escape")).unwrap(), PathBuf::from("/etc"));
        assert!(fs::symlink_metadata(out.join(".DirIcon")).unwrap().is_symlink());
        assert_eq!(extract(&p, &dir.join("out"), |_, _, _| false), Err(String::new()));

        let image = open(&p).unwrap();
        assert_eq!(read_file(&image, Path::new("/.DirIcon")).unwrap().len(), 24);
        let text = String::from_utf8(read_file(&image, Path::new("/demo.desktop")).unwrap()).unwrap();
        let entry = rewrite(&text, Path::new("/opt/Demo.AppImage"), "k", Some(Path::new("/i/demo.png")));
        assert_eq!(
            entry,
            "[Desktop Entry]\nTryExec=/opt/Demo.AppImage\nX-AppImage-Identifier=k\nIcon=/i/demo.png\n\
             Type=Application\nName=Demo\nExec=/opt/Demo.AppImage %U\n"
        );
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn resolves_links() {
        assert_eq!(resolve(Path::new("/.DirIcon"), Path::new("usr/share/a.png")), PathBuf::from("/usr/share/a.png"));
        assert_eq!(resolve(Path::new("/a/b/c"), Path::new("../../x")), PathBuf::from("/x"));
        assert_eq!(resolve(Path::new("/a"), Path::new("../../../etc/passwd")), PathBuf::from("/etc/passwd"));
        assert_eq!(relative(Path::new("/usr/../x")), None);
        assert_eq!(relative(Path::new("/")), None);
    }
}
