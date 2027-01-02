# 3LA File Explorer

A Thunar-style file manager for Linux, written in Rust with a Qt 6 / QML UI
(via [cxx-qt](https://github.com/KDAB/cxx-qt)). Files and folders are drawn
with **JetBrainsMono Nerd Font** glyphs, and the whole UI follows your
[matugen](https://github.com/InioX/matugen) palette live.

![3LA File Explorer](docs/screenshot.png)

> **About the code:** roughly 60% of this project is hand-written. I used
> Claude AI to enhance and tidy up some areas. To be fair, I couldn't figure
> out the encryption feature myself, so I largely handed that part off to AI.

## Requirements

| | Arch package | Needed for |
|---|---|---|
| Rust ≥ 1.88 | `rust` / `rustup` | building |
| Qt 6 (base, declarative, svg, multimedia) | `qt6-base qt6-declarative qt6-svg qt6-multimedia` | the UI, video preview |
| C++ compiler | `base-devel` | the Qt glue in `cpp/` |
| GIO | `glib2` | open with / default apps, gvfs mounts |
| udisks2 | `udisks2` | unlock / mount / unmount / eject drives |
| lsblk | `util-linux` | device list |
| Nerd Font | `ttf-jetbrains-mono-nerd` | all icons and text |

Optional:

| Arch package | Enables |
|---|---|
| `libarchive` | extract / compress (`bsdtar`) |
| `fuse2` | running AppImages |
| `smbclient` | SMB network browsing (`smbclient`, `nmblookup`) |
| `gvfs-smb` | mounting SMB shares |
| `libsecret` | saving SMB passwords in the keyring (`secret-tool`) |
| `ffmpeg` | video thumbnails |
| `qt6-webengine` | PDF preview (ships Qt's PDF image plugin) |
| `udiskie` | unlocking and mounting drives as they are plugged in ([setup](#mounting-drives-automatically-udiskie)) |
| `matugen` | live theming (a built-in dark palette is used otherwise) |

Developed and tested on Arch Linux with Qt 6.12; other distributions should
work with the equivalent packages.

## Build & install

```sh
git clone https://github.com/ne0tt/3LA-FileExplorer.git
cd 3LA-FileExplorer
cargo run --release -- ~/some/folder   # try it; the start folder is optional
./install.sh                           # install for the current user
```

`install.sh` builds a release binary and installs:

- `~/.local/bin/3la-fileexplorer`
- `~/.local/share/applications/3LA-FileExplorer.desktop`
- the matugen template, if `~/.config/matugen/templates/` exists

To make it the default folder handler:

```sh
xdg-mime default 3LA-FileExplorer.desktop inode/directory
```

## Usage

```sh
3la-fileexplorer [location]
```

`location` can be a path (`~` is expanded), `trash:///`, `network:///` or an
`smb://host[/share[/path]]` URI. Without one it opens your home folder.

Press **F1** in the app for the keyboard shortcuts.

## Theming (matugen)

The palette has two parts:

- **Wallpaper colours.** Backgrounds, text, borders, the toolbar and the file
  icons use the Material 3 roles matugen generates from your wallpaper, so
  they change every time the wallpaper does.
- **Custom accent colours.** Highlights use two fixed colours that you choose,
  defined in matugen's `[config.custom_colors]`. They stay the same whatever
  the wallpaper, which gives the app a recognisable signature colour on top
  of the generated scheme.

| Colour | Used for |
|---|---|
| `accent` | selected files (solid when focused, 55% opacity otherwise), the current menu item, checked toolbar buttons, the active place in the side pane, text selection, dialog title bars |
| `accent2` | drag-and-drop targets, the "fair" step of the password-strength meter |

Text drawn on top of `accent` is black or white automatically, whichever
contrasts better, so any colour works: dark or light.

Red and green are not taken from the wallpaper. Dangerous dialogs (Move to
Trash, Delete, Empty Trash, Replace, Encrypt) get a red title bar and red
action button, and finished jobs turn green, using one fixed shade per
matugen `mode` so both stay readable in light and dark themes.

### Setup

The [`matugen/`](matugen/) folder has the template, a sample config
([`config.example.toml`](matugen/config.example.toml)) and a
[README](matugen/README.md) listing every key the app reads. In short, add
both colours and the template to `~/.config/matugen/config.toml`:

```toml
[config.custom_colors]
accent = { color = "#690005", blend = false }
accent2 = { color = "#b38000", blend = false }

[templates.3la-fileexplorer]
input_path = '~/.config/matugen/templates/3la-fileexplorer-colors.json'
output_path = '~/.config/3la-fileexplorer/colors.json'
```

- `color` is the colour you want, in hex. The values above are the defaults
  (deep red and amber); pick your own.
- `blend = false` keeps the colour exactly as written. With `blend = true`,
  matugen shifts its hue towards the wallpaper colour, so the accent changes
  slightly with every wallpaper.
- The template reads `accent_source` / `accent2_source`, the colour itself
  rather than one of the tonal variants matugen also generates for it.
- Both entries are required: if either is missing, matugen can't render the
  template.

The app watches `colors.json` and recolours instantly: no restart, no hook.
Without a `colors.json` it falls back to a built-in dark palette that uses the
same default accents. The role → UI mapping lives in `qml/Theme.qml`.

## Features

**Browsing**
- Icon, detailed list (sortable, resizable, configurable columns) and compact
  views, with zoom
- Tabs (middle-click a folder, crumb or place to open it in a new tab) and new windows
- Side pane: shortcuts (places, removable and internal drives with mount /
  unmount / lock / eject via udisks and usage bars, network mounts, bookmarks) or a
  folder tree that follows the current folder (Preferences ▸ View, or Ctrl+B /
  Ctrl+E as in Thunar)
- LUKS-encrypted drives: click a locked drive in the side pane to enter its
  password. Lock (button or right-click) unmounts and locks it but leaves it
  connected, so it can be unlocked again without replugging; Eject also powers
  the drive off, and says it is safe to remove only when every step worked. A
  drive in use stays mounted, and the message names what is using it. To be
  asked as soon as a drive is plugged in, add [udiskie](#mounting-drives-automatically-udiskie)
- Path bar that remembers deeper crumbs; Ctrl+L for an editable location with
  Tab completion
- Filter the current folder (Ctrl+F), show hidden files (Ctrl+H), live
  updates when folders change
- View mode, sort order and zoom remembered per folder
- Picture and video thumbnails (freedesktop thumbnail cache first, then a
  direct decode or ffmpeg frame grab); Space opens a quick preview of
  pictures, videos and PDFs

**File operations**
- Copy / cut / paste that interoperates with Thunar, Nautilus and Dolphin
- Background jobs with progress, ETA, cancel and queueing; replace / skip /
  keep-both conflict handling; moves across filesystems
- Drag & drop between views, tabs, the side pane, crumbs and other apps (move
  on the same filesystem, copy across; Ctrl copies, Ctrl+Shift links)
- Undo the last copy, move, rename, trash or create (Ctrl+Z)
- Trash: browse, restore, delete, empty; permanent delete with confirmation
- Create folders, empty files and documents from `~/Templates`; make link; duplicate
- Rubber-band and Ctrl / Shift selection, type-ahead find, select by pattern,
  invert selection

**Integration**
- Open with the default app, an Open With menu, and a chooser with a custom
  command and "set as default"
- Properties: type, size (computed in the background), dates, free space,
  owner / group, permission editing (optionally recursive)
- Archives: Extract Here, or compress to zip / tar.gz / tar.xz / tar.zst / tar
- AppImages (type 2): double-click runs an executable one and offers to make a
  downloaded one executable first; Make Executable, Extract (the squashfs is
  read in-process, the AppImage is never run to unpack it), and Add to /
  Remove from Launcher, which writes an `appimagekit_<md5>` entry and the
  bundled icon under `~/.local/share` pointing at the file where it lies.
  Running needs `fuse2`
- Password encryption in the [age](https://age-encryption.org) format: a file
  becomes `<name>.age`, a folder is locked into a `VAULT` file. Both can be
  decrypted with the standard `age -d` tool
- SMB network browsing: host discovery, share lists, mounting through gvfs,
  with optional keyring-saved passwords
- Open a terminal here (F4; uses `$TERMINAL`, otherwise the first of kitty,
  foot, alacritty, wezterm, konsole, xfce4-terminal, gnome-terminal, xterm)
- Link a terminal: follow a zsh's `cd`s and `cd` it along with the tab, from
  the picker (Shift+F4) or with `3LA-FE --link` (see below)
- Send To desktop or drives

**Preferences**: default view, grid spacing, folders first, hidden files,
thumbnails, font sizes, row stripes, dialog style, date format (presets,
relative or custom), single-click activation, tab bar, trash confirmation.

## Linking a terminal

3LA can follow a zsh session: a `cd` in the terminal moves the explorer, and
when the terminal is *linked* the explorer moves the terminal too. You can
link from either side, from the explorer's picker or with `3LA-FE` in the
shell.

### Setup

The shell side is [`data/3la-follow.zsh`](data/3la-follow.zsh). Copy it
somewhere and source it from `~/.zshrc`:

```sh
install -Dm644 data/3la-follow.zsh ~/.zsh/3la-follow.zsh
echo 'source ~/.zsh/3la-follow.zsh' >> ~/.zshrc
```

Shells that source it show as **2-way** in the picker and get the `3LA-FE`
command. Without it, a shell can't be followed at all.

### From the explorer

Shift+F4 (or the link button in the toolbar) opens the picker: **Off**,
**Any terminal**, or one specific zsh session. Sessions are listed from
`/proc` with their Hyprland window class, workspace, tty and title.

- **Any terminal**: a `cd` in any zsh moves the active tab there (one way).
- **A specific session** links it two-way (see below).
- On Hyprland the highlighted session's window flashes between its active
  and inactive border colour, so you can see which terminal it is. Follow,
  Cancel, closing the picker or highlighting another row restores it.
- When the highlighted row is what's followed now, **Follow** becomes
  **Unfollow** and turns following off.

### From the terminal

| Command | Effect |
|---|---|
| `3LA-FE --link` | link this shell (same as picking it with Shift+F4) and jump to its directory |
| `3LA-FE --unlink` | unlink this shell; refused if a different shell (or Any terminal) is followed |
| `3LA-FE -i` / `-d` / `-c` | switch the active tab to icon, detailed list or compact view |
| `3LA-FE -h` | list these commands |

`3LA-FE` exits 1 with a message if 3LA isn't running or the request is
refused, and 2 with the command list for an unknown option. Run it
directly, not inside `$(…)` or a pipeline: a subshell is a different
process, and the explorer links whichever process actually connected.

### While linked

- A `cd` in the shell moves the active tab, and moving the tab (clicking a
  folder, Back, path bar, side pane, switching tabs) `cd`s the shell.
- The shell changes directory at its prompt and keeps whatever you've
  half-typed. If a command is running, the newest folder is applied when the
  prompt returns.
- The link ends when you unlink, pick Off or another session, or the shell
  exits. `3LA-FE` and a shell exiting show a toast.
- Linking plays a relay click and a confirm tone; unlinking plays a click
  and a falling tone (`data/sounds/link.mp3`, `unlink.mp3`, embedded in the
  binary).

Off / Any is remembered across restarts; a linked session is not.

### How it works

| Socket | Direction | Messages |
|---|---|---|
| `$XDG_RUNTIME_DIR/3la-fileexplorer.sock` | shell / other programs → explorer | the `chpwd` hook sends `<pid>\t<$PWD>`; `3LA-FE` sends `!link`, `!unlink` or `!view <0-2>`, any program `!open <folder>`, and reads back `ok` or a reason |
| `$XDG_RUNTIME_DIR/3la-shell-<pid>.sock` | explorer → shell | `<dir>\0`, the directory to change to |

`!open` shows an existing folder (absolute path, one line) in the active tab, as
if you had clicked it: Back returns, and a linked shell follows. While a dialog is
open it only shows a toast. It never opens files.

The border flash uses Hyprland's per-window `inactive_border_color`
property (`hl.dsp.window.set_prop`); with the 3LA-MilSpec plugin the frame
follows that property too.

Security: both ends check that the peer runs as your user. The explorer uses
the kernel-reported pid of the sender, never one written in a message, so a
process can only link itself, and only the linked shell can unlink. Each
connection gets at most 500 ms. The hook only talks to sockets you own.

Only one window listens at a time: the first one opened. When it closes,
another open window takes over within a few seconds.

When the explorer exits (closing the window, or SIGTERM / SIGINT / SIGHUP,
which go through the same clean quit) it drops the link and any pending
`cd`, restores a flashing terminal border and removes its socket. After a
crash or SIGKILL the next start restores any border left lit
(`$XDG_RUNTIME_DIR/3la-lit-<pid>` records them), and a stale socket is
reclaimed.

## Mounting drives automatically (udiskie)

3LA mounts and unlocks drives when you click them; it doesn't react to one
being plugged in. [udiskie](https://github.com/coldfix/udiskie) can do that
part: it asks for the password of an encrypted drive when it is connected,
then mounts it. Both use udisks2, so they work side by side.

Install `udiskie` and create `~/.config/udiskie/config.yml`. This example
handles one encrypted drive and leaves all others for you to mount from 3LA:

```yaml
program_options:
  automount: true
  password_prompt: "builtin:gui"
device_config:
  - id_label: vault-luks   # the LUKS container
    automount: true
  - id_label: vault        # the filesystem inside it
    automount: true
  - automount: false       # everything else
```

Replace the labels with your own (`lsblk -o NAME,FSTYPE,LABEL`; unlock the
drive first to see the inner one). To automount every drive, leave out
`device_config`.

Then start `udiskie` with your session, for example in `hyprland.conf`:

```ini
exec-once = udiskie
```

- A drive udiskie mounts shows as mounted in the side pane within 10 seconds,
  or as soon as you switch to the 3LA window.
- If you close udiskie's password prompt, the drive stays locked. Click it in
  the side pane to unlock it there.
- Lock, Unmount and Eject in 3LA work the same whichever program mounted the drive.

## Configuration files

Everything lives in `~/.config/3la-fileexplorer/`:

| File | Contents |
|---|---|
| `settings.conf` | preferences and window state |
| `bookmarks` | side-pane bookmarks (GTK format; imported once from `~/.config/gtk-3.0/bookmarks`) |
| `folders.json` | per-folder view settings |
| `colors.json` | the palette written by matugen |

## Project layout

| Path | Purpose |
|---|---|
| `src/bridge/folder_model.rs` | `FolderModel`: list model, background listing, inotify updates, trash view |
| `src/bridge/file_ops.rs` | `FileOps`: job queue, worker thread, conflicts, undo |
| `src/bridge/system.rs` | `Sys`: apps, clipboard, bookmarks, devices, theme watching, properties |
| `src/fsutil.rs`, `src/icons.rs`, `src/apps.rs` | stat / sort / format helpers, Nerd Font icon map, `.desktop` / `gio` integration |
| `src/config.rs` | config paths, one-time migration, per-folder view store |
| `src/archive.rs`, `src/crypt.rs` | archive handling (`bsdtar`), age encryption of files and folder vaults |
| `src/appimage.rs` | AppImage detection, run, squashfs extraction, launcher integration |
| `src/smb.rs` | SMB discovery, share listing, gvfs mounting, keyring credentials |
| `src/terminals.rs` | follow-terminal socket, zsh session discovery (`/proc` + `hyprctl`) |
| `src/trashdir.rs` | trash listing that avoids triggering automounts |
| `src/udisks.rs` | drive listing (`lsblk`), LUKS unlock, mount, lock and power-off (`udisksctl`) |
| `cpp/native.cpp` | clipboard formats, MIME database, theme-icon and thumbnail image providers |
| `qml/` | the UI: `Main.qml`, `BrowserPane.qml`, views, side pane, `Mil*` dialog kit (MilSpec frames), `T*` themed controls |
| `fonts/` | Chakra Petch, the dialog title font (embedded in the binary) |
| `data/` | `.desktop` entry template, `3la-follow.zsh` zsh hook and `3LA-FE`, link/unlink sounds |
| `matugen/` | colour template, sample matugen config, theming key reference |

Run the tests with `cargo test`.

## Roadmap

Not implemented yet: split view, recursive search, bulk
rename, custom actions, PDF thumbnails, tab drag-reorder.

## Credits

- [Chakra Petch](https://github.com/m4rc1e/Chakra-Petch) © The Chakra Petch
  Project Authors, under the SIL Open Font License 1.1 (`fonts/OFL.txt`)
- Icons from [Nerd Fonts](https://www.nerdfonts.com)
