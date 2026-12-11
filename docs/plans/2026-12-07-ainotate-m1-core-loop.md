# ainotate M1 — Core Loop Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Build the core loop. A native menu-bar app opens a review Chrome. Hyper+A freezes the screen; the user frames a crop and saves a note carrying page context. Agents read and resolve those notes over MCP. `ainotate install` wires up Claude Code and Codex.

**Architecture:** One Rust binary, `ainotate`, inside `ainotate.app`.
- **App mode** (AppKit through `objc2`) owns the hotkeys, the ScreenCaptureKit captures, the DevTools connection to the review Chrome, the overlay, and the notes store.
- **Client modes** (`mcp`, `review`) talk to the app through a Unix socket using JSON lines.
- Pure logic is unit-tested: note format, store, imaging, IPC, review lifecycle, MCP mapping, install, and coordinate geometry.
- Platform pieces (Chrome, capture, AppKit) get `#[ignore]` integration tests plus manual acceptance steps.

**Tech Stack:** Rust 1.100. `objc2` 0.6 with `objc2-app-kit`, `objc2-foundation`, `objc2-core-graphics`, `objc2-service-management` 0.3 and `dispatch2`. `screencapturekit` 12 (feature `macos_15_2`). `global-hotkey` 0.11 (Carbon). `tokio` 1 and `tokio-tungstenite` 0.30. `rmcp` 3. `clap` 4. `serde_yaml_ng` 0.10. `image` 0.25 (png only). `jiff`.

**Spec:** `docs/specs/2026-12-06-ainotate-design.md`. Diagrams: `docs/diagrams/ainotate-architecture.md`.

**Milestones.** This is Plan 1 of 4. Each later plan gets written after the previous one ships:
- **Plan 2:** Notes window B and the verify loop: after-screenshots, ✓/✗, re-crop, delete, "Open notes ⌘L".
  The [native review workspace plan](2026-12-08-native-review-workspace.md) records the approved delivery order and local WebKit direction.
- **Plan 3:** Motion: `SCStream` ring buffer, instant freeze from the stream, Hyper+R replay strip / mp4 / animation log, Hyper+F rAF-gate pause, pausing during framing.
- **Plan 4:** Context depth: React/Next source mapping, Hyper+P full page, viewport calibration for docked DevTools, emulation capture.

**M1 limitations, by design:**
- No notes window. Revise by editing `note.md` until Plan 2.
- Freezing uses a one-shot capture.
- Source links for Astro only.
- Menu-started reviews default to the inbox. The reviewer can choose a project folder.

## Delivery record · 2026-12-07

The signed app, CLI, and four MCP tools are installed. All 95 default tests and eight opt-in tests against isolated Chrome profiles passed. Both agent registrations and byte-for-byte install/uninstall on the existing global files passed. Claude Code and Codex each fixed two notes captured from the Studio North page, then persisted their summaries. The source fixture and user projects were untouched by those edits.

| Acceptance item | Evidence |
| --- | --- |
| Capture host, Task 11 | The optional Cargo-host capture test reported missing Screen Recording permission. The signed app exercised the same capture path on the local fixture, Finder, and detached DevTools. |
| Native shell, Task 12 | Observed live socket startup, project rooting, tab reuse, the menu count, and review shutdown. Switching and declining pass the review-manager tests. The menu-driven Cancel was not independently confirmed on the shared desktop. |
| Overlay, Task 13 | Exercised hover, element snapping, a second note from one freeze, parent/child keys, presets, viewport, jitter, drag, Escape, and focus restoration. Saved PNGs and Markdown confirmed the crop, context outline, Astro line, and hover transform. Finder and detached DevTools produced pixels-only notes. An offscreen AppKit check verified the rendered source and URL chips, the 8 pt gap, and native field growth from 20 to 66 pt across four lines. |
| Budgets, Task 14 | The signed-size, idle-memory, loopback-network, and median-freeze checks passed. One live snap exceeded 16 ms. The final incremental repaint passed pixel-equivalence checks at 1× and 2× and improved offscreen rendering. End-to-end snap latency after the repaint change has not been remeasured. |

**UX refinement approved on 2026-12-07.** The reviewer asked to resize selections made with 1, 2 and 3. Edges and corners now adjust a draft on the frozen display. “Start review…” offers an optional project folder and defaults to Inbox each time. “Show Notes in Finder” opens the current or most recent review’s notes. See the [M1 review flow](../diagrams/2026-12-07-m1-review-flow.md).

All 98 default tests passed. Offscreen AppKit checks used the preset keys, resized each selection, continued typing, and saved notes. The PNG dimensions and context outlines matched the final crop. The same checks exercised folder selection, cancellation and the Finder destination across review changes. The native picker response and Finder launch were simulated to keep the desktop free. The signed app was reinstalled and answered a socket ping after relaunch.

[Setup, shortcuts, and measured results](../../README.md)

**Menu bar fix approved on 2026-12-07.** On this Mac, Thaw marked the home-folder installation as stranded. After moving the signed bundle to `/Applications/ainotate.app`, an accessibility hit test identified ainotate’s `◎` button on the menu bar. The app answered a socket ping. A signed rebuild updated the shared copy through the old path. Claude Code and Codex both pointed at the working CLI, which listed all four MCP tools.

## Global Constraints

- **Platform:** macOS 15.2+ APIs. Developed on macOS 27.0.1, Apple Silicon. No Accessibility permission. Only Screen Recording, granted to `ainotate.app`.
- **Bundle:** `ainotate.app`, bundle id `dev.ainotate.app`, `LSUIElement` true (no Dock icon).
- **Signing:** sign every build with the keychain's `Apple Development` identity.
- **Launching the app:** the app process is only ever started through LaunchServices (`open -g -a`), never as a child of a terminal or agent. That keeps TCC responsibility with the app.
- **Socket:** `~/.ainotate/ainotate.sock` (override with `AINOTATE_SOCKET`). Home `~/.ainotate` (override with `AINOTATE_HOME`). Review Chrome profile `~/.ainotate/chrome-profile`. Inbox `~/.ainotate/inbox`.
- **Review Chrome:** `/Applications/Google Chrome.app/Contents/MacOS/Google Chrome` with exactly `--user-data-dir=<profile>`, `--remote-debugging-port=0`, `--no-first-run`, `--no-default-browser-check` and the URL. Read the port and path from `<profile>/DevToolsActivePort`.
- **Hotkeys:** Hyper = ⌃⌥⇧⌘. Hyper+A annotate, Hyper+S full screen. Registered only while a review is active.
- **Notes:** `<root>/.ainotate/notes/NNNN/` (4-digit zero-padded id) containing `note.md`, `crop.png`, `context.png` and `viewport.png`. Closed notes go to `<root>/.ainotate/archive/`. `<root>/.ainotate/state.json` holds `{"next_id": N}`. Add `.ainotate/` to `.git/info/exclude` when the root is a git repo. The app is the only writer.
- **Agent images:** long edge ≤ 1568 px. `get_note` returns at most 3 images. Never send `structuredContent` alongside images.
- **MCP tools** return quickly and never wait for the user (Codex `tool_timeout_sec` is 60).
- **Budgets:**
  - idle RSS < 40 MB
  - hotkey to overlay visible < 100 ms
  - element snap < 16 ms per move
  - bundle < 15 MB
  - network: localhost only
- **Code style:** comments explain *why*, not *what*.
- **Commits:** Conventional Commits, staging only named files, no attribution trailers.

## Review Focus

1. **The cursor is over a review-Chrome window that isn't the page**, such as undocked DevTools or a second Chrome window. Expected: the note treats it as pixels-only and never maps the cursor into the page. Covered by `page_for_window_ignores_non_page_windows` (Task 10).
2. **An agent passes a subdirectory of the repo as `project_dir`.** Expected: same store as the repo root; no stray `.ainotate/` in the subdirectory. Covered by `project_root_of_subdir_is_repo_root` (Task 4) and `subdir_project_dir_maps_to_repo_root` (Task 6).
3. **The user's note text contains `## Agent`, `## Follow-ups` or `---` lines.** Expected: `note.md` round-trips the text exactly. Covered by `roundtrips_text_with_reserved_headings` (Task 2).
4. **A global instruction file has hand-edited or mismatched `ainotate` markers.** Expected: install refuses with a clear error and leaves the file untouched. Covered by `mismatched_markers_refused` (Task 8).
5. **Tiny drags and crops at the display edge.** A click jitter must not become a 2×1 crop; a preset near a corner must stay on screen; the note box must stay visible. Covered by the geometry tests in Task 13.

---

## File Structure

