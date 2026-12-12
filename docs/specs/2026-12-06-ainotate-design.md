# ainotate — Design

- **Date:** 2026-12-06
- **Status:** Approved in brainstorming. Builder check done: minor gaps settled and marked *(my call)*, no open questions for the user. Ready for an implementation plan.
- **Diagrams:** [docs/diagrams/ainotate-architecture.md](../diagrams/ainotate-architecture.md)

## 1. Intent

ainotate is a small native macOS tool for reviewing websites visually and handing the findings to a coding agent.

The main loop:

1. An agent such as Claude Code or Codex CLI builds or changes a site.
2. The user reviews the running result in a browser, on localhost or a deployed URL.
3. At any moment the user presses a hotkey. That freezes the screen, frames the exact spot, and attaches a note.
4. Each note goes back to the agent as a self-contained fix task, with enough context for the agent to find the code.
5. The agent fixes the notes.
6. The user verifies each fix against before/after screenshots.

Two things make this hard and worth building:

- **Transitional states** (hover, transitions, animations) disappear when the mouse moves or time passes. Ordinary screenshot tools lose them.
- **Pixels alone** tell an agent *what* looks wrong but not *where in the code*. Notes need the element, its styles, and its source location.

Reviewing sites the user has no code for (clients, competitors, inspiration) is a secondary use. Those notes get pixels and page context but no source links.

## 2. Goals, non-goals, anti-goals

### Goals

- Capturing a targeted crop is the main action. Full screen and full page are available on demand.
- Hover states, transitions, and animations can be captured reliably, either by freezing the frame, by pausing the page's animations, or with a retroactive replay buffer.
- Every note is self-contained: crop, context, text, page details, and a source link when one is available.
- Claude Code and Codex CLI both have first-class access over MCP. The agent can start a review and work through the notes.
- The loop is two-way: agents resolve notes, and the user verifies or reopens them.
- The app is very fast and lightweight (see §11).

### Non-goals (v1)

- Browser extensions.
- Drawing tools: arrows, freehand, text on the image. The crop is the marker.
- Note categories, priority, or severity fields.
- Switching viewport sizes for responsive review. Use Chrome DevTools device mode in the review Chrome; the note records the emulation.
- Console errors and network failures in notes.
- Source links for Svelte. Astro and React/Next come first.
- Agents fixing notes live while the user is still reviewing.
- Distribution: notarization, an installer, auto-update. It's built for one user, with code clean enough to open-source later.
- Freezing JavaScript timers (virtual time). The spike showed it breaks pages.

### Anti-goals

These would count as failure even if everything technically works:

- Any lag, or the browser losing focus, during review.
- Agents misreading notes because context is missing.
- Setup needed for each project.

## 3. Constraints and facts

All of these were checked on 2026-12-06.

- **Environment:** macOS 27.0.1 on Apple Silicon. Chrome 158. Rust 1.100 (Homebrew). Xcode installed. Claude Code 2.1.337. Codex CLI 0.174.
- **Signing:** the keychain has an `Apple Development` code-signing identity. There's no paid Developer Program. Signing every build with this identity keeps the Screen Recording permission across rebuilds.
- **Chrome 136+** ignores `--remote-debugging-port` on the default profile. Debugging needs a non-default `--user-data-dir`. Since Chrome 144 the default profile can be debugged through `chrome://inspect/#remote-debugging`, but that shows an Allow prompt on every connection plus a "controlled by automated test software" bar. That's why it was rejected.
- **Codex** stops an MCP tool call after 60 s by default (`tool_timeout_sec`). The Claude Code CLI allows much longer. No ainotate tool may block for long.
- **Images:** both agents read an image when given its file path (Claude: `Read`/`@file`; Codex: `view_image`/`-i`). Neither can watch video. I couldn't confirm that Codex shows MCP image results to the model, so every image goes out both inline and as a file path.
- **Global hotkeys:** the user's Caps Lock is a Hyper key (⌃⌥⇧⌘) through Hyperkey. Rectangle uses ⌃⌥⌘ shortcuts. Raycast is installed, but its shortcuts can't be read.
- **Frameworks in the user's projects:** React 10, Astro 6, Next 4, GSAP 3, SvelteKit 1.
- **TCC (macOS privacy permissions):** the Screen Recording permission belongs to whichever process macOS considers responsible. The capture engine must therefore run in the app bundle, launched through LaunchServices. If the terminal or an agent spawned it as a child, the permission would be looked up on Herdr or the terminal instead.

