# Builds smooth-worker.exe from RIFE's source (MIT). Only needed after changing worker.cpp: build.ps1 uses a ready-made one otherwise.
# Needs: git, the Visual Studio C++ build tools with CMake, and the Vulkan SDK.
param([string]$Out = "$PSScriptRoot\..\target\smooth-worker")
$ErrorActionPreference = 'Stop'
$commit = 'a7532fc3f9f8f008cd6eecd6f2ffe2a9698e0cf7'
New-Item -ItemType Directory -Force $Out | Out-Null
$Out = (Resolve-Path $Out).Path
$src = "$Out\rife"
if (-not (Test-Path "$src\src\ncnn\CMakeLists.txt")) {
    git init -q $src
    git -C $src fetch -q --depth 1 https://github.com/nihui/rife-ncnn-vulkan.git $commit
    git -C $src checkout -q FETCH_HEAD
    git -C $src submodule update -q --init --recursive --depth 1
    if ($LASTEXITCODE) { throw 'The source could not be downloaded.' }
}
Copy-Item "$PSScriptRoot\worker.cpp" "$src\src\worker.cpp" -Force
$lists = Get-Content "$src\src\CMakeLists.txt" -Raw
[IO.File]::WriteAllText("$src\src\CMakeLists.txt", $lists.Replace("    main.cpp`n", "    worker.cpp`n").Replace("    main.cpp`r`n", "    worker.cpp`r`n"))
$vs = & "${env:ProgramFiles(x86)}\Microsoft Visual Studio\Installer\vswhere.exe" -latest -products * -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 Microsoft.VisualStudio.Component.VC.CMake.Project -property installationPath
if (-not $vs) { throw 'The Visual Studio C++ build tools with CMake were not found.' }
$cmake = "$vs\Common7\IDE\CommonExtensions\Microsoft\CMake"
$steps = "call `"$vs\VC\Auxiliary\Build\vcvars64.bat`" >nul && `"$cmake\CMake\bin\cmake.exe`" -S `"$src\src`" -B `"$Out\b`" -G Ninja -DCMAKE_MAKE_PROGRAM=`"$cmake\Ninja\ninja.exe`" -DCMAKE_BUILD_TYPE=Release -DCMAKE_POLICY_VERSION_MINIMUM=3.5 -DCMAKE_DISABLE_FIND_PACKAGE_OpenMP=ON -DNCNN_OPENMP=OFF -Wno-dev && `"$cmake\Ninja\ninja.exe`" -C `"$Out\b`" rife-ncnn-vulkan"
[IO.File]::WriteAllText("$Out\build.cmd", "@$steps")
cmd /c "$Out\build.cmd"
if ($LASTEXITCODE) { throw 'The build failed.' }
Copy-Item "$Out\b\rife-ncnn-vulkan.exe" "$Out\smooth-worker.exe" -Force
Write-Host "Built $Out\smooth-worker.exe"
