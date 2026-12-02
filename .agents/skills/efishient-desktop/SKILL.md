---
name: efishient-desktop
description: 在 Windows 上启动、配置和排查 eFishient Rust 桌面角色，选择 Codex 会话、接入审批 Hook、预览动画或构建便携包。也支持 eFishient 经典版和 Windows 11 锁屏状态卡。
---

# eFishient 桌面版

默认使用 Windows x64 的 Rust 版。

| 任务 | 入口 |
| --- | --- |
| 跟随真实 Codex 会话 | 从用户指定的安装位置启动 `eFishient.exe`。源码仓库的默认解压位置是 `dist/eFishient-Windows-x64/`。 |
| 只看角色动画 | 在 Rust 包根运行 `.\eFishient.exe --demo`。只有源码时，在仓库根运行 `cargo run --locked --manifest-path rust/Cargo.toml -- --demo`。离线演示可独立运行。 |
| 经典版悬浮窗、会话列表、批量偏好 | 使用 [经典版指南](references/classic.md)。 |
| 安装、固定或排查 Windows 11 锁屏卡片 | 使用 [锁屏指南](references/lock-screen.md)。Rust 桌面可以给已启用的卡片发布所选会话的状态。 |

## 实时会话

双击完整解压的 `eFishient.exe` 会启动实时模式。再次启动会打开已有实例的托盘菜单。点击通知区域里的 eFishient 图标勾选会话。标题相同时，用菜单显示的 ID 后缀与接收器返回的完整 ID 对照。隐藏角色后，可以在同一菜单中重新勾选。Rust 把隐藏列表保存在 `%LOCALAPPDATA%\eFishient\rust-hidden.json`，首次使用会读取旧版保存的选择。

托盘菜单的「最多显示的会话数」控制桌面上的角色数量，0 表示不限，也是默认值。超出上限时优先显示需要回应和工作中的会话，空位自动补上。重启会从 `%LOCALAPPDATA%\eFishient\rust-display.json` 恢复上限。

排查「托盘有图标，桌面没有角色」时，检查会话是否已出现、是否勾选，以及显示名额是否已满。下面的只读查询分别报告两个本机端口的连接和会话。两个端口可能报告同一个会话，汇总时按完整 `session` 去重。

```powershell
foreach ($port in 8765, 8766) {
    try {
        $snapshot = Invoke-RestMethod "http://127.0.0.1:$port/api/state" -TimeoutSec 2 -ErrorAction Stop
    } catch {
        "端口 $port 未返回状态"
        continue
    }
    if ($snapshot.PSObject.Properties.Name -notcontains 'session_states') {
        "端口 $port 的响应缺少 session_states"
        continue
    }
    $rows = @($snapshot.session_states | Where-Object source -eq 'codex')
    "端口 $port 返回 $($rows.Count) 个 Codex 会话"
    $rows | Select-Object session_title, session, state, tool_kind
}
```

接收器可达但列表为空时，观察一个正在运行的 Codex 回合。两个端口都无法连接时，检查 Rust 包里的 `receiver/efishient.py` 和 `receiver/runtime/pythonw.exe` 是否齐全。源码调试使用 `cargo run --locked --manifest-path rust/Cargo.toml`，可复用已解压 Rust 包的接收器或经典包的运行时和接收器。

## 配置或迁移审批 Hook

从准备长期使用的 **Rust 便携包根目录** 运行预览。发送器、解释器和配置助手都取自这份安装。

```powershell
.\receiver\runtime\python.exe -B -X utf8 .\.agents\skills\efishient-desktop\scripts\codex_hooks.py --scope user --rust-hook .\eFishient-Hook.exe
```

用户级配置遵循 `CODEX_HOME`，默认写到 `%USERPROFILE%\.codex\hooks.json`。旧安装在其他位置时，加 `--legacy-root <旧安装目录>`。若任务要求写入，在核对目标文件和发送器路径后加 `--apply`，再运行预览验证。项目级配置可用源码仓库里的助手传 `--scope project`，并将 `--rust-hook` 指向实际安装的 EXE。目标在助手所属项目的 `.codex/hooks.json`。

从只有八项的旧配置升级时，预览会列出新增的 `SubagentStart` 和 `SubagentStop`。十项事件共用同一个发送器。子代理的事件使用自己的 `agent_id` 区分，验收时可分别观察父会话和子代理。

更新命令后，在 Codex 的 Hooks 设置或 CLI 的 `/hooks` 审阅新命令，用新回合核对审批事件。遇到审批时角色会举手，是否批准由用户在 Codex 中决定。

## 动画与打包

- 要在真实命令执行中切换走走灯的动作，右键角色或打开托盘菜单，进入「本地工具动作」，选择「打铁与火星」「风箱炼铁」或「每次随机」。选择在本次运行中对使用同一动画包的角色生效。
- 右键角色打开「预览动作」，选择片段。实时模式选「跟随 Codex 会话」恢复。双击角色可切换已加载的动画包。校验自定义包可运行 `.\eFishient.exe --validate-pack <清单.json>`。
- 在源码中，`assets/packs/catalog.txt` 列出桌面角色，`assets/packs/walklight/pack.json` 定义走走灯的动作。解压便携包后，对应文件位于 `packs/`。
- 在源码根运行 `cargo test --locked --manifest-path rust/Cargo.toml`。针对步态衔接，使用 `cargo test --locked --manifest-path rust/Cargo.toml --test gait_continuity`。
- 在源码根运行 `.\rust\package.ps1`，产物是 `dist/eFishient-Windows-x64.zip`。构建需要 Rust MSVC 工具链、Windows SDK、x64 C++ 链接工具和已解压的嵌入式解释器，脚本默认从 `dist/eFishient-Classic-Windows-x64/runtime/` 取用。要将发布产物放在仓库外，传 `-DistDir <输出目录>`。
- 验证发行包时，从新 ZIP 解压后运行 `.\eFishient.exe --validate-pack .\packs\walklight\pack.json`，并在同一目录预览 Hook 配置，确认使用的是随包文件。
