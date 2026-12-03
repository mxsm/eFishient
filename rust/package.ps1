[CmdletBinding()]
param(
    [string]$DistDir = (Join-Path (Split-Path -Parent $PSScriptRoot) 'dist')
)

$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$name = 'eFishient-Windows-x64'
$DistDir = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($DistDir)
$output = Join-Path $DistDir $name
$assets = Join-Path $root 'assets'
$assetCatalog = Get-Content -LiteralPath (Join-Path $assets 'catalog.json') -Raw -Encoding utf8 | ConvertFrom-Json
$packCatalog = Join-Path $assets $assetCatalog.packCatalog
$packSource = Split-Path -Parent $packCatalog
$target = 'x86_64-pc-windows-msvc'
$manifest = Join-Path $PSScriptRoot 'Cargo.toml'
$runtime = Join-Path $root 'dist/eFishient-Classic-Windows-x64/runtime'
if (!(Test-Path -LiteralPath (Join-Path $runtime 'python.exe') -PathType Leaf)) {
    # Developers upgrading an existing checkout can reuse the previous interpreter.
    $runtime = Join-Path $root 'dist/StackLamp-Windows-x64/runtime'
    if (!(Test-Path -LiteralPath (Join-Path $runtime 'python.exe') -PathType Leaf)) {
        throw 'Extract the classic portable runtime to dist/eFishient-Classic-Windows-x64/runtime before packaging.'
    }
}

& cargo --config (Join-Path $PSScriptRoot 'portable.toml') build --locked --release --target $target --manifest-path $manifest -p efishient
if ($LASTEXITCODE -ne 0) { throw 'Rust release build failed.' }
$metadata = & cargo metadata --no-deps --format-version 1 --manifest-path $manifest
if ($LASTEXITCODE -ne 0) { throw 'Could not identify the Cargo target directory.' }
$targetDir = ($metadata | ConvertFrom-Json).target_directory
$exe = Join-Path $targetDir "$target\release\efishient.exe"
$hookExe = Join-Path $targetDir "$target\release\efishient-hook.exe"
$packOutput = [IO.Directory]::CreateDirectory((Join-Path $output 'packs')).FullName
Copy-Item -LiteralPath $exe -Destination (Join-Path $output 'eFishient.exe')
Copy-Item -LiteralPath $hookExe -Destination (Join-Path $output 'eFishient-Hook.exe')
Copy-Item -LiteralPath (Join-Path $PSScriptRoot 'README.md') -Destination $output
Copy-Item -LiteralPath $packCatalog -Destination (Join-Path $packOutput 'catalog.txt')
foreach ($scenario in 'showcase.json','demo.json','tomahawk.json') {
    Copy-Item -LiteralPath (Join-Path $PSScriptRoot "scenarios\$scenario") -Destination $output
}

$releaseFiles = @('eFishient.exe', 'eFishient-Hook.exe', 'README.md', 'showcase.json', 'demo.json', 'tomahawk.json', 'packs/catalog.txt')
foreach ($manifestName in (Get-Content -LiteralPath (Join-Path $packOutput 'catalog.txt'))) {
    if (-not $manifestName.Trim()) { continue }
    $json = Join-Path $packSource $manifestName
    $manifestData = Get-Content -Raw -Encoding utf8 -LiteralPath $json | ConvertFrom-Json
    $pages = if ($manifestData.schemaVersion -eq 2) { $manifestData.pages.atlas } else { $manifestData.atlas }
    $relativeDir = [IO.Path]::GetDirectoryName($manifestName).Replace('\','/')
    $prefix = if ($relativeDir) { "packs/$relativeDir" } else { 'packs' }
    $dest = [IO.Directory]::CreateDirectory((Join-Path $output $prefix)).FullName
    Copy-Item -LiteralPath $json -Destination $dest
    $releaseFiles += "packs/$manifestName"
    foreach ($atlas in ($pages | Select-Object -Unique)) {
        Copy-Item -LiteralPath (Join-Path (Split-Path -Parent $json) $atlas) -Destination $dest
        $releaseFiles += "$prefix/$atlas"
    }
}

# The Rust Hook posts to the existing receiver. Ship its private interpreter
# for cold starts, live-call observation and the one-time configuration helper.
$pythonSource = Join-Path $root 'python'
$receiver = [IO.Directory]::CreateDirectory((Join-Path $output 'receiver')).FullName
foreach ($relative in 'efishient.py','stacklamp.py','agent_hooks.py','codex_activity.py','codex_deletions.py') {
    Copy-Item -LiteralPath (Join-Path $pythonSource $relative) -Destination $receiver
    $releaseFiles += "receiver/$relative"
}
$runtimeDest = [IO.Directory]::CreateDirectory((Join-Path $receiver 'runtime')).FullName
foreach ($file in (Get-ChildItem -LiteralPath $runtime -File)) {
    Copy-Item -LiteralPath $file.FullName -Destination $runtimeDest
    $releaseFiles += "receiver/runtime/$($file.Name)"
}
# Both portable editions use the same skill manifest and receiver web assets.
$readManifest = @'
import json, sys
from pathlib import Path
sys.path.insert(0, sys.argv[1])
from desktop.package import SKILL, SKILL_FILES, copy_web_files
skill = [(SKILL / name).as_posix() for name in SKILL_FILES]
print(json.dumps(dict(web=copy_web_files(Path(sys.argv[2])), skill=skill)))
'@
$manifestJson = & (Join-Path $runtime 'python.exe') -B -X utf8 -c $readManifest $pythonSource $receiver
if ($LASTEXITCODE -ne 0) { throw 'Could not read the portable file manifest.' }
$files = $manifestJson | ConvertFrom-Json
foreach ($relative in $files.web) {
    $releaseFiles += "receiver/$relative"
}
foreach ($relative in $files.skill) {
    $destination = Join-Path $output $relative
    [void][IO.Directory]::CreateDirectory((Split-Path -Parent $destination))
    Copy-Item -LiteralPath (Join-Path $root $relative) -Destination $destination
    $releaseFiles += $relative
}
# Keep the helper at the location used by earlier Rust releases as well.
$hookAssistant = '.agents/skills/efishient-desktop/scripts/codex_hooks.py'
$assistantDest = Join-Path $receiver $hookAssistant
[void][IO.Directory]::CreateDirectory((Split-Path -Parent $assistantDest))
Copy-Item -LiteralPath (Join-Path $root $hookAssistant) -Destination $assistantDest
$releaseFiles += "receiver/$hookAssistant"

# Archive exactly the release contents. Users may have additional packs in the directory.
Add-Type -AssemblyName System.IO.Compression
Add-Type -AssemblyName System.IO.Compression.FileSystem
$archive = Join-Path $DistDir "$name.zip"
$scratch = "$archive.$([Guid]::NewGuid().ToString('N')).tmp"
try {
    $zip = [IO.Compression.ZipFile]::Open($scratch, [IO.Compression.ZipArchiveMode]::Create)
    try {
        foreach ($file in $releaseFiles) {
            [void][IO.Compression.ZipFileExtensions]::CreateEntryFromFile(
                $zip, (Join-Path $output $file), "$name/$file", [IO.Compression.CompressionLevel]::Optimal)
        }
    } finally { $zip.Dispose() }
    if ([IO.File]::Exists($archive)) { [IO.File]::Replace($scratch, $archive, [System.Management.Automation.Language.NullString]::Value) }
    else { [IO.File]::Move($scratch, $archive) }
} finally { if ([IO.File]::Exists($scratch)) { [IO.File]::Delete($scratch) } }
Write-Output $output
Write-Output $archive
