# Windows 11 锁屏小组件

首次安装或升级使用经典版便携包中的 `lock-widget/`。从经典版解压目录或源码工作目录执行[经典版目录初始化](classic.md#确定经典版目录)，取得 `$appDir` 与 `$scripts`。源码树中首次安装需要先把经典版 ZIP 解压到 `dist/eFishient-Classic-Windows-x64/`。

用户已点「添加小组件」时，直接核对已添加列表和系统卡片内容。从 Rust 便携包根目录可用 `$scripts = Join-Path (Get-Location).Path '.agents/skills/efishient-desktop/scripts'` 定位只读检查助手。Rust 实时版沿用经典版保存的共享开关；退出经典版后，Rust 才会接手向已启用的卡片发布其勾选会话的汇总。

## 首次安装与固定

1. 在当前登录账户下，从完整解压的 eFishient 经典版目录检查安装条件。

   ```powershell
   powershell.exe -NoProfile -ExecutionPolicy RemoteSigned -File (Join-Path $appDir 'lock-widget\Install-LockWidget.ps1') -CheckOnly
   ```

   `Supported` 汇总 Windows 构建、x64 Windows App Runtime 1.8、Windows Web 体验包和安装命令的可用性。为假时，根据 `WindowsBuild`、`AppRuntime18x64`、`WidgetsHost` 定位缺项。主机还需在锁屏设置中提供「添加小组件」入口。
2. 首次安装（`Registered=False`）或从旧名「走走灯」升级时，打开经典版「更多」或托盘菜单中的「锁屏状态卡 → 安装锁屏小组件…」，也可以运行同一安装助手并去掉 `-CheckOnly`。安装助手按版本升级同一包身份，原来固定的卡片可继续使用。安装本地未签名 MSIX 时，由当前账户在 Windows 弹窗确认提权。`DeveloperMode=False` 时，在 Windows 设置中查找「开发人员模式」，根据用户选择启用后重开选择器。[微软对侧载小组件的说明](https://github.com/microsoft/WindowsAppSDK-Samples/tree/main/Samples/Widgets#widgetprovider-app-distribution)
3. 在经典版「选择会话」中勾选想看的 Codex 会话，再到「锁屏状态卡」勾选「发布所选会话数量」。随后若切换到 Rust 实时版，退出经典版并从 Rust 托盘勾选会话。卡片显示汇总计数和角色静帧，任务标题与会话 ID 留在桌面。
4. 点「打开 Windows 锁屏设置…」，进入「个性化 → 锁屏界面 → 小组件 → 添加小组件」。左侧选「eFishient」，核对详情为「eFishient · Codex 状态」，点「添加小组件」。如果自动化工具只能看到设置主窗口，弹层由独立的 ShellHost 接管，让用户完成这两个点击，随即继续读回验证。

## 验证固定位置与卡片内容

- **固定到了哪里**　在 Windows「锁屏界面 → 小组件」的已添加列表中核对「eFishient」。Windows 的查询接口会返回本应用在各小组件宿主中的实例；数量大于零只说明系统已有实例。[WidgetManager.GetWidgetInfos](https://learn.microsoft.com/en-us/windows/windows-app-sdk/api/winrt/microsoft.windows.widgets.providers.widgetmanager.getwidgetinfos?view=windows-app-sdk-1.8)
- **桌面发布了什么**　读取当前账户的状态摘要。启用发布时桌面约每 15 秒写一次心跳，状态变化时也会写入。排查时可以观察一次真实工具执行或等待确认，再查看相应计数。

  ```powershell
  $file = Join-Path $env:LOCALAPPDATA 'StackLamp\lock-widget.json'
  if (Test-Path -LiteralPath $file) {
      $state = Get-Content -LiteralPath $file -Raw -Encoding UTF8 | ConvertFrom-Json
      $state | Select-Object enabled, online, attention, working, waiting, stopped, toolKind,
          @{Name='ageSeconds'; Expression={ [DateTimeOffset]::UtcNow.ToUnixTimeSeconds() - $_.updatedUtc }}
  } else { '尚无发布摘要，请检查桌面端是否运行及是否勾选「发布所选会话数量」。' }
  ```

- **Windows 收到了什么**　用下方只读助手通过系统的 64 位 Windows PowerShell 读取 eFishient 实例。结果是 JSON，`count` 是实例数，`widgets` 中每项包含状态标题 `headline`、模板类型 `template` 和最近提交时间 `lastUpdateUtc`。

  ```powershell
  powershell.exe -NoProfile -ExecutionPolicy RemoteSigned -File (Join-Path $scripts 'check_lock_widget.ps1')
  ```

  | `status` | 下一步 |
  | --- | --- |
  | `not_installed` | 检查当前账户的组件注册。 |
  | `not_pinned` | 系统返回零个实例，回到锁屏设置核对添加操作。 |
  | `pending_content` | 已有实例，等待首次内容提交后再读一次。 |
  | `ready` | 将每张卡片的标题与桌面摘要比对。 |
  | `error` | 查看 `reason` 和 `hresult`，定位脚本启动或系统 API 错误。 |

  在线且摘要新鲜时，卡片标题按「待确认 → 执行中 → 思考中 → 已结束」取第一个计数大于零的状态。例如只有 `waiting=1` 时，预期标题为「思考中」，模板类型为 `AdaptiveCard`。计数全零时是「暂无会话」。已关闭发布、接收器离线和启用后摘要超过 90 秒，分别检查「已关闭」「已离线」「状态未更新」。卡片只在显示内容变化时重新提交，两端的时间戳可以不同。
- **锁屏实际显示了什么**　需要目测时，请用户在方便时按 `Win+L` 查看。给用户反馈时说明已经核实的是已添加列表、系统卡片内容，还是用户亲眼看到的锁屏画面。

## 选择器里没有 eFishient

1. 先确认打开的是锁屏设置里的「添加小组件」。重新运行安装助手的 `-CheckOnly`，按缺项处理。若已开启开发人员模式，先关闭并重新打开选择器。
2. 若运行条件齐全、开发人员模式已开，而选择器仍只列出旧候选项，可在当前账户重新注册已安装的 eFishient 清单。以下命令核对包的名称和发布者，仅刷新该包的注册。这里的 `-DisableDevelopmentMode` 指使用已安装清单的正常注册方式，Windows 的「开发人员模式」由系统设置管理。

   ```powershell
   $pkg = Get-AppxPackage -Name StackLamp.LockWidget | Where-Object {
       $_.Publisher -eq 'CN=StackLamp, OID.2.25.311729368913984317654407730594956997722=1'
   } | Sort-Object Version -Descending | Select-Object -First 1
   if (!$pkg) { throw '当前账户尚未安装 eFishient 锁屏组件。' }
   Add-AppxPackage -Register (Join-Path $pkg.InstallLocation 'AppxManifest.xml') -DisableDevelopmentMode -ErrorAction Stop
   ```

3. 重新打开选择器。若仍是旧列表，关闭选择器，再刷新当前用户、当前登录会话中的微软小组件宿主。下面是本机解决候选列表缓存的操作；它会短暂中断该用户的小组件面板。先按安装包路径定位实际进程，再核对所有者。找不到匹配进程时跳过。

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

4. 重开「添加小组件」，找左侧的「eFishient」（首次出现时可能有「新建」标记），添加后按上节核验。如果整个「添加小组件」入口都缺失，记录 Windows 构建、Web 体验包版本和实际可见的锁屏选项，按宿主可用性排查。
