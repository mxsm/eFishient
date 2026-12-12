# eFishient · 可换动画的 Rust 桌面角色

解压整个便携包，双击 **eFishient.exe**，默认接入本机 Codex。每个勾选的会话各有一只角色，头顶的灯罩路牌用静态单行显示任务标题。文字区最宽 204 像素，超出时末尾显示「…」，鼠标悬停在名牌上即可查看全文。同名会话按完整 ID 区分。点击 Windows 通知区域里的 eFishient 图标可以勾选、隐藏或找回角色。没有活动会话时托盘仍保留，再次启动会打开选择菜单。Rust 版保存自己的选择，首次启动沿用旧桌面版已隐藏的会话。

在托盘菜单打开 **最多显示的会话数**，填写数量并点「确定」，即可限制桌面上同时出现的角色。默认值 **0** 表示不限。设置立即生效，重启后仍会保留。超过上限时，需要你回应的会话优先，其次是工作中、等待中和已停止的会话。同一状态优先保留已经显示的角色。其余勾选的会话继续跟踪，有空位时自动补上。

角色从本机 8765/8766 接收状态。十项 Codex Hook 共用原生发送程序 `eFishient-Hook.exe`。父会话和子代理各有自己的角色。子代理的开始、工具调用、审批和停止按它的 `agent_id` 归属。发送程序从标准输入读取一次事件，把事件类型和会话、回合、工具、调用标识发给本机接收器，然后退出。审批由 Codex 处理。桌面动画和 Hook 均采用 Rust；接收器与会话观察器使用随包 Python。已启用的锁屏卡片继续读取勾选会话的计数，窗口标题只在桌面显示。

首次安装或从旧版 Hook 升级时，在解压后的便携目录运行以下命令预览用户级配置。确认输出中的路径正确后，在同一命令末尾加 `--apply` 写入，并在 Codex 的「设置 → Hooks」或 CLI 的 `/hooks` 审阅十项事件的命令。旧版安装在其他目录时，加上 `--legacy-root <旧安装目录>` 来替换对应的处理器。

```powershell
.\receiver\runtime\python.exe -B .\.agents\skills\efishient-desktop\scripts\codex_hooks.py --scope user --rust-hook .\eFishient-Hook.exe
```

走走灯执行本地工具时会选择「打铁与火星」「风箱炼铁」或「一铲鱼火」。右键角色或打开通知区菜单，在「本地工具动作」中可选「每次随机」或指定其中一项，对本次运行使用同一包的角色生效。同一会话等待人工输入时，打铁可边挥锤边举手，拉风箱和铲矿时会先举手。输入先完成时恢复正在进行的本地动作，工具先完成时变为普通举手。只有待确认的调用时使用普通举手。结束的会话坐下。静默满 60 秒时，走走灯从坐姿播放一次「灯芯开花」，随后收起。同一会话再次活动时，角色会立即回来，退场中也能恢复。已核实的永久删除会从角色当时的姿势播放退场。

## 看动作

**右键角色 → 预览动作**，选一组再点动作名。「步态与折返 → 战斧巡航」会让摩托从当前位置向前骑，到桌面工作区边缘压弯，再往回骑。单选「战斧巡航 · 压弯折返」可以在原地看清转向动作。组合动作在「工具 → 边打铁，边举手」。实时模式选「跟随 Codex 会话」恢复，离线模式选「跟随自动展演」。完整包共有 39 个片段。

| 分组 | 收录的动作 |
| --- | --- |
| 步态与折返 | 持续工作时，走走灯会轮换步行与骑行，每段时长随机。摩托可水平、斜向前进和上下坡，在工作区边缘压弯折返。 |
| 思考 | 每次进入思考都重新打乱十种动作，按各自时长依次播放。持续思考时，每轮十种各播一次，下一轮首个动作与上一轮末尾不同。「双左轮转花」以 48 FPS 播放 192 帧，时长四秒。菜单还可预览托腮呼吸和旧版托腮沉思。 |
| 工具 | 角色停在原地打铁、拉风箱、铲矿或收发信号，保持停下时的朝向，直到工具动作收尾。恢复行走时从当前位置继续。 |
| 状态与退场 | 举手提醒、收工坐下、熄灯休息；按离开前的动作选择七种灯芯开花 |

使用 `--demo` 可另开约 111 秒一轮的离线展演。前 19 秒依次看到走路、本地工具动作、审批、恢复和短联网，随后是长思考，最后收工、熄灯，再从工作姿势开花退场。自然步当前可见高度约 153 像素。头顶名牌按标题长度收放。字体优先使用本机的 Noto Sans SC，缺少时使用微软雅黑 UI。

**双击角色换包，按住左键拖动，右键打开菜单。** 实时模式可为选中的角色指定外观。离线模式还可以重播、模拟等待确认或恢复。

## 换成自己画的动作

