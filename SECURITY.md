# Security Policy

## Reporting a Vulnerability
Please report security issues privately to the repository maintainers via GitHub Security Advisories (once the repository is published) rather than opening a public issue. Do **not** include live signed URLs, cookies, tokens, or sensitive local paths in reports.

## Scope & Security Model
See [docs/threat-model.md](docs/threat-model.md) for AUE's full threat model. Core invariants:
- No arbitrary code execution and no admin privileges required.
- Strict path normalization and relative no-follow filesystem writes (defends against ZIP Slip, Windows ADS/reserved names, symlink/junction escapes).
- Bounded metadata, decompression ratio, and ZSTD window limits.
- Credentials (`signed_url` tokens, headers, cookies, passwords) stored in OS credential storage, never plaintext SQLite or logs.
- No open unauthenticated HTTP control port; user-local IPC uses OS ACLs.
- Public website/analytics never proxy user archive URLs (prevents SSRF).