## 4. Approaches considered

### How the app reads the page

**Decision of 2026-12-08.** Local reviews will open in ainotate’s own window using the system WebKit engine. The page gets the window with an address field, Reload, Annotate, and Notes. Open in Chrome will use the existing isolated review profile for Chromium rendering and DevTools. Hosted reviews continue through that profile. The first delivery is the native Notes window. The local browser becomes the default after checks for live reload, animated hover capture, and memory use on a real development server. See the [delivery plan](../plans/2026-12-08-native-review-workspace.md).

**Rollout, 2026-12-10.** WebKit is available through **Use Native Window for Local Reviews**. Combined app and WebKit helper RSS exceeded the active-review budget on the test project, so Chrome remains the default.

These were the choices at M1:

| | Approach | Trade-off |
|---|---|---|
| **A ✓** | Native menu-bar app plus a dedicated **review Chrome**: a separate profile with a debugging port, driven over DevTools Protocol. | Real Chrome engine and DevTools, no prompts, no banner (verified). Costs a one-time login per site in that profile, and daily extensions aren't available there. |
| B | Native app plus the user's everyday Chrome through `chrome://inspect` remote debugging. | An Allow prompt on every connection, and an automation bar that makes the reviewed viewport shorter. |
| C | Own mini-browser with an embedded WebKit view. | Safari's engine, separate logins, no Chrome DevTools, and browser chrome to build. |
| D | Pixels only. | Works with any app, but no element snap, page details, pausing, full page, or source links. **Kept as the automatic fallback** for windows other than the review Chrome. |
| — | Chrome extension. | Rejected by the user. Not needed. |

### How notes reach the agent (decided: MCP)

| | Approach | Trade-off |
|---|---|---|
| Files plus command-line tool plus skill | No setup at all. Images opened by path. | The user preferred MCP. |
| **MCP ✓** | Structured tools, images inline, and the agent can start a review. | Must be registered in each agent, which `ainotate install` handles. |

Notes are still stored as plain files. MCP is the agent's interface to them.

### How to pause JavaScript animations (decided: rAF gate)

| | Approach | Result in the spike |
|---|---|---|
| `gsap.globalTimeline.pause()` / `gsap.ticker.sleep()` through `window.gsap` | **Doesn't work.** Bundled (npm) GSAP never sets `window.gsap`: in the ESM build `_installScope = {}`. | — |
| Virtual time (`Emulation.setVirtualTimePolicy`) | Didn't freeze anything, and after it was turned off nothing animated at all. | Rejected |
| **DevTools `Animation.setPlaybackRate(0)` plus an injected `requestAnimationFrame` gate ✓** | Froze CSS, WAAPI, GSAP tweens, the GSAP ticker, and raw rAF loops (≤3 px of residual movement from one in-flight frame). | Chosen |

## 5. Architecture

There is one Rust binary, `ainotate`, inside `ainotate.app` (LSUIElement: menu bar only, no Dock icon). It has these subcommands:

- **`ainotate`** (no arguments, or launched by LaunchServices): the menu-bar app. It owns everything stateful: the hotkeys, the capture engine, the review Chrome connection, the overlay, the notes window, and the notes store.
- **`ainotate review <url> [--project <dir>]`**: the user's command-line entry point.
- **`ainotate mcp`**: the MCP stdio server that agents spawn. It's a thin shim.
- **`ainotate install` / `ainotate uninstall`**: setup (§10.4).

`review` and `mcp` are clients. They talk to the running app over a Unix socket at `~/.ainotate/ainotate.sock` using JSON lines. If the app isn't running, the client starts it with `open -g -a ainotate` (through LaunchServices, which keeps the app's own screen permission) and waits for the socket. Clients never capture the screen themselves.

The app's components are shown in the diagram (§ architecture):

