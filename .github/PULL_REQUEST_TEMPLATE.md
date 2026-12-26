## Summary
-

## Verification
- [ ] `cargo build --release --workspace`
- [ ] `./target/release/gemc test examples`
- [ ] `python3 -m py_compile setup.py tools/*.py`
- [ ] `sh -n install.sh` (POSIX-compatible, no bashisms)
- [ ] No external Rust crate dependencies added
