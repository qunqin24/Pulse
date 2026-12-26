// Copyright (c) 2026 qunqin24. Licensed under the Apache License, Version 2.0.

import "./chrome.js";

const $ = (id) => document.getElementById(id), contents = $("contents");

// Beside the text the contents are always open; above it, on a phone, only when asked for.
const narrow = matchMedia("(max-width: 799px)"), fold = () => { contents.open = !narrow.matches; };
fold();
narrow.addEventListener("change", fold);

// The page being read, where it can be seen in a list longer than the window.
const current = contents.querySelector("[aria-current]");
if (current && !narrow.matches) contents.scrollTop = current.offsetTop - contents.clientHeight / 3;

// MARK: Finding a page by its name

const entries = [...contents.querySelectorAll("li")].map((row) => ({ row, name: row.textContent.toLowerCase() }));
$("find").addEventListener("input", (event) => {
  const words = event.target.value.toLowerCase().split(/\s+/).filter(Boolean);
  for (const { row, name } of entries) row.hidden = !words.every((word) => name.includes(word));
  for (const group of contents.querySelectorAll(".group")) group.hidden = !group.querySelector("li:not([hidden])");
  $("nothing").hidden = entries.some(({ row }) => !row.hidden);
});
$("find").addEventListener("keydown", (event) => {
  if (event.key !== "Enter") return;
  const first = entries.find(({ row }) => !row.hidden);
  if (first && event.target.value.trim()) first.row.firstElementChild.click();
});

// MARK: The section being read

const links = new Map([...document.querySelectorAll(".sections a")].map((a) => [decodeURIComponent(a.hash.slice(1)), a]));
const headings = [...document.querySelectorAll("article h2")].filter((heading) => links.has(heading.id));
const mark = () => {
  let here = headings.findLast((heading) => heading.getBoundingClientRect().top < 120);
  // The last sections may be too short to reach the top.
  if (innerHeight + scrollY >= document.documentElement.scrollHeight - 4) here = headings.at(-1);
  for (const [id, a] of links) a.classList.toggle("here", id === here?.id);
};
addEventListener("scroll", mark, { passive: true });
mark();
