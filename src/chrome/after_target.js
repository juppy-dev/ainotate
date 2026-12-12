async ({ selector, source_file, source_loc, target_box, crop, reveal }) => {
  const sleep = ms => new Promise(done => setTimeout(done, ms));
  // Hot reload lands asynchronously. Wait for the load and 500 ms without new resources.
  const deadline = performance.now() + 5000;
  while (document.readyState !== "complete" && performance.now() < deadline) await sleep(50);
  let seen = performance.getEntriesByType("resource").length;
  let quiet = performance.now();
  while (performance.now() - quiet < 500 && performance.now() < deadline) {
    await sleep(100);
    const now = performance.getEntriesByType("resource").length;
    if (now !== seen) {
      seen = now;
      quiet = performance.now();
    }
  }
  let element = null;
  try {
    element = document.querySelector(selector);
  } catch {}
  if (!element && source_file) {
    // Astro's dev toolbar strips these attributes; WebKit keeps the originals in a side table.
    const kept = globalThis.ainotateAstroSources;
    for (const candidate of document.querySelectorAll("*")) {
      const saved = kept?.get(candidate) || {};
      const file = candidate.getAttribute("data-astro-source-file") ?? saved["data-astro-source-file"];
      const loc = candidate.getAttribute("data-astro-source-loc") ?? saved["data-astro-source-loc"];
      if (file === source_file && (!source_loc || loc === source_loc)) {
        element = candidate;
        break;
      }
    }
  }
  if (!element) return { error: "The element is no longer on the page." };
  let box = element.getBoundingClientRect();
  // Keep the selection's margins around the element, so a fix that resizes it stays in frame.
  const clip = () => ({
    x: box.x + crop.x - target_box.x,
    y: box.y + crop.y - target_box.y,
    width: Math.max(1, box.width + crop.width - target_box.width),
    height: Math.max(1, box.height + crop.height - target_box.height),
  });
  let restore = null;
  const c = clip();
  if (reveal && (c.x < 0 || c.y < 0 || c.x + c.width > innerWidth || c.y + c.height > innerHeight)) {
    restore = { x: scrollX, y: scrollY };
    scrollTo({
      left: scrollX + c.x - Math.max(0, (innerWidth - c.width) / 2),
      top: scrollY + c.y - Math.max(0, (innerHeight - c.height) / 2),
      behavior: "instant",
    });
    await new Promise(done => requestAnimationFrame(() => requestAnimationFrame(done)));
    box = element.getBoundingClientRect();
  }
  return {
    url: location.href,
    clip: clip(),
    scroll_x: scrollX,
    scroll_y: scrollY,
    inner_w: innerWidth,
    inner_h: innerHeight,
    restore,
  };
}
