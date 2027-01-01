(() => {
  if (window !== top) return;
  let layer, frame, start, epoch, mode;
  const clean = (value) =>
    String(value || "")
      .replace(/[\x00-\x1f\s]+/g, " ")
      .trim()
      .slice(0, 100);
  function node(el) {
    if (!el) return "";
    const id = clean(el.getAttribute("data-testid") || el.id);
    const cls = [...el.classList].slice(0, 3).map(clean).join(".");
    return el.localName + (id ? " [id/testid=" + id + "]" : "") + (cls ? "." + cls : "");
  }
  function finish(detail, clip) {
    layer?.remove();
    layer = frame = start = null;
    window.ipc.postMessage(JSON.stringify({ epoch, detail, clip }));
  }
  function hit(e) {
    layer.style.pointerEvents = "none";
    const el = document.elementFromPoint(e.clientX, e.clientY);
    layer.style.pointerEvents = "auto";
    return el;
  }
  function rect(e) {
    if (mode === "element") return hit(e)?.getBoundingClientRect();
    if (!start) return;
    return new DOMRect(
      Math.min(start.x, e.clientX),
      Math.min(start.y, e.clientY),
      Math.abs(e.clientX - start.x),
      Math.abs(e.clientY - start.y),
    );
  }
  window.addEventListener(
    "keydown",
    (e) => {
      if (layer && e.key === "Escape") {
        e.preventDefault();
        e.stopImmediatePropagation();
        finish("");
      }
    },
    true,
  );
  window.__alulaPick = (kind, id) => {
    layer?.remove();
    layer = start = null;
    if (!["element", "region"].includes(kind)) return;
    epoch = id;
    mode = kind;
    layer = document.createElement("div");
    layer.style.cssText =
      "position:fixed;inset:0;z-index:2147483647;cursor:crosshair;pointer-events:auto;touch-action:none";
    frame = document.createElement("div");
    frame.style.cssText =
      "position:fixed;outline:2px solid #805cff;background:#805cff24;pointer-events:none";
    layer.append(frame);
    document.documentElement.append(layer);
    layer.onpointerdown = (e) => {
      e.preventDefault();
      start = { x: e.clientX, y: e.clientY };
      layer.setPointerCapture(e.pointerId);
    };
    layer.onpointermove = (e) => {
      const r = rect(e);
      if (r)
        Object.assign(frame.style, {
          left: r.x + "px",
          top: r.y + "px",
          width: r.width + "px",
          height: r.height + "px",
        });
    };
    layer.onpointerup = (e) => {
      if (!start) return;
      const r = rect(e);
      if (!r || r.width < 1 || r.height < 1) return;
      const info = [
        location.pathname.slice(0, 200),
        innerWidth + "×" + innerHeight,
        "xywh=" + [r.x, r.y, r.width, r.height].map(Math.round).join(","),
        "scroll=" + [scrollX, scrollY].map(Math.round).join(","),
      ];
      if (mode === "element") {
        const el = hit(e);
        if (!el) return;
        const style = getComputedStyle(el);
        const label = el.closest("input,textarea,select,[contenteditable]")
          ? ""
          : clean(
              el.getAttribute("aria-label") ||
                [...el.childNodes].find((n) => n.nodeType === 3)?.textContent,
            );
        info.push(
          node(el.parentElement) + " > " + node(el),
          label,
          ["display", "color", "backgroundColor", "fontSize", "padding", "gap", "borderRadius"]
            .map((key) => key + "=" + clean(style[key]))
            .join(" "),
        );
      }
      // Keep the overlay until the click generated after pointerup is consumed.
      layer.onclick = (e) => {
        e.preventDefault();
        e.stopImmediatePropagation();
      };
      const current = layer;
      const clip = [
        r.x / innerWidth,
        r.y / innerHeight,
        r.width / innerWidth,
        r.height / innerHeight,
      ];
      setTimeout(() => {
        if (layer === current) finish(info.join(" · "), clip);
      }, 0);
    };
  };
})();
