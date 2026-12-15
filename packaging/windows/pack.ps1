# Packs target/release/paneltrail.exe with everything it needs into
# target/publish/Paneltrail-v<version>-windows-x64.zip.
# Run `cargo build --release` first.
param(
    # A second word for the package, such as Store for the build without reading online.
    [string]$Edition = '',
    [string]$Target = $(if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { 'target' }),
    # Where the ort package keeps ONNX Runtime and DirectML.
    [string]$OrtCache = $(if ($env:ORT_CACHE_DIR) { $env:ORT_CACHE_DIR } else { "$env:LOCALAPPDATA\ort.pyke.io" })
)
$ErrorActionPreference = 'Stop'
Set-Location "$PSScriptRoot\..\.."

$version = [regex]::Match((Get-Content Cargo.toml -Raw), '(?m)^version = "(.+?)"').Groups[1].Value
$name = if ($Edition) { "Paneltrail-$Edition-v$version-windows-x64" } else { "Paneltrail-v$version-windows-x64" }
$out = Join-Path (Get-Location) 'target\publish'
$dir = Join-Path $out $name
if (Test-Path $dir) { throw "$dir exists already, move it away first" }
New-Item -ItemType Directory -Force $dir | Out-Null

Copy-Item "$Target\release\paneltrail.exe", LICENSE, NOTICE, THIRD-PARTY-LICENSES.md $dir
if ($Edition -eq 'Store') {
    # This build holds nothing of reading online, so the note on the code it came from goes.
    $notice = (Get-Content NOTICE -Raw) -replace '(?s)\r?\nThe code in src/online/host.*?src/online/testdata is built with it\.\r?\n', ''
    Set-Content -NoNewline -Path (Join-Path $dir NOTICE) -Value $notice
}
Copy-Item packaging\windows\README.txt, packaging\windows\MICROSOFT-FILES.txt $dir

# The Visual C++ runtime, so that nobody has to install it.
$vswhere = "${env:ProgramFiles(x86)}\Microsoft Visual Studio\Installer\vswhere.exe"
$newest = { param($pattern)
    & $vswhere -all -prerelease -products * -find $pattern |
        Where-Object { $_ -notmatch 'onecore|spectre|debug' } |
        Sort-Object { [version][regex]::Match($_, 'MSVC\\([\d.]+)').Groups[1].Value } |
        Select-Object -Last 1 }
foreach ($file in 'CRT\msvcp140', 'CRT\msvcp140_1', 'CRT\vcruntime140', 'CRT\vcruntime140_1', 'OpenMP\vcomp140') {
    $part, $dll = $file -split '\\'
    $found = & $newest "VC\Redist\MSVC\*\x64\Microsoft.VC*.$part\$dll.dll"
    if (-not $found) { throw "$dll.dll not found in Visual Studio" }
    Copy-Item $found $dir
}

# ONNX Runtime is linked with this DirectML, and Windows 10 has an older one.
$directml = Get-ChildItem $OrtCache -Recurse -Filter DirectML.dll |
    Sort-Object LastWriteTime | Select-Object -Last 1
if (-not $directml) { throw "DirectML.dll not found in $OrtCache" }
$known = [regex]::Match((Get-Content packaging\windows\MICROSOFT-FILES.txt -Raw), 'DirectML\.dll ([\d.]+):').Groups[1].Value
if (-not $directml.VersionInfo.FileVersion.StartsWith("$known+")) {
    throw "DirectML is now $($directml.VersionInfo.FileVersion), check MICROSOFT-FILES.txt"
}
Copy-Item $directml.FullName $dir

Compress-Archive $dir "$dir.zip" -Force
Get-ChildItem $dir | ForEach-Object { '{0,10} {1}' -f $_.Length, $_.Name }
"$dir.zip"
