// Interactive GB (decimal) vs GiB (binary) storage planner + theme toggle + copy + live GitHub stats.
const GIB = 1024 ** 3;
const GB = 1000 ** 3;

function fmtGiB(bytes) {
  return `${(bytes / GIB).toFixed(2)} GiB`;
}

function updateCalculator() {
  const compressedGiB = Math.max(0, Number(document.getElementById("in-compressed").value) || 0);
  const extractedGiB = Math.max(0, Number(document.getElementById("in-extracted").value) || 0);
  const freeGB = Math.max(0, Number(document.getElementById("in-free-gb").value) || 0);
  const largestEntryGiB = Math.max(0, Number(document.getElementById("in-largest-entry").value) || 0);

  const compressed = compressedGiB * GIB;
  const extracted = extractedGiB * GIB;
  const free = freeGB * GB;
  const largest = largestEntryGiB * GIB;
  const reserve = 0.5 * GIB;
  const overhead = Math.max(16 * 1024 * 1024, extracted / 1000);

  const conventionalPeak = compressed + extracted + overhead + reserve;
  const directPeak = extracted + largest + overhead + reserve;
  const avoided = Math.max(0, conventionalPeak - directPeak);
  const shortfallDirect = Math.max(0, directPeak - free);

  document.getElementById("out-conv").textContent = fmtGiB(conventionalPeak);
  document.getElementById("out-direct").textContent = fmtGiB(directPeak);
  document.getElementById("out-free").textContent = `${fmtGiB(free)} (${freeGB.toFixed(0)} GB)`;
  document.getElementById("out-avoided").textContent = fmtGiB(avoided);

  const chip = document.getElementById("chip-fit");
  if (shortfallDirect === 0) {
    chip.className = "chip chip--ok";
    chip.textContent = "Fits in Mode A";
  } else {
    chip.className = "chip chip--bad";
    chip.textContent = `Short by ${fmtGiB(shortfallDirect)}`;
  }

  const maxBar = Math.max(conventionalPeak, directPeak, free, 1);
  document.getElementById("bar-conv").style.width = `${Math.min(100, (conventionalPeak / maxBar) * 100).toFixed(1)}%`;
  document.getElementById("bar-direct").style.width = `${Math.min(100, (directPeak / maxBar) * 100).toFixed(1)}%`;
  document.getElementById("bar-free").style.width = `${Math.min(100, (free / maxBar) * 100).toFixed(1)}%`;
}

function initThemeToggle() {
  const btn = document.getElementById("theme-toggle");
  const root = document.documentElement;
  const saved = localStorage.getItem("aue-mode");
  if (saved === "light" || saved === "dark") {
    root.dataset.mode = saved;
  }
  const syncLabel = () => {
    const isLight = root.dataset.mode === "light";
    btn.setAttribute("aria-label", isLight ? "Switch to dark theme" : "Switch to light theme");
    btn.textContent = isLight ? "Dark" : "Light";
  };
  syncLabel();
  btn.addEventListener("click", () => {
    const next = root.dataset.mode === "light" ? "dark" : "light";
    root.dataset.mode = next;
    localStorage.setItem("aue-mode", next);
    syncLabel();
  });
}

function initCopyButtons() {
  document.querySelectorAll("[data-copy]").forEach((btn) => {
    btn.addEventListener("click", async () => {
      const value = btn.getAttribute("data-copy") || "";
      const original = btn.textContent;
      try {
        await navigator.clipboard.writeText(value);
        btn.textContent = "Copied";
        setTimeout(() => { btn.textContent = original; }, 1600);
      } catch {
        btn.textContent = "Copy manually";
        setTimeout(() => { btn.textContent = original; }, 1600);
      }
    });
  });
}

async function fetchPublicStats() {
  const starsEl = document.getElementById("stat-stars");
  const relEl = document.getElementById("stat-downloads");
  const verEl = document.getElementById("stat-version");
  try {
    const repoRes = await fetch("https://api.github.com/repos/kalyangupta12/Airborne-Unpacking-Engine");
    if (repoRes.ok) {
      const repo = await repoRes.json();
      starsEl.textContent = String(repo.stargazers_count ?? 0);
    }
    const relRes = await fetch("https://api.github.com/repos/kalyangupta12/Airborne-Unpacking-Engine/releases");
    if (relRes.ok) {
      const releases = await relRes.json();
      if (Array.isArray(releases) && releases.length > 0) {
        const total = releases.reduce(
          (sum, r) => sum + (r.assets || []).reduce((s, a) => s + (a.download_count || 0), 0),
          0
        );
        relEl.textContent = String(total);
        verEl.textContent = releases[0].tag_name || "v0.1.0-alpha.0";
      }
    }
  } catch {
    // Keep honest pre-release labels when repo is private or offline.
  }
}

document.addEventListener("DOMContentLoaded", () => {
  initThemeToggle();
  initCopyButtons();
  for (const id of ["in-compressed", "in-extracted", "in-free-gb", "in-largest-entry"]) {
    document.getElementById(id)?.addEventListener("input", updateCalculator);
  }
  updateCalculator();
  fetchPublicStats();
});
