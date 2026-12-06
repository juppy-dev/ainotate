(() => {
  if (window !== top || Object.hasOwn(window, "ainotatePointer")) return;
  window.ainotatePointer = null;
  function remember(event) {
    if (event.isTrusted && event.pointerType === "mouse") {
      window.ainotatePointer = [event.screenX, event.screenY, event.clientX, event.clientY];
    }
  }
  const options = { capture: true, passive: true };
  addEventListener("pointermove", remember, options);
  addEventListener("pointerover", remember, options);
  addEventListener("resize", () => { window.ainotatePointer = null; }, options);
})();
