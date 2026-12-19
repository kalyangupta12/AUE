# Design: AUE (Airborne Unpacking Engine)

The locked design system for AUE desktop (`apps/desktop`) and public website (`apps/website`), derived from **Hallmark v2.0.0** using the dealt **Console** theme (`deal: aue-airborne-unpacking-engine-e385·ae5156af·2026-12-19·r0`).

## System
- **Genre:** `modern-minimal`
- **Theme:** Console (`console: graphite` dark default + `paper` light colourway + `system` auto)
- **Axes:** dark/grotesk-sans/chromatic-amber · posture: `restrained`
- **Typography:**
  - Display / Body / Labels / Controls: `"Host Grotesk", ui-sans-serif, system-ui, sans-serif` (weights 400, 500; headings 500, tight tracking `-0.03em`, line-height `1.04`, sentence case, roman).
  - Measurements only (bytes, GB/GiB, MiB/s, Mbps, ETA, CRC32, offsets, timestamps, HTTP codes): `"Atkinson Hyperlegible Mono", ui-monospace, monospace` (`tabular-nums slashed-zero`, 400/500). **Never** on labels, headings, or buttons.
- **Iconography:** Lucide icons (`16px` compact UI, `20px` actions). Never emoji icons.
- **Hard rules (Hallmark Floor):**
  - Every color and font via `:root` / `[data-mode]` tokens. No literal colors past token block.
  - No `transition: all`; animate `transform` and `opacity` only.
  - No pure `#000` or `#fff`; no drop shadows, glows, glass blur, or excessive gradients.
  - No eyebrow labels in tracked uppercase/small caps; no decorative status dots; no middle-dot meta strings; no glued link arrows.
  - `overflow-x: clip` on `html` and `body`. Never `100vw`.
  - Instant `:focus-visible` outlines (`>= 3:1` contrast) on every interactive control.
  - Full `prefers-reduced-motion: reduce` support; content visible with scripting off.

## Tokens (`tokens.css` source of truth)

### Dark mode (`console: graphite`, default)
```css
:root, [data-mode="dark"] {
  color-scheme: dark light;
  --color-paper: oklch(17% 0.008 250);      /* canvas ground */
  --color-paper-2: oklch(21% 0.009 250);    /* elevated panel surface (+3-4% L) */
  --color-paper-3: oklch(13.5% 0.007 250);  /* recessed logs, inputs, track wells */
  --color-ink: oklch(95% 0.005 250);        /* primary text */
  --color-ink-2: oklch(83% 0.008 250);      /* secondary reading text */
  --color-muted: oklch(71% 0.01 250);       /* captions, table headers, quiet meta */
  --color-rule: oklch(31% 0.01 250);        /* 1px panel borders & dividers */
  --color-rule-2: oklch(42% 0.012 250);     /* selected rows, focus base, outlines */
  --color-accent: oklch(82% 0.15 80);       /* amber: human action, primary button, user intervention */
  --color-accent-ink: oklch(18% 0.04 75);   /* dark ink on amber fill */
  --color-accent-soft: oklch(29% 0.05 80);  /* warning / waiting-for-user chip bg */
  --color-focus: oklch(82% 0.15 80);
  --color-cool: oklch(77% 0.12 245);        /* cool blue: instrument, network stream, active telemetry */
  --color-cool-soft: oklch(29% 0.05 245);
  --color-ok: oklch(76% 0.15 150);          /* verified / committed */
  --color-ok-soft: oklch(24.5% 0.03 150);
  --color-bad: oklch(70% 0.17 25);          /* error / corrupt / blocked */
  --color-bad-soft: oklch(24.5% 0.035 25);
  --font-display: "Host Grotesk", ui-sans-serif, system-ui, sans-serif;
  --font-body: var(--font-display);
  --font-outlier: "Atkinson Hyperlegible Mono", ui-monospace, monospace;
  --radius-card: 10px;
  --radius-pill: 6px;
  --radius-chip: 4px;
  --rule-hair: 1px;
  --shadow-card: none;
  --tracking-display: -0.03em;
  --display-weight: 500;
}
```