- **Hotkeys:** Carbon `RegisterEventHotKey`, which needs no Accessibility permission. Registered only while a review is active.
- **Capture engine:** ScreenCaptureKit (macOS 15.2+ APIs). A continuous `SCStream` runs during a review and serves both the instant freeze and the replay buffer. One-shot `SCScreenshotManager` captures are the fallback.
- **Review Chrome controller:** launches and owns the review Chrome, holds a DevTools connection, installs the rAF gate, logs animations, and answers element and context queries.
- **Local review window:** WKWebView shares an AppKit window with Notes. WebKit snapshots supply the frozen viewport. An isolated script reads elements and styles and retains Astro source locations when the dev toolbar removes its attributes. Notes hides the page without unloading it.
- **Overlay:** the freeze-and-frame UI (§7).
- **Notes store:** reads and writes the note folders (§8).
- **Notes window and menu-bar dropdown:** §9.

UI technology: Rust with `objc2` bindings straight to AppKit and ScreenCaptureKit. No web UI, no Tauri, no egui.

## 6. Review lifecycle

A review can start in four ways:

1. **From an agent:** it calls MCP `start_review(url, project_dir)`, usually after offering one line to the user (§10.3).
2. **From the command line:** `ainotate review localhost:4321` at the repo root. The project is the current git root.
3. **From the menu bar:** “Start Review” asks for the website address. “Save notes in” defaults to Inbox each time. “Choose Project Folder…” uses the selected folder or its enclosing Git root.
4. **From the review window:** “New Window” (⌘N) shows the native window with an empty address field. A local address starts the review there regardless of the native-window setting; a hosted address or Open in Chrome starts it in Chrome. Notes go to the active review’s project, otherwise the inbox. An already open local page comes to the front instead.

Starting a review:

1. For an opted-in loopback HTTP(S) URL, open the local page in ainotate. Otherwise launch the review Chrome, or reuse it if it's already running:
   - Binary: `/Applications/Google Chrome.app/Contents/MacOS/Google Chrome`
   - Flags: `--user-data-dir=~/.ainotate/chrome-profile --remote-debugging-port=0 --no-first-run --no-default-browser-check <url>`
   - Read the port and browser WebSocket path from `<user-data-dir>/DevToolsActivePort`.
   - Attach to every page target with `Target.setAutoAttach {autoAttach: true, waitForDebuggerOnStart: true, flatten: true}`, so the rAF gate (§7.6) is installed with `Page.addScriptToEvaluateOnNewDocument` before any page script runs.
2. Start the `SCStream` replay buffer on the display that shows the review Chrome window.
3. Register the hotkeys.
4. Mark the review active. The menu-bar icon shows its state and the number of open notes.

Only one review runs at a time:
- If the user starts another review from the command line or the menu bar while one is active, the app asks them first.
- If an agent calls `start_review` while a review for a different project is active, the tool returns at once with an error naming the active review, so the agent can ask the user to end it. It never blocks on a dialog. *(My call: Codex stops tool calls after 60 s.)*
- `start_review` for the project that's already under review navigates the native page or opens a new Chrome tab.

`ainotate review` outside a git repo uses the current directory as the project and skips the `.git/info/exclude` entry. *(My call.)*

The review stays open through each fix-and-verify round. **End review** unregisters the hotkeys, releases the embedded page, and disconnects from DevTools. Quitting Chrome ends a Chrome-only review; it does not end a native review with a Chrome comparison open. The review Chrome profile stays on disk, so logins persist.

Notes belong to the repo, not to a review or an agent session. The next review in the same repo continues the note numbering.

## 7. Capture

### 7.1 Hotkeys (active only during a review)

| Hotkey | Action |
|---|---|
| **Hyper+A** | Annotate: freeze, then frame a crop, then write the note |
| **Hyper+S** | Full screen: the display under the cursor, then the note box |
| **Hyper+P** | Full page: the whole scrolling page through DevTools (review Chrome only), then the note box |
| **Hyper+R** | Save replay: the last ~5 s, framed on the last frame, then the note box |
| **Hyper+F** | Pause or resume the page's animations (review Chrome only) |

### 7.2 Freeze and frame (Hyper+A): overlay design "A · Bare"

In the native page, the image and context requests go directly to WKWebView before the overlay appears. The overlay covers its viewport. **Hyper+S** still captures the full display. On the display-capture path, these happen in parallel at keydown:

