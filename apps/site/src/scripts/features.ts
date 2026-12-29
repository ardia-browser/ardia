export {};

const wall = document.querySelector<HTMLElement>(".feature-wall")!;
const browse = wall.querySelector<HTMLElement>(".wall-browse")!;
const tabs = [...wall.querySelectorAll<HTMLButtonElement>('[role="tab"]')];
const search = wall.querySelector<HTMLInputElement>('input[type="search"]')!;
const gems = wall.querySelector<HTMLButtonElement>(".wall-gems")!;
const filters = [...wall.querySelectorAll<HTMLButtonElement>(".wall-categories button")];
const total = wall.querySelector<HTMLElement>("[data-total]")!;
const empty = wall.querySelector<HTMLElement>(".wall-empty")!;
const dialog = wall.querySelector<HTMLDialogElement>(".wall-guide")!;
const content = dialog.querySelector<HTMLElement>(".guide-content")!;
const prev = dialog.querySelector<HTMLButtonElement>("[data-prev]")!;
const next = dialog.querySelector<HTMLButtonElement>("[data-next]")!;
const position = dialog.querySelector<HTMLElement>("nav > span")!;
const reduced = matchMedia("(prefers-reduced-motion: reduce)");
const hover = matchMedia("(any-hover: hover)");
const previews = wall.querySelectorAll<HTMLVideoElement>("a video");
const cards = [...wall.querySelectorAll<HTMLElement>(".wall-grid article")].map(tile => {
  const template = tile.querySelector("template")!;
  const hash = tile.querySelector("a")!.hash;
  const title = tile.querySelector("h3")!.textContent!;
  const text = [
    title,
    tile.querySelector("p")!.textContent,
    tile.querySelector(".wall-tags")!.textContent,
    template.content.querySelector("p")!.textContent,
    template.content.querySelector(".guide-path")?.textContent,
  ].join(" ").toLowerCase();
  return { tile, hash, title, text, template };
});
let category = "";
let results = cards;
let current = 0;

function pausePreviews() {
  for (const video of previews) video.pause();
}

function preview(video: HTMLVideoElement | null) {
  if (video && !reduced.matches && !dialog.open) {
    video.muted = true;
    void video.play().catch(() => {});
  }
}

const visibility = new IntersectionObserver(entries => {
  for (const entry of entries) {
    if (!entry.isIntersecting) (entry.target as HTMLVideoElement).pause();
  }
});

for (const video of previews) {
  visibility.observe(video);
  const link = video.closest("a")!;
  link.addEventListener("pointerenter", e => {
    if (hover.matches && e.pointerType !== "touch") preview(video);
  });
  link.addEventListener("pointerleave", () => video.pause());
  video.addEventListener("playing", () => link.classList.add("playing"));
  video.addEventListener("pause", () => link.classList.remove("playing"));
}

reduced.addEventListener("change", () => {
  if (reduced.matches) {
    pausePreviews();
    content.querySelector("video")?.pause();
  }
});

function selectTab(active: HTMLButtonElement) {
  pausePreviews();
  for (const tab of tabs) {
    const panel = document.getElementById(tab.getAttribute("aria-controls")!)!;
    panel.hidden = tab !== active;
    tab.tabIndex = tab === active ? 0 : -1;
    tab.setAttribute("aria-selected", String(tab === active));
    if (tab === active) preview(panel.querySelector("video"));
  }
}

tabs.forEach((tab, index) => {
  tab.addEventListener("click", () => selectTab(tab));
  tab.addEventListener("keydown", e => {
    const target = { ArrowDown: index + 1, ArrowUp: index - 1, Home: 0, End: tabs.length - 1 }[e.key];
    if (target === undefined) return;
    e.preventDefault();
    const active = tabs[(target + tabs.length) % tabs.length];
    selectTab(active);
    active.focus();
  });
});

