# xr-agxrui-bridge

## 单窗口可信快照

`xr-agxrui-bridge snapshot DESKTOP_SOCKET SURFACE_ID` 由本地调用方启动。标准输出使用调用方继承的 Unix `SOCK_SEQPACKET`，返回一个元数据包和一个 `SCM_RIGHTS` 描述符。描述符是密封、只读的紧密 BGRA 帧，由接收方用毕关闭。

HyperSpace 仅受理当前焦点可见窗口。合成器内部 `xr-panel-shell` 渲染确认卡并核验受管 OpenXR 操作绑定的按下和释放。回执绑定操作摘要、会话、请求连接、窗口与焦点代次。未批准、焦点离开、断连或超时均撤销请求。回执在取帧前消费，普通输入与调试会话不参与签发。

当前取帧源为 WM 持有的 SHM 窗口帧。DMA-BUF 需独立授权读回提供者，透视采集和其他 Tier 2 服务操作需各自的权威路径。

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

Use `AG_XRUI_SURFACE_UPSERT` to declare fixed-layout native widgets with typed
bindings. `AG_XRUI_DATA_MODEL_DELTA` atomically replaces declared values with
the same type. Controls emit unsolicited `widget_action` records on stdout
after the compositor resolves the release. The owner updates data bindings
after applying an action. Disconnect and timeout reclaim the owned surfaces.

The widget transport covers OrbitCard, AttachedBadge, SpatialToast and
RadialQuickRing. `AG_XRUI_PREVIEW_GHOST` renders a non-interactive preview of
mapped windows. TrustedGateCard remains on the protected panel path.
World and window-edge anchors use WM geometry. Wrist and gaze anchors require
tracked OpenXR pose input. Aura anchors use the avatar frame produced by the
active renderer. MediaPreview accepts the five installed Aether cover assets.
VoiceOrTextInput requires a private provider for voice or keyboard composition.
