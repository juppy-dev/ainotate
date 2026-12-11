# ainotate

A native macOS menu-bar app for reviewing websites with a coding agent. Open a local or live page, freeze the screen over the detail you want to change, and write a note. Claude Code and Codex can read the screenshot, element details, and Astro source location, then mark the note resolved.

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

## Review a page

From the project directory, pass the URL of a running site.

```sh
ainotate review localhost:4321
```

Use `--project /path/to/project` when starting elsewhere. A dedicated Chrome profile keeps review logins between sessions. Repeating the command for the same project opens another Chrome tab or navigates the existing native page.

For a local dev server, turn on **◎ → Use Native Window for Local Reviews**. This setting applies to menu, CLI, and agent starts. HTTP and HTTPS addresses on `localhost`, IPv4 loopback, or `[::1]` open in ainotate. **Notes** and **Back to Page** switch views without losing your place. Choose **Annotate** to freeze the page, or hover an element and press **Hyper+A** to capture its hover state. **Open in Chrome** opens the current URL in the isolated review profile. Hosted reviews always use Chrome.

To start from the menu bar, open **◎ → Start Review** and enter the website address. Leave **Save notes in** set to **Inbox**, or pick **Choose Project Folder…**. During a review, **◎** shows the open-note count and capture shortcuts.

To open the native window yourself, choose **◎ → New Window**, or press **⌘N** while ainotate is active. Enter a local address to start a review there, even with the setting off. Notes go to the running review’s project, or to the inbox when no review is open. A hosted address, or **Open in Chrome**, starts the review in Chrome instead. When a local page is already open, New Window brings it to the front.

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

Open **◎ → Open Notes** to review saved feedback. While ainotate is active, press **⌘L**. Choose the inbox or a project folder in the upper left. Saved notes work with the dev server stopped.

| View | What you can do |
| --- | --- |
| Open | Select a thumbnail, inspect the selection or its context, and edit the comment. **Re-crop…** picks a new area from the saved screenshot. **Delete…** moves a note to the Trash. Reopened notes include the reviewer’s follow-up. |
| To verify | Read the agent’s fix. Compare images when an after-image is available. ainotate takes one when the agent resolves a note during that project’s review, or says why it couldn’t. Choose **Close Note** to archive the fix or **Reopen…** to send a follow-up to the agent. |
| Closed | Read archived notes, including their feedback and screenshots. |

**◎ → Show Notes in Finder** opens the active review’s notes folder. After a review ends, it opens the last review’s folder, including after an app restart. Before the first review it opens the inbox.

Each note lives at `<project>/.ainotate/notes/NNNN/`. Choosing a folder within a Git checkout uses the checkout root. The default inbox is `~/.ainotate/inbox/.ainotate/notes/`.

| File | Contents |
| --- | --- |
| `note.md` | Feedback and status, plus the URL, target, styles, and source location when available. |
| `crop.png` | The selected area. |
| `context.png` | The surrounding view, with the selection outlined. |
| `viewport.png` | The native-resolution reference image. |

The MCP tools are `start_review`, `list_notes`, `get_note`, and `resolve_note`. Tell your agent **done** when the notes are ready. It can read the crop and context inline or open the listed local paths. Both inline PNGs have a maximum long edge of 1568 pixels. Resolution records the agent’s summary in `note.md`.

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
