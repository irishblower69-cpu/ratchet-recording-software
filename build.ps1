# Builds the app and gathers everything it needs into the "app" folder.
# Needs: Rust (MSVC) and the Visual Studio C++ build tools. Works from any folder on any PC.
# The engine files come from OBS Studio 33.0.3 if it is installed, otherwise from this project's own release on GitHub.
# -Obs FOLDER uses another OBS folder. -Download always takes them from the release.
param([string]$Obs, [switch]$Download)
$ErrorActionPreference = 'Stop'
Set-Location $PSScriptRoot
if (-not $Obs -and -not $Download) {
    $Obs = @("$env:ProgramFiles\obs-studio") + @(Get-ItemProperty 'HKLM:\SOFTWARE\OBS Studio' -ErrorAction SilentlyContinue | ForEach-Object { $_.'(default)' }) |
        Where-Object { $_ -and (Test-Path "$_\bin\64bit\obs.dll") -and (Test-Path "$_\core\win-capture") -and (Get-Item "$_\bin\64bit\obs.dll").VersionInfo.ProductVersion -like '33.0.3*' } | Select-Object -First 1
}
if ($Obs -and -not (Test-Path "$Obs\bin\64bit\obs.dll")) { throw "There is no OBS Studio in $Obs." }
# Keeps this PC's folder names out of the program.
$env:CARGO_ENCODED_RUSTFLAGS = "--remap-path-prefix=$env:USERPROFILE=home$([char]0x1f)--remap-path-prefix=$PSScriptRoot=src"
cargo build --release
if ($LASTEXITCODE) { throw 'The build failed.' }
New-Item -ItemType Directory -Force app\core, app\data, app\licenses | Out-Null
Copy-Item target\release\ratchet-recording-software.exe 'app\Ratchet Recording Software.exe' -Force
if ($Obs) {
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
} else {
    $zip = 'Ratchet-Recording-Software-1.0.0-win64.zip'
    $sha = '6214684A4104D4B7F23DD4A4B94C8F9966C243073AD74934457EB268439EF808'
    New-Item -ItemType Directory -Force target | Out-Null
    if (-not (Test-Path "target\$zip")) {
        [Net.ServicePointManager]::SecurityProtocol = 'Tls12'
        $ProgressPreference = 'SilentlyContinue'
        Invoke-WebRequest "https://github.com/irishblower69-cpu/ratchet-recording-software/releases/download/v1.0.0/$zip" -OutFile "target\$zip" -UseBasicParsing
    }
    if ((Get-FileHash "target\$zip" -Algorithm SHA256).Hash -ne $sha) { Remove-Item "target\$zip"; throw 'The engine download was damaged. Run this again.' }
    Expand-Archive "target\$zip" target\engine -Force
    Get-ChildItem 'target\engine\Ratchet Recording Software' | Where-Object { $_.Name -notin 'Ratchet Recording Software.exe', 'licenses', 'Read me first.txt' } | Copy-Item -Destination app -Recurse -Force
}
# The tools behind Smooth video: FFmpeg, RIFE and the frame worker (smooth\build-worker.ps1 makes that one from source).
$zip = 'smooth-tools-1.zip'
$sha = '09A889FDB9EAB9692CDF84ECBCA854B210565939A6C6E2BC5D4C50B239D4D414'
New-Item -ItemType Directory -Force target | Out-Null
if (-not (Test-Path "target\$zip")) {
    [Net.ServicePointManager]::SecurityProtocol = 'Tls12'
    $ProgressPreference = 'SilentlyContinue'
    Invoke-WebRequest "https://github.com/irishblower69-cpu/ratchet-recording-software/releases/download/v1.1.0/$zip" -OutFile "target\$zip" -UseBasicParsing
}
if ((Get-FileHash "target\$zip" -Algorithm SHA256).Hash -ne $sha) { Remove-Item "target\$zip"; throw 'The Smooth video download was damaged. Run this again.' }
Expand-Archive "target\$zip" app -Force
# Microsoft's C++ runtime, so other PCs need nothing installed.
$crt = Get-ChildItem "$env:ProgramFiles\Microsoft Visual Studio", "${env:ProgramFiles(x86)}\Microsoft Visual Studio" -Directory -Recurse -Filter 'Microsoft.VC14*.CRT' -ErrorAction SilentlyContinue | Where-Object { $_.FullName -like '*\Redist\MSVC\*\x64\*' -and $_.FullName -notmatch 'onecore|debug' } | Sort-Object { [version]($_.FullName -replace '.*\\MSVC\\([\d.]+)\\.*', '$1') } | Select-Object -Last 1
if ($crt) { Copy-Item "$($crt.FullName)\*.dll" app -Force } elseif (-not (Test-Path app\vcruntime140.dll)) { Write-Warning 'The C++ runtime files were not found. Other PCs will need the Visual C++ Redistributable.' }
Copy-Item LICENSE, THIRD_PARTY.md, assets\OFL-*.txt app\licenses -Force
Copy-Item 'Read me first.txt' app -Force
Write-Host 'Done. Start "app\Ratchet Recording Software.exe".'
