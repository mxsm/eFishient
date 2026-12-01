# Run by the desktop menu. -CheckOnly prints prerequisites without installing.
[CmdletBinding()]
param(
    [switch]$CheckOnly,
    [switch]$Quiet,
    [string]$ExpectedSha256,
    [string]$RequestingSid
)
$ErrorActionPreference = 'Stop'
$name = 'StackLamp.LockWidget'
$publisher = 'CN=StackLamp, OID.2.25.311729368913984317654407730594956997722=1'
$package = Join-Path $PSScriptRoot 'eFishient.LockWidget.msix'

function Show-Result([string]$message, [bool]$errorIcon) {
    Add-Type -AssemblyName System.Windows.Forms
    $icon = if ($errorIcon) { 'Warning' } else { 'Information' }
    [void][Windows.Forms.MessageBox]::Show($message, 'eFishient 锁屏状态卡', 'OK', $icon)
}

try {
    if (!(Test-Path -LiteralPath $package -PathType Leaf)) { throw '请先完整解压便携包，再打开安装程序。' }
    $hash = (Get-FileHash -LiteralPath $package -Algorithm SHA256).Hash
    $identity = [Security.Principal.WindowsIdentity]::GetCurrent()
    $admin = ([Security.Principal.WindowsPrincipal]$identity).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)
    if ($RequestingSid -and $identity.User.Value -ne $RequestingSid) {
        throw '请使用当前登录用户的管理员身份安装，避免把锁屏组件注册到另一个账户。'
    }
    if ($ExpectedSha256 -and $hash -ne $ExpectedSha256) { throw '安装包在确认期间发生了变化，请重新解压并再试。' }
    $build = [int](Get-ItemProperty 'HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion').CurrentBuildNumber
    $runtime = @(Get-AppxPackage -Name 'Microsoft.WindowsAppRuntime.1.8' | Where-Object Architecture -eq 'X64')
    $widgets = @(Get-AppxPackage -Name 'MicrosoftWindows.Client.WebExperience')
    $installed = @(Get-AppxPackage -Name $name | Where-Object Publisher -eq $publisher)
    $modeKey = 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\AppModelUnlock'
    $policyKey = 'HKLM:\SOFTWARE\Policies\Microsoft\Windows\Appx'
    $devMode = (Get-ItemProperty $modeKey -Name AllowDevelopmentWithoutDevLicense -ErrorAction SilentlyContinue).AllowDevelopmentWithoutDevLicense
    $policyMode = (Get-ItemProperty $policyKey -Name AllowDevelopmentWithoutDevLicense -ErrorAction SilentlyContinue).AllowDevelopmentWithoutDevLicense
    if ($null -ne $policyMode) { $devMode = $policyMode }
    $supported = $build -ge 22621 -and $runtime.Count -gt 0 -and $widgets.Count -gt 0 -and
        (Get-Command Add-AppxPackage).Parameters.ContainsKey('AllowUnsigned')
    if ($CheckOnly) {
        [pscustomobject]@{ Supported = $supported; WindowsBuild = $build; AppRuntime18x64 = $runtime.Count -gt 0
            WidgetsHost = $widgets.Count -gt 0; DeveloperMode = $devMode -eq 1
            Registered = $installed.Count -gt 0; Elevated = $admin; SHA256 = $hash }
        return
    }
    if (!$supported) {
        throw '此组件需要 Windows 11（内部版本 22621 或更新）、Windows Web 体验包与 Windows App Runtime 1.8 x64。请查看便携版使用说明。'
    }
    Add-Type -AssemblyName System.IO.Compression.FileSystem
    $zip = [IO.Compression.ZipFile]::OpenRead($package)
    try {
        $reader = New-Object IO.StreamReader($zip.GetEntry('AppxManifest.xml').Open())
        try { [xml]$manifest = $reader.ReadToEnd() } finally { $reader.Dispose() }
    } finally { $zip.Dispose() }
    $spec = $manifest.Package.Identity
    if ($spec.Name -ne $name -or $spec.Publisher -ne $publisher) { throw '组件标识与 eFishient 安装程序不匹配。' }
    $latest = $installed | Sort-Object Version -Descending | Select-Object -First 1
    if (!$latest -or [version]$latest.Version -lt [version]$spec.Version) {
        if (!$admin) {
            # Windows requires elevation for unsigned MSIX packages with executable content.
            $shell = Join-Path $env:SystemRoot 'System32\WindowsPowerShell\v1.0\powershell.exe'
            $arguments = '-NoProfile -ExecutionPolicy RemoteSigned -File "{0}" -ExpectedSha256 {1} -RequestingSid {2}' -f $PSCommandPath, $hash, $identity.User.Value
            if ($Quiet) { $arguments += ' -Quiet' }
            $child = Start-Process -FilePath $shell -Verb RunAs -ArgumentList $arguments -WindowStyle Hidden -Wait -PassThru
            exit $child.ExitCode
        }
        Add-AppxPackage -Path $package -AllowUnsigned -ErrorAction Stop
        if (!(Get-AppxPackage -Name $name | Where-Object { $_.Publisher -eq $publisher -and [version]$_.Version -ge [version]$spec.Version })) {
            throw 'Windows 尚未确认本账户的小组件注册。'
        }
    }
    if (!$Quiet) {
        $next = '组件已注册。请在 eFishient 的“锁屏状态卡”中启用共享，再打开“Windows 锁屏设置”，在“小组件 → 添加小组件”选择“eFishient · Codex 状态”。'
        if ($devMode -ne 1) {
            $next = '组件已注册。微软要求本地侧载的小组件开启 Windows“开发人员模式”后才能在选择器中测试。这是整机设置，请在 Windows 设置中自行决定是否开启。开启后重新打开锁屏小组件选择器。'
        }
        Show-Result $next $false
    }
} catch {
    if ($CheckOnly) { throw }
    if ($Quiet) { [Console]::Error.WriteLine($_.Exception.Message) }
    else { Show-Result $_.Exception.Message $true }
    exit 2
}
