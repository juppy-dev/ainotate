function (savedSources) {
  const element = this.nodeType === Node.ELEMENT_NODE ? this : this.parentElement;
  const generated = /^(astro|css|sc|jsx|svelte)-[A-Za-z0-9]{4,}$|[A-Za-z]+_[A-Za-z0-9]{5,}$/;
  const unique = value => document.querySelectorAll(value).length === 1;
  const id = element.id && "#" + CSS.escape(element.id);
  let selector = "";
  if (id && unique(id)) {
    selector = id;
  } else {
    for (let node = element, level = 0; node && level <= 4; node = node.parentElement, level++) {
      const tag = node.localName;
      const classes = [...node.classList].filter(name => !generated.test(name)).slice(0, 2);
      let part = tag + classes.map(name => "." + CSS.escape(name)).join("");
      const siblings = node.parentElement && [...node.parentElement.children].filter(child => child.localName === tag);
      if (siblings && siblings.length > 1) part += ":nth-of-type(" + (siblings.indexOf(node) + 1) + ")";
      selector = selector ? part + " > " + selector : part;
      if (unique(selector)) break;
    }
  }

  const computed = getComputedStyle(element);
  const omit = new Set(["none", "normal", "auto", "0px", "0px 0px", "rgba(0, 0, 0, 0)", "static", "visible", "1", "0s", "all 0s ease 0s"]);
  const styles = {};
  for (const property of [
    "display", "position", "top", "left", "width", "height", "margin", "padding", "color",
    "background-color", "background-image", "font-family", "font-size", "font-weight", "line-height",
    "letter-spacing", "text-align", "border", "border-radius", "box-shadow", "transform", "opacity",
    "transition", "animation-name", "z-index", "overflow", "cursor"
  ]) {
    const value = computed.getPropertyValue(property);
    if (value && !omit.has(value)) styles[property] = value;
  }

  let source = null;
  for (let owner = element; owner; owner = owner.parentElement) {
    const saved = savedSources?.get(owner);
    const file = owner.getAttribute("data-astro-source-file") || saved?.["data-astro-source-file"];
    if (!file) continue;
    const loc = (owner.getAttribute("data-astro-source-loc") || saved?.["data-astro-source-loc"] || "").match(/^(\d+)(?::(\d+))?$/);
    source = {
      file, line: loc ? Number(loc[1]) : null, column: loc && loc[2] ? Number(loc[2]) : null,
      component: file.split("/").pop().replace(/\.[^.]+$/, "")
    };
    break;
  }
  const { x, y, width, height } = element.getBoundingClientRect();
  const text = (element.innerText || element.textContent || "").replace(/\s+/g, " ").trim();
  return {selector, tag: element.localName, text: [...text].slice(0, 80).join(""),
    box: {x, y, width, height}, hover: element.matches(":hover"), styles, source};
}
