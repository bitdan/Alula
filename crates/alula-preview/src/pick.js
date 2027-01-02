(() => {
  if (window !== top) return;
  let layer, frame, start, epoch, mode, ink, bounds;
  const marks = new Map();
  // The editor owns the notes. Only opaque handles and their order cross this boundary.
  window.__alulaMarks = (ids, visible) => {
    for (const [id, mark] of marks) {
      const index = ids.indexOf(id);
      if (index < 0) {
        mark.remove();
        marks.delete(id);
      } else {
        mark.style.display = visible ? 'block' : 'none';
        mark.lastChild.textContent = index + 1;
      }
    }
  };
  // Responsive pages reflow when the native notes list changes the viewport.
  function align(mark) {
    const el = mark.target;
    if (!el) return;
    const r = el.getBoundingClientRect();
    mark.style.left = scrollX + r.x + 'px';
    mark.style.top = scrollY + r.y + 'px';
    mark.firstChild.style.width = r.width + 'px';
    mark.firstChild.style.height = r.height + 'px';
  }
  window.addEventListener('resize', () => marks.forEach(align));
  function remember(id, r, target) {
    const mark = document.createElement('div');
    mark.style.cssText = 'position:absolute;pointer-events:none;z-index:2147483646;width:0;height:0';
    mark.style.left = scrollX + r.x + 'px';
    mark.style.top = scrollY + r.y + 'px';
    if (mode === 'pen') {
      const stroke = document.createElement('canvas');
      stroke.width = r.width;
      stroke.height = r.height;
      stroke.style.cssText = 'position:absolute;left:0;top:0';
      stroke.getContext('2d').drawImage(ink, -r.x, -r.y);
      mark.append(stroke);
      ink = null;
    } else if (mode !== 'label') {
      const outline = document.createElement('div');
      outline.style.cssText = 'position:absolute;box-sizing:border-box;border:2px solid #2563eb;border-radius:4px;background:#2563eb0c';
      outline.style.width = r.width + 'px';
      outline.style.height = r.height + 'px';
      mark.append(outline);
      mark.target = target;
    }
    const pin = document.createElement('span');
    pin.style.cssText = 'position:absolute;left:0;top:0;min-width:23px;height:23px;text-align:center;border-radius:20px;background:#2563eb;color:white;font:600 13px/23px system-ui;box-shadow:0 1px 5px #0004';
    pin.textContent = marks.size + 1;
    mark.append(pin);
    document.documentElement.append(mark);
    marks.set(id, mark);
  }
  function stroke(e) {
    if (!ink || !start) return;
    const x = Math.round(e.clientX), y = Math.round(e.clientY);
    const ctx = ink.getContext('2d');
    ctx.lineTo(x, y);
    ctx.stroke();
    ctx.beginPath();
    ctx.moveTo(x, y);
    bounds = [Math.min(bounds[0],x),Math.min(bounds[1],y),Math.max(bounds[2],x),Math.max(bounds[3],y)];
  }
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
    if (mode === 'label') return new DOMRect(start.x, start.y, 24, 24);
    if (mode === 'pen') {
      stroke(e);
      const [l,t,r,b] = bounds;
      return new DOMRect(l - 8, t - 8, r - l + 16, b - t + 16);
    }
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
  window.__alulaPick = (kind, id, mark) => {
    layer?.remove();
    layer = start = ink = null;
    if (!["element", "region", "pen", "label"].includes(kind)) return;
    epoch = id;
    mode = kind;
    layer = document.createElement("div");
    layer.style.cssText =
      "position:fixed;inset:0;z-index:2147483647;cursor:crosshair;pointer-events:auto;touch-action:none";
    frame = document.createElement("div");
    frame.style.cssText =
      "position:fixed;outline:2px solid #805cff;background:#805cff24;pointer-events:none";
    if (mode === 'pen') {
      ink = document.createElement('canvas');
      ink.width = innerWidth;
      ink.height = innerHeight;
      ink.style.cssText = 'position:fixed;left:0;top:0;pointer-events:none';
      layer.append(ink);
    } else if (mode === 'label') layer.style.cursor = 'text';
    else layer.append(frame);
    layer.onwheel = e => e.preventDefault();
    layer.onpointercancel = () => finish('');
    document.documentElement.append(layer);
    layer.onpointerdown = (e) => {
      e.preventDefault();
      start = { x: e.clientX, y: e.clientY };
      if (ink) {
        const ctx = ink.getContext('2d');
        ctx.lineWidth = 4;
        ctx.lineCap = 'round';
        ctx.strokeStyle = '#ef4444';
        ctx.moveTo(start.x, start.y);
        bounds = [start.x,start.y,start.x,start.y];
      }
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
      const target = mode === 'element' ? hit(e) : null;
      if (mode === "element") {
        const el = target;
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
      start = null;
      frame.remove();
      if (mode === 'pen' || mode === 'label') info.push(mode);
      const clip = [
        r.x / innerWidth,
        r.y / innerHeight,
        r.width / innerWidth,
        r.height / innerHeight,
      ];
      setTimeout(() => {
        if (layer !== current) return;
        remember(mark, r, target);
        finish(info.join(" · "), clip);
      }, 0);
    };
  };
})();
