# Facet++ — Claude Code Instructions

Follow [AGENTS.md](AGENTS.md) and [skill/facetpp/SKILL.md](skill/facetpp/SKILL.md).
- Build with `cargo build --release --workspace` (zero external Rust dependencies).
- Validate `.gpp` changes with `./target/release/facetc test examples` and `./target/release/facetc doc --json`.
- Keep all scripts portable across Linux, macOS, Windows, OpenBSD, FreeBSD, and NetBSD (`install.sh` must remain pure POSIX `sh`).
