# eFishient 经典版（WinForms）

## 确定经典版目录

从用户指定的经典版解压目录运行。源码开发时也可以从项目根目录或其 `python/` 目录运行。以下命令在源码树中优先选择已完整解压的经典版，否则使用源码接收器和项目里的配置脚本。

```powershell
$project = (Get-Location).Path
if (Test-Path -LiteralPath (Join-Path $project 'desktop/build.py')) {
    $project = Split-Path -Parent $project
}
$appDir = $project
$scripts = Join-Path $project '.agents/skills/efishient-desktop/scripts'
if (Test-Path -LiteralPath (Join-Path $project 'python/desktop/build.py')) {
    $release = Join-Path $project 'dist/eFishient-Classic-Windows-x64'
    $appDir = Join-Path $project 'python'
    if ((Test-Path -LiteralPath (Join-Path $release 'eFishient-Classic.exe')) -and
        (Test-Path -LiteralPath (Join-Path $release 'runtime/python.exe'))) {
        $appDir = $release
        $scripts = Join-Path $release '.agents/skills/efishient-desktop/scripts'
    }
}
$py = Join-Path $appDir 'runtime/python.exe'
if (!(Test-Path -LiteralPath $py)) { $py = 'python' }
```

## 启动、构建与打包

启动经典版或唤回同一个悬浮窗。在 Windows 通知区域双击 eFishient 图标也可以找回窗口。

```powershell
Start-Process -FilePath (Join-Path $appDir 'eFishient-Classic.exe') -WorkingDirectory $appDir
```

| 从项目根目录操作 | 命令及结果 |
| --- | --- |
| 编译经典版 | `python -B python/desktop/build.py` 生成 `python/eFishient-Classic.exe`，需要 Windows .NET Framework C# 编译器、Node.js 和 Pillow。 |
| 打包 Windows x64 便携版 | `python -B python/desktop/package.py` 生成 `dist/eFishient-Classic-Windows-x64.zip`。锁屏组件构建还需要 x64 MSVC 工具、含 C++/WinRT 与 MakeAppx 的 Windows SDK，以及 x64 Windows App Runtime 1.8。已有对应的官方嵌入式 Python 压缩包时可传 `--runtime-zip <文件>`。 |

ZIP 根目录含桌面程序、Python 运行时、接收器、技能与锁屏安装助手。在源码树中验证新包时，将 ZIP 解压到 `dist/eFishient-Classic-Windows-x64/` 后重新执行目录初始化。

经典版会尝试连接已有的本机接收器，并在需要时后台启动它。首选端口为 8765，与旧接收器共存时也会使用 8766。要诊断启动错误，在端口空闲时运行 `& $py -B (Join-Path $appDir 'efishient.py') serve --source codex --follow-codex`。直接运行源码接收器需要带 SQLite 的 Python 3.10+。从经典版接入 Codex 原生审批 Hook 时，用 `& $py -X utf8 -B (Join-Path $scripts 'codex_hooks.py') --scope user` 预览 Python 处理器，核对安装路径后可追加 `--apply` 写入，并在 Codex 的 Hooks 设置中审阅。

## 会话、漫游与偏好

窗口中的「选择会话」按标题勾选，重名时核对完整会话 ID。「只显示 A、B」需要同时取消勾选其他当前会话。新会话默认显示，已结束的角色在静默 60 秒后收起，同一会话恢复活动后可重新显示。

- 「更多 → 桌面散步（仅角色）」为每个已选会话显示独立角色与任务标题。右键角色或托盘可切回列表。
- 「桌面漫游」移动整个列表面板。拖动标题栏可定位，选择「移回屏幕右上角」可找回面板。「暂停动作」期间仍会更新会话状态。
- 窗口运行时从菜单修改即可生效。批量写入前从「更多 → 退出 eFishient」关闭经典版，完成后再启动。后台接收器可以继续运行。

```powershell
$prefs = Join-Path $scripts 'preferences.py'
& $py -X utf8 -B $prefs show
& $py -X utf8 -B $prefs set --walkers on --pause off
& $py -X utf8 -B $prefs show
```

`show` 可在经典版运行时读取已保存的偏好。给 `set` 传入本次需要调整的选项，包括 `--walkers on/off`、`--roam on/off`、`--pause on/off`、`--position X Y` 和可重复的 `--hide 完整ID`、`--show 完整ID`。设置保存在 `%LOCALAPPDATA%\StackLamp\desktop.settings`。启动后用面板底部的「显示 n / m」及会话勾选项核对。Rust 实时版通过自己的托盘管理会话。

锁屏共享开关是 `--lock-widget on/off`，窗口内对应「锁屏状态卡 → 发布所选会话数量」。安装、固定和读取状态见[锁屏小组件指南](lock-screen.md)。

## 核对走走灯动画

在经典版包或项目根目录打开 `assets/classic/走走灯-五态动画.html` 可点选动作。页面片段 `#long-local`、`#long-network` 演示持续工具调用，`#short-local`、`#short-network` 演示收尾。

| 现象 | 核对方法 |
| --- | --- |
| 步态与折返 | 普通工作或尚未分型的调用会迈步。每个会话在连续四次开始行走时轮换自然步、背手巡街、摆臂赶路、抬靴探步。移开鼠标看斜向漫步和左右折返；悬停、暂停、列表与独立角色互切会保留本段步态。 |
| 黄灯思考 | 在预览页选择「等待中」逐个重播思考动作。桌面上连续等待 15 秒后可出现侧看、解绳，45 秒后可出现折纸。审批到达时应立即举手。 |
| 工具持续与收尾 | 有明确 `tool_kind=local` 或 `network` 时，角色面向当前朝向停步打铁或收发。取长于 5 秒的调用，在返回前查看同一会话的 `observation` 与 `tool_kind`。短调用完成时 `recent_tool` 会让当前轮火星或回波收尾；审批、结束或离线会打断。旧接收器可能只报告已完成调用，经典版可通过 `observe-tools` 补读。 |
| 删除退场 | 已显示会话的永久删除成功后，角色约用 0.9 秒开花退场。Windows 关闭动画时使用原位淡出。排查时核对同一会话的成功删除回执、本地线程记录移除及接收器的 `deleted_sessions`。归档、取消删除和正常结束均不会触发开花。 |