```
Cargo.toml
bundle/Info.plist                 app bundle plist
scripts/bundle.sh                 build, assemble, sign and update the installed bundle
README.md
src/main.rs                       dispatch Cli → app / review / mcp / install / uninstall
src/lib.rs                        module tree
src/cli.rs                        clap types, normalize_url
src/paths.rs                      Paths (home, socket, profile, inbox)
src/geom.rs                       Rect (f64 points/CSS px), shared by store, chrome, overlay
src/store/mod.rs                  NoteStore
src/store/note.rs                 Note model + note.md parse/render
src/store/project.rs              project_root, ensure_git_exclude
src/imaging.rs                    crop, fit, outline, prepare → PreparedImages
src/ipc/mod.rs                    Request, Reply, IpcError, ErrorCode, Origin, Handler
src/ipc/server.rs                 serve()
src/ipc/client.rs                 Client, connect_or_launch, launch_app_bundle
src/review.rs                     ReviewManager, BrowserControl, Ui
src/mcp.rs                        AinotateMcp, NotesApi, SERVER_INSTRUCTIONS, run_stdio
src/install.rs                    upsert/remove block, install, uninstall, CommandRunner, LoginItem
src/chrome/mod.rs
src/chrome/cdp.rs                 async DevTools client
src/chrome/launch.rs              ReviewChrome, chrome_args, parse_devtools_active_port
src/chrome/context.rs             WindowMetrics, page_for_window, node queries, target_info
src/chrome/target_info.js         runs on an element via Runtime.callFunctionOn
src/capture.rs                    Capturer, DisplayFrame, WindowAtPoint
src/app/mod.rs                    run_app: NSApplication, tokio runtime, IPC server, wiring
src/app/status_item.rs            menu-bar item + menu, status_title
src/app/hotkeys.rs                Hyper hotkeys via global-hotkey
src/app/alerts.rs                 confirm_switch / start-review URL prompt (NSAlert)
src/app/chrome_control.rs         ChromeControl: BrowserControl over ReviewChrome
src/app/freeze.rs                 keydown pipeline → Frozen
src/app/overlay/mod.rs            overlay controller (Framing → Noting → save)
src/app/overlay/geometry.rs       pure layout rules
src/app/overlay/view.rs           NSView subclass: frozen frame, dim, crop, outline, label
src/app/overlay/note_box.rs       note field + chips + key hints
tests/…                           one file per task, named below
tests/fixtures/page.html          fixture page for Chrome integration tests
```

---

### Task 1: Scaffold, CLI and bundle

**Files:**
- Create: `Cargo.toml`, `src/main.rs`, `src/lib.rs`, `src/cli.rs`, `src/paths.rs`, `src/geom.rs`, `bundle/Info.plist`, `scripts/bundle.sh`
- Test: `tests/cli_test.rs`

**Interfaces:**
- Produces:
  - `cli::Cli` (clap derive)
  - `cli::Command { App, Review { url: String, project: Option<PathBuf> }, Mcp, Install, Uninstall }`
  - `Cli::command(&self) -> Command`: no subcommand gives `App`
  - `cli::normalize_url(&str) -> String`
  - `paths::Paths { home, socket, chrome_profile, inbox }`, with `Paths::new(home: PathBuf)` and `Paths::from_env()` (honors `AINOTATE_HOME`, `AINOTATE_SOCKET`)
  - `geom::Rect { x: f64, y: f64, width: f64, height: f64 }` (Serialize/Deserialize, Copy, PartialEq), with `contains((f64,f64)) -> bool`, `intersects(&Rect) -> bool` and `approx_eq(&Rect, tol: f64) -> bool`

- [x] **Step 1: Create the crate and add dependencies**

```bash
cargo init --name ainotate
cargo add clap --features derive
cargo add serde --features derive
cargo add serde_json serde_yaml_ng anyhow thiserror dirs jiff base64 futures-util
cargo add tokio --features rt-multi-thread,macros,net,io-util,sync,time,process,fs
cargo add tokio-tungstenite
cargo add image --no-default-features --features png
cargo add rmcp --features server,transport-io
cargo add screencapturekit --features macos_15_2
cargo add objc2 objc2-foundation objc2-app-kit objc2-core-graphics objc2-service-management dispatch2 block2
cargo add global-hotkey
cargo add --dev tempfile
```

If a feature name is rejected, look it up in that crate's README and keep the intent: rmcp needs a stdio server; screencapturekit needs the 15.2 APIs.

- [x] **Step 2: Write the failing tests** in `tests/cli_test.rs`

```rust
use ainotate::{cli::{Cli, Command, normalize_url}, paths::Paths, geom::Rect};
use clap::Parser;
use std::path::PathBuf;

#[test]
fn no_subcommand_runs_app() {
    assert_eq!(Cli::try_parse_from(["ainotate"]).unwrap().command(), Command::App);
}

#[test]
fn review_takes_url_and_optional_project() {
    let c = Cli::try_parse_from(["ainotate", "review", "localhost:4321", "--project", "/r"]).unwrap();
    assert_eq!(c.command(), Command::Review { url: "localhost:4321".into(), project: Some(PathBuf::from("/r")) });
}

#[test]
fn normalize_url_adds_scheme_only_when_missing() {
    assert_eq!(normalize_url("localhost:4321"), "http://localhost:4321");
    assert_eq!(normalize_url("https://example.com/a"), "https://example.com/a");
}

#[test]
fn paths_derive_from_home() {
    let p = Paths::new(PathBuf::from("/tmp/ai"));
    assert_eq!(p.socket, PathBuf::from("/tmp/ai/ainotate.sock"));
    assert_eq!(p.chrome_profile, PathBuf::from("/tmp/ai/chrome-profile"));
    assert_eq!(p.inbox, PathBuf::from("/tmp/ai/inbox"));
}

#[test]
fn rect_contains_and_intersects() {
    let r = Rect { x: 10.0, y: 10.0, width: 100.0, height: 50.0 };
    assert!(r.contains((10.0, 10.0)) && !r.contains((110.0, 30.0)));
    assert!(r.intersects(&Rect { x: 100.0, y: 50.0, width: 20.0, height: 20.0 }));
}
```

- [x] **Step 3: Run** `cargo test --test cli_test`. Expected: FAIL (modules missing).

- [x] **Step 4: Implement `cli.rs`, `paths.rs`, `geom.rs`, `lib.rs`, and a `main.rs` that dispatches** (each arm can `todo!()` for now except `App`, which prints and exits).
  - `Rect::contains` uses a half-open right/bottom edge.

- [x] **Step 5: Run** `cargo test --test cli_test`. Expected: PASS.

- [x] **Step 6: Write `bundle/Info.plist` and `scripts/bundle.sh`**
  - Plist keys: `CFBundleIdentifier` = `dev.ainotate.app`, `CFBundleName` = `ainotate`, `CFBundleExecutable` = `ainotate`, `CFBundlePackageType` = `APPL`, `CFBundleShortVersionString` = `0.1.0`, `LSMinimumSystemVersion` = `15.2`, `LSUIElement` = true.
  - The script does:
    1. `cargo build --release`
    2. assemble `target/ainotate.app/Contents/{MacOS/ainotate,Info.plist}`
    3. sign with `codesign --force --sign "$ID"`, where `ID` is `${AINOTATE_SIGN_ID:-$(security find-identity -v -p codesigning | awk '/Apple Development/{print $2; exit}')}`
    4. Stage and atomically publish the signed bundle in `~/Applications`. When the previous app path is a symlink to `/Applications/ainotate.app`, publish in `/Applications`.
  - Exit non-zero with a message if no identity is found.

- [x] **Step 7: Verify the bundle**

Run: `scripts/bundle.sh && codesign --verify --strict ~/Applications/ainotate.app && ~/Applications/ainotate.app/Contents/MacOS/ainotate --help`
Expected: no codesign output. The help lists `review`, `mcp`, `install`, `uninstall`.

- [x] **Step 8: Commit**

```bash
git add Cargo.toml Cargo.lock src/main.rs src/lib.rs src/cli.rs src/paths.rs src/geom.rs bundle/Info.plist scripts/bundle.sh tests/cli_test.rs
git commit -m "feat(cli): scaffold ainotate binary, paths, and signed app bundle"
```

---

### Task 2: Note model and `note.md` format

**Files:**
- Create: `src/store/note.rs`, and `src/store/mod.rs` (module declarations only for now)
- Test: `tests/note_format_test.rs`

**Interfaces:**
- Consumes: `geom::Rect`
- Produces (all Serialize/Deserialize/Clone/PartialEq/Debug):
  - `Status { Open, Resolved, Reopened, Closed }` and `Kind { Annotate, Screen, Page, Replay }`, both `snake_case`
  - `Viewport { width: u32, height: u32, dpr: f64, scroll_x: f64, scroll_y: f64 }`
  - `Target { selector: String, tag: String, text: String, #[serde(rename="box")] bbox: Rect, hover: bool, styles: BTreeMap<String,String> }`
  - `Source { file: String, line: Option<u32>, column: Option<u32>, component: Option<String> }`
  - `Frontmatter`, with fields in this order: `id: u32`, `status`, `kind`, `created: String`, `url: Option<String>`, `app: Option<String>`, `viewport: Option<Viewport>`, `color_scheme: Option<String>`, `reduced_motion: Option<bool>`, `crop: Rect`, `target: Option<Target>`, `source: Option<Source>`. `Option`s are skipped when `None`.
  - `FollowUp { at: String, text: String }`
  - `Note { front: Frontmatter, text: String, agent: Option<String>, follow_ups: Vec<FollowUp> }`
  - `Note::parse(&str) -> Result<Note, NoteFormatError>` and `Note::render(&self) -> String`

**Format rules:**
- `---\n<yaml>---\n<text>\n`, then optionally `\n## Agent\n<agent>\n`, then optionally `\n## Follow-ups\n- <at> — <text>\n…`.
- In `text` and `agent`, a line equal to `## Agent` or `## Follow-ups` is written with a leading backslash (`\## Agent`), and parse removes it. This makes text round-trip exactly.
- Newlines inside a follow-up `text` are replaced with spaces when rendering.

- [x] **Step 1: Write the failing tests**

