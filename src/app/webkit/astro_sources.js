(() => {
  // Astro's dev toolbar removes these attributes after indexing the rendered elements.
  const sources = new WeakMap();
  globalThis.ainotateAstroSources = sources;
  const observer = new MutationObserver(records => {
    for (const { target, attributeName, oldValue } of records) {
      if (!oldValue) continue;
      const source = sources.get(target) || {};
      source[attributeName] = oldValue;
      sources.set(target, source);
    }
  });
  observer.observe(document, {
    subtree: true, attributes: true, attributeOldValue: true,
    attributeFilter: ["data-astro-source-file", "data-astro-source-loc"]
  });
})();
