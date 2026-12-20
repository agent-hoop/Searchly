# FastFind

FastFind is a lightweight desktop code-search application built with Rust and
Slint. It opens a project folder, discovers eligible source files, builds a
persistent search index, and lets you search and inspect matching lines without
changing the project files.

## Features

- Open any project folder
- Persistent local indexing with Tantivy and SQLite
- Live substring search
- Case-sensitive, whole-word, and regular-expression options
- Grouped file and line results
- Integrated file viewer
- Copy file path, open in the default editor, or reveal the file
- `.gitignore`-aware file discovery
- Binary-file and oversized-file filtering
- Incremental file-change monitoring

## Prerequisites

### All platforms

- Rust 1.75 or newer
- A graphical desktop session
- Internet access for the first `cargo` dependency build

Install Rust with:

```bash
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
```

Restart your terminal, or load Cargo's environment:

```bash
source "$HOME/.cargo/env"
```

Verify the toolchain:

```bash
rustc --version
cargo --version
```

### Linux

Slint's native GTK backend requires the GTK 3 development packages and X11
development libraries.

Ubuntu/Debian:

```bash
sudo apt update
sudo apt install -y \
  libgtk-3-dev \
  libxcb1-dev \
  libxcb-render0-dev \
  libxcb-shape0-dev \
  libxcb-xfixes0-dev \
  pkg-config
```

Fedora:

```bash
sudo dnf install gtk3-devel libxcb-devel pkgconf-pkg-config
```

### Windows

Install Rust using the standard [Rust installer](https://rustup.rs/) and make sure
Visual Studio Build Tools 2022 with the **Desktop development with C++** workload
are available. Open **Developer Command Prompt** or **PowerShell** before running
Cargo.

### macOS

Install the Xcode Command Line Tools:

```bash
xcode-select --install
```

## Download and Open the Project

If the source is in a Git repository:

```bash
git clone <repository-url>
cd Searchly
```

Or download the source archive and change into the extracted project directory,
where `Cargo.toml` is located.

## Run the App

### Debug mode

```bash
cargo run
```

The first run downloads and compiles dependencies, so it may take several
minutes.

### Release mode

```bash
cargo run --release
```

Release mode is slower to compile but provides better runtime performance.

### Build without launching

```bash
cargo build
```

The debug executable is generated at:

```text
target/debug/fastfind
```

Run it directly:

```bash
./target/debug/fastfind
```

On Windows:

```powershell
.\target\debug\fastfind.exe
```

## How to Use FastFind

1. Start FastFind.
2. Click **Open Folder** in the top-right corner.
3. Select the root folder of a project.
4. Wait for the indexing status at the bottom of the window to report that the
   workspace is ready.
5. Enter text in **Search in project**.
6. Read the results in the left panel:
   - File names are grouped under their relative paths.
   - Matching lines show their line numbers.
   - The status bar displays the number of matches and files.
7. Click a matching line to load the complete file in the viewer.
8. Use **Copy**, **Open**, or **Reveal** in the viewer toolbar.

### Search Options

| Option | Behavior |
| --- | --- |
| `Aa` | Toggle case-sensitive matching |
| `Word` | Match complete words instead of substrings |
| `.*` | Interpret the query as a regular expression |

Search queries are live: typing or changing an option updates the result set.
Invalid regular expressions are handled safely and do not crash the application.

### Viewer Actions

- **Copy** copies the selected file's absolute path to the clipboard.
- **Open** opens the file in the operating system's default application.
- **Reveal** opens the containing folder or reveals the file in the system
  explorer/finder.

## Indexing Behavior

FastFind stores workspace and index metadata outside the original project folder.
It does not edit or rewrite source files.

Index discovery respects `.gitignore` rules and skips:

- Binary file formats
- Files larger than the configured 5 MB limit
- Files containing binary zero bytes
- Files it cannot read as UTF-8 text

File changes can trigger workspace re-indexing. The repository currently uses a
bounded indexing and search setup; custom settings are available through the
application status or source configuration.

## Testing

Run the unit tests:

```bash
cargo test
```

Check code and UI compilation:

```bash
cargo check
```

Format the Rust source:

```bash
cargo fmt
```

## Troubleshooting

### Linux: missing GTK or X11 libraries

Install the packages listed in the Linux prerequisites, then run:

```bash
cargo clean
cargo run
```

### No folder-selection dialog

Run the application from a graphical desktop session. A folder dialog cannot
open in a headless shell or terminal-only environment.

### The app starts but no folder is shown

Make sure a readable folder was selected. Files denied by `.gitignore`, binary
files, files over 5 MB, or unreadable UTF-8 files are excluded.

### Search is slow

For a large project:

- Exclude generated directories with `.gitignore`
- Use a more specific search term
- Prefer a normal substring or whole-word search
- Run a release build with `cargo run --release`

### Clipboard or system-open errors

Clipboard and desktop integration vary by Linux distribution. Ensure a desktop
session and a supported clipboard/tool integration are active.