```rust
use ainotate::store::note::*;
use ainotate::geom::Rect;

fn sample() -> Note {
    Note {
        front: Frontmatter {
            id: 7, status: Status::Open, kind: Kind::Annotate, created: "2026-12-06T16:40:12-08:00".into(),
            url: Some("http://localhost:4321/".into()), app: Some("Google Chrome (review)".into()),
            viewport: Some(Viewport { width: 1440, height: 900, dpr: 2.0, scroll_x: 0.0, scroll_y: 0.0 }),
            color_scheme: Some("light".into()), reduced_motion: Some(false),
            crop: Rect { x: 24.0, y: 221.0, width: 150.0, height: 46.0 },
            target: None, source: Some(Source { file: "src/components/Hero.astro".into(), line: Some(42), column: Some(5), component: Some("Hero".into()) }),
        },
        text: "Hover lift clips the shadow at the bottom".into(),
        agent: Some("Moved the shadow to a pseudo-element.".into()),
        follow_ups: vec![FollowUp { at: "2026-12-06T17:10".into(), text: "still clips below 400px wide".into() }],
    }
}

#[test]
fn render_then_parse_roundtrips() {
    let n = sample();
    let md = n.render();
    assert!(md.starts_with("---\nid: 7\nstatus: open\nkind: annotate\n"));
    assert!(md.contains("\n---\nHover lift clips the shadow at the bottom\n"));
    assert!(md.contains("\n## Agent\nMoved the shadow to a pseudo-element.\n"));
    assert!(md.contains("\n## Follow-ups\n- 2026-12-06T17:10 — still clips below 400px wide\n"));
    assert_eq!(Note::parse(&md).unwrap(), n);
}

#[test]
fn omits_absent_sections_and_fields() {
    let mut n = sample();
    n.agent = None; n.follow_ups.clear(); n.front.source = None;
    let md = n.render();
    assert!(!md.contains("## Agent") && !md.contains("## Follow-ups") && !md.contains("source:"));
}

#[test]
fn roundtrips_text_with_reserved_headings() {
    let mut n = sample();
    n.text = "Fix this\n## Agent\n---\n## Follow-ups\nend".into();
    n.agent = None;
    assert_eq!(Note::parse(&n.render()).unwrap().text, n.text);
}

#[test]
fn missing_frontmatter_is_error() {
    assert!(Note::parse("just text").is_err());
}
```

- [x] **Step 2: Run** `cargo test --test note_format_test`. Expected: FAIL.
- [x] **Step 3: Implement `src/store/note.rs`** with `serde_yaml_ng` for the frontmatter. Parse sections by splitting on unescaped heading lines only.
- [x] **Step 4: Run** `cargo test --test note_format_test`. Expected: PASS.
- [x] **Step 5: Commit** with `git add src/store tests/note_format_test.rs src/lib.rs` and the message `feat(store): add note model and note.md format`

---

### Task 3: Imaging

**Files:**
- Create: `src/imaging.rs`
- Test: `tests/imaging_test.rs`

**Interfaces:**
- Produces:
  - `MAX_AGENT_EDGE: u32 = 1568`
  - `PixelRect { x: u32, y: u32, w: u32, h: u32 }`
  - `crop(&RgbaImage, PixelRect) -> RgbaImage`: clamps to the image bounds and is always at least 1×1
  - `fit_long_edge(&RgbaImage, max: u32) -> RgbaImage`: never upscales; uses `FilterType::Triangle`
  - `outline(&mut RgbaImage, PixelRect, stroke: u32, rgba: [u8; 4])`
  - `encode_png(&RgbaImage) -> Vec<u8>`
  - `PreparedImages { crop_png: Vec<u8>, context_png: Vec<u8>, viewport_png: Vec<u8> }`
  - `prepare(viewport: &RgbaImage, crop_px: PixelRect) -> PreparedImages`:
    - crop at native resolution, then fit to 1568
    - context = viewport fitted to 1568, with the crop outlined (scaled), stroke 3, color `[10,132,255,255]`
    - viewport stays at native resolution

- [x] **Step 1: Write the failing tests**

```rust
#[test] fn crop_clamps_to_bounds() {
    let img = RgbaImage::new(100, 50);
    let c = crop(&img, PixelRect { x: 80, y: 40, w: 50, h: 50 });
    assert_eq!(c.dimensions(), (20, 10));
}
#[test] fn fit_long_edge_downscales_only() {
    assert_eq!(fit_long_edge(&RgbaImage::new(4000, 1000), 1568).dimensions(), (1568, 392));
    assert_eq!(fit_long_edge(&RgbaImage::new(800, 600), 1568).dimensions(), (800, 600));
}
#[test] fn outline_paints_edges_not_inside() {
    let mut img = RgbaImage::new(50, 50);
    outline(&mut img, PixelRect { x: 10, y: 10, w: 20, h: 20 }, 2, [255, 0, 0, 255]);
    assert_eq!(img.get_pixel(10, 10).0, [255, 0, 0, 255]);
    assert_eq!(img.get_pixel(20, 20).0, [0, 0, 0, 0]);
}
#[test] fn prepare_sizes() {
    let vp = RgbaImage::new(2560, 1546);
    let p = prepare(&vp, PixelRect { x: 48, y: 442, w: 300, h: 92 });
    let dims = |b: &[u8]| image::load_from_memory(b).unwrap().to_rgba8().dimensions();
    assert_eq!(dims(&p.crop_png), (300, 92));
    assert_eq!(dims(&p.context_png), (1568, 947));
    assert_eq!(dims(&p.viewport_png), (2560, 1546));
}
```

- [x] **Step 2: Run** `cargo test --test imaging_test`. Expected: FAIL.
- [x] **Step 3: Implement `src/imaging.rs`.**
- [x] **Step 4: Run** `cargo test --test imaging_test`. Expected: PASS.
- [x] **Step 5: Commit** with message `feat(imaging): add crop, fit, outline, and note image preparation`

---

### Task 4: NoteStore, project root, git exclude

**Files:**
- Create: `src/store/project.rs`
- Modify: `src/store/mod.rs`
- Test: `tests/store_test.rs`

**Interfaces:**
- Consumes: Task 2 types, and `imaging::{PreparedImages, encode_png}` (Task 3)
- Produces:
  - `project::project_root(dir: &Path) -> PathBuf`: the canonical `git -C dir rev-parse --show-toplevel`, or the canonical `dir` if that fails
  - `project::ensure_git_exclude(root: &Path) -> io::Result<bool>`: uses `git -C root rev-parse --git-path info/exclude`, appends the line `.ainotate/` only if it isn't already there, and returns false for non-git roots
  - `NoteMeta { url: Option<String>, app: Option<String>, viewport: Option<Viewport>, color_scheme: Option<String>, reduced_motion: Option<bool>, crop: Rect, target: Option<Target>, source: Option<Source> }`
  - `NewNote { kind: Kind, text: String, meta: NoteMeta, images: PreparedImages }`
  - `NoteFiles { dir, note, crop, context, viewport: PathBuf, after: Option<PathBuf> }` (Serialize/Deserialize)
  - `NoteSummary { id: u32, status: Status, kind: Kind, first_line: String, url: Option<String>, source: Option<Source> }` (Serialize/Deserialize)
  - `StoreError { NotFound(u32), InvalidTransition { id: u32, from: Status }, Io(io::Error), Format(String) }` (thiserror)
  - `NoteStore`, with:
    - `open(root: &Path) -> Result<Self, StoreError>`: creates `.ainotate/notes`, `.ainotate/archive`, and `state.json` if missing; calls `ensure_git_exclude`
    - `root(&self) -> &Path` and `notes_dir(&self) -> PathBuf`
    - `create(&self, NewNote) -> Result<u32, _>`: status open, `created` is the local time formatted as `%Y-%m-%dT%H:%M:%S%:z`
    - `list(&self, statuses: &[Status]) -> Result<Vec<NoteSummary>, _>`: ascending id; searches `archive/` only when `Closed` is requested
    - `get(&self, id) -> Result<(Note, NoteFiles), _>`
    - `resolve(&self, id, summary: &str) -> Result<Status, _>`: allowed from `Open` or `Reopened`; sets `Resolved` and the agent section
- `state.json` is written to a temp file and renamed.

- [x] **Step 1: Write the failing tests.** The helper `fake_new_note(text)` builds `PreparedImages` from three 1×1 PNGs made with `imaging::encode_png`.

```rust
#[test] fn create_allocates_sequential_ids_and_writes_files() {
    let t = tempfile::tempdir().unwrap();
    let s = NoteStore::open(t.path()).unwrap();
    assert_eq!(s.create(fake_new_note("a")).unwrap(), 1);
    assert_eq!(s.create(fake_new_note("b")).unwrap(), 2);
    for f in ["note.md", "crop.png", "context.png", "viewport.png"] {
        assert!(t.path().join(".ainotate/notes/0002").join(f).exists(), "{f}");
    }
    assert_eq!(std::fs::read_to_string(t.path().join(".ainotate/state.json")).unwrap().trim(), r#"{"next_id":3}"#);
}
#[test] fn ids_continue_after_reopening_store() { /* open, create 1, drop, open again, create → 2 */ }
#[test] fn list_filters_by_status_sorted() { /* create 3, resolve #2; list([Open]) ids == [1,3]; list([Resolved]) == [2] */ }
#[test] fn resolve_transitions() {
    // open → resolved writes the summary; resolving again → InvalidTransition { from: Resolved }
    // a note.md hand-edited to `status: reopened` → resolve succeeds
}
#[test] fn get_unknown_id_is_not_found() { /* matches!(err, StoreError::NotFound(99)) */ }
#[test] fn project_root_of_subdir_is_repo_root() {
    let t = tempfile::tempdir().unwrap();
    std::process::Command::new("git").args(["init", "-q"]).current_dir(t.path()).status().unwrap();
    let sub = t.path().join("apps/web"); std::fs::create_dir_all(&sub).unwrap();
    assert_eq!(project_root(&sub), t.path().canonicalize().unwrap());
    let plain = tempfile::tempdir().unwrap();
    assert_eq!(project_root(plain.path()), plain.path().canonicalize().unwrap());
}
#[test] fn git_exclude_added_once() { /* git init; ensure twice; exclude file has exactly one ".ainotate/" line */ }
```

