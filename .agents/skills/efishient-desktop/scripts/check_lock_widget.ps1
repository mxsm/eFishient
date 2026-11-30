#requires -Version 5.1
# Read only the cards Windows has stored for the current user's eFishient lock widget package.
[CmdletBinding()]
param()

$ErrorActionPreference = 'Stop'
$family = 'StackLamp.LockWidget_hqsx432kh4vv0'
$server = $null
$reader = $null
$exitCode = 0
$phase = 'package_lookup'

try {
    $package = Get-AppxPackage -Name StackLamp.LockWidget |
        Where-Object PackageFamilyName -eq $family | Select-Object -First 1
    if (!$package) {
        [ordered]@{ status = 'not_installed'; count = 0; widgets = @() } | ConvertTo-Json -Compress
        return
    }

    $phase = 'create_pipe'
    $name = 'eFishient-card-' + [guid]::NewGuid().ToString('N')
    $acl = [IO.Pipes.PipeSecurity]::new()
    $user = [Security.Principal.WindowsIdentity]::GetCurrent().User
    $network = [Security.Principal.SecurityIdentifier]::new('S-1-5-2')
    $acl.SetOwner($user)
    $acl.SetAccessRuleProtection($true, $false)
    $acl.AddAccessRule([IO.Pipes.PipeAccessRule]::new($network, 'FullControl', 'Deny'))
    $acl.AddAccessRule([IO.Pipes.PipeAccessRule]::new($user, 'FullControl', 'Allow'))
    if ($PSVersionTable.PSEdition -eq 'Core') {
        $server = [IO.Pipes.NamedPipeServerStreamAcl]::Create(
            $name, 'In', 1, 'Byte', 'Asynchronous', 4096, 4096, $acl, 'None', 0)
    } else {
        $server = [IO.Pipes.NamedPipeServerStream]::new(
            $name, 'In', 1, 'Byte', 'Asynchronous', 4096, 4096, $acl)
    }

    # Windows PowerShell 5.1 resolves the public widget WinRT projection inside
    # the installed package graph, including when the caller runs PowerShell 7.
    $child = @'
$ErrorActionPreference = 'Stop'
$pipe = [IO.Pipes.NamedPipeClientStream]::new('.', '__PIPE__', 'Out')
$writer = $null
try {
    $pipe.Connect(4000)
    $writer = [IO.StreamWriter]::new($pipe, [Text.UTF8Encoding]::new($false))
    try {
        $manager = [Microsoft.Windows.Widgets.Providers.WidgetManager,Microsoft.Windows.Widgets,ContentType=WindowsRuntime]
        $cards = @(foreach ($info in $manager::GetDefault().GetWidgetInfos()) {
            if ($info.WidgetContext.DefinitionId -ne 'StackLampStatus') { continue }
            $headline = $null
            $template = $null
            if ($info.Data) { $headline = ($info.Data | ConvertFrom-Json).headline }
            if ($info.Template) { $template = ($info.Template | ConvertFrom-Json).type }
            $time = ([datetimeoffset]$info.LastUpdateTime).ToUniversalTime()
            [ordered]@{
                headline = $headline
                template = $template
                lastUpdateUtc = if ($time.Year -gt 1601) { $time.UtcDateTime.ToString('o') } else { $null }
            }
        })
        $status = 'ready'
        if ($cards.Count -eq 0) { $status = 'not_pinned' }
        elseif (@($cards | Where-Object { !$_.headline -or $_.template -ne 'AdaptiveCard' }).Count) {
            $status = 'pending_content'
        }
        $reply = [ordered]@{ status = $status; count = $cards.Count; widgets = $cards }
    } catch {
        $reply = [ordered]@{ status = 'error'; reason = 'widget_api'; hresult = ('0x{0:X8}' -f $_.Exception.GetBaseException().HResult) }
    }
    $writer.WriteLine(($reply | ConvertTo-Json -Depth 4 -Compress))
} finally {
    if ($null -ne $writer) { $writer.Dispose() }
    $pipe.Dispose()
}
'@
    $encoded = [Convert]::ToBase64String([Text.Encoding]::Unicode.GetBytes($child.Replace('__PIPE__', $name)))
    $osFolder = if ([Environment]::Is64BitProcess) { 'System32' } else { 'Sysnative' }
    $shell = Join-Path $env:WINDIR "$osFolder\WindowsPowerShell\v1.0\powershell.exe"
    $clock = [Diagnostics.Stopwatch]::StartNew()
    $connected = $server.WaitForConnectionAsync()
    $phase = 'launch'
    $null = Invoke-CommandInDesktopPackage -PackageFamilyName $family -AppId Widget -Command $shell -Args (
        "-NoLogo -NoProfile -NonInteractive -WindowStyle Hidden -EncodedCommand $encoded")
    $phase = 'timeout'
    if (!$connected.Wait([Math]::Max(0, 12000 - [int]$clock.ElapsedMilliseconds))) {
        throw [TimeoutException]::new()
    }
    $reader = [IO.StreamReader]::new($server, [Text.Encoding]::UTF8)
    $read = $reader.ReadToEndAsync()
    if (!$read.Wait([Math]::Max(0, 12000 - [int]$clock.ElapsedMilliseconds))) {
        throw [TimeoutException]::new()
    }
    $phase = 'invalid_reply'
    $reply = ConvertFrom-Json -InputObject $read.Result -ErrorAction Stop
    if ($reply.status -notin @('ready', 'not_pinned', 'pending_content', 'error')) { throw 'Invalid widget status.' }
    if ($reply.status -eq 'error') { $exitCode = 1 }
    # Keep the UTC value emitted by Windows PowerShell. Re-serializing a parsed
    # ISO timestamp in PowerShell 7 may convert it to the caller's local zone.
    $read.Result.TrimEnd()
} catch {
    [ordered]@{ status = 'error'; reason = $phase; hresult = ('0x{0:X8}' -f $_.Exception.GetBaseException().HResult) } |
        ConvertTo-Json -Compress
    $exitCode = 1
} finally {
    if ($null -ne $reader) { $reader.Dispose() }
    if ($null -ne $server) { $server.Dispose() }
}
exit $exitCode
