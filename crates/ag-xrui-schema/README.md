# AG-XRUI v0.1 离线编译契约

消息使用 `type` 和 `payload`。例如撤销请求为
`{"type":"AG_XRUI_UNDO","payload":{}}`。协议入口 `compile` 接受调用方
从连接取得的方向及协商 FOV。`DEIXIS_FRAME` 只能由场景 tap 上行，
`TRUSTED_GATE` 只能产生待物理确认请求。特权卡、随机 nonce 和物理输入回执由 L5 受保护通道实现。

布局目标按主窗口、左邻、右邻排序。在窄视场中侧槽代表可选择的边缘提示。
`PREVIEW_GHOST` 和实际编排使用同一求解器，消费者以命令类型选择固定虚影材质。

主题 Schema 描述实时生成的程序化三色天穹。输入颜色按 OKLCH 排列。
玻璃和天光在线性 sRGB 混合，编译器按颜色通道的连续取值范围检查最不利背景，
用带符号 APCA 分别计算深字和浅字，要求正文和强调色都达到绝对 Lc 75。
超出固定色相、色度下可达对比度的主题返回错误。Uniform 使用 16 字节槽位，
固定单细边反射率与面板内部阴影衰减。算法依据见
[APCA SA98G](https://github.com/Myndex/apca-w3/blob/master/src/apca-w3.js)
和 [CSS Color 4](https://www.w3.org/TR/css-color-4/#color-conversion-code)。