- **Frame:** take the newest frame from the running `SCStream` for the display under the cursor. That's effectively instant. If no stream frame is available, fall back to `SCScreenshotManager`, which the spike measured at 52–74 ms warm.
- **Page context**, only if the window under the cursor is the review Chrome: element at cursor, computed styles, URL, viewport, and so on (§8.2). This **must be read before the overlay appears**: once the overlay covers Chrome, the page loses `:hover`.

Then the overlay appears:

- It's a borderless window above everything on that display, showing the frozen frame. The rest is dimmed and the current crop stays lit.
- Display capture excludes ainotate’s own windows except for the visible native review page.
- While framing, the page's animations are paused (§7.6) so that live element boxes match the frozen frame. On exit they're restored to their previous state. *(Builder's call.)*

Framing keys:

| Input | Result |
|---|---|
| drag | rectangle crop |
| move | live outline of the element under the cursor, with a label `selector · W×H` |
| click | snap the crop to that element |
| ↑ / ↓ | snap out to the parent element, or back in to the child (`DOM.getNodeForLocation` returns the innermost node, e.g. a `SPAN` inside an `H1`) |
| 1 / 2 / 3 | Start a selection centred on the cursor at 320×200, 640×400 or 1024×640 pt. Drag its edges or corners to resize it. |
| Space | the whole viewport (WebKit or review Chrome) or the whole window (fallback) |
| Esc | cancel |

After framing, the note box sits below the crop when space allows. For a display-sized selection it sits inside the outline so the handles stay accessible. Drag any edge or corner to resize. Click another element or drag a new area to replace the selection on the same frozen frame. These gestures keep the draft and return keyboard focus to the note. The note box shows the filename and line, plus the page URL when available. Its tooltip includes the full source path.

- ↵ saves.
- ⌘↵ saves and returns to the same frozen frame to frame another crop.
- Esc discards.

macOS dictation works in the text field. An empty note is allowed and can be filled in later.

Screen coordinates map to page coordinates through the viewport origin: `(screenX, screenY + (outerHeight − innerHeight))`. macOS Chrome windows have no side frame, so the viewport's left edge is the window's left edge. This is correct at 100% zoom with DevTools undocked or docked to the right. Docked left or bottom, it isn't (risk §14.1).

### 7.3 Full screen (Hyper+S)

Captures the display under the cursor and goes straight to the note box. The crop is the whole display.

### 7.4 Full page (Hyper+P)

Uses `Page.captureScreenshot {captureBeyondViewport: true}` in the review Chrome. It's best effort: very tall pages get capped, and sticky or lazy-loaded content may look odd. The user said this feature can be dropped if it slows the main features down.

### 7.5 Replay (Hyper+R)

- The `SCStream` runs during a review on the display showing the review Chrome. Frames are hardware-encoded (VideoToolbox) into a ring of about 6 s. Raw Retina frames run about 43 MB each, so they can't be kept raw.
- Hyper+R copies out the last ~5 s, opens the freeze overlay on the last frame, and lets the user frame a crop once. That crop applies to every frame.
- The note gets:
  - `motion.png`: about 8 frames, picked where the cropped region changed most, laid out in one strip and each labeled with its time in milliseconds.
  - `motion.mp4`: the same clip, cropped, for the user.
  - The **animation log**: the review Chrome keeps the last ~10 s of `Animation` domain events (`animationStarted`: target node, property or name, duration, delay, easing, keyframes). Entries whose target box intersects the crop are attached, for example `.cta: transform 300ms cubic-bezier(.2,.8,.2,1)`. GSAP and rAF animations don't appear in this log; the frames cover them.

### 7.6 Pausing animations (Hyper+F)

- The **rAF gate** is installed through `Page.addScriptToEvaluateOnNewDocument` on every page in the review Chrome. It wraps `requestAnimationFrame` and `cancelAnimationFrame`. While paused, callbacks are queued instead of run; on resume they're flushed. The spike's version is in §13.
- Pausing does both of these: DevTools `Animation.setPlaybackRate(0)` (CSS and WAAPI), and `window.__ainotatePause(true)`. Resuming reverses both.
- The menu-bar icon shows a paused state.
- Animations driven by `setTimeout` or `setInterval` aren't caught. That's a known, accepted gap.
- The gate's global name should be hard to collide with. *(Builder's call.)*

