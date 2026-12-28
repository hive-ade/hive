# Coverage exclusions

Files excluded from `cargo llvm-cov` (via `--ignore-filename-regex`) and from `cargo mutants` (via `.cargo/mutants.toml`). Every entry was approved by the human.

| File | Reason | Approved |
|---|---|---|
| `src-tauri/src/main.rs` | Pure wiring. It builds the Tauri app, registers plugins and commands, and runs the event loop, which needs a display and a WebView. It may only contain `tauri::Builder` setup; commands and any logic live in `src-tauri/src/lib.rs`, which is covered. | 2026-09-23 |
| `crates/hive/src/macos.rs` | macOS-only glue, not compiled on Linux; tested with coverage by the macOS CI in 5.3 (`macos.yml`), and with mutants after the merge (`mutants-new.yml`, since 2026-12-28). | 2026-09-24 |
| `src-tauri/src/macos.rs` | macOS-only glue of the app (17.7: `applicationShouldTerminate:`; 17.19: the notification center through the Objective-C runtime), not compiled on Linux, so excluded from the Linux mutants only (`.cargo/mutants.toml`); tested with coverage (100% lines) by the macOS CI (`macos.yml`) and with mutants after the merge (`mutants-new.yml`), as `crates/hive/src/macos.rs`. | approved by the human 2026-12-12 (32.8l, Q22) |
| `crates/hive/src/windows*` | Native-Windows-only code (12.5), not compiled on Linux; tested with coverage (100% lines) by the Windows CI (`windows.yml`) and with mutants weekly (`mutants-full.yml`). | 2026-09-28 |
| `crates/hive-plugin/src/native_bindings.rs` | Generated `wit-bindgen` host-import glue, and nothing else (31.2j): natively the fake host (`hive_plugin::testing`) replaces every host call, so no native test can run it; the WebAssembly build is checked in CI (`ci.yml`: linted and built for `wasm32-wasip2`, the component checked by `hive-plugins check`). Coverage only: it has no function for `cargo mutants` to mutate. | approved by the human 2026-12-10 |
