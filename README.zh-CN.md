# eFishient

![三个 eFishient 角色分别在思考、执行工具和举手等待确认](assets/design/efishient-cover.png)

[English](README.md) · 简体中文

eFishient 是一款用 Rust 构建的 Windows 桌面宠物应用。每个选中的 Codex 会话和子 Agent 都有自己的 eFishient 角色。它思考时亮起黄灯，调用本地工具时打铁、拉风箱或铲矿入炉，调用网络工具时收发信号，需要你确认时就亮起红灯、举手示意。多个 Agent 并行工作时，看一眼桌面就知道谁在忙、谁在等你。

## Rust 桌面版（Windows x64）

解压便携包，双击 `eFishient.exe`。点击系统托盘里的 eFishient 图标，勾选要跟随的 Codex 会话。默认显示所有勾选的会话。在同一菜单打开 **最多显示的会话数** 可以设置上限，填 **0** 恢复不限。名额满时，需要你回应的会话优先，其次是工作中的会话。

### 让 Codex 用技能编译并启动 eFishient

在 Windows 上用 Codex 打开本仓库，把下面任意一段提示词发给它。`$efishient-desktop` 是项目自带的桌面版技能。如果用的是按文件路径读取指令的 AI 编程工具，可以让它先阅读[桌面版技能说明](.agents/skills/efishient-desktop/SKILL.md)。

**编译并运行当前源码**

```text
请使用 $efishient-desktop 编译当前仓库的 Rust 桌面版，并以实时模式启动。如果本机接收器已经在运行，就复用它。请确认系统托盘中出现了 eFishient 图标，并告诉我接收器使用的端口和识别到的 Codex 会话数。
```

**启动已安装的便携版**

```text
请使用 $efishient-desktop 以实时模式启动我已安装的 eFishient。先检查桌面程序和接收器是否已在运行，启动缺少的进程，再确认接收器的状态接口可以访问。
```