### 7.7 Pixels-only fallback

If the window under the cursor isn't the review Chrome, every hotkey still works on pixels:

- Hyper+F and Hyper+P do nothing.
- Element snapping is unavailable.
- Notes record the app name and window title (from the `SCShareableContent` window list) instead of page context.
- Notes go to the active review's project.

## 8. Notes

### 8.1 Storage

```
<repo>/.ainotate/                 added to .git/info/exclude (never committed; .gitignore untouched)
  notes/
    0007/
      note.md                     frontmatter + your text + agent summary + follow-ups
      crop.png                    the framed crop
      viewport.png                clean viewport (review Chrome) or window/display (fallback), for re-cropping
      context.png                 viewport downscaled, with the crop outlined (what agents see)
      motion.png  motion.mp4      replay notes only
      after.png                   after-screenshot, added when the note is resolved
  archive/
    0003/ …                       closed notes move here; nothing is deleted automatically
  state.json                      next note id
~/.ainotate/inbox/                same layout, for reviews with no repo
```

- The app is the only process that writes to `.ainotate/`. MCP and the command line go through its socket, so the agent and the notes window can't conflict.
- `source.file` is stored relative to the project root when it's inside it, and as an absolute path otherwise. *(My call.)*
- Note ids are integers, unique per project, and never reused. Folders are named by the zero-padded id. *(My call: no text slug, so folder names never change when the note text is edited.)*
- Images given to agents are downscaled so the long edge is at most 1568 px. `crop.png` stays at native resolution if it's already smaller. *(My call: this keeps the agent's token cost down.)*

### 8.2 `note.md`

```markdown
---
id: 7
status: open                 # open | resolved | reopened | closed
kind: annotate               # annotate | screen | page | replay
created: 2026-12-06T16:40:12-08:00
url: http://localhost:4321/
app: Google Chrome (review)  # or app name + window title in fallback notes
viewport: { width: 1440, height: 900, dpr: 2, scroll_x: 0, scroll_y: 0 }
emulation: null              # device-mode metrics when active
color_scheme: light
reduced_motion: false
crop: { x: 24, y: 221, width: 150, height: 46 }   # CSS px, viewport-relative
target:                      # absent in fallback notes and when the crop isn't an element
  selector: "main .hero a.cta"
  tag: a
  text: "Start a project →"
  box: { x: 24, y: 221, width: 150, height: 46 }
  hover: true                # :hover was active at capture time
  styles: { transform: "translateY(-2px)", box-shadow: "0 8px 18px rgba(0,0,0,.25)" }
source: { file: src/components/Hero.astro, line: 42, column: 5, component: Hero }
animations: []               # replay notes only
---
Hover lift clips the shadow at the bottom

## Agent
Moved the shadow to a pseudo-element and added 12px bottom padding on .cta-row (Hero.astro:42, 58).

## Follow-ups
- 2026-12-06T17:10 — still clips below 400px wide
```

