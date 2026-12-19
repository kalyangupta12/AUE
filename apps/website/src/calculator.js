// Interactive GB (decimal) vs GiB (binary) storage planner matching crates/storage/src/lib.rs.
const GIB = 1024 ** 3;
const GB = 1000 ** 3;

function fmtGiB(bytes) {
  return `${(bytes / GIB).toFixed(2)} GiB`;
}

function fmtGB(bytes) {
  return `${(bytes / GB).toFixed(2)} GB`;
}

function updateCalculator() {
  const compressedGiB = Math.max(0, Number(document.getElementById("in-compressed").value) || 0);
  const extractedGiB = Math.max(0, Number(document.getElementById("in-extracted").value) || 0);
  const freeGB = Math.max(0, Number(document.getElementById("in-free-gb").value) || 0);
  const largestEntryGiB = Math.max(0, Number(document.getElementById("in-largest-entry").value) || 0);
  const reserveGiB = Math.max(0, Number(document.getElementById("in-reserve").value) || 0);

  const compressed = compressedGiB * GIB;
  const extracted = extractedGiB * GIB;
  const free = freeGB * GB;
  const largest = largestEntryGiB * GIB;
  const reserve = reserveGiB * GIB;
  const overhead = Math.max(16 * 1024 * 1024, extracted / 1000);

  const conventionalPeak = compressed + extracted + overhead + reserve;
  const directPeak = extracted + largest + overhead + reserve;
  const avoided = Math.max(0, conventionalPeak - directPeak);
  const shortfallConv = Math.max(0, conventionalPeak - free);
  const shortfallDirect = Math.max(0, directPeak - free);

  document.getElementById("out-free").textContent = `${fmtGiB(free)} (${fmtGB(free)})`;
  document.getElementById("out-conv").textContent = `${fmtGiB(conventionalPeak)} (${fmtGB(conventionalPeak)})`;
  document.getElementById("out-direct").textContent = `${fmtGiB(directPeak)} (${fmtGB(directPeak)})`;
  document.getElementById("out-avoided").textContent = fmtGiB(avoided);

  const convChip = document.getElementById("chip-conv");
  if (shortfallConv === 0) {
    convChip.className = "chip chip--ok";
    convChip.textContent = "Fits";
  } else {
    convChip.className = "chip chip--bad";
    convChip.textContent = `Short by ${fmtGiB(shortfallConv)}`;
  }

  const directChip = document.getElementById("chip-direct");
  if (shortfallDirect === 0) {
    directChip.className = "chip chip--ok";
    directChip.textContent = "Fits";
  } else {
    directChip.className = "chip chip--bad";
    directChip.textContent = `Short by ${fmtGiB(shortfallDirect)}`;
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
    const mode = root.dataset.mode || "dark";
    btn.textContent = mode === "dark" ? "Light theme" : "Dark theme";
    btn.setAttribute("aria-pressed", mode === "light" ? "true" : "false");
  };
  syncLabel();
  btn.addEventListener("click", () => {
    const next = root.dataset.mode === "light" ? "dark" : "light";
    root.dataset.mode = next;
    localStorage.setItem("aue-mode", next);
    syncLabel();
  });
}

document.addEventListener("DOMContentLoaded", () => {
  initThemeToggle();
  for (const id of ["in-compressed", "in-extracted", "in-free-gb", "in-largest-entry", "in-reserve"]) {
    document.getElementById(id)?.addEventListener("input", updateCalculator);
  }
  updateCalculator();
});
