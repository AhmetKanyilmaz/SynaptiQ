[CmdletBinding()]
param([string]$TargetDir = $env:CARGO_TARGET_DIR)

# Cargo can reuse the CMake configuration from an earlier specialized build.
# Check only the portable host target. Workers must use separate target dirs.
$ErrorActionPreference = 'Stop'
if (!$TargetDir) { $TargetDir = Join-Path $PSScriptRoot '../../target' }
$build = Join-Path $TargetDir 'release/build'
$caches = @(
    foreach ($pattern in 'llama-cpp-sys-2-*', 'llama-cpp-sys-2/*') {
        Get-Item -Path (Join-Path $build "$pattern/out/build/CMakeCache.txt") -ErrorAction SilentlyContinue
    }
)
if (!$caches.Count) { throw 'Missing portable GGML release configuration.' }
foreach ($cache in $caches) {
    foreach ($flag in 'AVX','AVX2','FMA','F16C','SSE42','BMI2','NATIVE','CUDA') {
        if (!(Select-String -LiteralPath $cache.FullName -Pattern "^GGML_${flag}:[^=]+=OFF$" -Quiet)) {
            throw "Portable host requires GGML_$flag=OFF. Rebuild in a fresh target directory."
        }
    }
    $project = Join-Path $cache.DirectoryName 'ggml/src/ggml-cpu.vcxproj'
    if (Select-String -LiteralPath $project -Pattern '/arch:AVX|>AdvancedVectorExtensions|GGML_AVX2|GGML_FMA|GGML_F16C' -Quiet) {
        throw 'The portable MSVC project enables optimized instructions.'
    }
}
Write-Host 'Verified portable Windows GGML settings.'
