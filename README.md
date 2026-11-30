# eFishient

![三只走走灯分别在思考、执行工具和举手等待确认](assets/design/efishient-cover.png)

eFishient 是一款用 Rust 构建的 Windows 桌面宠物应用。每个选中的 Codex 会话和子 Agent 都有一只自己的「走走灯」。它思考时亮起黄灯，调用本地工具时挥锤打铁，调用网络工具时收发信号，需要你确认时就亮起红灯、举手示意。多个 Agent 并行工作时，看一眼桌面就知道谁在忙、谁在等你。

## Rust 桌面版（Windows x64）

解压便携包，双击 `eFishient.exe`。点击系统托盘里的 eFishient 图标，勾选要跟随的 Codex 会话。每个选中的会话都会显示一个桌面角色。

## 从源码运行

安装 Rust MSVC 工具链、Windows SDK 和 x64 C++ 链接工具后，在项目根目录运行离线演示。

```powershell
cargo run --locked --manifest-path rust/Cargo.toml -- --demo
```

准备好本机接收器后，去掉命令末尾的 `-- --demo` 即可跟随 Codex 会话。

在项目根目录运行 `.\rust\package.ps1` 可生成便携包 `dist/eFishient-Windows-x64.zip`。打包依赖、Codex Hook 配置和自定义动画的步骤见 [Rust 桌面版使用说明](rust/README.md)。

## 动画素材

项目素材集中在 [assets/](assets/)，各类素材的入口见[素材清单](assets/catalog.json)。新增 Rust 内置角色时，把角色清单和图集放在 `assets/packs/`，并在[角色包列表](assets/packs/catalog.txt)登记清单路径。每个角色使用的图集由自己的清单管理。
