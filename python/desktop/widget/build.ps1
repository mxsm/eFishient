param([Parameter(Mandatory)][string]$Output)
$ErrorActionPreference = 'Stop'
$sdkRoot = (Get-ItemProperty 'HKLM:\SOFTWARE\Microsoft\Windows Kits\Installed Roots').KitsRoot10
$sdk = Get-ChildItem (Join-Path $sdkRoot 'Include') -Directory | Where-Object {
    Test-Path (Join-Path $sdkRoot ("bin\{0}\x64\cppwinrt.exe" -f $_.Name))
} | Sort-Object { [version]$_.Name } -Descending | Select-Object -First 1
$vswhere = Join-Path ${env:ProgramFiles(x86)} 'Microsoft Visual Studio\Installer\vswhere.exe'
$vc = & $vswhere -latest -products '*' -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath
if (!$vc -or !$sdk) { throw 'Install Visual Studio C++ x64 tools and a Windows SDK with C++/WinRT.' }
$vcVersion = (Get-Content (Join-Path $vc 'VC\Auxiliary\Build\Microsoft.VCToolsVersion.default.txt') -Raw).Trim()
$toolsDir = Join-Path $vc "VC\Tools\MSVC\$vcVersion"
$sdkVer = $sdk.Name
$sdkBin = Join-Path $sdkRoot "bin\$sdkVer\x64"
$framework = Get-AppxPackage -Name Microsoft.WindowsAppRuntime.1.8 | Where-Object Architecture -eq X64 |
    Sort-Object Version -Descending | Select-Object -First 1
if (!$framework) { throw 'The x64 Microsoft.WindowsAppRuntime.1.8 framework is required to build the widget.' }
$outputPath = [IO.Path]::GetFullPath($Output)
$assetRoot = (Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '..\..\..\assets')).Path
$catalog = Get-Content -LiteralPath (Join-Path $assetRoot 'catalog.json') -Raw -Encoding UTF8 | ConvertFrom-Json
$widgetArt = Join-Path $assetRoot $catalog.widget
$scratch = [IO.Directory]::CreateDirectory((Join-Path ([IO.Path]::GetTempPath()) ('efishient-widget-' + [guid]::NewGuid().ToString('N')))).FullName
$compilerDir = Join-Path $toolsDir 'bin\Hostx64\x64'
$includeRoot = Join-Path $sdkRoot "Include\$sdkVer"
$libraryRoot = Join-Path $sdkRoot "Lib\$sdkVer"
$oldPath = $env:Path
$oldInclude = $env:INCLUDE
$oldLib = $env:LIB
try {
    $env:Path = "$compilerDir;$sdkBin;$env:Path"
    $env:INCLUDE = (@((Join-Path $toolsDir 'include')) + @('ucrt','shared','um','winrt','cppwinrt' | ForEach-Object { Join-Path $includeRoot $_ })) -join ';'
    $env:LIB = (@((Join-Path $toolsDir 'lib\x64'),(Join-Path $libraryRoot 'um\x64'),(Join-Path $libraryRoot 'ucrt\x64'))) -join ';'
    & (Join-Path $sdkBin 'cppwinrt.exe') -input (Join-Path $framework.InstallLocation 'Microsoft.Windows.Widgets.winmd') -reference (Join-Path $sdkRoot "UnionMetadata\$sdkVer\Windows.winmd") -include Microsoft.Windows.Widgets.Providers -output $scratch
    if ($LASTEXITCODE) { throw 'C++/WinRT projection generation failed.' }
    $intermediate = Join-Path $scratch 'eFishientWidget.exe'
    & (Join-Path $compilerDir 'cl.exe') /nologo /std:c++17 /EHsc /utf-8 /permissive- /O2 /MT /DUNICODE /D_UNICODE /DNOMINMAX "/I$scratch" "/Fo$scratch\widget.obj" "/Fe$intermediate" (Join-Path $PSScriptRoot 'provider.cpp') /link /SUBSYSTEM:WINDOWS windowsapp.lib ole32.lib shell32.lib crypt32.lib /INCREMENTAL:NO
    if ($LASTEXITCODE) { throw 'Widget provider compilation failed.' }
    $outputDir = [IO.Path]::GetDirectoryName($outputPath)
    $images = [IO.Directory]::CreateDirectory((Join-Path $outputDir 'Assets')).FullName
    foreach ($file in (Get-ChildItem -LiteralPath $widgetArt -File -Filter '*.png' -ErrorAction Stop)) {
        Copy-Item -LiteralPath $file.FullName -Destination $images -ErrorAction Stop
    }
    [IO.File]::Copy($intermediate, $outputPath, $true)
    Write-Output $outputPath
} finally {
    $env:Path = $oldPath
    $env:INCLUDE = $oldInclude
    $env:LIB = $oldLib
    $safeTemp = [IO.Path]::GetFullPath([IO.Path]::GetTempPath()).TrimEnd('\')
    if ([IO.Path]::GetDirectoryName($scratch) -ieq $safeTemp -and [IO.Path]::GetFileName($scratch) -match '^efishient-widget-[0-9a-f]{32}$') {
        Remove-Item -LiteralPath $scratch -Recurse -Force
    }
}
