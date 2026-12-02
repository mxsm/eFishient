# Windows 11 lock screen widget

For a first installation or an upgrade, use the `lock-widget/` folder in the eFishient Classic portable package. Set `$appDir` and `$scripts` using the [Classic path setup](classic.md#resolve-the-classic-paths). When working from a source checkout, first extract the Classic ZIP to `dist/eFishient-Classic-Windows-x64/`.

If the user has already selected **Add widget**, go straight to [verification](#verify-the-pin-and-card-content). To locate the read-only helper from the root of a Rust portable installation, run `$scripts = Join-Path (Get-Location).Path '.agents/skills/efishient-desktop/scripts'`. Rust live mode reads the publishing setting saved by Classic. Once Classic exits, Rust publishes counts for the sessions selected in its own tray menu.

## Install and pin the widget

1. From the extracted Classic package, check the prerequisites for the signed-in Windows account.

   ```powershell
   powershell.exe -NoProfile -ExecutionPolicy RemoteSigned -File (Join-Path $appDir 'lock-widget\Install-LockWidget.ps1') -CheckOnly
   ```

   `Supported` checks for Windows build 22621 or later, Windows App Runtime 1.8 (x64), the Windows Web Experience Pack, and support for `Add-AppxPackage -AllowUnsigned`. If the check fails, inspect `WindowsBuild`, `AppRuntime18x64`, and `WidgetsHost`. Also check that **Add widget** is available in the Windows lock screen settings.

2. If `Registered` is false or you are upgrading from the earlier **走走灯** widget, open **更多** (More) or the Classic tray menu and select **锁屏状态卡 → 安装锁屏小组件…** (Lock screen status card → Install lock screen widget). You can also run the installer command above without `-CheckOnly`. The installer upgrades the existing package identity so pinned cards remain available. When Windows prompts for elevation to install the unsigned MSIX, confirm with the signed-in account. If `DeveloperMode` is false, search Windows Settings for **Developer Mode**. If the user chooses to enable it, reopen the widget picker. [Microsoft’s widget sideloading guidance](https://github.com/microsoft/WindowsAppSDK-Samples/tree/main/Samples/Widgets#widgetprovider-app-distribution)

3. In Classic, open **选择会话** (Select sessions) and select the Codex sessions to count. Under **锁屏状态卡**, enable **发布所选会话数量** (Publish selected session counts). To switch to Rust live mode, exit Classic and select the sessions in the Rust tray menu. The lock screen card shows counts and a still image of the character. Session titles and IDs stay on the desktop.

4. Select **打开 Windows 锁屏设置…** (Open Windows lock screen settings). In Windows, go to **Settings → Personalization → Lock screen → Widgets → Add widget**. Select **eFishient** on the left, verify that the widget is named **eFishient · Codex 状态**, then select **Add widget**. If automation can see only the Settings window because ShellHost owns the picker, ask the user to select the widget and add it. Then verify the result. [Microsoft’s lock screen settings guide](https://support.microsoft.com/en-us/windows/experience/personalization/customize-the-lock-screen-in-windows)

## Verify the pin and card content

**Lock screen placement.** Look for **eFishient** in the widget list under **Settings → Personalization → Lock screen → Widgets**. The Windows API reports instances across all widget hosts. A positive count confirms that an instance exists. The Settings list identifies its lock screen placement. [WidgetManager.GetWidgetInfos](https://learn.microsoft.com/en-us/windows/windows-app-sdk/api/winrt/microsoft.windows.widgets.providers.widgetmanager.getwidgetinfos?view=windows-app-sdk-1.8)

**Published counts.** Read the summary for the current Windows account. While publishing is enabled, the desktop app writes it when the reported state changes and sends a heartbeat about every 15 seconds. To check a specific count, observe a running tool or an approval request and read the summary again.

```powershell
$file = Join-Path $env:LOCALAPPDATA 'StackLamp\lock-widget.json'
if (Test-Path -LiteralPath $file) {
    $state = Get-Content -LiteralPath $file -Raw -Encoding UTF8 | ConvertFrom-Json
    $state | Select-Object enabled, online, attention, working, waiting, stopped, toolKind,
        @{Name='ageSeconds'; Expression={ [DateTimeOffset]::UtcNow.ToUnixTimeSeconds() - $_.updatedUtc }}
} else { 'No summary yet. Check that the desktop app is running and publishing is enabled.' }
```

**Card content reported by Windows.** Run the read-only helper. It queries the installed eFishient widget through 64-bit Windows PowerShell and returns JSON. `count` is the number of instances. Each entry in `widgets` reports its `headline`, `template` type and `lastUpdateUtc`.

```powershell
powershell.exe -NoProfile -ExecutionPolicy RemoteSigned -File (Join-Path $scripts 'check_lock_widget.ps1')
```

| `status` | What to check |
| --- | --- |
| `not_installed` | Check the widget package registration for the current account. |
| `not_pinned` | Windows returned zero instances. Open lock screen settings and check the widget list. |
| `pending_content` | At least one instance still needs a headline or an `AdaptiveCard` template. Wait for a content update and check again. |
| `ready` | Compare each headline with the desktop summary. |
| `error` | Inspect `reason` and `hresult` to identify the failed helper step or Windows API call. |

When the receiver is online and the summary is fresh, the first nonzero count in this order sets the headline.

| Count | Headline shown on the card |
| --- | --- |
| `attention` | 待确认 (Awaiting confirmation) |
| `working` | 执行中 (Working) |
| `waiting` | 思考中 (Thinking) |
| `stopped` | 已结束 (Finished) |

For example, with only `waiting=1`, expect `headline` to be **思考中** and `template` to be `AdaptiveCard`. When all counts are zero, the headline is **暂无会话** (No sessions). Disabled publishing shows **已关闭** (Turned off). With publishing enabled, a summary older than 90 seconds shows **状态未更新** (Status out of date). A fresh summary with an offline receiver shows **已离线** (Offline). The provider submits a card when its displayed content changes, so `lastUpdateUtc` can differ from the summary heartbeat.

**On-screen appearance.** When visual confirmation is needed, ask the user to press **Win+L** at a convenient time and check the lock screen. When reporting the result, identify whether you verified the list in Settings, read the card content from Windows, or received visual confirmation from the user.

## If eFishient is missing from the picker

1. Open **Add widget** from the lock screen settings. Run the installer with `-CheckOnly` and address any missing prerequisites. If Developer Mode is already enabled, close and reopen the picker.

2. If the prerequisites pass and Developer Mode is enabled but the picker still shows an old list, re-register the installed eFishient manifest for the current account. The command matches the package name and publisher before refreshing its registration. Here `-DisableDevelopmentMode` selects normal registration of an installed manifest. Windows Settings controls the system-wide Developer Mode setting.

   ```powershell
   $pkg = Get-AppxPackage -Name StackLamp.LockWidget | Where-Object {
       $_.Publisher -eq 'CN=StackLamp, OID.2.25.311729368913984317654407730594956997722=1'
   } | Sort-Object Version -Descending | Select-Object -First 1
   if (!$pkg) { throw 'The eFishient lock screen widget is not installed for this account.' }
   Add-AppxPackage -Register (Join-Path $pkg.InstallLocation 'AppxManifest.xml') -DisableDevelopmentMode -ErrorAction Stop
   ```

3. Reopen the picker. If the list is still stale, close it and refresh the Microsoft widget host processes for the signed-in user and session. This briefly interrupts that user’s Widgets board. The commands check each executable against its installed package path and verify process ownership. They skip unmatched processes.

   ```powershell
   $hostsByPackage = [ordered]@{
       'MicrosoftWindows.Client.WebExperience' = 'WidgetBoard.exe'
       'Microsoft.WidgetsPlatformRuntime' = 'WidgetService\WidgetService.exe'
   }
   $session = (Get-Process -Id $PID).SessionId
   $sid = [Security.Principal.WindowsIdentity]::GetCurrent().User.Value
   foreach ($name in $hostsByPackage.Keys) {
       $hostPkg = Get-AppxPackage -Name $name | Select-Object -First 1
       if (!$hostPkg) { continue }
       $exe = Join-Path $hostPkg.InstallLocation $hostsByPackage[$name]
       $processName = [IO.Path]::GetFileNameWithoutExtension($exe)
       $matches = Get-Process -Name $processName -ErrorAction SilentlyContinue |
           Where-Object { $_.SessionId -eq $session -and $_.Path -eq $exe }
       foreach ($match in $matches) {
           $proc = Get-CimInstance Win32_Process -Filter "ProcessId=$($match.Id)"
           if (!$proc) { continue }
           $owner = Invoke-CimMethod -InputObject $proc -MethodName GetOwnerSid
           if ($owner.ReturnValue -eq 0 -and $owner.Sid -eq $sid) {
               Stop-Process -InputObject $match -ErrorAction Stop
           }
       }
   }
   Start-Process 'ms-settings:lockscreen'
   ```

4. Open **Add widget** again, look for **eFishient** on the left (it may have a **New** badge), add it and [verify the pin and card content](#verify-the-pin-and-card-content). If **Add widget** itself is missing, record the Windows build, the Windows Web Experience Pack version and the options visible under **Lock screen** to diagnose widget host availability.