### Light mode (`console: paper` colourway)
```css
[data-mode="light"] {
  --color-paper: oklch(98% 0.006 85);
  --color-paper-2: oklch(95% 0.007 85);
  --color-paper-3: oklch(92% 0.008 85);
  --color-ink: oklch(19% 0.010 60);
  --color-ink-2: oklch(30% 0.010 60);
  --color-muted: oklch(46% 0.010 60);
  --color-rule: oklch(84% 0.009 75);
  --color-rule-2: oklch(72% 0.010 75);
  --color-accent: oklch(54% 0.14 70);
  --color-accent-ink: oklch(98% 0.005 85);
  --color-accent-soft: oklch(92% 0.04 75);
  --color-focus: oklch(54% 0.14 70);
  --color-cool: oklch(52% 0.14 250);
  --color-cool-soft: oklch(92% 0.035 250);
  --color-ok: oklch(45% 0.14 150);
  --color-ok-soft: oklch(92% 0.04 150);
  --color-bad: oklch(50% 0.18 25);
  --color-bad-soft: oklch(92% 0.04 25);
}
```

## Two-Signal Semantic Contract (Never Swap)
- **Amber (`--color-accent`)** = human action, primary CTA, user-requested confirmation (e.g., *Replace URL*, *Confirm Mode C*, *Storage blocked*).
- **Cool blue (`--color-cool`)** = instrument telemetry (network range bytes, active download stream, extraction rate, timestamps).
- **Ok (`--color-ok`)** = CRC32/SHA-256 verified and atomically committed.
- **Bad (`--color-bad`)** = integrity mismatch, truncation abort, unsafe entry rejected, fatal error.

## Surfaces, Density & Layout
- **Panels:** `1px solid var(--color-rule)` on `--color-paper-2`, `10px` radius (`6px` on controls, `4px` on state chips). Sibling panels share `1px` seams rather than nested card-in-card borders.
- **Desktop app shell:** Compact utility density; fixed left sidebar (`Downloads`, `Queue`, `History`, `Settings`, `Help`); single capped content region; virtualized manifest tree for 1,000–100,000+ entries.
- **Website container:** Capped and centered (`max-width: 1180px`); hero headline + 1 concise sentence + primary actions visible above the fold at `1280×800`. Responsive across desktop (`>=1200px`), tablet (`768px`), and mobile (`390px`).
- **Two pipeline diagrams:** Real structured SVG/HTML comparisons (no stock photos) showing `Traditional (71 + 75 = 146 GiB peak)` vs. `AUE Mode A (≈75 GiB + active entry + overhead)`, plus interactive storage calculator showing **GB** and **GiB** clearly.

## Progress Bars & Time-Series Charts
- **Dual-layer progress bar:**
  - Base track: `--color-paper-3` with `1px` `--color-rule`.
  - Committed/verified segment: `--color-ok`.
  - Active in-flight entry progress: `--color-cool` (distinct from verified bytes so rollbacks on retry never corrupt committed progress).
- **Charts:** Separate non-overlapping lanes or lines for `Network payload (MiB/s)`, `Extraction output (MiB/s)`, and `Disk write (MiB/s)`. Gridlines in `--color-rule`, no glowing fills. Never substitute OS NIC traffic for AUE-specific counters.

## Required UI States (Desktop & Web QA Checklist)
Every job view and control must have distinct, accessible designs for:
1. `empty` (concise action to paste URL or open local archive)
2. `loading` / `inspecting` (bounded range probe & manifest fetch progress)
3. `downloading` / `decompressing` / `writing` (independent sub-state readouts)
4. `verifying` (clearly labeled active CPU/disk check even when network = `0 MiB/s`)
5. `stalled` / `waiting_for_server` / `waiting_for_network` (elapsed stall timer + retry backoff)
6. `waiting_for_fresh_url` (amber prompt to supply new authorized link without losing verified files)
7. `storage_blocked` (explicit GiB shortfall, relocate folder / pause options)
8. `paused` / `recovered` (note reused verified bytes on resume)
9. `error` / `failed` (typed error explanation, recovery remedy, sanitized diagnostic copy)
10. `completed` (verified entry count, committed bytes, estimated temporary storage avoided)

## Motion
- Value updates cross-fade / snap cleanly; bars animate via `transform: scaleX(...)` only (`--dur-short` on `--ease-out`). No parallax, bounce, hover lift, or decorative spinner loops. Reduced motion resolves transitions instantly.

## Exports
- Target stylesheets: `apps/desktop/src/styles/tokens.css`, `apps/website/src/styles/tokens.css` (shared single token contract).
