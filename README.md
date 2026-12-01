# xr-agxrui-bridge

Standalone A2XRUI / AG-XRUI v0.1 spatial protocol daemon, ergonomic constraint solver, and `aether-compiler` (OKLCH / APCA `Lc >= 75`) for openKylin XR 1.0 (Project Lumen / 知微 · Cortex).

Extracted from `openkylin-xr-1.0-lumen` (`lumen/l5-agxrui-bridge@5fb692c`).

## Workspace Members

- `crates/ag-xrui-schema`: frozen A2XRUI / AG-XRUI v0.1 and `xr-aether/1.0` JSON Schemas, ergonomic & OKLCH/APCA contrast compiler.
- `crates/xr-agxrui-bridge`: bounded streaming compiler daemon, deixis deadband debouncer, and 1,000-case deterministic adversarial test suite.

## Live desktop transport

`xr-agxrui-bridge scene` emits an initial read-only deixis record and then waits for semantic
changes on the desktop component socket. The stream contains generation-qualified window
IDs, bounded title and application metadata, the focus epoch, active workspace, negotiated
horizontal FOV and available physical ray hits. Unavailable telemetry is null.

`xr-agxrui-bridge agent` reads newline-delimited A2XRUI messages from stdin and writes
application results to stdout. Each layout uses the desktop's negotiated FOV. The optional
`aether_preset` field in a layout intent combines an official theme with the placements in
one WM transaction. `AG_XRUI_UNDO` restores the previous geometry and theme together.
The bridge can apply a compiled procedural theme if the active renderer offers it.
Both modes default to `$XDG_RUNTIME_DIR/xr-desktop/shell.sock` and accept its path as the
optional second argument.

A passive OrbitCard owns one native companion slot per desktop. Use
`AG_XRUI_SURFACE_UPSERT` with static labels or `status_chip` nodes bound to strings
in `data_model`. `AG_XRUI_DATA_MODEL_DELTA` accepts JSON Patch `replace`
operations on declared `/data_model/<key>` paths. Bound text changes in place,
preserving the initial panel size and geometry. Closing the owning bridge
connection removes the card and its native scene nodes.
