/* The host owns the summary and layout. sync(rows) returns visible rows in
   server order. onChange(visibleRows) runs only when a preference changes. */
(() => {
  "use strict";
  const prefix = "stacklamp.walklight.hidden.v1:";
  const keyFor = row => JSON.stringify([row.source, row.session]);
  const titleFor = row => typeof row.session_title === "string" && row.session_title.trim()
    ? row.session_title : "未命名会话";
  const shortId = id => id.length > 14 ? id.slice(0, 4) + "…" + id.slice(-6) : id;

  window.createWalklightPicker = function createWalklightPicker(root, onChange) {
    const doc = root.ownerDocument;
    let details = root.matches("details") ? root : root.querySelector("details");
    const createdDetails = !details;
    if (!details) {
      details = doc.createElement("details");
      root.append(details);
    }
    let summary = details.querySelector("summary");
    if (!summary) {
      summary = doc.createElement("summary");
      summary.textContent = "选择会话";
      details.prepend(summary);
    }
    let count = summary.querySelector("[data-picker-count]");
    if (!count) {
      count = doc.createElement("span");
      count.dataset.pickerCount = "";
      summary.append(" ", count);
    }
    let list = details.querySelector("[data-picker-list]");
    if (!list) {
      list = doc.createElement("div");
      list.className = "picker-list";
      list.dataset.pickerList = "";
      details.append(list);
    }
    list.setAttribute("role", "group");
    list.setAttribute("aria-label", "选择要显示的会话");
    const empty = doc.createElement("p");
    empty.className = "picker-empty";
    empty.textContent = "暂无可选择的会话";
    list.append(empty);

    let storage;
    try { storage = window.localStorage; } catch { /* Local file or private mode. */ }
    const hidden = new Map();
    const views = new Map();
    const inputs = new WeakMap();
    let rows = new Map();
    let destroyed = false;

    function isHidden(key) {
      if (!hidden.has(key)) {
        let value = false;
        try { value = storage?.getItem(prefix + key) === "1"; } catch { /* Keep the choice in memory. */ }
        hidden.set(key, value);
      }
      return hidden.get(key);
    }

    function visible() {
      const selected = [];
      for (const [key, row] of rows) if (!isHidden(key)) selected.push(row);
      return selected;
    }

    function updateChecks() {
      let selected = 0;
      for (const [key, view] of views) {
        const checked = !isHidden(key);
        if (view.input.checked !== checked) view.input.checked = checked;
        if (checked) selected++;
      }
      const label = selected + " / " + rows.size;
      if (count.textContent !== label) count.textContent = label;
      count.title = "已选 " + selected + " 个，共 " + rows.size + " 个会话";
      empty.hidden = rows.size !== 0;
    }

    function makeView(key) {
      const label = doc.createElement("label");
      label.className = "picker-row";
      const input = doc.createElement("input");
      input.type = "checkbox";
      inputs.set(input, key);
      const body = doc.createElement("span");
      body.className = "picker-body";
      const title = doc.createElement("span");
      title.className = "picker-title";
      const context = doc.createElement("small");
      context.className = "picker-context";
      body.append(title, context);
      label.append(input, body);
      list.append(label);
      return {label, input, title, context};
    }

    function orderViews() {
      // While the chooser is open, changing lamp priorities must not move a
      // checkbox out from under the pointer or blur the focused DOM element.
      if (details.open) return;
      let before = empty.nextElementSibling;
      for (const key of rows.keys()) {
        const label = views.get(key).label;
        if (label !== before) list.insertBefore(label, before);
        before = label.nextElementSibling;
      }
    }

    function sync(entries) {
      if (destroyed) return [];
      const next = new Map(), titleCounts = new Map(), compactCounts = new Map();
      for (const row of Array.isArray(entries) ? entries : []) {
        if (typeof row?.source !== "string" || !row.source || typeof row.session !== "string" || !row.session) continue;
        const key = keyFor(row);
        if (next.has(key)) continue;
        next.set(key, row);
        const title = titleFor(row).trim().replace(/\s+/g, " ");
        const compact = JSON.stringify([title, row.source, shortId(row.session)]);
        titleCounts.set(title, (titleCounts.get(title) || 0) + 1);
        compactCounts.set(compact, (compactCounts.get(compact) || 0) + 1);
      }
      rows = next;
      const active = doc.activeElement;
      let lostFocus = false;
      for (const [key, view] of views) {
        if (rows.has(key)) continue;
        if (view.label.contains(active)) lostFocus = true;
        view.label.remove();
        views.delete(key);
      }
      for (const [key, row] of rows) {
        const view = views.get(key) || makeView(key);
        views.set(key, view);
        const name = titleFor(row);
        const title = name.trim().replace(/\s+/g, " ");
        const compactId = shortId(row.session);
        const collision = compactCounts.get(JSON.stringify([title, row.source, compactId])) > 1;
        const context = row.source + " · " + (collision ? row.session : compactId);
        if (view.title.textContent !== name) view.title.textContent = name;
        if (view.context.textContent !== context) view.context.textContent = context;
        const named = typeof row.session_title === "string" && row.session_title.trim();
        view.context.hidden = titleCounts.get(title) === 1 && Boolean(named);
        const description = view.context.hidden ? name : name + "，" + context;
        if (view.input.getAttribute("aria-label") !== description) view.input.setAttribute("aria-label", description);
      }
      orderViews();
      updateChecks();
      if (lostFocus && details.open) summary.focus({preventScroll:true});
      return visible();
    }

    function changed(event) {
      const key = inputs.get(event.target);
      if (!rows.has(key)) return;
      const next = !event.target.checked;
      if (isHidden(key) === next) return;
      hidden.set(key, next);
      // One key per hidden session lets tabs independently update different
      // sessions. Nothing about a conversation's title or content is stored.
      try {
        if (next) storage?.setItem(prefix + key, "1");
        else storage?.removeItem(prefix + key);
      } catch { /* Retain the preference for this page's lifetime. */ }
      updateChecks();
      onChange?.(visible());
    }

    function storageChanged(event) {
      if (event.storageArea && event.storageArea !== storage) return;
      if (event.key === null) {
        const affected = [...rows.keys()].some(key => hidden.get(key));
        hidden.clear();
        updateChecks();
        if (affected) onChange?.(visible());
      } else if (event.key.startsWith(prefix)) {
        const key = event.key.slice(prefix.length);
        const next = event.newValue === "1", previous = hidden.get(key);
        hidden.set(key, next);
        if (!rows.has(key) || previous === next) return;
        updateChecks();
        onChange?.(visible());
      }
    }

    list.addEventListener("change", changed);
    details.addEventListener("toggle", orderViews);
    window.addEventListener("storage", storageChanged);
    updateChecks();
    return {
      sync, visible,
      destroy() {
        if (destroyed) return;
        destroyed = true;
        list.removeEventListener("change", changed);
        details.removeEventListener("toggle", orderViews);
        window.removeEventListener("storage", storageChanged);
        for (const view of views.values()) view.label.remove();
        rows.clear(); views.clear(); hidden.clear();
        empty.remove();
        if (createdDetails) details.remove();
      }
    };
  };
})();
