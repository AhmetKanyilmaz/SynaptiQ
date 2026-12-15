[CmdletBinding()]
param(
    [string]$TargetDir = (Join-Path ([System.IO.Path]::GetTempPath()) 'rust-rag-windows-avx2'),
    [switch]$Offline
)

$ErrorActionPreference = 'Stop'
$root = (Resolve-Path (Join-Path $PSScriptRoot '../..')).Path
$envOverrides = @{
    CARGO_TARGET_DIR = [System.IO.Path]::GetFullPath($TargetDir)
    LLAMA_BUILD_SHARED_LIBS = '0'
}
foreach ($feature in @('AVX', 'AVX2', 'FMA', 'F16C', 'BMI2', 'SSE42')) { $envOverrides["GGML_$feature"] = 'ON' }
foreach ($feature in @('NATIVE', 'BACKEND_DL', 'CPU_ALL_VARIANTS', 'AVX_VNNI', 'AVX512', 'AVX512_VBMI', 'AVX512_VNNI', 'AVX512_BF16', 'OPENMP', 'CPU_REPACK')) { $envOverrides["GGML_$feature"] = 'OFF' }
$savedEnv = @{}

Push-Location $root
try {
    foreach ($key in $envOverrides.Keys) {
        $savedEnv[$key] = [Environment]::GetEnvironmentVariable($key, 'Process')
        [Environment]::SetEnvironmentVariable($key, $envOverrides[$key], 'Process')
    }
    $arguments = @('build', '--message-format=json-render-diagnostics', '--release', '--locked', '-p', 'rust-rag-providers', '--features', 'native', '--bin', 'rust-rag-cpu-avx2')
    if ($Offline) { $arguments += '--offline' }
    $ErrorActionPreference = 'Continue'
    $messages = & cargo @arguments | ForEach-Object {
        $entry = ConvertFrom-Json -InputObject $_
        if ($entry.reason -eq 'build-script-executed' -and $entry.package_id -match 'llama-cpp-sys-2[@#]') { $entry }
    }
    $ErrorActionPreference = 'Stop'
    if ($LASTEXITCODE -ne 0) { throw 'The AVX2 native worker failed to build.' }
    if (@($messages).Count -ne 1) { throw 'Could not locate the selected pinned llama.cpp build.' }
    $cache = Get-Item (Join-Path $messages.out_dir 'build/CMakeCache.txt')
    foreach ($check in @('^BUILD_SHARED_LIBS:BOOL=OFF$', '^GGML_BACKEND_DL:BOOL=OFF$', '^GGML_AVX2:BOOL=ON$', '^GGML_BMI2:BOOL=ON$', '^GGML_CPU_REPACK:BOOL=OFF$', '^GGML_NATIVE:BOOL=OFF$', '^GGML_OPENMP:BOOL=OFF$')) {
        if (!(Select-String -Path $cache -Pattern $check -Quiet)) { throw "Unexpected CPU build flags: $check" }
    }
    $project = Join-Path $cache.DirectoryName 'ggml/src/ggml-cpu.vcxproj'
    foreach ($flag in @('/arch:AVX2|>AdvancedVectorExtensions2<', 'GGML_FMA', 'GGML_F16C')) {
        if (!(Select-String -Path $project -Pattern $flag -Quiet)) { throw "Unexpected native project flags: $flag" }
    }
    $stage = Join-Path $root 'apps/desktop/src-tauri/native-cpu'
    New-Item -ItemType Directory -Force -Path $stage | Out-Null
    Copy-Item -LiteralPath (Join-Path $env:CARGO_TARGET_DIR 'release/rust-rag-cpu-avx2.exe') -Destination $stage -Force
    & (Join-Path $PSScriptRoot 'verify-worker-protocol.ps1') -Worker (Join-Path $stage 'rust-rag-cpu-avx2.exe')
} finally {
    foreach ($key in $savedEnv.Keys) {
        [Environment]::SetEnvironmentVariable($key, $savedEnv[$key], 'Process')
    }
    Pop-Location
}
