# Security Policy

## Supported Versions
| Version | Supported |
|---|---|
| `0.1.x` (`main`) | Yes |

## Reporting a Vulnerability
Please report security vulnerabilities privately via [GitHub Security Advisories](https://github.com/mangowithyou/facetpp/security/advisories/new) instead of opening a public issue.

## Security Boundaries
- Zero external Cargo dependencies in the Rust workspace.
- `facet-mcp` speaks strictly over local `stdio` with no open network ports.
- `setup.py` creates `.facetpp.bak` backups before editing configs and never invokes privileged installs silently.
- `facet-game-opt` and `facet-clock-tune` operate non-invasively (no anti-cheat/DRM bypass, no process injection, no voltage/MSR writes).
- `facet-3dfind-prep` blocks Zip-Slip path traversal; `facet-ref` restricts downloads to `http://` and `https://`.
