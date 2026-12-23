export type Theme = "auto" | "light" | "dark";

export function theme(): Theme {
  const saved = localStorage.getItem("theme");
  return saved === "light" || saved === "dark" ? saved : "auto";
}

export function applyTheme(chosen: Theme = theme()) {
  localStorage.setItem("theme", chosen);
  document.documentElement.dataset.theme = chosen;
}
