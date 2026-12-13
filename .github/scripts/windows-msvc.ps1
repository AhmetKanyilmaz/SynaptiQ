[CmdletBinding()]
param([switch]$Preflight)

# Run in the same pwsh process as Cargo or Tauri. Each Actions step starts
# a new shell, so reconstruct the developer environment from the pinned VS.
$ErrorActionPreference = 'Stop'
$vs = $env:RUST_RAG_VS2022
if ($Preflight) {
    $vswhere = Join-Path ${env:ProgramFiles(x86)} 'Microsoft Visual Studio/Installer/vswhere.exe'
    $vs = & $vswhere -products '*' -latest -version '[17.14,18.0)' -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath
    if ($LASTEXITCODE -or !$vs) { throw 'Visual Studio 2022 17.14 with x64 MSVC is required.' }
}
if (!$vs) { throw 'Windows toolchain preflight did not run.' }
Import-Module "$vs/Common7/Tools/Microsoft.VisualStudio.DevShell.dll"
Enter-VsDevShell -VsInstallPath $vs -SkipAutomaticLocation -DevCmdArguments '-arch=x64 -host_arch=x64 -vcvars_ver=14.44'
if ($env:VCToolsVersion -notmatch '^14\.44\.' -or $env:VSCMD_ARG_TGT_ARCH -ne 'x64') {
    throw 'Expected MSVC 14.44 for x64.'
}
$env:CMAKE_GENERATOR = 'Visual Studio 17 2022'
$env:CMAKE_GENERATOR_INSTANCE = $vs.Replace('\','/')
if ($Preflight) {
    rustfmt --version
    if ($LASTEXITCODE) { throw 'Missing rustfmt.' }
    cmake --version
    if ($LASTEXITCODE) { throw 'Missing CMake.' }
    $clang = Join-Path $env:ProgramFiles 'LLVM/bin'
    if (!(Test-Path "$clang/libclang.dll")) { $clang = Join-Path $vs 'VC/Tools/Llvm/x64/bin' }
    if (!(Test-Path "$clang/libclang.dll")) { throw 'Missing libclang for bindgen.' }

    $probe = Join-Path $env:RUNNER_TEMP "rr-msvc-$([guid]::NewGuid())"
    New-Item -ItemType Directory -Path $probe | Out-Null
    @'
cmake_minimum_required(VERSION 3.18)
project(probe LANGUAGES C CXX)
if(NOT MSVC OR NOT MSVC_VERSION EQUAL 1944 OR NOT CMAKE_SIZEOF_VOID_P EQUAL 8)
    message(FATAL_ERROR "Expected x64 MSVC 19.44")
endif()
add_executable(probe main.cpp)
'@ | Set-Content "$probe/CMakeLists.txt"
    'int main() { return 0; }' | Set-Content "$probe/main.cpp"
    cmake -S $probe -B "$probe/build" -G $env:CMAKE_GENERATOR -A x64 "-DCMAKE_GENERATOR_INSTANCE=$env:CMAKE_GENERATOR_INSTANCE"
    if ($LASTEXITCODE) { throw 'Failed to configure the VS 2022 generator.' }
    cmake --build "$probe/build" --config Release
    if ($LASTEXITCODE) { throw 'Failed to build the x64 MSVC probe.' }
    "RUST_RAG_VS2022=$vs" >> $env:GITHUB_ENV
    "RUST_RAG_MSVC=$($env:VCToolsVersion)" >> $env:GITHUB_ENV
    "CMAKE_GENERATOR=$env:CMAKE_GENERATOR" >> $env:GITHUB_ENV
    "LIBCLANG_PATH=$clang" >> $env:GITHUB_ENV
}
