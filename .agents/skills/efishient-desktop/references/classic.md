# eFishient Classic (WinForms)

## Resolve the classic paths

Open PowerShell in the user's extracted Classic installation. In a source checkout, start at the repository root or in `python/`. The following commands prefer a complete extracted Classic release under `dist/`. If there is no extracted release, they use the receiver and skill scripts in the checkout.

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

## Launch, build, and package Classic

Run the executable to open the floating window or bring the existing instance back into view. Double-clicking the eFishient icon in the Windows notification area also brings the window back.

```powershell
Start-Process -FilePath (Join-Path $appDir 'eFishient-Classic.exe') -WorkingDirectory $appDir
```

| Task | Command from the repository root | Requirements and output |
| --- | --- | --- |
| Build the Classic executable | `python -B python/desktop/build.py` | Requires the Windows .NET Framework C# compiler, Node.js, and Pillow. Writes `python/eFishient-Classic.exe`. |
| Package the Windows x64 portable release | `python -B python/desktop/package.py` | Writes `dist/eFishient-Classic-Windows-x64.zip`. Building the lock-screen component also requires the x64 MSVC tools, a Windows SDK with C++/WinRT and MakeAppx, and the x64 Windows App Runtime 1.8. Pass `--runtime-zip <file>` to use a matching official Python embeddable ZIP you have already downloaded. |

The ZIP contains the desktop executable, Python runtime, receiver, skill, and lock-screen installer. To test a new package from a checkout, extract its contents into `dist/eFishient-Classic-Windows-x64/`, then rerun the path setup above.

Classic connects to an existing local receiver or starts one in the background. It uses port 8765 by default and can use 8766 alongside an older receiver. To diagnose startup errors, run `& $py -B (Join-Path $appDir 'efishient.py') serve --source codex --follow-codex` in the foreground while the default port is free. Running the receiver from source requires Python 3.10 or later with SQLite support.

To connect Codex approval hooks to Classic, preview the Python handler configuration with `& $py -X utf8 -B (Join-Path $scripts 'codex_hooks.py') --scope user`. Check the installation path, add `--apply` to save the configuration, and review the handler in Codex's Hooks settings.

## Select sessions and set preferences

Open **选择会话** (Select sessions) and check sessions by title. Use the full session ID to distinguish duplicate titles. To show only A and B, also uncheck the other current sessions. New sessions are visible by default. A finished session's character disappears after 60 seconds of inactivity and can reappear when the session becomes active again.

- Choose **更多 → 桌面散步（仅角色）** (More → Characters only) to give each selected session its own character and task title. Right-click a character or use the tray menu and choose **切回会话列表** (Return to session list) to restore the panel.
- **桌面漫游** (Desktop roaming) moves the entire list panel. Drag its title bar to position it, or use **移回屏幕右上角** (Move to the upper-right corner) to bring it back. Session states continue to update while **暂停动作** (Pause animation) is active.
- Menu changes take effect immediately. Before applying a batch of settings with the script, close Classic using **更多 → 退出 eFishient** (More → Quit eFishient), then restart it when finished. The receiver can keep running.

```powershell
$prefs = Join-Path $scripts 'preferences.py'
& $py -X utf8 -B $prefs show
& $py -X utf8 -B $prefs set --walkers on --pause off
& $py -X utf8 -B $prefs show
```

Use `show` to read the saved preferences, even while Classic is running. Pass `set` only the options you want to change. Available options include `--walkers on/off`, `--roam on/off`, `--pause on/off`, and `--position X Y`. Repeat `--hide <full-session-id>` or `--show <full-session-id>` for individual sessions. Classic stores its settings in `%LOCALAPPDATA%\StackLamp\desktop.settings`. After restarting, check the **显示 n / m** (Showing n of m) count at the bottom of the panel and the checkboxes in the session menu. The Rust live client manages its sessions through its own tray menu.

The `--lock-widget on/off` option controls whether Classic publishes the selected session counts. The equivalent menu setting is **锁屏状态卡 → 发布所选会话数量** (Lock-screen widget → Publish selected session counts). For installation, pinning, and checking the published status, see the [lock-screen widget guide](lock-screen.md).

## Preview Walklight animations

Open `assets/classic/走走灯-五态动画.html` from the Classic package or the repository root and select an action. Append `#long-local` or `#long-network` to preview a sustained tool call. Use `#short-local` or `#short-network` to see how a short call finishes.

| Behavior | What to check |
| --- | --- |
| Walking and turning | During regular work or a tool call whose kind is still unknown, the character walks. Over four walking bouts, each session cycles through a natural walk, a hands-behind-the-back patrol, a brisk arm-swinging walk, and a high-stepping exploratory walk. Move the pointer away to see diagonal movement and changes of direction. Hovering, pausing, or switching between the list and individual characters preserves the current gait. |
| Thinking under the yellow light | Choose **等待中** (Waiting) on the preview page to replay individual gestures. The current artwork shuffles gestures during each wait. With older cue sheets, a sideways glance or untangling a thread can appear after 15 seconds, and paper folding after 45 seconds. An approval request should interrupt the gesture and raise the character's hand immediately. |
| Sustained tool calls and their endings | With `tool_kind=local` or `tool_kind=network`, the character stops walking, keeps its facing direction, and hammers or operates the radio. Use a call lasting over 5 seconds and check the same session's `observation` and `tool_kind` before it returns. For a short call, `recent_tool` lets the current shower of sparks or radio echo finish. An approval request, a session ending, or going offline interrupts it. With an older receiver that reports only completed calls, Classic can use `observe-tools` to read live tool activity. |
| Session deletion | After a visible session is permanently deleted, its character blooms and disappears in about 0.9 seconds. With Windows animations disabled, it fades in place. To troubleshoot, match the successful deletion acknowledgement, removal of the local thread record, and the receiver's `deleted_sessions` entry for the same session. Distinguish a confirmed permanent deletion from archiving, a cancelled deletion, or a normal session end. |
