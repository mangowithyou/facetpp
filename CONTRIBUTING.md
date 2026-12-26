# Contributing to Facet++

Contributions are welcome — especially cross-platform fixes (Windows, macOS, OpenBSD, FreeBSD, NetBSD, Solaris/illumos, Termux), compiler improvements, and adapters for additional AI coding apps.

## Ground Rules
1. Keep the Rust workspace (`crates/`) at **zero external crate dependencies**.
2. Keep `install.sh` strictly POSIX `#!/bin/sh` (no bashisms) so BSDs and Alpine work out of the box.
3. Keep `setup.py` strictly Python 3 standard library.
4. Keep the repository focused on the language, compiler, MCP bridge, companion CLI tools, skill, and AI adapters — no GUI apps, heavy benchmarks, or personal hardware configs.
5. Before opening a PR, run:
   ```sh
   cargo test --workspace
   cargo build --release --workspace
   ./target/release/facetc test examples
   python3 -m py_compile setup.py tools/*.py
   sh -n install.sh
   ```

All contributions are licensed under the project's [MIT License](LICENSE).
