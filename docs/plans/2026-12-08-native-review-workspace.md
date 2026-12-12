# Native review workspace

## Decision · 2026-12-08

The reviewer approved a native window for local work, with WebKit as the intended default and the isolated review Chrome available for Chromium checks. Notes comes first. The storage format, agent tools, optional project folders, inbox default, and existing capture shortcuts carry forward.

## 1. Review saved notes

- Open Notes from the menu bar or with ⌘L while ainotate is active. Browse a project or the inbox, including after the dev server stops.
- Show thumbnails in capture order. Group open and reopened notes under Open, agent resolutions under To verify, and archived notes under Closed.
- Show the saved selection, surrounding context, comment, source, agent summary, and follow-ups. Show the comparison when an after-image exists.
- Allow edits to open feedback. Close a verified fix into the archive or reopen it with a follow-up visible to the agent. Refresh the window when captures and agent resolutions arrive.
- Exercise the native controls with isolated note files, including older notes with limited metadata. Verify changes through the store and the existing agent interface.

**Delivered 2026-12-09.** The signed app is installed in `/Applications`. A native offscreen run exercised project switching, the status filters, screenshot views, editing, follow-ups, archiving, and reopening the window with ⌘L. The signed MCP client resolved the same offline note twice. The installed app then served its archived text and original crop through MCP. The default Rust suite passed 100 tests, with nine opt-in tests skipped. Light and dark window layouts were checked at 916 × 558 and the window was resized to 740 × 380.

## 2. Bring the local page into the window

- Add an AppKit page view backed by WKWebView for loopback HTTP(S) dev servers. Offer the existing review Chrome for Chromium and hosted reviews.
- Share the window between the page and Notes. Preserve the page and its viewport when switching. Keep the address, Reload, Annotate, and Notes within reach.
- Route selection, source lookup, viewport metrics, and frozen pixels through the displayed WebKit page. Preserve the 1, 2, 3 selection sizes and edge resizing.
- Verify live reload and animated hover on a real project. Measure app and WebKit helper memory, idle and active, before changing the default for local reviews.

**Delivered as opt-in, 2026-12-10.** **◎ → Use Native Window for Local Reviews** applies to loopback HTTP(S) URLs from the menu, CLI, and MCP. Hosted reviews and **Open in Chrome** use the isolated review profile. The native window uses one toolbar with system controls so the page retains the rest of the viewport.

An offscreen release build exercised an isolated copy of a real Astro 7 site on `127.0.0.1`. Address entry, SPA address changes, Reload, a stopped-server error, and recovery worked. Switching to Notes and back preserved the JavaScript document, scroll position, and 916 × 514 viewport. The Astro dev server applied a CSS edit without reloading the document. The controls also fit the 740 × 380 minimum window in dark appearance.

An in-process mouse move triggered the booking button’s CSS hover transition. The same pixel in the 2× WebKit snapshot changed from RGB `(75, 48, 39)` to `(69, 48, 45)` and then `(42, 50, 74)`. The note recorded `hover: true` and `src/components/Booking.astro:33:161` after Astro removed its source attributes. MCP returned the saved crop byte-for-byte. Annotate opened the overlay; keys 1, 2, and 3 selected the expected sizes and edge drags kept the draft text. Both local Chrome handoff and hosted routing opened tabs in an isolated headless review Chrome.

| RSS sample (KiB) | ainotate test host | Web content | GPU | Networking | Sum |
| --- | ---: | ---: | ---: | ---: | ---: |
| Idle, 62 seconds after launch | 62,736 | 0 | 0 | 0 | 62,736 |
| Local page loaded, before capture | 116,480 | 123,264 | 63,264 | 23,376 | 326,384 |
| After capture and resize checks | 195,488 | 187,424 | 98,384 | 27,456 | 508,752 |
| Three seconds after End Review | 196,640 | 0 | 71,072 | 27,440 | 295,152 |

The samples use `ps` RSS and include only WebKit helpers attributed to the host. Adding RSS can count shared pages more than once. Even before capture, the sum was about 319 MiB against the 150 MB active-review budget. Chrome remains the default. One cold toolbar capture took 108 ms to show the overlay, above the 100 ms target; this was not a hardware-hotkey latency measurement.

The signed 6,220 KiB bundle was installed and relaunched from `/Applications/ainotate.app`. With the dev server stopped, the installed app answered IPC and its MCP client returned the original WebKit crop. The default Rust suite passed 102 tests; nine opt-in tests were skipped. Formatting and Clippy passed.

## 3. Finish the verify loop

The [original milestone](2026-12-07-ainotate-m1-core-loop.md) also covers deleting a note, automatically taking an after-image, and re-cropping from the saved viewport. They ship in that order, each with its own commit.

**Delete.** The Open view gains **Delete…** for open and reopened notes. After confirmation, the note folder moves to the macOS Trash, so it stays recoverable. Note ids are never reused. `NoteStore::delete(id, trash)` checks the status under the store lock and takes the move as a closure, which keeps AppKit out of the store and lets tests use a plain rename.

**After-image.** `resolve_note` still returns within a few seconds:

1. Resolve the note first. The after-image never blocks or undoes the resolution.
2. Only the active review’s project gets an after-image. The page must show the note’s URL, ignoring the fragment.
3. In the page, wait for the document to load and for 500 ms without new resource timing entries, capped at 5 s. Find the element by its saved selector, then by its Astro source location.
4. Capture the saved crop moved with the element and resized by the element’s change in size, keeping the crop’s margins around it. Round the clip outward to whole points, because WebKit snaps snapshot rects. Chrome uses a clipped `Page.captureScreenshot` beyond the viewport. WebKit snapshots the visible rect, scrolling the element into view first only when needed and restoring the scroll afterward.
5. Save `after.png`. Otherwise record the reason as `after_skipped` in the frontmatter, which Notes and the agent reply both show. Notes without a saved element are skipped with a reason.
6. `get_note` adds `after.png` as its third image when present.

**Delivered 2026-12-12.** Release self-test builds resolved two notes on the fixture page through the IPC handler, once in the native window and once in an isolated review Chrome. Each run saved a 440 × 160 `after.png` of the button at the saved offset, and recorded “The element is no longer on the page.” for a missing selector. Each resolution took about 0.5 s, mostly the settle wait.

**Re-crop.** Open and reopened notes gain **Re-crop…**. A sheet shows `viewport.png` with the current selection. Drag a new rectangle, or drag its edges and corners, then save. `crop.png` and `context.png` are regenerated from `viewport.png`, and `crop` is updated in viewport units. Note text, target, and source stay the same.

**Delivered 2026-12-12.** Page notes convert with their recorded device pixel ratio. Other notes infer it from `crop.png` against `crop`, and fall back to the main display's scale when `crop.png` was shrunk for agents. That fallback only affects the starting outline and the saved points, because the new images are cut from the pixels the user selected. A release self-test build opened the sheet on an 800 × 600 test viewport, dragged a new area through synthetic mouse events, widened it from the right edge, and saved. `crop.png` became 360 × 161 px, `crop` became 40, 93, 180 × 80.5, and `context.png` outlined the new area.