- [x] **Step 2: Run** `cargo test --test store_test`. Expected: FAIL.
- [x] **Step 3: Implement `src/store/mod.rs` and `src/store/project.rs`.**
- [x] **Step 4: Run** `cargo test --test store_test`. Expected: PASS.
- [x] **Step 5: Commit** with message `feat(store): add NoteStore with ids, status transitions, and git exclude`

---

### Task 5: IPC protocol, server, client

**Files:**
- Create: `src/ipc/mod.rs`, `src/ipc/server.rs`, `src/ipc/client.rs`
- Test: `tests/ipc_test.rs`

**Interfaces:**
- Consumes: `NoteSummary`, `NoteFiles`, `Status` (Tasks 2 and 4)
- Produces:
  - `Origin { Agent, Cli, Menu }`
  - `Request`, serde-tagged `op`, `snake_case`:
    - `Ping`
    - `StartReview { url: String, project_dir: Option<PathBuf>, origin: Origin }`
    - `ListNotes { project_dir: PathBuf, statuses: Vec<Status> }`
    - `GetNote { project_dir: PathBuf, id: u32 }`
    - `ResolveNote { project_dir: PathBuf, id: u32, summary: String }`
  - `Reply`:
    - `Pong`
    - `Review(ReviewInfo { project_root: PathBuf, notes_dir: PathBuf, url: String, reused: bool })`
    - `Notes(Vec<NoteSummary>)`
    - `Note(NoteDetail { id: u32, markdown: String, files: NoteFiles })`
    - `Resolved(ResolveResult { id: u32, status: Status, after_shot: bool })`
  - `ErrorCode { AlreadyActive, Declined, NotFound, InvalidState, Chrome, Internal }`, and `IpcError { code: ErrorCode, message: String }`
  - Wire format, one JSON object per line: `{"ok":true,"data":<Reply>}` or `{"ok":false,"error":{"code":"already_active","message":"…"}}`
  - `trait Handler: Send + Sync + 'static { fn handle(&self, req: Request) -> impl Future<Output = Result<Reply, IpcError>> + Send; }`
  - `server::serve<H: Handler>(path: &Path, h: Arc<H>) -> io::Result<()>`: removes a stale socket file and starts a task per connection
  - `client::Client::connect(path) -> io::Result<Client>` and `Client::call(&mut self, Request) -> Result<Reply, IpcError>`
  - `client::connect_or_launch(path, launch: impl FnOnce() -> io::Result<()>) -> io::Result<Client>`: polls every 100 ms for up to 5 s
  - `client::launch_app_bundle() -> io::Result<()>`: canonicalizes `current_exe`, requires `…/X.app/Contents/MacOS/ainotate`, then runs `open -g -a <X.app>`

- [x] **Step 1: Write the failing tests:** `ping_roundtrips_over_socket`, `error_wire_shape_is_exact` (serialize `IpcError{AlreadyActive,"x"}` → `{"ok":false,"error":{"code":"already_active","message":"x"}}`), `stale_socket_file_is_replaced` (create a plain file at the path; `serve` still binds), and `connect_or_launch_invokes_launch_then_connects` (the launch closure spawns `serve` in the background; the call succeeds; launch ran exactly once).
- [x] **Step 2: Run** `cargo test --test ipc_test`. Expected: FAIL.
- [x] **Step 3: Implement** with `tokio::net::UnixListener` / `UnixStream` and `BufReader::lines()`.
- [x] **Step 4: Run** `cargo test --test ipc_test`. Expected: PASS.
- [x] **Step 5: Commit** with message `feat(ipc): add JSON-lines socket protocol, server, and client`

---

### Task 6: ReviewManager

**Files:**
- Create: `src/review.rs`
- Test: `tests/review_test.rs`

**Interfaces:**
- Consumes: `NoteStore`, `project_root`, the `ipc` types, `normalize_url`
- Produces:
  - `trait BrowserControl: Send + Sync + 'static`:
    - `fn launch(&self, url: &str) -> impl Future<Output = Result<(), String>> + Send`
    - `fn open_tab(&self, url: &str) -> impl Future<Output = Result<(), String>> + Send`
  - `trait Ui: Send + Sync + 'static`:
    - `fn confirm_switch(&self, active: &Path, requested: &Path) -> impl Future<Output = bool> + Send`
    - `fn review_changed(&self, active: Option<ActiveReviewInfo>)`
  - `ActiveReviewInfo { project_root: PathBuf, url: String, inbox: bool }` (Clone)
  - `ReviewManager<B, U>`, with:
    - `new(browser: B, ui: U, inbox: PathBuf) -> Self`
    - `start(&self, url: &str, project_dir: Option<PathBuf>, origin: Origin) -> Result<ReviewInfo, IpcError>`
    - `end(&self)`
    - `active(&self) -> Option<ActiveReviewInfo>`
    - `active_store(&self) -> Option<Arc<NoteStore>>`
    - `store_for(&self, project_dir: &Path) -> Result<Arc<NoteStore>, IpcError>`: caches by root
  - `impl Handler for ReviewManager<B, U>`

**Rules** (from spec §6):
- `project_dir: None` → the inbox.
- Same root already active → `open_tab`, `reused: true`.
- A different root is active:
  - `Origin::Agent` → `AlreadyActive`, with the message `A review of <root> is open. Ask the user to end it from the ainotate menu.` Never prompts.
  - `Cli` or `Menu` → `confirm_switch`. False → `Declined`. True → `end()` and continue.
- `browser.launch` failure → `Chrome` error, and no review is left active.
- `ListNotes`, `GetNote` and `ResolveNote` work whether or not a review is active. They go through `store_for(project_dir)`.
- `ResolveNote` returns `after_shot: false` in M1.

- [x] **Step 1: Write the failing tests** using a `FakeBrowser` (records calls, can be set to fail) and a `FakeUi` (configurable confirm answer, records `review_changed` calls):
  - `start_sets_active_and_launches`
  - `same_project_reuses_and_opens_tab`
  - `agent_start_with_other_active_fails_fast`: asserts `code == AlreadyActive` and that `FakeUi` was never asked
  - `cli_start_with_other_active_asks_then_switches`
  - `cli_start_declined_keeps_old_review`
  - `browser_failure_leaves_no_active_review`
  - `subdir_project_dir_maps_to_repo_root`: `git init` a temp repo, start with `root/apps/web`, assert `active().project_root == root`
  - `notes_api_works_without_active_review`: create through `store_for(...).create`, then `handle(ListNotes)` and `handle(ResolveNote)`
- [x] **Step 2: Run** `cargo test --test review_test`. Expected: FAIL.
- [x] **Step 3: Implement `src/review.rs`.** Use a `tokio::sync::Mutex` around the active state so concurrent starts are serialized.
- [x] **Step 4: Run** `cargo test --test review_test`. Expected: PASS.
- [x] **Step 5: Commit** with message `feat(review): add review lifecycle manager and IPC handler`

---

### Task 7: MCP server

**Files:**
- Create: `src/mcp.rs`
- Modify: `src/main.rs` (`Command::Mcp` → `mcp::run_stdio()`)
- Test: `tests/mcp_test.rs`, `tests/mcp_stdio_test.rs`

**Interfaces:**
- Consumes: the `ipc` types, `client::connect_or_launch`, `launch_app_bundle`, `Paths`
- Produces:
  - `trait NotesApi: Send + Sync + 'static { fn request(&self, req: Request) -> impl Future<Output = Result<Reply, IpcError>> + Send; }`
  - `IpcNotesApi` (reconnects per call through `connect_or_launch`)
  - `AinotateMcp<A: NotesApi>`, with tool methods that return `rmcp::model::CallToolResult`:
    - `start_review(url: String, project_dir: String)` → `Origin::Agent`
    - `list_notes(project_dir: String, status: Option<String>)`: `"open"` (the default) maps to `[Open, Reopened]`; `"resolved"`, `"reopened"` and `"closed"` map to themselves; `"all"` maps to all four
    - `get_note(project_dir: String, id: u32)`
    - `resolve_note(project_dir: String, id: u32, summary: String)`
  - `SERVER_INSTRUCTIONS: &str` (exact text below)
  - `run_stdio() -> anyhow::Result<()>`

**Results:**
- `start_review`: `Review open for <project_root> at <url>. Notes go to <notes_dir>. Wait until the user says they're done, then call list_notes.` When `reused` is true: `Opened <url> in the existing review.`
- `list_notes`: one text block holding the compact JSON array of summaries.
- `get_note`: one text block, `markdown` + `\n\nFiles:\n- crop: <abs>\n- context: <abs>\n- viewport: <abs>`. Then image blocks (base64, `image/png`) for `crop` and `context`. No `structuredContent`.
- `resolve_note`: `Note <id> resolved.`
- Errors: `is_error: true` with the `IpcError.message` text.

`SERVER_INSTRUCTIONS` (exact):

