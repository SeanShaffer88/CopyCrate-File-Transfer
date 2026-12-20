# Windows Direct3D 12 renderer experiment

This branch starts from the exact copy-only Fluxit beta 3 source. Its normal desktop feature still uses OpenGL. With the separate `desktop-dx12-pilot` feature, eframe uses its WGPU renderer with the Direct3D 12 backend and FXC shader compiler. No automatic fallback is enabled. The adapter backend and type are emitted only for the experimental build.

```powershell
cargo build --offline --locked --release --features desktop-dx12-pilot --bins
cargo test --offline --locked --features desktop-dx12-pilot
cargo clippy --offline --locked --features desktop-dx12-pilot --all-targets -- -D warnings
```

Use an isolated Windows guest and synthetic files. Record the desktop executable and CLI hashes before turning 3D acceleration off. Demonstrate native window/input, Explorer selection without write, and per-file Skip before attributing compatibility to software rendering. Do not call it WARP without a CPU-adapter receipt. The experiment is not evidence for the existing beta 3 ZIP, and does not qualify keyboard recovery, Narrator, or DPI layouts unless those checks actually run. There are no changes to file jobs, persistence, CLI, or shell integration.
