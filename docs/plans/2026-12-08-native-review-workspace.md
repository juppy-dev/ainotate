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

## Remaining M2 work

The [original milestone](2026-12-07-ainotate-m1-core-loop.md) also covers automatically taking an after-image, re-cropping from the saved viewport, and deleting a note. Those operations have their own acceptance checks. The Notes reader can display an existing after-image independently of automatic capture.