```
ainotate holds visual review notes the user captured on a running website. Each note has the user's text, a cropped screenshot, a context screenshot, the page URL, the element (selector and styles) and, when known, the source file and line.
Workflow: after you finish frontend changes the user can see in a browser, offer once per finished task: "Open a review of <url>?" On yes, call start_review with the dev-server URL and the project directory. Then stop and wait; the user tells you when they're done.
On "done", call list_notes and handle notes in id order: get_note, fix the code, then resolve_note with a one-sentence summary of what changed. If you can't act on a note confidently, leave it open and ask about all skipped notes together at the end. Finish by saying how many notes you resolved.
```

- [x] **Step 1: Write the failing unit tests** in `tests/mcp_test.rs` with a `FakeApi` that records requests and returns canned replies. A `NoteDetail` points at temp PNGs.
  - `get_note_returns_text_then_two_png_images`: 3 content items; items 1 and 2 are images with `image/png`; the text contains `crop: <path>`.
  - `list_notes_defaults_to_open_and_reopened`
  - `start_review_sends_agent_origin`
  - `already_active_maps_to_tool_error`: `is_error == Some(true)` and the text starts with `A review of`.
- [x] **Step 2: Write the failing stdio test** in `tests/mcp_stdio_test.rs`:
  1. Serve a test `Handler` on a temp socket.
  2. Spawn `env!("CARGO_BIN_EXE_ainotate") mcp` with `AINOTATE_SOCKET` set.
  3. Write `initialize`, `notifications/initialized` and `tools/list` JSON-RPC lines.
  4. Assert the tool names are exactly `{start_review, list_notes, get_note, resolve_note}`, and the initialize result's `instructions == SERVER_INSTRUCTIONS`.
- [x] **Step 3: Run** `cargo test --test mcp_test --test mcp_stdio_test`. Expected: FAIL.
- [x] **Step 4: Implement `src/mcp.rs`** with rmcp's tool macros and stdio transport. Add JSON Schema descriptions to each argument, e.g. `project_dir: "Absolute path of the project (repo) the notes belong to"`.
- [x] **Step 5: Run** both tests. Expected: PASS.
- [x] **Step 6: Commit** with message `feat(mcp): expose review notes to agents over MCP stdio`

---

### Task 8: Installer

**Files:**
- Create: `src/install.rs`
- Modify: `src/main.rs` (`Install` / `Uninstall`)
- Test: `tests/install_test.rs`

**Interfaces:**
- Produces:
  - `MARKER_START = "<!-- ainotate:start -->"` and `MARKER_END = "<!-- ainotate:end -->"`
  - `GLOBAL_BLOCK: &str` (exact text below)
  - `upsert_block(existing: &str) -> Result<String, InstallError>` and `remove_block(existing: &str) -> Result<String, InstallError>`
  - `InstallError::MismatchedMarkers`: start and end counts aren't both 0 or both 1, or end comes before start
  - `trait CommandRunner { fn run(&self, program: &str, args: &[&str]) -> io::Result<bool /* exit success */>; }`
  - `trait LoginItem { fn register(&self) -> anyhow::Result<()>; fn unregister(&self) -> anyhow::Result<()>; }`, with `SmAppServiceLoginItem` (`SMAppService::mainAppService`)
  - `InstallPaths { claude_md: PathBuf, codex_agents_md: PathBuf, bin_link: PathBuf, exe: PathBuf }`, with `InstallPaths::default_for_user()` = `~/.claude/CLAUDE.md`, `~/.codex/AGENTS.md`, `~/.local/bin/ainotate`, canonical `current_exe`
  - `install(&InstallPaths, &dyn CommandRunner, &dyn LoginItem) -> Result<Vec<String> /* report lines */, InstallError>`
  - `uninstall(…) -> Result<Vec<String>, InstallError>`

**Behavior:**
- **Block:** written as `MARKER_START\nGLOBAL_BLOCK\nMARKER_END\n`. Appended after one blank line if the file already has content. A missing file is created.
- **Symlink:**
  - A link already pointing at `exe` is left alone.
  - A link pointing elsewhere is replaced.
  - A regular file at that path is an error.
- **MCP registration:**
  - Claude Code: `claude mcp get ainotate`, and if it fails, `claude mcp add -s user ainotate -- <bin_link> mcp`.
  - Codex: `codex mcp get ainotate`, and if it fails, `codex mcp add ainotate -- <bin_link> mcp`.
  - A program that's not found becomes the report line `<program> not found; skipped` and isn't an error.
- **Uninstall:** runs `claude mcp remove -s user ainotate` and `codex mcp remove ainotate`, calls `remove_block` on both files, removes the link only if it points at `exe`, and unregisters the login item.

`GLOBAL_BLOCK` (exact):

```
## ainotate — visual review notes
- After you finish frontend changes the user can see in a browser, offer once per finished task, in one line: "Open a review of <url>?" On yes, call the ainotate MCP tool `start_review` with the dev-server URL and this project's directory.
- Then wait. The user captures notes and tells you when they're done.
- On "done": go through `list_notes` in order with `get_note`, fix, then `resolve_note` saying what changed. Skip notes you can't act on confidently and ask about them together at the end.
```

- [x] **Step 1: Write the failing tests**

```rust
#[test] fn upsert_is_idempotent() {
    for x in ["", "# Mine\n", "# Mine"] {
        let once = upsert_block(x).unwrap();
        assert_eq!(upsert_block(&once).unwrap(), once);
    }
}
#[test] fn remove_restores_original() {
    for x in ["", "# Mine\n", "# Mine"] { assert_eq!(remove_block(&upsert_block(x).unwrap()).unwrap(), x); }
}
#[test] fn upsert_replaces_stale_block_only() {
    let old = format!("top\n\n{MARKER_START}\nold body\n{MARKER_END}\nbottom\n");
    let new = upsert_block(&old).unwrap();
    assert!(new.starts_with("top\n\n") && new.ends_with("bottom\n") && !new.contains("old body") && new.contains(GLOBAL_BLOCK));
}
#[test] fn mismatched_markers_refused() {
    for bad in [format!("{MARKER_START}\nx\n"), format!("{MARKER_START}\n{MARKER_START}\n{MARKER_END}\n"), format!("{MARKER_END}\n{MARKER_START}\n")] {
        assert!(matches!(upsert_block(&bad), Err(InstallError::MismatchedMarkers { .. })));
    }
}
```

Also write these, using a `FakeRunner` that keeps a set of registered servers (`get` succeeds iff registered, `add` inserts, `remove` deletes, and the program `codex` can be set to not-found) and a `FakeLoginItem`:
- `install_twice_registers_once`: exactly one `add` per agent; the files are byte-identical after the second run.
- `install_skips_missing_cli`
- `symlink_rules`: covers the three symlink cases.
- `install_aborts_on_mismatched_markers_without_writing`: the file content is unchanged.
- `uninstall_restores_files_and_removes_registration`

- [x] **Step 2: Run** `cargo test --test install_test`. Expected: FAIL.
- [x] **Step 3: Implement `src/install.rs`.** Validate both files before writing either, so a refusal leaves everything untouched.
- [x] **Step 4: Run** `cargo test --test install_test`. Expected: PASS.
- [x] **Step 5: Commit** with message `feat(install): add idempotent agent setup and uninstall`

---

### Task 9: DevTools client and review Chrome launcher

**Files:**
- Create: `src/chrome/mod.rs`, `src/chrome/cdp.rs`, `src/chrome/launch.rs`, `tests/fixtures/page.html`
- Test: `tests/cdp_test.rs`, `tests/chrome_integration.rs` (`#[ignore]`, needs Chrome)

**Interfaces:**
- Produces (cdp):
  - `CdpEvent { session_id: Option<String>, method: String, params: Value }` (Clone)
  - `CdpError { Timeout { method: String }, Protocol { code: i64, message: String }, Closed }`
  - `Cdp::connect(ws_url: &str) -> Result<Arc<Cdp>, CdpError>`
  - `Cdp::call(&self, session: Option<&str>, method: &str, params: Value) -> Result<Value, CdpError>`: 5 s timeout
  - `Cdp::call_with_timeout(…, Duration)`
  - `Cdp::events(&self) -> broadcast::Receiver<CdpEvent>`
  - `Cdp::is_closed(&self) -> bool`
  - A single reader task routes responses by `id` to `oneshot` senders and broadcasts everything else. One writer task. Events never block responses.
- Produces (launch):
  - `CHROME_BIN`
  - `chrome_args(profile: &Path, url: &str) -> Vec<String>`
  - `parse_devtools_active_port(&str) -> Option<(u16, String)>`
  - `ReviewChrome { pub cdp: Arc<Cdp>, pub browser_pid: u32 }`, with:
    - `launch_or_reuse(profile: &Path, url: &str) -> Result<ReviewChrome, ChromeError>`
    - `open_tab(&self, url) -> Result<(), ChromeError>` (`Target.createTarget`)
    - `page_sessions(&self) -> Vec<String>`
    - `is_alive(&self) -> bool`

**`launch_or_reuse`:**
1. If `<profile>/DevToolsActivePort` parses and `Cdp::connect` succeeds, reuse it and `open_tab(url)`.
2. Otherwise delete the file, spawn `CHROME_BIN` with `chrome_args`, wait up to 10 s for the file, and connect to `ws://127.0.0.1:<port><path>`.
3. Then: `Target.setDiscoverTargets{discover:true}` and `Target.setAutoAttach{autoAttach:true, waitForDebuggerOnStart:true, flatten:true}`.
4. For each `Target.attachedToTarget` with `targetInfo.type == "page"`: `Page.enable` and `DOM.enable`, then `Runtime.runIfWaitingForDebugger` on that session. Track it in the page map; remove it on `Target.detachedFromTarget`.
5. `browser_pid` comes from `SystemInfo.getProcessInfo` (the process with type `browser`).

