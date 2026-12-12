<div align="center">

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="assets/logo-dark.svg">
  <source media="(prefers-color-scheme: light)" srcset="assets/logo-light.svg">
  <img alt="ainotate" src="assets/logo-light.svg" width="340">
</picture>

### Point at what's wrong. Your coding agent fixes it.

Visual review notes for Claude Code and Codex. A native macOS menu bar app, written in Rust.

[![macOS 15.2+](https://img.shields.io/badge/macOS-15.2%2B-111111?logo=apple&logoColor=white)](#install)
[![Rust 2024](https://img.shields.io/badge/Rust-2024_edition-DEA584?logo=rust&logoColor=white)](Cargo.toml)
[![MCP](https://img.shields.io/badge/MCP-Claude_Code_%C2%B7_Codex-6366F1)](#what-your-agent-sees)
[![License: MIT OR Apache-2.0](https://img.shields.io/badge/license-MIT_OR_Apache--2.0-8B5CF6)](#license)
[![PRs welcome](https://img.shields.io/badge/PRs-welcome-22C55E)](#contributing)

[![GitHub stars](https://img.shields.io/github/stars/juppy-dev/ainotate?style=flat&logo=github&color=6366F1)](https://github.com/juppy-dev/ainotate/stargazers)
[![GitHub forks](https://img.shields.io/github/forks/juppy-dev/ainotate?style=flat&logo=github&color=6366F1)](https://github.com/juppy-dev/ainotate/network/members)
[![Open issues](https://img.shields.io/github/issues/juppy-dev/ainotate?style=flat&color=8B5CF6)](https://github.com/juppy-dev/ainotate/issues)
[![Contributors](https://img.shields.io/github/contributors/juppy-dev/ainotate?style=flat&color=8B5CF6)](https://github.com/juppy-dev/ainotate/graphs/contributors)
[![Last commit](https://img.shields.io/github/last-commit/juppy-dev/ainotate?style=flat&color=8B5CF6)](https://github.com/juppy-dev/ainotate/commits)

[Why](#why-ainotate) · [How it works](#how-it-works) · [Install](#install) · [Usage](#review-a-page) · [Contributing](#contributing)

<br>

<img alt="Capturing a note on a button in the ainotate review window" src="docs/images/capture.png" width="880">

</div>

## Why ainotate

Coding agents are good at changing a UI and bad at seeing one. Front-end review still runs on vague messages, pasted screenshots, and checking every fix by hand. ainotate turns each piece of feedback into a precise, local note your agent can read.

| Without ainotate | With ainotate |
| --- | --- |
| “The button near the bottom feels off.” The agent guesses which element you mean. | Click the element. The note records its selector, computed styles, and the **Astro source file and line**. |
| A pasted screenshot loses the URL, viewport size, and color scheme. | Each note keeps a **crop**, the **surrounding view** with the selection outlined, and the **full viewport** at native resolution, plus the page metadata. |
| Feedback goes out one chat message at a time. | Capture as many notes as you like with **Hyper+A**. When you say **done**, the agent picks them all up. |
| You re-open the page to check every fix. | When the agent resolves a note, ainotate takes an **after-image** of the same element, so you can compare the two images. |
| Feedback is scattered across chat history. | Notes are plain files in `<project>/.ainotate/notes/`, readable offline and easy to diff. |
| Many review tools need an account and upload your screenshots. | Everything stays on your Mac. During a review, the only observed TCP connection was to Chrome on `127.0.0.1`. |

## How it works

```mermaid
flowchart LR
    capture["You press Hyper+A<br/>and click an element"] --> note[("Note saved in<br/>.ainotate/notes")]
    note --> read["Agent calls<br/>list_notes and get_note"]
    read --> fix["Agent edits<br/>the code"]
    fix --> resolve["Agent calls<br/>resolve_note"]
    resolve --> after["ainotate captures<br/>an after-image"]
    after --> verify{"You verify"}
    verify -- "Close Note" --> done(["Done"])
    verify -- "Reopen… with a follow-up" --> read
```

<table>
  <tr>
    <td width="50%"><img alt="The Notes window listing three open notes" src="docs/images/notes.png"></td>
    <td width="50%"><img alt="A resolved note with its selection and after-image side by side" src="docs/images/verify.png"></td>
  </tr>
  <tr>
    <td align="center"><b>Review your notes</b><br>Thumbnails, comments, source locations, and screenshots, even with the dev server stopped.</td>
    <td align="center"><b>Verify the fix</b><br>The agent’s summary next to the before and after images. Close the note, or reopen it with a follow-up.</td>
  </tr>
</table>

## Features

- **Element-aware capture.** Hover to snap to an element, press ↑ and ↓ to move between parent and child, or drag any rectangle. Hover states are captured when you hover before pressing Hyper+A.
- **Source mapping.** WebKit and the isolated review Chrome read Astro’s source attributes, so a note can point at `src/components/Hero.astro:18`.
- **Native review window.** Review a local dev server in a built-in WebKit window, with live reload and no Screen Recording permission. Hosted sites open in an isolated Chrome profile that keeps your review logins.
- **MCP tools for agents.** `start_review`, `list_notes`, `get_note`, and `resolve_note` work with Claude Code and Codex. The installer registers them for you.
- **After-images.** When an agent resolves a note during that project’s review, ainotate captures the element again where it now sits, at its new size. If that isn’t possible, the note records why.
- **Edit, re-crop, and delete.** Fix a comment, choose a new area from the saved viewport, or move a note to the Trash.
- **Light footprint.** About 33 MiB of memory at idle, and a 61 ms median from shortcut to visible overlay.

## Install

Requires macOS 15.2 or later, Rust, the Xcode command-line tools, and a valid Apple Development signing identity in your login keychain. The default review browser also needs Google Chrome in `/Applications`. Native local reviews use the system WebKit. Run these commands from the checkout.

```sh
scripts/bundle.sh
~/Applications/ainotate.app/Contents/MacOS/ainotate install
open -g -a ~/Applications/ainotate.app
```

On macOS 27 with Thaw, keep the app in `/Applications/ainotate.app` and link `~/Applications/ainotate.app` to it. The commands above use that link, and future builds update the copy in `/Applications`. [Thaw’s guide to missing menu bar items](https://www.getthaw.app/docs/thaw/frequent-issues)

For Chrome or full-display capture, open **System Settings → Privacy & Security → Screen & System Audio Recording**. Enable **ainotate**. If it is missing, click **+**, press **⇧⌘G**, enter `~/Applications/ainotate.app`, and click **Open**. Quit and reopen ainotate if macOS requests it. Capturing the embedded WebKit page needs no Screen Recording permission.

The installer links `~/.local/bin/ainotate`, registers the app as a login item, configures each installed agent’s MCP server, and adds a marked review workflow to `~/.claude/CLAUDE.md` and `~/.codex/AGENTS.md`. Put `~/.local/bin` on your shell’s `PATH` if needed. Start a fresh agent session to pick up the integration.

ainotate lives in the menu bar. It appears in the Dock only while the Notes or review window is open.

## Review a page

From the project directory, pass the URL of a running site.

```sh
ainotate review localhost:4321
```

Use `--project /path/to/project` when starting elsewhere. A dedicated Chrome profile keeps review logins between sessions. Repeating the command for the same project opens another Chrome tab or navigates the existing native page.

For a local dev server, turn on **Use Native Window for Local Reviews** in the ainotate menu. This setting applies to menu, CLI, and agent starts. HTTP and HTTPS addresses on `localhost`, IPv4 loopback, or `[::1]` open in ainotate. **Notes** and **Back to Page** switch views without losing your place. Choose **Annotate** to freeze the page, or hover an element and press **Hyper+A** to capture its hover state. **Open in Chrome** opens the current URL in the isolated review profile. Hosted reviews always use Chrome.

To start from the menu bar, choose **Start Review** in the ainotate menu and enter the website address. Leave **Save notes in** set to **Inbox**, or pick **Choose Project Folder…**. During a review, the menu bar icon shows the open-note count, and the menu lists the capture shortcuts.

To open the native window yourself, choose **New Window** in the ainotate menu, or press **⌘N** while ainotate is active. Enter a local address to start a review there, even with the setting off. Notes go to the running review’s project, or to the inbox when no review is open. A hosted address, or **Open in Chrome**, starts the review in Chrome instead. When a local page is already open, New Window brings it to the front.

### Shortcuts

**Hyper** means **Control + Option + Shift + Command**. Both shortcuts are active during a review.

| Shortcut or gesture | Action |
| --- | --- |
| Hyper+A | Freeze the native page under the pointer, or the display when pointing elsewhere. |
| Move, then click | Snap to a page element. Hover the element before pressing Hyper+A to capture its hover state. |
| Drag | Frame any rectangle, including content from another app. |
| ↑ / ↓ | Expand to the parent or return to the previous child. |
| 1 / 2 / 3 | Start with a 320 × 200, 640 × 400, or 1024 × 640 point selection. |
| Drag an edge or corner | Resize the selection while keeping your draft. Drag elsewhere to draw a new selection. |
| Space | Frame the page viewport or the underlying window. |
| Hyper+S | Freeze the whole display and open its note field. |
| Return | Save and return to the previous app. |
| Command+Return | Save and frame another note from the same frozen image. |
| Escape | Discard the current draft and return to the previous app. |

### The Notes window

Choose **Open Notes** in the ainotate menu to review saved feedback. While ainotate is active, press **⌘L**. Choose the inbox or a project folder in the upper left. Saved notes work with the dev server stopped.

| View | What you can do |
| --- | --- |
| Open | Select a thumbnail, inspect the selection or its context, and edit the comment. **Re-crop…** picks a new area from the saved screenshot. **Delete…** moves a note to the Trash. Reopened notes include the reviewer’s follow-up. |
| To verify | Read the agent’s fix. Compare images when an after-image is available. ainotate takes one when the agent resolves a note during that project’s review, or says why it couldn’t. Choose **Close Note** to archive the fix or **Reopen…** to send a follow-up to the agent. |
| Closed | Read archived notes, including their feedback and screenshots. |

**Show Notes in Finder** opens the active review’s notes folder. After a review ends, it opens the last review’s folder, including after an app restart. Before the first review it opens the inbox.

## What your agent sees

Each note lives at `<project>/.ainotate/notes/NNNN/`. Choosing a folder within a Git checkout uses the checkout root. The default inbox is `~/.ainotate/inbox/.ainotate/notes/`.

| File | Contents |
| --- | --- |
| `note.md` | Feedback and status, plus the URL, target, styles, and source location when available. |
| `crop.png` | The selected area. |
| `context.png` | The surrounding view, with the selection outlined. |
| `viewport.png` | The native-resolution reference image. |
| `after.png` | The element after the agent’s fix, when ainotate could capture it. |

Here is a trimmed `note.md` from the review shown above.

```yaml
---
id: 2
status: resolved
url: http://localhost:4321/
viewport: { width: 1280, height: 744, dpr: 2.0 }
target:
  selector: '#cta'
  tag: button
  text: Start a project →
  styles:
    background-color: rgb(34, 52, 60)
    font-size: 15px
    padding: 6px 10px
source:
  file: src/components/Hero.astro
  line: 18
  column: 7
  component: Hero
---
Button feels cramped. Match the Figma padding of 16 × 28.

## Agent
Increased the primary button padding to 16px × 28px.
```

The MCP tools are `start_review`, `list_notes`, `get_note`, and `resolve_note`. Tell your agent **done** when the notes are ready. It can read the crop and context inline or open the listed local paths. Both inline PNGs have a maximum long edge of 1568 pixels. `get_note` adds the after-image as a third image when there is one. Resolution records the agent’s summary in `note.md`.

## Current scope

WebKit and the isolated review Chrome supply element context and Astro source locations when the page provides them. Other apps and unrecognized geometry produce pixels-only notes. The [workspace verification](docs/plans/2026-12-08-native-review-workspace.md#2-bring-the-local-page-into-the-window) covers live reload, hover capture, and why WebKit is opt-in. Motion replay, full-page capture, and React/Next source mapping are still planned.

## Measured

At M1 acceptance on Apple Silicon running macOS 27.0.1, the app used **33,872 KiB RSS** after 62 seconds idle. During a review, its only observed TCP connection was to Chrome on `127.0.0.1`. The signed bundle with resizable selections occupies **5,928 KiB**.

Ten warm Hyper+A captures had a **61 ms median** from shortcut to visible overlay. The first capture took 162 ms. Across 22 live pointer moves, median snap latency was **1.393 ms**. One move took 45.833 ms, above the 16 ms target.

The overlay now redraws the two changed regions and their labels. In 80 paired offscreen AppKit draws at 2880 × 1800, final repaint time was 3.807 ms median and 4.047 ms maximum. The full-redraw comparison took 37.557 ms median. The live snap measurements preceded this change.

During end-to-end testing, Claude Code and Codex each applied two captured notes to the local page and saved a resolution for each note. Codex read all four of its images inline.

## Remove integrations

```sh
ainotate uninstall
```

This removes the CLI link, MCP registrations, managed instruction blocks, and login item. Your notes and review Chrome profile stay on disk. The installed app is accessible at `~/Applications/ainotate.app`.

## Contributing

ainotate is young, and contributions of every size are welcome: bug reports, docs fixes, new source mappings, and features. If you review websites with a coding agent, your feedback on the workflow is a contribution too.

**Good places to start**

- **React and Next.js source mapping.** Astro works today. Mapping elements to source in other frameworks would help the most people.
- **Full-page capture.** Capture content below the fold in one note.
- **Motion replay.** Record a short clip for animation and transition feedback.
- **Your rough edges.** If something surprised you, [open an issue](https://github.com/juppy-dev/ainotate/issues) with what you expected.

**Build and test**

```sh
cargo test                   # unit and integration tests
cargo clippy --all-targets   # lints
cargo fmt --check            # formatting
scripts/bundle.sh            # signed app in ~/Applications
```

**Where things live**

| Path | What it does |
| --- | --- |
| `src/app/` | AppKit UI: menu bar item, capture overlay, Notes window, and the WebKit review page. |
| `src/chrome/` | Review Chrome over the DevTools protocol: launch, element context, and after-images. |
| `src/store/` | The on-disk note format and its locked, atomic writes. |
| `src/review.rs` | Review lifecycle shared by the menu, the CLI, and agents. |
| `src/mcp.rs` | The MCP server that agents talk to. |
| `docs/` | The [design spec](docs/specs/2026-12-06-ainotate-design.md), implementation plans, and diagrams. |

**Before you open a pull request**

1. For a larger change, open an issue first so we can agree on the approach.
2. Keep each pull request focused on one change, with tests for new behavior.
3. Write commits in the [Conventional Commits](https://www.conventionalcommits.org/) style, such as `fix(review): keep resized elements whole in after-images`.
4. Make sure `cargo test`, `cargo clippy --all-targets`, and `cargo fmt --check` pass.

### Contributors

<a href="https://github.com/juppy-dev/ainotate/graphs/contributors">
  <img alt="Contributors" src="https://contrib.rocks/image?repo=juppy-dev/ainotate">
</a>

### Star history

<a href="https://star-history.com/#juppy-dev/ainotate&Date">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="https://api.star-history.com/svg?repos=juppy-dev/ainotate&type=Date&theme=dark">
    <img alt="Star history chart" src="https://api.star-history.com/svg?repos=juppy-dev/ainotate&type=Date" width="600">
  </picture>
</a>

## License

Licensed under either of [Apache License, Version 2.0](LICENSE-APACHE) or [MIT license](LICENSE-MIT), at your option.

Unless you explicitly state otherwise, any contribution intentionally submitted for inclusion in ainotate by you, as defined in the Apache-2.0 license, shall be dual licensed as above, without any additional terms or conditions.
