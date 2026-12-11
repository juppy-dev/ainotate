(inspect, metrics, id, x, y) => {
  const ids = new WeakMap();
  const nodes = new Map();
  let next = 0;
  function describe(element) {
    if (!element?.isConnected) return null;
    if (!ids.has(element)) {
      ids.set(element, ++next);
      nodes.set(next, new WeakRef(element));
    }
    return { node: ids.get(element), ...inspect.call(element, globalThis.ainotateAstroSources) };
  }
  const { url, scroll_x, scroll_y, inner_w, inner_h } = metrics;
  function unchanged() {
    return location.href === url && scrollX === scroll_x && scrollY === scroll_y
      && innerWidth === inner_w && innerHeight === inner_h && visualViewport.scale === 1;
  }
  const capture = {
    id,
    at(x, y) {
      return unchanged() ? describe(document.elementFromPoint(x, y)) : null;
    },
    parent(node) {
      const parent = nodes.get(node)?.deref()?.parentElement;
      return unchanged() && parent !== document.documentElement ? describe(parent) : null;
    }
  };
  globalThis.ainotateCapture = capture;
  return visualViewport.scale === 1 ? { metrics, hit: capture.at(x, y) } : null;
}
