# Tao Windows Runner `Arc` Patch

Upstream `tao 0.37.x` shares its Windows `EventLoopRunner<T>` through `Rc` (`EventLoopRunnerShared<T> = Rc<EventLoopRunner<T>>`) inside `EventLoopWindowTarget`, which is wrapped inside Tauri's `Context` / `AppHandle` (`Send + Sync`). When background threads (watchers, global hotkey handler, IPC servers, WebView2 recovery workers) clone and drop `AppHandle`, concurrent non-atomic updates to that `Rc` reference count can corrupt the heap (`0xc0000374`) or trigger an illegal instruction abort (`0xc000001d`) after extended uptime.

## Pinned Source

- **Fork**: `https://github.com/jazzenchen/tao`
- **Branch**: `agent-hud/nonactivating-panel-arc-runner`
- **Pinned Revision**: `e5c8659a4b91a44e806bafcd63ece1f11fcba503` (based on `tao-v0.37.1`)
- **Selection**: `[patch.crates-io]` in workspace [Cargo.toml](../Cargo.toml)

Only the Windows `EventLoopRunnerShared` reference counter is atomic (`Arc` instead of `Rc`); all UI-thread `Cell` / `RefCell` state remains confined to the Windows event-loop thread.

## Re-verifying After Tauri Upgrades

Whenever upgrading `tauri` or `tauri-runtime-wry`:

1. Check `Cargo.lock` to ensure `tao` still resolves to `git+https://github.com/jazzenchen/tao?rev=e5c8659a4b91a44e806bafcd63ece1f11fcba503` (not `crates.io`).
2. Confirm Cargo does not emit a `patch for tao was not used` warning (which happens if `tauri-runtime-wry` bumps its semver requirement past `0.37.x`).
3. Run `cargo check -p tao` / `cargo test --workspace` on the Windows GNU toolchain (`stable-x86_64-pc-windows-gnu`).
