# Contributing to AUE

Thank you for helping build AUE (Airborne Unpacking Engine).

## Ground Rules
- Never commit copyrighted archives, private signed URLs, credentials, or giant binary test fixtures. Use synthetic on-demand generators in `tests/fixtures`.
- Never claim unverified capabilities, fake benchmarks, or fabricated test passes.
- Respect dependency licensing compatible with **MIT OR Apache-2.0**. Do not vendor GPL/LGPL code without explicit maintainer review.
- Keep `DESIGN.md` token contracts intact (Hallmark Console theme, no literal colors past `:root`, `prefers-reduced-motion`, full keyboard/focus accessibility).

## Planned Checks (once Rust toolchain is available)
- `cargo fmt --check`
- `cargo clippy --all-targets -- -D warnings`
- `cargo test --workspace`
- `pnpm typecheck` / `pnpm lint` / `pnpm test`
