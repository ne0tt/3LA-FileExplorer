# matugen theming

| File | Purpose |
|---|---|
| `3la-fileexplorer-colors.json` | the template; matugen renders it to `~/.config/3la-fileexplorer/colors.json` |
| `config.example.toml` | a sample matugen config: the two custom colours and the template entry |

## Setup

1. Copy the template (or run `./install.sh`, which does it when the folder
   exists):

   ```sh
   install -Dm644 matugen/3la-fileexplorer-colors.json \
       ~/.config/matugen/templates/3la-fileexplorer-colors.json
   ```

2. Merge `[config.custom_colors]` and `[templates.3la-fileexplorer]` from
   `config.example.toml` into `~/.config/matugen/config.toml`.
3. Run matugen as usual (`matugen image <wallpaper>`). The app watches
   `colors.json` and recolours straight away, with no restart or post hook.

To try a palette without touching your own config:

```sh
matugen color hex "#b55d1f" -m light -c matugen/config.example.toml
```

That writes to the `output_path` in the example (your real `colors.json`);
edit the path first if you want to keep your current palette.

## Keys the app reads

`qml/Theme.qml` maps these keys to the UI. A missing key falls back to the
built-in dark palette, so a partial file still works.

| Key | Used for | Fallback |
|---|---|---|
| `mode` | `dark` or `light`; picks the danger/success shades | `dark` |
| `background` | views, side pane, dialog fill | `#0d1515` |
| `surface`, `surface_container_lowest` … `_highest` | window, fields, menus, cards | `#0d1515` … `#2e3636` |
| `on_surface`, `on_surface_variant` | text, dimmed text | `#dce4e3`, `#bacac9` |
| `primary` | focus rings, dialog frames, links, progress | `#b4fffe` |
| `primary_light` | file icons | `primary` |
| `primary_container`, `secondary`, `tertiary_container` | usage bars, chips, minor highlights | `#2decec`, `#98d1d0`, `#d5d0ff` |
| `source_color` | folder icons | `primary_container` |
| `outline`, `outline_variant` | faint text, borders | `#849493`, `#3b4949` |
| `main` | toolbar / chrome and dividers | `#0c3a3a` |
| `accent` | selection, dialog title bars, current menu item, checked buttons | `#690005` |
| `accent2` | drag-and-drop targets, "fair" password strength | `#b38000` |

The template also writes the other Material 3 roles (`on_primary`,
`error`, `inverse_surface`, …) so it can be reused, but the app doesn't need
them.

## Colours that don't come from matugen

Red for dangerous actions and green for success are fixed, with one shade per
`mode`, so they stay readable whatever the wallpaper:

| Role | Dark | Light | Used for |
|---|---|---|---|
| `danger` | `#ef5350` | `#c62828` | error text, destructive progress |
| `dangerFill` | `#d32f2f` | `#c62828` | title bars and buttons of Trash / Delete / Replace / Encrypt dialogs |
| `success` | `#66bb6a` | `#2e7d32` | finished jobs, decryption, strong passwords |