如果便携版解压在仓库以外的位置，请在提示词中写明目录。也可以直接在 PowerShell 中按[从源码运行](#从源码运行)的步骤操作。

## Codex Hook 与 eFishient 动作

Rust 桌面版默认接入 10 种 Codex Hook。接收器按会话汇总正在运行的工具和待处理的提问、审批，桌面端据此选择动作。子 Agent 的事件按 `agent_id` 归到自己的角色。下表以 eFishient 的默认动画包为例，可对照下方的[动作图鉴](#efishient-动作图鉴)。

| Codex Hook | 触发时机与接收事件 | 桌面上看到的动作 |
| --- | --- | --- |
| `UserPromptSubmit`、`SubagentStart` | 提交新提示词或启动子 Agent → `begin` | 新回合还没有工具运行时，亮黄灯思考。思考期间按随机顺序轮换十种动作，包括托腮眨眼和双左轮转花。 |
| `PreModelRequest` | 即将请求模型 → `waiting`。后台上下文压缩会被过滤。 | 等模型回复时保持黄灯。若仍有工具运行或审批待处理，继续显示相应动作。 |
| `PreToolUse` | 普通工具开始 → `tool_start` | 本地命令、文件修改（如 `exec_command`、`apply_patch`）让角色原地打铁、鼓风或铲矿。同一段连续本地执行保持当前动作。网页搜索、抓取（如 `web.run`）让它原地发报、接收回波。工具类别未知时，亮绿灯行走或骑行。 |
| `PreToolUse`、`PostToolUse` | 进入或结束被动等待（如 `wait_agent`、`wait_threads`、`sleep`）→ `waiting` | 只有等待时，角色亮黄灯思考。 |
| `PreToolUse`、`PermissionRequest` | 调用 `request_user_input` 或 `request_user_input_async` 提问，或工具请求权限 → `attention` | 亮红灯、举手等你处理。打铁时可用空着的手举手，拉风箱或铲矿时先举手，问题处理完后若工具仍在运行，就接着做原来的动作。 |
| `PostToolUse` | 工具或提问返回 → `tool_end` | Codex 桌面版送达异步问题卡片后，角色持续举手，直到用户处理完待答的问题。还有工具或提问时，继续显示对应动作。正常回到思考时，打铁和发报播完当前一轮后收势，鼓风和铲矿播完后淡出。 |
| `Stop`、`Interrupt`、`SubagentStop` | 回合完成、中断或子 Agent 停止 → `end` | 走走灯坐下，绿灯点亮对勾，黄灯闭眼微笑，红灯显示距退场还剩多少秒。持续停止满 60 秒时「灯芯开花」，随后收起。会话恢复活动时取消倒计时。 |
| `SessionEnd` | 会话断开 → `detach` | 接收器移除这条会话的 Hook 状态。已坐下的角色沿用原有退场计时。 |

**打铁时遇到弹窗。** 例如，终端正在跑测试并显示打铁动作，同一会话又发起提问，eFishient 会一手挥锤、一手举起。先回答且测试仍在跑，它放下手继续打铁。测试先结束而问题还在，它放下锤子继续举手。如果弹窗正在为这条命令本身申请执行权限，且没有其他本地工具在运行，角色只举手。

接收器也会用同一回合的活动记录补充工具状态，例如识别由 Codex 托管的网页搜索。接收器断连时，活动角色进入「熄灯休息」。当 Codex 确认会话已永久删除时，仍在桌面上的角色从当时的姿势播放「灯芯开花」退场。[Hook 事件映射](rust/src/hook_event.rs) · [接收器状态判断](python/efishient.py) · [eFishient 动作清单](assets/packs/walklight/pack.json)

### eFishient 动作图鉴

下面是默认动画包在桌面上播放的动作。右键角色，打开「预览动作」，即可逐个查看。

| 普通工作 · 自然步 | 等待模型 · 抬眼思索 | 等待输入 · 举手提醒 |
| :---: | :---: | :---: |
| ![绿灯亮起，eFishient 迈步前行](assets/design/walklight-actions/working.gif) | ![黄灯亮起，eFishient 托腮抬眼](assets/design/walklight-actions/glance.png) | ![红灯亮起，eFishient 摊掌举手](assets/design/walklight-actions/attention.png) |

| 本地工具 · 打铁与火星（[动作分镜](assets/design/efishient-solo-forge-impact.png) · [铁花细节](assets/design/efishient-solo-forge-sparks.png)） | 网络工具 · 发报与回波 | 本地工具运行中等待输入 |
| :---: | :---: | :---: |
| ![eFishient 挥锤击中铁坯，铁花向两侧和上方迸开，锤头回弹时余烬越过砧沿下落](assets/design/walklight-actions/local_tool.gif) | ![eFishient 发出信号，等待回波返回](assets/design/walklight-actions/network_tool.gif) | <img src="assets/design/walklight-forge-and-attention.gif" width="180" alt="边打铁，边举手：一只手保持举起，另一只手蓄力并落锤"> |

**本地工具 · 风箱炼铁。** 拉杆加速时，炭缝先亮，几股火舌从炭块之间先后升起。前推时风更强，火星越过炉沿；换向时火苗收低，炭芯仍红。[观看 60 fps 视频](assets/design/walklight-actions/bellows_tool.mp4) · [查看高清静帧](assets/design/walklight-actions/bellows_tool.png)

![走走灯推拉木风箱，炉里的炭火随送风起伏](assets/design/walklight-actions/bellows_tool.gif)

**本地工具 · 一铲鱼火。** 走走灯把矿石送进炉膛，火鲤跃出烟囱，落下的一片金鳞正好被空铲接住。[观看 60 fps 视频](assets/design/walklight-actions/ore-shovel.mp4) · [查看动作分镜](assets/design/walklight-ore-shovel.md)

![走走灯铲矿入炉，火鲤跃出烟囱，金鳞落回铲面](assets/design/walklight-actions/ore_shovel_tool.gif)

右键角色，打开「本地工具动作」，可选「每次随机」，也可以固定使用「打铁与火星」「风箱炼铁」或「一铲鱼火」。

| 回合结束 · 收工坐下 | 接收器断连 · 熄灯休息 | 停止满 60 秒 · 灯芯开花 |
| :---: | :---: | :---: |
| ![走走灯坐稳，绿灯亮起对勾，红灯倒数至退场](assets/design/walklight-actions/stopped.gif) | ![三盏灯熄灭，eFishient 低头休息](assets/design/walklight-actions/offline.png) | ![eFishient 从坐姿变成花团，花瓣逐渐消散](assets/design/walklight-actions/delete_stopped.gif) |

收工动图跳过了这一分钟的中段。桌面上的每盏红灯都会按各自会话的实际剩余时间逐秒倒数。[查看坐稳后的静帧](assets/design/walklight-actions/stopped.png)

<details>
<summary>四种步态、战斧巡航与折返</summary>

Rust 桌面版会根据实际移动距离推进脚步。一只黄靴踩稳，另一只从灯箱下方迈过，灯箱随之换重心。[步态设计与关键姿势](assets/design/walklight-natural-stride.md)

| 步态 | 行走 | 收步转身 |
| :---: | :---: | :---: |
| 自然步 | ![自然步](assets/design/walklight-actions/working.gif) | ![自然步走到折返点时收住脚步](assets/design/walklight-actions/turn_working.gif) |
| 背手巡街 | ![背手巡街](assets/design/walklight-actions/walk_patrol.gif) | ![背手巡街走到折返点时收住脚步](assets/design/walklight-actions/turn_walk_patrol.gif) |
| 摆臂赶路 | ![摆臂赶路](assets/design/walklight-actions/walk_brisk.gif) | ![摆臂赶路走到折返点时收住脚步](assets/design/walklight-actions/turn_walk_brisk.gif) |
| 抬靴探步 | ![抬靴探步](assets/design/walklight-actions/walk_scout.gif) | ![抬靴探步走到折返点时收住脚步](assets/design/walklight-actions/turn_walk_scout.gif) |

持续工作时，走走灯会随机决定走多久、骑多久，步行时从四种步态中选用。摩托沿水平路段、斜线和缓坡前进，靠近桌面工作区边缘时压弯，回正后继续骑。右键选择 **预览动作 → 步态与折返 → 战斧巡航**，可以从当前位置持续试骑。[巡航动图](assets/design/walklight-actions/tomahawk-cruise.gif) · [桌面巡航实测路线](assets/design/walklight-tomahawk-desktop-route.png) · [巡航设计分镜](assets/design/walklight-tomahawk-storyboard.md)

</details>

<details>
<summary>黄灯思考与手动预览</summary>

每次开始思考，eFishient 都会把下面十种动作打乱顺序。一个动作播完才接下一个。如果还在思考，十种播完后会重新打乱，前后两个动作总是不同。

| 托腮眨眼 | 抬眼思索 | 轻点脸颊 |
| :---: | :---: | :---: |
| ![托腮眨眼](assets/design/walklight-actions/blink.png) | ![抬眼思索](assets/design/walklight-actions/glance.png) | ![轻点脸颊](assets/design/walklight-actions/tap.gif) |

| 揉太阳穴 | 松肩伸臂 | 掌心天平 |
| :---: | :---: | :---: |
| ![揉太阳穴](assets/design/walklight-actions/temple.png) | ![松肩伸臂](assets/design/walklight-actions/stretch.gif) | ![掌心天平](assets/design/walklight-actions/think_balance.png) |

| 换个角度 | 理顺线头 | 把难题折小 |
| :---: | :---: | :---: |
| ![换个角度](assets/design/walklight-actions/think_angle.png) | ![理顺线头](assets/design/walklight-actions/think_thread.png) | ![把难题折小](assets/design/walklight-actions/think_fold.png) |

| 双左轮转花 · [动作分镜](assets/design/walklight-dual-revolvers-storyboard.md) |
| :---: |
| ![走走灯双臂停稳，双手反向转动左轮，收势后各朝一侧先后开火，两缕枪烟逐渐消散](assets/design/walklight-actions/think_dual_revolvers.gif) |

右键菜单还可以预览这两个托腮动作。

| 托腮呼吸 | 托腮沉思 |
| :---: | :---: |
| ![托腮呼吸](assets/design/walklight-actions/waiting.png) | ![托腮沉思](assets/design/walklight-actions/legacy_ponder.png) |

</details>

<details>
<summary>本地和网络工具结束时的收势</summary>

| 打铁与火星 · 收势 | 发报与回波 · 收势 |
| :---: | :---: |
| ![打铁与火星 · 收势](assets/design/walklight-actions/settle_local.gif) | ![发报与回波 · 收势](assets/design/walklight-actions/settle_network.gif) |

</details>

<details>
<summary>不同姿势下的灯芯开花</summary>

永久删除会话时，eFishient 从当前姿势开始退场。「收工坐下」的退场见上方，另外六种起始姿势如下。边打铁边举手时，使用举手退场片段。

| 从自然步退场 | 从托腮退场 | 从举手退场 |
| :---: | :---: | :---: |
| ![从自然步退场](assets/design/walklight-actions/delete_working.gif) | ![从托腮退场](assets/design/walklight-actions/delete_waiting.gif) | ![从举手退场](assets/design/walklight-actions/delete_attention.gif) |

| 从熄灯休息退场 | 从铁砧前退场 | 从收发机前退场 |
| :---: | :---: | :---: |
| ![从熄灯休息退场](assets/design/walklight-actions/delete_offline.gif) | ![从铁砧前退场](assets/design/walklight-actions/delete_local.gif) | ![从收发机前退场](assets/design/walklight-actions/delete_network.gif) |

</details>

## 从源码运行

安装 Rust MSVC 工具链、Windows SDK 和 x64 C++ 链接工具后，在项目根目录编译桌面程序和 Hook 发送器。

```powershell
cargo build --locked --manifest-path rust/Cargo.toml
```

实时模式会复用正在运行的接收器。如果便携包已解压到 `dist/eFishient-Windows-x64/`，桌面程序也能使用随包的 Python 运行时启动接收器。如果刚克隆仓库，并且本机装有 Python 3.10 或更高版本，可以另开一个 PowerShell 窗口，在项目根目录启动接收器。

```powershell
python -B python/efishient.py serve --source codex --follow-codex
```

回到原来的 PowerShell 窗口，在项目根目录启动桌面程序，跟随实时 Codex 会话。

```powershell
cargo run --locked --manifest-path rust/Cargo.toml
```

在另一个 PowerShell 窗口查询接收器状态。默认端口是 `8765`，技能也会检查兼容端口 `8766`。如果请求成功且 `session_states` 是空列表，说明服务已启动，当前还没有检测到会话。

```powershell
Invoke-RestMethod http://127.0.0.1:8765/api/state | Select-Object sessions, session_states
```

要离线预览动画，可运行 `cargo run --locked --manifest-path rust/Cargo.toml -- --demo`。

在项目根目录运行 `.\rust\package.ps1` 可生成便携包 `dist/eFishient-Windows-x64.zip`。打包依赖、Codex Hook 配置和自定义动画的步骤见 [Rust 桌面版使用说明](rust/README.md)。

## 动画素材

项目素材集中在 [assets/](assets/)，各类素材的入口见[素材清单](assets/catalog.json)。新增 Rust 内置角色时，把角色清单和图集放在 `assets/packs/`，并在[角色包列表](assets/packs/catalog.txt)登记清单路径。每个角色使用的图集由自己的清单管理。

更新 eFishient 图集后，可在项目根目录运行 `python rust/tools/walklight-art/preview_gallery.py` 重新导出图鉴缩略图。脚本需要 Pillow。