Spike lessons:
- Always use the DevToolsActivePort file and the WebSocket, never HTTP `/json`.
- If HTTP is ever used, the `Host` header must include the port.

- [x] **Step 1: Write the failing unit tests** (`tests/cdp_test.rs`). Each test starts a fake WebSocket server on `127.0.0.1:0` with `tokio_tungstenite::accept_async`.
  - `call_resolves_amid_event_flood`: for each request, the server sends 2,000 `Animation.animationStarted` events, then the response. `call` returns the result, and a subscriber receives ≥ 2,000 events. This is the regression test for the spike hang.
  - `call_includes_session_id_when_given`: the server asserts the request JSON has `"sessionId":"S1"`.
  - `call_times_out`: the server never replies. `call_with_timeout(.., 200ms)` gives `Timeout`.
  - `protocol_error_surfaces`: the reply `{"id":1,"error":{"code":-32000,"message":"x"}}` gives `Protocol{code:-32000,..}`.
  - `chrome_args_exact`, `parse_port_ok_and_garbage`.
- [x] **Step 2: Run** `cargo test --test cdp_test`. Expected: FAIL.
- [x] **Step 3: Implement `cdp.rs` and `launch.rs`.**
- [x] **Step 4: Run** `cargo test --test cdp_test`. Expected: PASS.
- [x] **Step 5: Write the integration tests** in `tests/chrome_integration.rs`, all `#[ignore]`, each using a temp profile and the `file://` URL of `tests/fixtures/page.html`:
  - `launches_and_attaches_page`: within 5 s, `page_sessions()` is non-empty.
  - `second_call_reuses_same_browser`: same `browser_pid`.
  - `stale_port_file_relaunches`: write `garbage` to DevToolsActivePort before launching; the launch still succeeds.

  Each test kills Chrome at the end (`Browser.close`).

  The fixture page contains:
  - `<button id="cta" class="btn primary" data-astro-source-file="/proj/src/components/Hero.astro" data-astro-source-loc="42:5"><span class="label">Start a project →</span></button>`
  - A `<ul class="cards">` with three `<li class="card">` that have no ids
  - A `<p>` with no attributes inside `<main>`
- [x] **Step 6: Run** `cargo test --test chrome_integration -- --ignored`. Expected: PASS. A Chrome window opens and closes.
- [x] **Step 7: Commit** with message `feat(chrome): add event-safe DevTools client and review Chrome launcher`

---

### Task 10: Page context and coordinate mapping

**Files:**
- Create: `src/chrome/context.rs`, `src/chrome/target_info.js`
- Test: `tests/context_test.rs`, plus additions to `tests/chrome_integration.rs`

**Interfaces:**
- Consumes: `Cdp`, `ReviewChrome`, `Rect`, `Target`, `Source`, `Viewport`
- Produces:
  - `WindowMetrics { screen_x, screen_y, outer_w, outer_h, inner_w, inner_h, dpr, scroll_x, scroll_y: f64, visible: bool, color_scheme: String, reduced_motion: bool, url: String }`
  - Methods on `WindowMetrics`:
    - `window_rect() -> Rect`
    - `viewport_origin() -> (f64, f64)`, which is `(screen_x, screen_y + outer_h − inner_h)`
    - `viewport_rect_screen() -> Rect`
    - `screen_to_viewport((f64,f64)) -> Option<(f64,f64)>`: `None` outside the viewport
    - `viewport_to_screen(Rect) -> Rect`
    - `viewport() -> Viewport`
  - `page_for_window(pages: &[(String, WindowMetrics)], window_frame: Rect) -> Option<String>`: the visible page whose `window_rect` matches within 2 pt
  - `metrics(cdp, session) -> Result<WindowMetrics, CdpError>`
  - `node_at(cdp, session, vp: (f64,f64)) -> Result<Option<i64>>` (backend node id, via `DOM.getNodeForLocation`)
  - `parent_element(cdp, session, id) -> Result<Option<i64>>`: stops below `<html>`
  - `node_rect(cdp, session, id) -> Result<Rect>`: the bounding box of the `DOM.getBoxModel` border quad, in viewport CSS px
  - `target_info(cdp, session, id) -> Result<(Target, Option<Source>)>`
  - `relativize_source(Source, root: &Path) -> Source`

**`target_info.js`** is called with `this` = the element and returns `{selector, tag, text, hover, styles, source}`:
- **selector:** `#id` if that id is unique. Otherwise walk up at most 4 ancestors, building `tag` + up to 2 classes per level. Skip generated-looking classes matching `/^(astro|css|sc|jsx|svelte)-[A-Za-z0-9]{4,}$|[A-Za-z]+_[A-Za-z0-9]{5,}$/`. Add `:nth-of-type(n)` when a same-tag sibling exists. Stop as soon as `document.querySelectorAll(sel).length === 1`.
- **text:** `innerText` with whitespace collapsed, trimmed, at most 80 characters.
- **hover:** `this.matches(':hover')`.
- **styles:** computed values for `display`, `position`, `top`, `left`, `width`, `height`, `margin`, `padding`, `color`, `background-color`, `background-image`, `font-family`, `font-size`, `font-weight`, `line-height`, `letter-spacing`, `text-align`, `border`, `border-radius`, `box-shadow`, `transform`, `opacity`, `transition`, `animation-name`, `z-index`, `overflow`, `cursor`. Drop any value in {`none`, `normal`, `auto`, `0px`, `0px 0px`, `rgba(0, 0, 0, 0)`, `static`, `visible`, `1`, `0s`, `all 0s ease 0s`}.
- **source:** from the nearest ancestor-or-self with `data-astro-source-file`: `{file, line, column}` taken from `data-astro-source-loc` (`"42:5"`), and `component` = the file's basename without its extension.

- [x] **Step 1: Write the failing unit tests** (`tests/context_test.rs`):

```rust
fn spike() -> WindowMetrics { WindowMetrics { screen_x: 80.0, screen_y: 60.0, outer_w: 1280.0, outer_h: 860.0, inner_w: 1280.0, inner_h: 773.0, dpr: 2.0, scroll_x: 0.0, scroll_y: 0.0, visible: true, color_scheme: "light".into(), reduced_motion: false, url: "http://x/".into() } }

#[test] fn viewport_origin_matches_spike() {
    let m = spike();
    assert_eq!(m.viewport_origin(), (80.0, 147.0));
    let (x, y) = m.screen_to_viewport((138.88, 283.94)).unwrap();
    assert!((x - 58.88).abs() < 0.01 && (y - 136.94).abs() < 0.01);
    assert!(m.screen_to_viewport((100.0, 100.0)).is_none());
    assert!(m.screen_to_viewport((1365.0, 300.0)).is_none());
}
#[test] fn right_docked_devtools_keeps_left_origin() {
    let m = WindowMetrics { inner_w: 900.0, ..spike() };
    assert_eq!(m.viewport_origin().0, 80.0);
    assert!(m.screen_to_viewport((80.0 + 950.0, 300.0)).is_none());
}
#[test] fn page_for_window_ignores_non_page_windows() {
    let a = spike();
    let hidden = WindowMetrics { visible: false, ..spike() };
    let pages = vec![("H".to_string(), hidden), ("A".to_string(), a.clone())];
    assert_eq!(page_for_window(&pages, a.window_rect()).as_deref(), Some("A"));
    let devtools = Rect { x: 1400.0, y: 60.0, width: 600.0, height: 800.0 };
    assert_eq!(page_for_window(&pages, devtools), None);
}
#[test] fn relativize_source_inside_and_outside_root() { /* /proj/src/a.astro under /proj → src/a.astro; /other/b.astro stays absolute */ }
```

- [x] **Step 2: Run** `cargo test --test context_test`. Expected: FAIL.
- [x] **Step 3: Implement `context.rs` and `target_info.js`** (embed it with `include_str!`). `metrics` evaluates one expression returning JSON: `screenX`, `screenY`, `outerWidth`, `outerHeight`, `innerWidth`, `innerHeight`, `devicePixelRatio`, `scrollX`, `scrollY`, `document.visibilityState==='visible'`, `matchMedia('(prefers-color-scheme: dark)').matches ? 'dark' : 'light'`, `matchMedia('(prefers-reduced-motion: reduce)').matches`, `location.href`.
- [x] **Step 4: Run** `cargo test --test context_test`. Expected: PASS.
- [x] **Step 5: Add integration tests** to `tests/chrome_integration.rs` (`#[ignore]`):
  - `target_info_for_cta`: `selector == "#cta"`; `source == {file: "/proj/src/components/Hero.astro", line: 42, column: 5, component: "Hero"}`; no style value is in the drop set.
  - `target_info_for_span_uses_ancestor_source`
  - `selector_for_second_card_is_unique`: the selector contains `:nth-of-type(2)`, and evaluating `document.querySelectorAll(sel).length` gives 1.
  - `node_at_center_of_cta_is_inside_cta`: walking `parent_element` from the result reaches the `#cta` node.
- [x] **Step 6: Run** `cargo test --test chrome_integration -- --ignored`. Expected: PASS.
- [x] **Step 7: Commit** with message `feat(chrome): add page context queries and screen-to-page mapping`

---

### Task 11: Capture