1. 要改走走灯，复制整个 `packs/walklight` 文件夹。它的 `pack.json` 用 `pages` 列出每张图集文件名、格子宽高和列数。较小的单图包可参考同目录的 `packs/brasswing.json` 与 `brasswing.png`。
2. 微调外观时保留格子布局，直接改对应 PNG。要改时序，编辑片段的 `frames`（从 0 开始逐行编号）、`fps` 和 `loop`。例如调低完整包的 `clips.local_tool.fps` 会放慢挥锤。`label` 和 `group` 决定预览菜单的名称和分组。`playback` 配置步态、转身、思考、工具收势和退场。
3. 给新角色一个独立的 `id` 和 `name`。右键角色 → **载入动画包…**，选新 JSON 后立即切换。重新导入相同 ID 会更新这一套；导入失败会保留当前动画。程序只读取本地素材。
4. 要在下次启动时也能选择新包，把完整包文件夹放进便携版的 `packs`，在 `packs/catalog.txt` 末尾加一行清单的相对路径，例如 `my-character/pack.json`。第一行指定启动外观。

v2 包可为每项 `playback.gaits[]` 添加 `stride`，让桌面漫游按实际位移选帧。角色经过屏幕中部时，水平行走的参考速度由步幅和片段时长决定，接近边缘时脚步随角色一起放慢。车轮动画可使用 `rollDistance`，填写一轮滚动对应的图格像素距离，取值大于零且不超过图格宽度的两倍。`stride` 与 `rollDistance` 只能选用其中一项。两项都省略时按片段的 `fps` 播放。

- `length` 是同一只靴子连续两次落地之间的行进距离，单位为原图格像素。取值须大于零，且不超过图格宽度的两倍。
- `contacts` 按片段播放顺序逐帧记录承重靴的 `[x, y]`。坐标须落在朝右的图格中，原点位于左上角。循环至少有两帧，帧数为偶数，前半轮记录近脚，后半轮记录远脚。
- 有 `turn` 片段时，用 `turnContacts` 逐帧记录转身支点。每份坐标表的长度均须等于对应片段的帧数。

v2 包可以把 `playback.thinking` 写成片段 ID 列表，例如 `["blink", "think_thread", "think_fold"]`。每个 ID 须对应本包 `clips` 中的不同片段。每段按 `frames` 和 `fps` 给出的时长播完，再切换到下一段。单项列表会循环这一个动作。已有包使用阶段对象数组时，仍按其中的 `start`、`cues` 和可选 `period` 编排思考动作。省略此配置或使用空列表时，播放器使用本包的 `slots.waiting`。

五个必需槽为 `working`、`waiting`、`attention`、`stopped`、`offline`。角色包可提供 `tool.local`、`tool.network`、`tool.local.attention` 和 `lifecycle.deleted`。`tool.local.attention` 使用与 `tool.local` 相同的锤击时钟，角色包缺少这个组合片段时会播放 `attention`。普通工具槽缺少片段时使用当前包的工作动作。v1 的思考动作取自 `slots.waiting`。

v2 包可通过 `playback.localTools` 提供本地工具动作。每项用 `clip` 指定工作片段，可用 `attention`、`settle` 和 `departure` 指定对应的举手、收势或退场片段。走走灯包提供 `local_tool`、`bellows_tool` 和 `ore_shovel_tool`。风箱和铲矿均按 60 fps 播放，每轮分别为 132 帧和 240 帧。两者在工具结束后播完当前一轮，淡出并回到思考。

在 v2 包里，`slots.stopped` 指向的片段可加 `countdown`。给原画留出空白镜片，播放器会在 `lens: [左, 上, 宽, 高]` 指定的图格像素区域内绘制秒数。角色入座后，从 `loopFrom` 指定的播放帧下标开始循环呼吸（下标从 0 算起）。如果镜片会随动作移动，可用 `offsets` 按 `frames` 的顺序为每个播放帧填写相对镜片位置的整数位移 `[dx, dy]`。数字使用本会话的退场时限，接入一个已停止 18 秒的会话时，按当前 60 秒时限会直接显示 42。

停止超时在 Trace 中记为 `lifecycle.retired`，永久删除记为 `lifecycle.deleted`。v2 包可用 `playback.departures.stopped` 指定坐姿退场，完整走走灯包使用 `delete_stopped`。缺少对应姿势时，两个版本都可通过 `slots["lifecycle.deleted"]` 提供通用退场片段。退场播放一次，包中缺少可用片段时直接隐藏。Windows 启用减少动态效果时，有退场片段的角色会从当前姿势快速淡出。

## 自定义事件录像

便携版里的 `showcase.json` 是默认完整展演的可编辑副本。`demo.json` 保留上一版 25 秒的换装验收录像。`tomahawk.json` 让角色骑战斧漫游、压弯折返并收工。三条录像都使用模拟事件。

```powershell
.\eFishient.exe --scenario .\demo.json
.\eFishient.exe --scenario .\tomahawk.json
.\eFishient.exe --pack .\packs\walklight\pack.json --pack .\packs\brasswing.json
.\eFishient.exe --scenario .\demo.json --trace .\replay.jsonl --exit-after-ms 22000
```