- `styles` keeps only the properties that matter for the element: those changed by `:hover`, and the layout and visual properties that differ from defaults. *(Builder's call: the exact rule set.)*
- **Source links:**
  - **Astro:** read `data-astro-source-file` and `data-astro-source-loc` from the element or its nearest ancestor. Astro adds these in dev. Verify the names against Astro 7.
  - **React / Next (React 19):** read the fiber on the DOM node (`__reactFiber$*`) in the page's main world, walk `_debugOwner` for component names, and resolve `_debugStack` call sites to `file:line` through the dev server's source maps. React Grab and bippy are prior art.
  - Best effort: always include the component name when there is one, and `file:line` when it can be resolved. Otherwise leave `source` out.

### 8.3 Status lifecycle

- `open` → `resolved`: the agent calls `resolve_note` with a summary. `after.png` is captured.
- `resolved` → `closed`: the user clicks ✓. The note moves to `archive/`.
- `resolved` → `reopened`: the user clicks ✗ and adds a follow-up comment. The agent sees the note again on its next pass.
- `reopened` → `resolved` → …

There's no draft state. Telling the agent "done" counts as submitting. Until then the user can edit, delete, or re-crop notes freely; re-cropping uses `viewport.png`.

**After-screenshot:**

1. On `resolve_note`, wait for the page to settle after HMR. That means the document has loaded and no new resource timing entries appeared for 500 ms, capped at 5 s. *(My call.)*
2. Find the element again by selector, then by source location.
3. Capture the saved selection, moved and resized with the element so its margins around the element stay the same, with `Page.captureScreenshot` using a clip. In the native window, a WebKit snapshot of the same rect; the page scrolls it into view first only if needed and then restores the scroll.
4. If the element is gone, the page isn't showing the note's URL, or no review of the project is open, record the reason as `after_skipped` in the frontmatter and skip `after.png`. The resolution stands either way. The agent's reply and the Notes window both show the reason.

## 9. UI surfaces

- **Overlay:** design "A · Bare" (§7.2). The approved mockup is in `.superpowers/brainstorm/` (`freeze-overlay.html`), not committed.
- **Notes window:** design "B" (`notes-list.html`). A normal window:
  - The project selector opens notes from the inbox or a chosen project folder without starting a review. On first open it uses the active review, the last review, or the inbox, in that order.
  - **Tabs:** Open / To verify / Closed.
  - **Left:** list rows with a thumbnail, the first line of text, and the id with `file:line`.
  - **Right:** detail with before/after images side by side, an editable text field, the agent's summary, context chips, and **✓ Close** / **✗ Reopen…** (a comment sheet).
  - **Also:** delete, and re-crop.
  - **Opens:** from the menu bar, or with ⌘L while the app is active.
- **Menu-bar dropdown:** review status (URL and project), "Start Review", "New Window ⌘N", "Open Notes ⌘L", "Pause animations", "End Review", "Quit". The icon shows the number of open notes and a paused indicator.
- **M1 Finder access.** “Show Notes in Finder” opens the active project’s notes folder. When idle, it opens the last review’s notes, or the inbox before the first review. The menu shows both capture shortcuts during a review.

## 10. Agent integration (MCP)

### 10.1 Server

`ainotate mcp` is a stdio MCP server that relays to the app over the socket. Its `instructions` field explains the loop (§10.3). Tool descriptions are specific enough to work without the global instructions.

### 10.2 Tools

| Tool | Arguments | Returns |
|---|---|---|
| `start_review` | `url`, `project_dir` | Review opened, the notes directory, and the reminder "wait until the user says they're done" |
| `list_notes` | `project_dir`, `status?` (default: open + reopened) | id, status, kind, first line, url, `source` |
| `get_note` | `project_dir`, `id` | `note.md` rendered as text, image blocks for `crop.png`, `context.png` and `motion.png`, plus absolute paths to every file |
| `resolve_note` | `project_dir`, `id`, `summary` | New status, and whether an after-shot was captured |

- Every tool returns quickly, well under Codex's 60 s default. Nothing blocks waiting for the user.
- The inbox can be reached by passing `~/.ainotate/inbox` as `project_dir`.

### 10.3 Agent behavior (taught by the server instructions and the global block)

1. After finishing frontend changes that are visible in a browser, **offer once per finished task**, not after every edit, in one line: "Open a review of `<url>`?" On yes, or whenever the user asks, call `start_review`.
2. Then **wait**. The user reviews, revises in the notes window, and says "done" in the terminal.
3. On "done", call `list_notes` and work through open and reopened notes **in capture order**: `get_note`, fix, then `resolve_note` with what changed.
4. **Skip** any note the agent can't act on confidently and leave it open. Ask about all skipped notes together at the end.
5. Finish by telling the user how many notes were resolved and that they can be verified in the notes window.

### 10.4 Install and uninstall

`ainotate install` is **idempotent**: running it N times gives exactly the same result as running it once.

1. Symlink `~/.local/bin/ainotate` to the binary inside the app bundle.
2. Register MCP:
   - Claude Code: `claude mcp get ainotate`, and if missing, `claude mcp add -s user ainotate -- ~/.local/bin/ainotate mcp`.
   - Codex: the same with `codex mcp …` (verify the subcommands; fall back to an `[mcp_servers.ainotate]` table in `~/.codex/config.toml`).
3. Upsert the instruction block in `~/.claude/CLAUDE.md` and `~/.codex/AGENTS.md`:
   - Replace whatever sits between the `<!-- ainotate:start -->` and `<!-- ainotate:end -->` markers.
   - Append the markers if they're missing.
   - Never touch anything outside them.
   - The block is about 5 lines, saying *when* to use ainotate.
4. Register the app as a login item (`SMAppService.mainApp`).

`ainotate uninstall` removes 2–4 and the symlink. Acceptance test: run `install` twice and diff the files to confirm nothing changed; then run `uninstall` and confirm the files match their state before install.

## 11. Performance budgets

| Metric | Budget |
|---|---|
| Idle memory (no review) | < 40 MB RSS, ~0% CPU |
| Hotkey to frozen overlay visible | < 100 ms (target < 50 ms using the stream frame) |
| Element snap per mouse move | < 16 ms (`getNodeForLocation` measured 0.13 ms p50) |
| Active review: CPU | < 5% average with the replay buffer (hardware encode) *(my call)* |
| Active review: memory | < 150 MB RSS *(my call)* |
| App bundle | < 15 MB |
| Network | Localhost only (DevTools and the socket). Nothing else, ever. |

## 12. Permissions, signing, privacy

- **Screen Recording:** required for display capture, including review Chrome, and granted to `ainotate.app`. WebKit page snapshots work without it. Hotkeys and element lookup need no Accessibility permission.
- **Signing:** every build is signed with the `Apple Development` identity, so the permission survives rebuilds.
- **Data:**
  - Screenshots can contain private data from logged-in pages. They stay in `.ainotate/`, which is excluded from git.
  - They reach a model provider only when an agent reads them.
  - The review Chrome's debugging port listens on localhost only. Any local process could drive the review profile, but that profile is separate from the user's daily one.
- During the spike, Herdr Core was given Screen Recording permission. That lets anything running in Herdr capture the screen. The user may revoke it, since ainotate has its own permission.

## 13. Spike findings (2026-12-06, throwaway, on `kaju-labs`)

- **Capture:**
  - Full Retina display (4112×2658): 52–74 ms warm, ~200 ms on the first capture.
  - `capture_image_in_rect`: 30–43 ms.
  - First `SCShareableContent::get()`: 95–230 ms, so prefetch it when a review starts.
- **Mapping:** a screen crop at the computed rect versus Chrome's own render of the `H1` had a mean absolute difference of 3.4, against 37.6 when shifted 12 pt. Checked visually as well.
- **Review Chrome:** no infobar. The top chrome measured 87 pt, and the only extra is a "Sign In to Chrome?" button. The debugging endpoint was ready in 1.0–1.6 s.
- **Pausing:** see §4. The gate used in the spike:
  ```js
  (()=>{const raf=window.requestAnimationFrame.bind(window),caf=window.cancelAnimationFrame.bind(window);
  let paused=false,q=new Map(),n=1e9;
  window.requestAnimationFrame=cb=>{if(!paused)return raf(cb);const id=++n;q.set(id,cb);return id};
  window.cancelAnimationFrame=id=>{if(q.delete(id))return;caf(id)};
  window.__ainotatePause=p=>{paused=p;if(!p){const c=[...q.values()];q.clear();c.forEach(cb=>raf(cb))}}})()
  ```
- **Notes for the DevTools client:**
  - The HTTP endpoint ignores `Connection: close`, so read the body by `Content-Length`.
  - It builds WebSocket URLs from the `Host` header, so include the port.
  - The spike's simple synchronous WebSocket client hung twice while `Animation` events streamed. Use a robust event-driven client.

## 14. Risks and open items

1. **Viewport origin.** The formula in §7.2 breaks with DevTools docked at the left or bottom, or at page zoom other than 100%. The builder should detect these cases (`Browser.getWindowForTarget`, zoom through `window.devicePixelRatio` against the display scale) or add a calibration step: template-match a thin strip of the frozen frame against `Page.captureScreenshot`.
2. **React source mapping.** React's internals change between versions, and source maps vary by bundler. Ship component names first; `file:line` when it resolves.
3. **Repeated screen-recording prompts.** macOS may ask the user to reconfirm Screen Recording from time to time for apps that use ScreenCaptureKit. The app can't avoid this, and it should be documented.
4. **Codex MCP images.** Verified with Codex CLI 0.174.0 on 2026-12-07. It read two real annotations, identified the button and heading from both inline PNG pairs, changed the fixture, and resolved both notes. Keep the absolute file paths as a fallback for other clients.
5. **Memory during review.** Retina full-display streaming. Capture the review Chrome's display at native resolution, encode in hardware, and measure against §11.
6. **The rAF gate only covers pages loaded after the review starts.** The review Chrome always loads pages fresh, and new tabs are covered by auto-attach.
7. **MCP output size.** Claude Code limits how much an MCP tool can return. Keep `get_note` to at most three images, each with a long edge of 1568 px or less, and measure real results early. If a limit is hit, shrink `context.png` first. File paths remain the fallback.

## 15. Decision log

**Decided by the user:**

- The main loop and that it's for their own sites.
- Freeze, then frame (one hotkey).
- Both full screen and full page (full page can be dropped).
- The crop plus the outlined viewport.
- Both pausing and the replay buffer.
- Note context levels 1–3; console and network deferred.
- Self-contained notes, resolvable by agents.
- Note box at the crop.
- No drawing tools.
- The performance budget.
- Just for them for now.
- Approach A with the pixels-only fallback.
- MCP for agents.
- Starting from the repo, with `.ainotate/` excluded from git, plus the inbox.
- On 2026-12-07, the user approved an optional project folder for menu-started reviews, the inbox as the default, and “Show Notes in Finder.” They requested resizable selections for the three size presets.
- On 2026-12-07, the user approved moving the signed app to `/Applications/ainotate.app` so Thaw could show its menu item. The previous path links to the moved bundle for CLI calls, agent integrations and updates.
- On 2026-12-08, the user approved delivering native Notes first, followed by an embedded WebKit window for local work. The isolated Chrome remains available for Chromium-specific reviews.
- The Hyper hotkeys.
- The replay frame strip plus the animation log.
- No category fields.
- ✓/✗ verification.
- The spike.
- A shared review profile.
- Source links for Astro plus React/Next.
- The agent offers a review.
- The user says "done" (no waiting tool).
- Idempotent install with global instruction blocks.
- After-screenshots.
- No draft state.
- A review lasts through every fix-and-verify round, with an archive.
- Unclear notes are skipped and asked about at the end.
- Overlay A.
- Notes window B.
- ⌘↵ for several notes from one freeze.
- Responsive review out of v1.
- The rAF gate in place of GSAP-specific pausing.

**My calls (to review):**

- AppKit through `objc2`, no web UI.
- One binary with subcommands.
- A socket shim between MCP/CLI and the app.
- The app launched through LaunchServices.
- `~/.ainotate/chrome-profile/`.
- `--remote-debugging-port=0` plus `DevToolsActivePort`.
- The stream frame used for the freeze.
- Pausing during framing.
- ↑/↓ parent/child snapping.
- Folders named by id only.
- Images capped at 1568 px.
- After-shot settle timing.
- Notes stored in `notes/` and `archive/`.
- Active-review budgets: < 5% CPU, < 150 MB.
- Login item through `SMAppService`.
- `start_review` failing fast when another project is under review.
- The current directory as the project outside git.
- The app as the only writer of `.ainotate/`.
- Source paths relative to the project root.
- Offering a review once per finished task.

## 16. Left to the builder

- Crate choices: `objc2-app-kit`, `screencapturekit` or `objc2-screen-capture-kit`, async runtime and DevTools client, YAML/markdown handling, MCP SDK.
- Overlay rendering details, preset sizes, outline and label styling within design A.
- Encoder settings, ring segmenting, the frame-selection algorithm for `motion.png`, and the strip layout.
- The socket protocol shape.
- The `styles` filter rules.
- Error and status UX, such as Chrome missing or permission missing.
- The test strategy: unit tests for the store, install idempotence and coordinate mapping; integration tests against a fixture page in the review Chrome.
- Build, bundle, and sign scripts.
