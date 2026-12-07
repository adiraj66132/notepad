<img src="assets/notepad-256.png" width="72" alt="Notepad icon" align="left">

# Notepad

A small, fast plain-text editor for Windows, written in Rust with egui/eframe.

## Features

- New / Open / Save / Save As, recent files, drag-and-drop, and opening a file
  passed on the command line (`notepad.exe path\to\file.txt`)
- Works with any text file extension; the extension is shown in the status bar
  and used to suggest a default extension when saving
- Preserves the original encoding (UTF-8, UTF-8 BOM, UTF-16 LE/BE, and legacy
  encodings via charset detection) and line endings (CRLF / LF / CR) on save
- Atomic saves (temporary file + rename)
- Warnings for very large files (> 20 MB) and files that look binary
- Undo/redo, find/replace (with match count and repeat via F3 / Shift+F3),
  go-to-line, and select all
- Word wrap, line-number gutter (when wrap is off), zoom, and light/dark/system
  theme
- Status bar with line/column, selection and character counts, file kind,
  encoding, line endings, and wrap state
- **Vim mode** (opt-in): toggle with `Alt+V`. Core modal editing — normal,
  insert, visual and visual-line modes; `h j k l w b e 0 ^ $ gg G`, counts,
  `i a I A o O`, `x X`, `dd dw d$ d0 dh dl dj dk`, `yy yw p P`, `u` and
  `Ctrl+R`, visual `d y c x`, and a block cursor in command mode
- **Language server (LSP) support**: when a server for the file type is
  installed (`rust-analyzer`, `pyright-langserver`, `clangd`, `gopls`, ...) the
  app connects to it automatically and shows squiggly diagnostics (errors and
  warnings in the status bar), hover documentation, and completions
  (`Ctrl+Space`)
- Remembers window size/position, theme, zoom, wrap preference, last folder, and
  recent files in `%APPDATA%\Notepad\settings.json`

## Keyboard shortcuts

| Shortcut | Action |
| --- | --- |
| `Ctrl+N` | New |
| `Ctrl+O` | Open |
| `Ctrl+S` | Save |
| `Ctrl+Shift+S` | Save As |
| `Ctrl+W` | Close |
| `Ctrl+F` | Find |
| `Ctrl+H` | Replace |
| `F3` / `Shift+F3` | Find next / previous |
| `Ctrl+G` | Go to line |
| `Ctrl++` / `Ctrl+-` / `Ctrl+0` | Zoom in / out / reset |
| `Ctrl+Z` / `Ctrl+Y` | Undo / redo |
| `Ctrl+A` | Select all |
| `Alt+V` | Toggle Vim mode |
| `Ctrl+Space` | LSP completion |

In Vim mode, `Alt+V` still toggles the mode off. `Esc` returns to normal mode;
`Ctrl+Z` and `Ctrl+R` undo/redo. Common motions and operators: `h j k l`,
`w b e`, `0 ^ $`, `gg G`, `i a I A o O`, `x`, `dd yy dw d$ d0`, `p P`, and
visual mode via `v` / `V`.

Pressing `:` opens a Vim-style command line:

| Command | Action |
| --- | --- |
| `:w` | Save |
| `:wq` / `:x` | Save and close |
| `:q` | Close (asks about unsaved changes) |
| `:q!` | Close without saving |
| `:wq!` | Save and close unconditionally |

`Esc` cancels the command line; an unknown command shows `E492` in the status bar.

### LSP servers

Notepad spawns the server via `PATH`; no server is bundled. Supported languages
and their servers:

| File type | Server |
| --- | --- |
| Rust (`.rs`) | `rust-analyzer` |
| Python (`.py`) | `pyright-langserver` (fallback: `pylsp`) |
| TypeScript / JavaScript | `typescript-language-server` |
| C (`c`/`.h`) | `clangd` |
| C++ (`.cpp`, `.hpp`, …) | `clangd` |
| Go (`.go`) | `gopls` |

## Download and install

Two ways to get Notepad:

- **Portable zip** — extract `notepad.exe` anywhere and run it. No install
  needed. Build it yourself with `scripts/package.ps1`, or grab the asset from
  the **Releases** page of this repository (created automatically when a
  `v*` tag is pushed).
- **Installer wizard** — `packaging/notepad.iss` is a ready-to-use
  [Inno Setup](https://jrsoftware.org/isinfo.php) script. Compile it with
  `iscc packaging\notepad.iss` to produce `dist\NotepadSetup-<version>.exe`,
  a standard Windows setup wizard with Start Menu shortcuts, a desktop icon
  and an uninstaller.

## Build and run

```powershell
cargo run --release -- samples\sample.rs
```

The release executable is `target\release\notepad.exe`. It uses the Windows GUI
subsystem, so it starts without a console window. It is a single self-contained
executable; no installer or runtime is required.

## License

MIT — see [LICENSE](LICENSE). Notepad is built with free and open-source
software; the About dialog lists the components and their licenses.

## Tests

```powershell
cargo test
cargo clippy --all-targets -- -D warnings
```

## Not in v0.1

Syntax highlighting, tabbed documents, printing, installer/file associations,
autosave/backups, and session restore.
