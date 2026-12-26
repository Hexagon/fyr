// The product theme: tabs for screenshots and for panels of text, and the newest release and stars from GitHub. Without
// this script everything is shown, one after another. No dependencies.
addEventListener("DOMContentLoaded", () => {
  // <div class="panels"> or <div class="shots"> with children that have data-label: one at a time, with a tab for each.
  for (const box of document.querySelectorAll(".panels, .shots")) {
    const panels = [...box.querySelectorAll(":scope > [data-label]")];
    if (panels.length < 2) continue;
    const bar = document.createElement("div");
    bar.className = "switch";
    bar.setAttribute("role", "tablist");
    const show = (i, focus) => {
      panels.forEach((p, j) => (p.hidden = i !== j));
      [...bar.children].forEach((b, j) => {
        b.setAttribute("aria-selected", String(i === j));
        b.tabIndex = i === j ? 0 : -1;
      });
      if (focus) bar.children[i].focus();
    };
    panels.forEach((panel, i) => {
      const button = document.createElement("button");
      button.type = "button";
      button.textContent = panel.dataset.label;
      button.setAttribute("role", "tab");
      panel.setAttribute("role", "tabpanel");
      panel.setAttribute("aria-label", panel.dataset.label);
      button.addEventListener("click", () => show(i));
      button.addEventListener("keydown", (e) => {
        const step = { ArrowRight: 1, ArrowLeft: -1 }[e.key];
        if (step) show((i + step + panels.length) % panels.length, true);
      });
      bar.append(button);
    });
    box.prepend(bar);
    show(0);
    // A link to something in a panel opens it.
    const open = () => {
      let target;
      try {
        target = location.hash && document.getElementById(decodeURIComponent(location.hash.slice(1)));
      } catch {}
      const i = panels.findIndex((p) => target && p.contains(target));
      if (i < 0) return;
      show(i);
      target.scrollIntoView();
    };
    addEventListener("hashchange", open);
    open();
  }

  // The version and stars that the page has are what is shown without a network. Asked for once per visit, as GitHub
  // limits how often. Pre-releases count: /releases/latest leaves them out.
  const repo = document.body.dataset.github;
  const versions = document.querySelectorAll("[data-release]");
  const stars = document.querySelectorAll("[data-stars]");
  if (!repo || !(versions.length || stars.length)) return;
  const apply = (d) => {
    if (d.tag) versions.forEach((e) => (e.textContent = d.tag));
    if (typeof d.stars === "number") stars.forEach((e) => ((e.textContent = d.stars.toLocaleString("en-US")), (e.hidden = false)));
  };
  const key = `github:${repo}`;
  try {
    const saved = JSON.parse(sessionStorage.getItem(key));
    if (saved) return apply(saved);
  } catch {}
  const get = (path) => fetch(`https://api.github.com/repos/${repo}${path}`).then((r) => (r.ok ? r.json() : null)).catch(() => null);
  Promise.all([get(""), get("/releases?per_page=1")]).then(([about, releases]) => {
    const d = { stars: about?.stargazers_count, tag: releases?.[0]?.tag_name };
    apply(d);
    try {
      if (d.tag || d.stars != null) sessionStorage.setItem(key, JSON.stringify(d));
    } catch {}
  });
});
