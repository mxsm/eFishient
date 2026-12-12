---
name: efishient-desktop
description: Install and run the eFishient Rust desktop pet on Windows x64, follow live Codex sessions, preview animations, or configure approval hooks. Use when building eFishient from source, checking its compiler and packaging requirements, or troubleshooting a missing character. Includes guides for eFishient Classic and the Windows 11 lock-screen widget.
---

# eFishient Desktop

Use the Rust edition for Windows x64 by default. The checkout and the extracted portable app both include this skill under `.agents/skills/efishient-desktop/`. Open either folder in Codex and ask `Use $efishient-desktop to start eFishient and check which sessions it sees.` If the app is installed elsewhere, include its folder path.

## Install and launch the portable app

The portable ZIP includes both executables, animation packs, and a private Python runtime for the receiver. You can run it on a Windows x64 PC without installing Rust or Python.

Open PowerShell in the folder containing `eFishient-Windows-x64.zip`. Set the extraction destination to the parent folder where you want to keep the app. This example installs it under the current directory.

```powershell
Expand-Archive -LiteralPath .\eFishient-Windows-x64.zip -DestinationPath .
Set-Location .\eFishient-Windows-x64
.\eFishient.exe
```

For an existing installation, launch `eFishient.exe` from its extracted folder. Keep `packs/`, `receiver/`, and `.agents/` beside the executables. Live mode reuses an available receiver and starts one when needed. Launching the app again opens the running instance's tray menu.

## Use the desktop pet

- **Follow a session.** Click the eFishient tray icon. New sessions are checked by default. Leave a checked entry selected to follow it, or click an unchecked entry to show its character. For duplicate titles, match the ID suffix against the receiver's full `session` ID.
- **Limit the number of pets.** Choose **最多显示的会话数** (maximum visible sessions) in the tray menu. The default is `0` for unlimited. With a limit, sessions waiting for input have priority, followed by working sessions.
- **Preview an animation.** From the portable folder, run `.\eFishient.exe --demo` for an offline demo. In live mode, right-click a pet and choose **预览动作** (preview action). Select **跟随 Codex 会话** (follow Codex session) to return to live activity.
- **Change the forge action.** For the Walklight character, open **本地工具动作** (local tool action) in the tray or character menu. Choose **打铁与火星** (hammer and sparks), **风箱炼铁** (bellows), **一铲鱼火** (ore shovel), or **每次随机** (choose randomly each time).

### Check the live receiver

If the tray icon appears but a pet is missing, check the default receiver on port `8765` and the companion port `8766`. Run this in a separate PowerShell window.

```powershell
foreach ($port in 8765, 8766) {
    try {
        $state = Invoke-RestMethod "http://127.0.0.1:$port/api/state" -TimeoutSec 2 -ErrorAction Stop
    } catch {
        "Port $port did not respond"
        continue
    }
    if ($state.PSObject.Properties.Name -notcontains 'session_states') {
        "Port $port returned an unexpected response"
        continue
    }
    $sessions = @($state.session_states | Where-Object source -eq 'codex')
    "Port $port reported $($sessions.Count) Codex sessions"
    $sessions | Select-Object session_title, session, state, tool_kind
}
```

An empty session list means the receiver is up. Start a Codex turn and check again. The app uses a current receiver on `8765` alone. With an older primary, it can combine both ports by full `session` ID. If the primary is down, it can use a current receiver on `8766`.

For a listed session, check its tray selection, display limit, and state. A stopped session can remain listed after its pet's 60-second departure countdown. If neither port responds, check that `receiver/efishient.py` and `receiver/runtime/pythonw.exe` exist in the extracted app.

## Build from source

Install the stable Rust MSVC toolchain for `x86_64-pc-windows-msvc` (includes Cargo). In Visual Studio Build Tools, select **Desktop development with C++**, including the x64 MSVC linker (`link.exe`) and a Windows SDK with the resource compiler (`rc.exe`). The Rust build produces both the desktop app and the hook sender.

Run these commands from the **repository root** to compile, test, and preview offline.

```powershell
cargo build --locked --manifest-path rust/Cargo.toml
cargo test --locked --manifest-path rust/Cargo.toml
cargo run --locked --manifest-path rust/Cargo.toml -- --demo
```

For **live mode**, use the command below. It can reuse a running receiver or start one from a portable release extracted to `dist/eFishient-Windows-x64/`. On a fresh checkout with neither available, first run `python -B python/efishient.py serve --source codex --follow-codex` from the repository root in a separate PowerShell window using Python 3.10 or later.

```powershell
cargo run --locked --manifest-path rust/Cargo.toml
```

### Make a portable ZIP

Packaging also requires the complete embedded Python runtime from eFishient Classic. From the repository root, extract the Classic ZIP into `dist/eFishient-Classic-Windows-x64/` so that `runtime/python.exe`, `runtime/pythonw.exe`, and their supporting files are present. To build the Classic package yourself, see the [Classic build guide](references/classic.md#launch-build-and-package-classic).

```powershell
.\rust\package.ps1
```

The script produces `dist/eFishient-Windows-x64.zip` and the unpacked app beside it. Pass `-DistDir` to change the output directory. To verify the ZIP, extract it into a fresh folder and enter its `eFishient-Windows-x64` directory. Wait for the check to finish and confirm it exits with code `0`.

```powershell
$check = Start-Process .\eFishient.exe -ArgumentList '--validate-pack', '.\packs\walklight\pack.json' -Wait -PassThru
$check.ExitCode
```

## Configure Codex approval hooks

From the **permanent Rust installation folder**, preview the user-level changes with the bundled interpreter and hook sender.

```powershell
.\receiver\runtime\python.exe -B -X utf8 .\.agents\skills\efishient-desktop\scripts\codex_hooks.py --scope user --rust-hook .\eFishient-Hook.exe
```

When asked to install the hooks, check the previewed paths, repeat with `--apply`, then rerun the preview to verify. User hooks go in `hooks.json` under `CODEX_HOME` (default `%USERPROFILE%\.codex`). For a moved installation, pass `--legacy-root` with the old folder. For project hooks, run the checkout's helper with `--scope project` and the absolute path to the installed sender. Review the commands in Codex Hooks settings or `/hooks`, then start a new turn.

For the WinForms floating window and its preferences, use the [Classic guide](references/classic.md). For installing, pinning, or diagnosing a Windows 11 status card, use the [lock-screen guide](references/lock-screen.md).
