# Builds the app and gathers everything it needs into the "app" folder.
# Needs: Rust (MSVC), Visual Studio C++ build tools, and OBS Studio 33 installed (its engine files are copied, not changed).
param([string]$Obs = "$env:ProgramFiles\obs-studio")
$ErrorActionPreference = 'Stop'
Set-Location $PSScriptRoot
if (-not (Test-Path "$Obs\bin\64bit\obs.dll")) { throw "OBS Studio was not found in $Obs. Pass its folder with -Obs." }
# Keeps this PC's folder names out of the program.
$env:CARGO_ENCODED_RUSTFLAGS = "--remap-path-prefix=$env:USERPROFILE=home$([char]0x1f)--remap-path-prefix=$PSScriptRoot=src"
cargo build --release
if ($LASTEXITCODE) { throw 'The build failed.' }
New-Item -ItemType Directory -Force app\core, app\data, app\licenses | Out-Null
Copy-Item target\release\ratchet-recording-software.exe 'app\Ratchet Recording Software.exe' -Force
Get-ChildItem "$Obs\bin\64bit" -File | Where-Object { $_.Extension -in '.dll', '.exe' -and $_.Name -notmatch '^(Qt|obs64|obs-frontend|obs-scripting|lua|python)' } | Copy-Item -Destination app -Force
foreach ($m in 'win-capture', 'win-wasapi', 'win-dshow', 'obs-ffmpeg', 'obs-nvenc', 'obs-qsv11', 'obs-x264', 'obs-outputs', 'rtmp-services', 'obs-filters', 'image-source', 'obs-text') {
    New-Item -ItemType Directory -Force "app\core\$m" | Out-Null
    Copy-Item "$Obs\core\$m\$m.dll" "app\core\$m" -Force
    if (Test-Path "$Obs\core\$m\data") {
        Copy-Item "$Obs\core\$m\data" "app\core\$m" -Recurse -Force
        Get-ChildItem "app\core\$m\data" -Recurse -Filter *.pdb | Remove-Item
        if (Test-Path "app\core\$m\data\locale") { Get-ChildItem "app\core\$m\data\locale" -File | Where-Object Name -ne 'en-US.ini' | Remove-Item }
    }
}
Copy-Item "$Obs\data\libobs" app\data -Recurse -Force
# Microsoft's C++ runtime, so other PCs need nothing installed.
$crt = Get-ChildItem "$env:ProgramFiles\Microsoft Visual Studio", "${env:ProgramFiles(x86)}\Microsoft Visual Studio" -Directory -Recurse -Filter 'Microsoft.VC14*.CRT' -ErrorAction SilentlyContinue | Where-Object { $_.FullName -like '*\Redist\MSVC\*\x64\*' -and $_.FullName -notmatch 'onecore|debug' } | Sort-Object { [version]($_.FullName -replace '.*\\MSVC\\([\d.]+)\\.*', '$1') } | Select-Object -Last 1
if ($crt) { Copy-Item "$($crt.FullName)\*.dll" app -Force } else { Write-Warning 'The C++ runtime files were not found. Other PCs will need the Visual C++ Redistributable.' }
Copy-Item LICENSE, THIRD_PARTY.md, assets\OFL-*.txt app\licenses -Force
Copy-Item 'Read me first.txt' app -Force
Write-Host 'Done. Start "app\Ratchet Recording Software.exe".'
