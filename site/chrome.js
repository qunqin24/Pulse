// Copyright (c) 2026 qunqin24. Licensed under the Apache License, Version 2.0.

// The top bar's menus, on every page.

for (const menu of document.querySelectorAll(".drop")) {
  document.addEventListener("click", (event) => { if (!menu.contains(event.target)) menu.open = false; });
  menu.addEventListener("keydown", (event) => { if (event.key === "Escape") { menu.open = false; menu.firstElementChild.focus(); } });
}

// The appearance is the system's until the reader chooses one; `paint` is in the page's head.
const theme = document.getElementById("theme");
const markTheme = () => {
  const choice = window.paint();
  theme.querySelectorAll("button").forEach((button) => button.setAttribute("aria-pressed", button.dataset.theme === choice));
};
theme.addEventListener("click", (event) => {
  const choice = event.target.closest("button")?.dataset.theme;
  if (!choice) return;
  try {
    if (choice === "system") localStorage.removeItem("theme"); else localStorage.setItem("theme", choice);
  } catch {}
  markTheme();
  theme.open = false;
  theme.firstElementChild.focus({ focusVisible: false });
});
addEventListener("storage", markTheme);
markTheme();
