# Design brief

Keep the reviewer’s attention on the exact pixels they meant to discuss. A cropped shadow, a shifted label or a hover transition should remain visible while they write.

## Review surfaces

| Surface | Visual and interaction direction |
| --- | --- |
| Menu bar | Use a native accessory app. The menu header names the active URL and project. The status item shows the open-note count during review. Start review, End review and Quit are the M1 menu actions. |
| Framing overlay | Fill the display under the pointer with the frozen image. Dim the surrounding area with 45% black. Leave the crop at full brightness and mark its edge with a 1.5 pt blue stroke. Show the selector and dimensions beside an outlined page element. |
| Note field | Anchor the native multiline field 8 pt below the crop. Show the source file and line when available, plus the page address when known. Keep a visible reminder for save, discard and save-and-continue. The field grows to four lines. |

## Keyboard, text and focus

Hyper is Control+Option+Shift+Command on this Mac. Hyper+A starts framing and Hyper+S goes straight to full-display capture. Keyboard presets, Space and parent/child navigation support adjusting the selection. The native field supports macOS dictation and accepts an empty note. Escape must work from framing and from text entry. Saving or discarding restores the app that was frontmost.

## Display fit and legibility

Use a visible border and a text label alongside dimming. Keep notes and keyboard hints readable over both light and dark pages. Anchor the field above the crop when there is too little space below. Clamp it at display edges. Clamp 320 × 200, 640 × 400 and 1024 × 640 pt presets to the available screen. Treat a drag under 4 pt on either axis as a click.

## Review conditions

Inspect a hovered Astro element, a window without page context and a crop at a Retina display corner. Verify focus restoration after save and discard. M1 uses the existing browser viewport. The notes window and side-by-side verification belong to M2.