Trace 含会话 ID、状态槽、所选包、动作进度、朝向、坐标、窗口句柄和实际绘制后端。文件会写到指定路径，已有文件会被覆盖。默认启动不记录。

## 从源码构建和验证

以下命令在源码项目根目录执行。开发机需要 Rust MSVC 工具链、Windows SDK 和 x64 C++ 链接工具。原生桌面使用 D3D11、Direct2D 和 DirectComposition 绘制，无法创建或使用 GPU 合成时可切换到 CPU 分层窗口。

Rust 桌面端与原生 Hook 的源码都在 `rust/src/`。源码中的 `assets/packs/catalog.txt` 列出内置角色包，打包时会将它们复制到便携版的 `packs/`。接收器来自 `python/`，网页使用的动画图集位于 `assets/classic/`。构建机需有已解压的经典版运行时，脚本会从 `dist/eFishient-Classic-Windows-x64/runtime/` 复制嵌入式解释器。默认产物位于 `dist/eFishient-Windows-x64/` 和同名 ZIP。需要另选输出位置时，给打包命令传 `-DistDir <目录>`。

```powershell
cargo test --locked --manifest-path rust/Cargo.toml
cargo test --locked --manifest-path rust/Cargo.toml --test native_hit -- --ignored --nocapture
cargo test --locked --manifest-path rust/Cargo.toml --test native_library -- --ignored --nocapture
cargo test --locked --manifest-path rust/Cargo.toml --test native_replay -- --ignored --nocapture
cargo run --locked --manifest-path rust/Cargo.toml
.\rust\package.ps1
```

点透测试在独立 Windows 桌面创建下层见证窗口。组合动作测试在独立桌面检查锤击相位和两种退出顺序。动画库测试逐项播放 39 个片段，回放测试用 `assets/samples/walklight.json` 和 `assets/packs/brasswing.json` 检查换肤和审批。测试结束后均会关闭各自的角色。完整包的文件已包含在 `assets/packs/walklight/` 中。普通构建直接使用这些文件。

重新导出动画包需要 Node.js 24、.NET Framework SDK，以及装有 Pillow 和 NumPy 的 Python。「一铲鱼火」的[动画脚本](../concepts/source/ore_shovel.cjs)用 `@napi-rs/canvas` 绘制透明图集。以下命令与[样片](../assets/design/walklight-ore-shovel.md)共用依赖目录，在项目根目录运行。

```powershell
$out = 'dist/ore-shovel-preview'
npm install --prefix $out --no-audit --no-fund --ignore-scripts @napi-rs/canvas@1.2.1
$env:NODE_PATH = (Resolve-Path "$out/node_modules").Path
node rust/tools/walklight-art/build.cjs
```

「边打铁，边举手」的原始分镜在 `assets/design/walklight-forge-and-attention-reference.png`。四张透明原画收在 `assets/source/forge-attention/`。第 0 帧半握抬手，第 16 帧摊掌蓄力，第 27 帧锤面碰到热铁，第 40 帧回弹。每轮按 36 fps 播放 60 帧。要对照实际播放效果，可打开 `assets/design/walklight-forge-and-attention.gif`。更新原画后运行上述导出命令，再执行 `python rust/tools/walklight-art/test_forge_attention.py` 核对四个姿势、双手和火星时序。

风箱的 [透明原画](../assets/source/bellows/master.png) 与[逐帧渲染器](../concepts/source/bellows.py) 同时用于桌面图集和[高清视频](../assets/design/walklight-actions/bellows_tool.mp4)。要单独刷新 README 动图，在仓库根运行 `python -B rust/tools/walklight-art/preview_gallery.py --bellows-only`。渲染 60 fps 视频可用 Blender 5.2 执行以下命令。

```powershell
$frames = Join-Path $env:TEMP ('walklight-bellows-' + [guid]::NewGuid().ToString('N'))
python -B concepts/source/bellows.py assets/packs/walklight --frames $frames --width 1920
$blender = Join-Path $env:ProgramFiles 'Blender Foundation\Blender 5.2\blender.exe'
& $blender -b --factory-startup --python-exit-code 1 --python rust/tools/walklight-art/bellows_video.py -- $frames assets/design/walklight-actions/bellows_tool.mp4 --poster assets/design/walklight-actions/bellows_tool.png
```

桌面默认在主显示器工作区内漫游。要复测 Rust 锁屏接口投影，在安装了 x64 Windows App Runtime 1.8 的开发机上执行下列命令。它会从真实 WinMD 生成 Rust 投影，在本进程内调用提供程序接口，无需安装或重新固定小组件。

```powershell
$framework = Get-AppxPackage Microsoft.WindowsAppRuntime.1.8 | Where-Object Architecture -eq X64 | Sort-Object Version -Descending | Select-Object -First 1
$env:EFISHIENT_WIDGET_WINMD = Join-Path $framework.InstallLocation 'Microsoft.Windows.Widgets.winmd'
cargo run --locked --manifest-path rust/Cargo.toml -p efishient-widget-probe
```