function filter() {
  if (browse.getBoundingClientRect().top < 0) browse.scrollIntoView({ behavior: "instant" });
  pausePreviews();
  const query = search.value.trim().toLowerCase();
  const gemsOnly = gems.getAttribute("aria-pressed") === "true";
  const counts = new Map<string, number>();
  results = cards.filter(({ tile, text }) => {
    const id = tile.dataset.category!;
    const matches = (!gemsOnly || tile.hasAttribute("data-gem")) && text.includes(query);
    if (matches) {
      counts.set("", (counts.get("") ?? 0) + 1);
      counts.set(id, (counts.get(id) ?? 0) + 1);
    }
    tile.hidden = !matches || Boolean(category && category !== id);
    return !tile.hidden;
  });
  for (const button of filters) {
    button.setAttribute("aria-pressed", String(button.value === category));
    button.querySelector("span")!.textContent = String(counts.get(button.value) ?? 0);
  }
  total.textContent = String(results.length);
  empty.hidden = results.length > 0;
}

function clearFilters() {
  category = "";
  search.value = "";
  gems.setAttribute("aria-pressed", "false");
  filters[0].parentElement!.scrollLeft = 0;
  filter();
}

for (const button of filters) {
  button.addEventListener("click", () => {
    category = button.value;
    filter();
    button.scrollIntoView({ inline: "nearest", block: "nearest", behavior: "instant" });
  });
}
search.addEventListener("input", filter);
gems.addEventListener("click", () => {
  gems.setAttribute("aria-pressed", String(gems.getAttribute("aria-pressed") !== "true"));
  filter();
});
empty.querySelector("button")!.addEventListener("click", () => {
  clearFilters();
  search.focus();
});

function show(index: number, play = true) {
  pausePreviews();
  const n = results.length;
  current = (index + n) % n;
  const item = results[current];
  content.replaceChildren(item.template.content.cloneNode(true));
  content.scrollTop = 0;
  const video = content.querySelector("video");
  if (video) {
    video.muted = true;
    video.autoplay = play && !reduced.matches;
  }
  prev.disabled = next.disabled = n === 1;
  prev.querySelector("span")!.textContent = n === 1 ? "Previous" : results[(current + n - 1) % n].title;
  next.querySelector("span")!.textContent = n === 1 ? "Next" : results[(current + 1) % n].title;
  position.textContent = `${current + 1} / ${n}`;
  history.replaceState(history.state, "", item.hash);
  if (!dialog.open) dialog.showModal();
}

function openGuide(hash: string, play = false) {
  const item = cards.find(card => card.hash === hash);
  if (!item) return dialog.close();
  if (item.tile.hidden) clearFilters();
  show(results.indexOf(item), play);
}

wall.addEventListener("click", e => {
  if (e.defaultPrevented || e.button !== 0 || e.ctrlKey || e.metaKey || e.altKey || e.shiftKey) return;
  const link = (e.target as Element).closest<HTMLAnchorElement>('a[aria-haspopup="dialog"]');
  if (!link) return;
  e.preventDefault();
  openGuide(link.hash, true);
});
prev.addEventListener("click", () => show(current - 1));
next.addEventListener("click", () => show(current + 1));
dialog.addEventListener("keydown", e => {
  if (e.target instanceof HTMLVideoElement || e.metaKey || e.altKey || e.ctrlKey || e.shiftKey) return;
  if (e.key !== "ArrowLeft" && e.key !== "ArrowRight") return;
  e.preventDefault();
  if (results.length > 1) show(current + (e.key === "ArrowLeft" ? -1 : 1));
});
dialog.addEventListener("click", e => {
  if (e.target === dialog) dialog.close();
});
dialog.addEventListener("close", () => {
  if (dialog.open) return;
  content.replaceChildren();
  if (location.hash === results[current]?.hash) history.replaceState(history.state, "", location.pathname + location.search);
});
addEventListener("hashchange", () => openGuide(location.hash));
if (search.value) filter();
if (location.hash) openGuide(location.hash);
