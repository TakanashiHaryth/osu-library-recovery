# Security Policy

## Scope

**Beatmap Library Recovery** handles local game directories, account lookups, optional OAuth credentials, and third-party archive downloads. Security and data-safety bugs are treated as high priority.

Examples of security-relevant issues:
- Path traversal, symlink/junction escapes, or unintended writes into osu!lazer (`client.realm` / `files/`) or outside user-selected recovery directories
- Archive validation bypasses (zip bombs, malicious entry names, invalid CRC/checksums)
- Credential or sensitive path leakage in logs, manifests, or settings files
- Unsafe process invocation during client handoff

## Reporting a Vulnerability

Please **do not** open a public issue containing exploit details, credentials, or personal data.

Instead, report vulnerabilities privately through GitHub Security Advisories on this repository (or contact the maintainer directly) with:
- Affected version or commit hash
- Operating system and runtime details
- Minimal synthetic reproduction steps (never attach real `.realm`, `.osr`, `.osz`, or API secrets)
- Expected vs. actual behavior

## Privacy & Hygiene

- All recovery jobs, manifests, and settings remain local to the user's device; no telemetry is collected.
- Settings persistence (`settings.json`) stores non-secret UI preferences only and never writes OAuth client secrets or tokens.
- Before sharing diagnostic reports or logs, redact personal usernames, local home-directory paths, and credentials.