**Files:**
- Create: `src/capture.rs`
- Test: `tests/capture_test.rs` (unit), `tests/capture_integration.rs` (`#[ignore]`, needs Screen Recording for the test runner's responsible app)

**Interfaces:**
- Produces:
  - `DisplayFrame { pub bounds_pt: Rect, pub scale: f64, … }`, with:
    - `to_rgba(&self) -> RgbaImage`
    - `ns_image(&self, mtm: MainThreadMarker) -> Retained<NSImage>`
    - `pixel_rect(&self, r_pt: Rect) -> PixelRect`: the global-point rect converted to frame pixels, rounded outward and clamped
  - `WindowAtPoint { pub owner_pid: i32, pub app_name: String, pub title: String, pub frame_pt: Rect }`
  - `Capturer::prefetch() -> anyhow::Result<Capturer>`: caches `SCShareableContent` and the own pid
  - `Capturer::refresh(&mut self)`
  - `Capturer::display_at(&self, p: (f64,f64)) -> anyhow::Result<DisplayFrame>`: `SCScreenshotManager` on the display containing `p`, excluding this app's windows, at native pixel size
  - `Capturer::window_at(&self, p) -> Option<WindowAtPoint>`: from `CGWindowListCopyWindowInfo(kCGWindowListOptionOnScreenOnly | ExcludeDesktopElements)` (front-to-back order), layer 0, containing `p`, not owned by this pid

Global points use a top-left origin. NSEvent's bottom-left `mouseLocation` is converted in Task 13.

- [x] **Step 1: Write the failing unit test** `pixel_rect_scales_and_rounds_outward`:

```rust
let f = DisplayFrame::test_frame(Rect { x: 0.0, y: 0.0, width: 2056.0, height: 1329.0 }, 2.0); // cfg(test)-only constructor
assert_eq!(f.pixel_rect(Rect { x: 10.5, y: 20.0, width: 100.0, height: 50.0 }), PixelRect { x: 21, y: 40, w: 200, h: 100 });
assert_eq!(f.pixel_rect(Rect { x: 2000.0, y: 1300.0, width: 200.0, height: 200.0 }), PixelRect { x: 4000, y: 2600, w: 112, h: 58 });
```

Expose `test_frame` through `#[doc(hidden)] pub fn`, since integration tests can't see `cfg(test)` items.

- [x] **Step 2: Run** `cargo test --test capture_test`. Expected: FAIL.
- [x] **Step 3: Implement `src/capture.rs`.** Getting the `NSImage` from the screencapturekit `CGImage`: use the crate's raw `CGImageRef` accessor if it has one. Otherwise build an `NSBitmapImageRep` from `to_rgba()`. Note which path you used in a comment, since it affects freeze latency.
- [x] **Step 4: Run** `cargo test --test capture_test`. Expected: PASS.
- [ ] **Step 5: Integration test** `capture_display_under_point` (`#[ignore]`): capture at `(10,10)`; the image dimensions equal `bounds_pt × scale`; print the elapsed ms for 5 captures after `prefetch`. Run `cargo test --test capture_integration -- --ignored --nocapture`. Expected: PASS, with timings printed (the spike saw 52–74 ms).
- [x] **Step 6: Commit** with message `feat(capture): add display capture and window-at-point lookup`

---

### Task 12: App shell — menu bar, IPC server, hotkeys, review CLI

**Files:**
- Create: `src/app/mod.rs`, `src/app/status_item.rs`, `src/app/hotkeys.rs`, `src/app/alerts.rs`, `src/app/chrome_control.rs`
- Modify: `src/main.rs` (`App` → `app::run_app()`; `Review` → client)
- Test: `tests/status_title_test.rs`, plus a manual checklist

**Interfaces:**
- Consumes: `ReviewManager`, `serve`, `ReviewChrome`, `Capturer`, `Paths`
- Produces:
  - `app::run_app() -> !`
  - `ChromeControl` (implements `BrowserControl`), with `current() -> Option<Arc<ReviewChrome>>` and `set_on_closed(f: Box<dyn Fn() + Send + Sync>)`. `run_app` installs a closure holding a `Weak<ReviewManager>`, which avoids an `Arc` cycle. When `cdp.is_closed()` becomes true, the closure calls `end()`.
  - `AppUi` (implements `Ui`): posts to the main thread with `dispatch2`. `review_changed` updates the status item and registers or unregisters hotkeys.
  - `status_item::status_title(active: bool, open: usize) -> String`: `"◎"` when idle, `"◎ {open}"` during a review
  - `hotkeys::Hotkeys::register(&mut self, keys: &[(Code, HotkeyAction)]) -> Vec<String /* failures */>` and `unregister_all()`
  - `HotkeyAction { Annotate, FullScreen }`
  - `hyper() -> Modifiers`, which is `CONTROL | ALT | SHIFT | SUPER`
  - `app::App` (main-thread singleton), with `fn on_hotkey(&self, action: HotkeyAction)` (Task 13 fills this in) and `fn refresh_status(&self)`

**Behavior:**
- **Startup:**
  - `NSApplication` with the `Accessory` activation policy.
  - A tokio multi-thread runtime (2 workers) on background threads.
  - `serve(paths.socket, manager)` on that runtime.
  - `Capturer::prefetch()` when a review starts. If that fails, show an alert explaining how to enable Screen Recording for ainotate and end the review.
- **Menu:**
  - A disabled header: `No review` or `Reviewing <url> — <root name>`.
  - `Start review…`: a native alert with a website address and an optional project folder. Defaults to the inbox and starts with `Origin::Menu`.
  - `Show Notes in Finder` opens the current or last review’s notes folder, falling back to the inbox before the first review.
  - `End review` (enabled only when a review is active).
  - A separator, then `Quit ainotate`.
- **Hotkeys:** registration failures (for example, a key taken by Raycast) show one alert listing the failed combinations.
- **`ainotate review <url> [--project p]`:**
  - Calls `connect_or_launch(paths.socket, launch_app_bundle)`, then `StartReview{url, project_dir: Some(p or cwd), origin: Cli}`.
  - Prints `Review open: <url> → <notes_dir>`. On error, prints the message and exits 1.

- [x] **Step 1: Write the failing test** `status_title_formats`: `status_title(false, 0) == "◎"`, `status_title(true, 0) == "◎ 0"`, `status_title(true, 3) == "◎ 3"`.
- [x] **Step 2: Run** `cargo test --test status_title_test`. Expected: FAIL.
- [x] **Step 3: Implement the app shell modules.**
- [x] **Step 4: Run** `cargo test --test status_title_test`. Expected: PASS.
- [ ] **Step 5: Manual acceptance.** Run `scripts/bundle.sh`. Grant Screen Recording to `ainotate` when asked. Then:
  1. Run `open -a ~/Applications/ainotate.app`. Expected: the menu bar shows `◎` and no Dock icon.
  2. Run `~/Applications/ainotate.app/Contents/MacOS/ainotate review file://$PWD/tests/fixtures/page.html` from the repo root. Expected: the review Chrome opens the fixture; the menu header shows `Reviewing …`; the title shows `◎ 0`; `.ainotate/` exists and `.git/info/exclude` contains `.ainotate/`.
  3. Run the same command again. Expected: a new tab, and the output reports reuse.
  4. Start a review from the menu while one is active, then decline. Expected: the old review stays.
  5. Quit the review Chrome. Expected: within ~2 s the menu shows `No review`.
  6. Run `ps -o rss= -p $(pgrep -x ainotate)` after 60 s idle with no review. Expected: under 40960 (KB).
- [x] **Step 6: Commit** with message `feat(app): add menu-bar app, socket server, hotkeys, and review command`

---

### Task 13: Freeze-and-frame overlay (Hyper+A, Hyper+S)

**Files:**
- Create: `src/app/freeze.rs`, `src/app/overlay/mod.rs`, `src/app/overlay/geometry.rs`, `src/app/overlay/view.rs`, `src/app/overlay/note_box.rs`
- Test: `tests/overlay_geometry_test.rs`, plus a manual checklist

**Interfaces:**
- Consumes: `Capturer`, `DisplayFrame`, `WindowAtPoint`, `ChromeControl::current`, the context functions, `imaging::prepare`, `NoteStore::create` via `manager.active_store()`, `App::refresh_status`
- Produces:
  - geometry:
    - `MIN_DRAG_PT = 4.0`
    - `PRESETS_PT = [(320.,200.), (640.,400.), (1024.,640.)]`
    - `NOTE_GAP_PT = 8.0`
    - `preset_rect(center, size, bounds: Rect) -> Rect`: centered, shifted to fit, shrunk to `bounds` if larger
    - `drag_rect(a, b, bounds) -> Option<Rect>`: normalized and clamped; `None` if width or height is under `MIN_DRAG_PT`
    - `note_box_frame(crop: Rect, size: (f64,f64), bounds: Rect) -> Rect`: below the crop with an `NOTE_GAP_PT` gap, left-aligned; flipped above if there isn't room; clamped horizontally
  - freeze:
    - `PageSnapshot { session: String, metrics: WindowMetrics, keydown_node: Option<i64>, keydown_target: Option<(Target, Option<Source>, Rect /* node rect, viewport px */)> }`
    - `Frozen { frame: DisplayFrame, page: Option<PageSnapshot>, window: Option<WindowAtPoint>, prev_app: Option<Retained<NSRunningApplication>>, t0: Instant }`
    - `freeze(cursor_pt) -> Frozen`

**Freeze pipeline** (spec §7.2):
1. Record `t0` and `NSWorkspace.frontmostApplication`.
2. Convert `NSEvent::mouseLocation` to top-left global points.
3. Run in parallel:
   - (a) `display_at` on a blocking thread
   - (b) `window_at`. If its `owner_pid == review_chrome.browser_pid`, take `metrics` for every page session, pick the page with `page_for_window`, then `node_at` + `node_rect` + `target_info`, with an overall timeout of **150 ms**. On timeout, `page = None`.
4. Show the overlay on the main thread.
5. If `AINOTATE_TRACE=1`, print `freeze_ms=<t0→visible>`.

**Overlay** (design A, spec §7.2):
- A borderless window subclass that can become key, at screen-saver level, covering `frame.bounds_pt`. Activate the app.
- `view.rs` draws:
  - the frozen image
  - a 45% black dim with the crop cut out (even-odd path)
  - a 1.5 pt `#0a84ff` crop stroke
  - the hover outline
  - a `selector · W×H` label (`#0066d6` background, white text, 11 px)
- Framing state:
  - **Mouse move** (page present): map to the viewport → `node_at` → `node_rect` → outline. Tag each request with a sequence number and drop stale replies.
  - **Click:** snap the crop to the outlined element.
  - **↑ / ↓:** parent / child, using a stack of nodes.
  - **Drag:** `drag_rect`. If it returns `None`, treat it as a click.
  - **1 / 2 / 3:** `preset_rect` around the cursor. In the note editor, drag an edge or corner to resize. Drag elsewhere or click another element to reframe while keeping the draft.
  - **Space:** the viewport rect (page), the window frame (fallback), or the display.
  - **Esc:** cancel.
- Hyper+S skips framing and uses crop = the display.
- Note box (`note_box.rs`):
  - An `NSTextField` (multi-line, grows up to 4 lines).
  - A chips line: `file:line` (if there's a source), then the URL host+path.
  - A key-hint line: `↵ save · esc discard · ⌘↵ save & keep framing`, in 11 px `#636366`.
  - Placed with `note_box_frame`.

**Saving the note:**
- `kind`: `Annotate` or `Screen`.
- **viewport image:** with a page, `frame.to_rgba()` cropped to `frame.pixel_rect(metrics.viewport_rect_screen())`. Fallback: cropped to the `window.frame_pt`, or the whole display.
- **`crop` (meta):** with a page, the screen rect converted to viewport CSS px. Fallback: relative to the window or display origin, in points.
- **`crop_px`** for `prepare`: `pixel_rect(crop_screen)` minus the viewport image's pixel origin.
- **`url`, `viewport`, `color_scheme`, `reduced_motion`:** from `metrics`.
- **`app`:** `"Google Chrome (review)"` with a page, else `"<app_name> — <title>"`.
- **Target choice:**
  1. Click-snapped node equal to `keydown_node` → the keydown info (`hover` true if it was).
  2. Any other click-snapped node → a fresh `target_info` (`hover` false).
  3. Drag, preset or Space → the keydown target if its rect intersects the crop, else none.
  4. `Screen` kind → none.
- **`source`:** `relativize_source(…, store.root())`.
- Then `prepare`, `store.create` (on a blocking thread), and `refresh_status`.
- **↵:** close the overlay. **⌘↵:** back to framing on the same frozen frame. **Esc in the note box:** discard and close.
- **On every close:** `prev_app.activateWithOptions(...)`, so the browser is frontmost again.

- [x] **Step 1: Write the failing geometry tests**

```rust
const D: Rect = Rect { x: 0.0, y: 0.0, width: 1440.0, height: 900.0 };
#[test] fn tiny_drag_is_a_click() { assert!(drag_rect((100.0, 100.0), (102.0, 101.0), D).is_none()); }
#[test] fn drag_is_normalized_and_clamped() {
    assert_eq!(drag_rect((500.0, 500.0), (-50.0, 1000.0), D).unwrap(), Rect { x: 0.0, y: 500.0, width: 500.0, height: 400.0 });
}
#[test] fn preset_near_corner_stays_inside() {
    assert_eq!(preset_rect((1430.0, 890.0), PRESETS_PT[1], D), Rect { x: 800.0, y: 500.0, width: 640.0, height: 400.0 });
}
#[test] fn preset_larger_than_display_shrinks() {
    let small = Rect { x: 0.0, y: 0.0, width: 800.0, height: 500.0 };
    assert_eq!(preset_rect((400.0, 250.0), PRESETS_PT[2], small), small);
}
#[test] fn note_box_below_crop_or_flipped_above() {
    let crop = Rect { x: 24.0, y: 221.0, width: 150.0, height: 46.0 };
    assert_eq!(note_box_frame(crop, (300.0, 80.0), D), Rect { x: 24.0, y: 275.0, width: 300.0, height: 80.0 });
    let low = Rect { x: 24.0, y: 850.0, width: 150.0, height: 40.0 };
    assert_eq!(note_box_frame(low, (300.0, 80.0), D).y, 850.0 - 8.0 - 80.0);
}
#[test] fn note_box_clamped_at_right_edge() {
    let crop = Rect { x: 1400.0, y: 100.0, width: 30.0, height: 30.0 };
    assert_eq!(note_box_frame(crop, (300.0, 80.0), D).x, 1140.0);
}
```

- [x] **Step 2: Run** `cargo test --test overlay_geometry_test`. Expected: FAIL.
- [x] **Step 3: Implement `geometry.rs`.**
- [x] **Step 4: Run** `cargo test --test overlay_geometry_test`. Expected: PASS.
- [x] **Step 5: Implement `freeze.rs`, `overlay/mod.rs`, `view.rs`, `note_box.rs`**, and wire up `App::on_hotkey`.
- [x] **Step 6: Manual acceptance** with `scripts/bundle.sh`, a review of `tests/fixtures/page.html` (add `button:hover{transform:translateY(-2px);box-shadow:0 8px 18px rgba(0,0,0,.25)}` to the fixture first), and `AINOTATE_TRACE=1` set through `launchctl setenv AINOTATE_TRACE 1` before launching the app:
  1. Hover `#cta` and press Hyper+A. Expected: the overlay shows the lifted (hover) button; an outline follows the mouse.
  2. Click `#cta`. Expected: the crop snaps; the note box sits under it with the chips `src/components/Hero.astro:42` (or the absolute path, if the fixture is outside the root) and the URL.
  3. Type text and press ↵. Expected: `.ainotate/notes/0001/note.md` has `target.selector: '#cta'`, `hover: true`, and `transform` in `styles`; `crop.png` shows the button; `context.png` has a blue outline; the menu shows `◎ 1`; Chrome is frontmost again.
  4. Hyper+A, click `#cta`, then ↑. Expected: the outline grows to the parent. Then ⌘↵ twice with different crops. Expected: two notes from one freeze.
  5. Check 1/2/3, Space and a tiny drag (which acts as a click), and Esc (nothing saved; Chrome frontmost).
  6. Hyper+S over Finder. Expected: a note with `app: Finder — …` and no `target`.
  7. Undock Chrome DevTools, hover it, and press Hyper+A. Expected: a pixels-only note (no `target`).
  8. Press Hyper+A 10 times. Expected: `freeze_ms` p50 < 100 in Console.app or the trace output.
- [x] **Step 7: Commit** with message `feat(overlay): add freeze-and-frame overlay with element snapping and notes`

---

### Task 14: End-to-end, budgets, README

**Files:**
- Create: `README.md`
- Modify: none, unless a check fails

- [x] **Step 1: Write `README.md`**:
  - Build: `scripts/bundle.sh`.
  - Grant Screen Recording to ainotate. Herdr or the terminal doesn't need it.
  - `~/Applications/ainotate.app/Contents/MacOS/ainotate install`.
  - Usage: `ainotate review <url>`, the hotkey table (Hyper+A, Hyper+S), framing keys, where notes live, and `ainotate uninstall`.
  - M1 limitations (from the header of this plan).
- [x] **Step 2: Check install idempotence on the real files**

```bash
cp ~/.claude/CLAUDE.md /tmp/claude.before; cp ~/.codex/AGENTS.md /tmp/agents.before
ainotate install && cp ~/.claude/CLAUDE.md /tmp/claude.once && ainotate install
diff ~/.claude/CLAUDE.md /tmp/claude.once && claude mcp get ainotate && codex mcp get ainotate
ainotate uninstall && diff ~/.claude/CLAUDE.md /tmp/claude.before && diff ~/.codex/AGENTS.md /tmp/agents.before
ainotate install
```

Expected: every `diff` prints nothing, and both `get` commands succeed.

- [x] **Step 3: Agent loop with Claude Code**
  1. In a scratch git repo serving `tests/fixtures/page.html` (for example `python3 -m http.server 8000`), start `claude`.
  2. Say "open a review of http://localhost:8000/page.html". Expected: it calls `start_review`, and the review Chrome opens.
  3. Capture 2 notes with Hyper+A.
  4. Say "done". Expected: Claude calls `list_notes`, then `get_note` (it sees both images), then `resolve_note` for each; the `note.md` files show `status: resolved` and an `## Agent` section.
- [x] **Step 4: Repeat Step 3 with Codex** (`codex` in the same repo). Expected: the same result. If `get_note` images don't appear to reach the model, confirm the model opened the listed file paths instead, and record the result in `docs/specs/2026-12-06-ainotate-design.md` §14.4.
- [x] **Step 5: Budgets.**
  - Idle RSS < 40960 KB (no review, 60 s).
  - `du -sk ~/Applications/ainotate.app` < 15360.
  - During a review, `lsof -nP -i -a -p $(pgrep -x ainotate)` shows only `127.0.0.1` endpoints.
  - `freeze_ms` p50 < 100 (from Task 13).
  - Record the measured numbers in the README "Measured" section.
- [x] **Step 6: Commit** with `git add README.md` and the message `docs(readme): add setup, usage, and measured budgets for M1`
