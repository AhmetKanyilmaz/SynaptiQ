[CmdletBinding()]
param(
    [string]$TargetDir = (Join-Path ([IO.Path]::GetTempPath()) 'rust-rag-cuda'),
    [switch]$PrepareToolkit,
    [switch]$ReuseWorker,
    [switch]$Offline,
    [switch]$LocalSm75
)
# Invoke in a dedicated PowerShell process. No machine-wide installs or PATH edits.
$ErrorActionPreference = 'Stop'
$root = (Resolve-Path (Join-Path $PSScriptRoot '../..')).Path
$target = [IO.Path]::GetFullPath($TargetDir)
if ($ReuseWorker -and (!$PrepareToolkit -or $LocalSm75)) { throw 'Only the multi-architecture CI worker is reusable.' }
if ($Offline -and $PrepareToolkit) { throw 'Toolkit preparation requires explicit network access.' }
if ($PrepareToolkit) {
    $sdk = Join-Path $target 'sdk'
    if (Test-Path $sdk) { throw 'Use an empty, isolated SDK directory.' }
    New-Item -ItemType Directory -Path $sdk -Force | Out-Null
    # SHA-256 from developer.download.nvidia.com/compute/cuda/redist/redistrib_12.8.1.json
    $packages = @{
        cuda_nvcc = @('12.8.93','9fdc70b4271ed9aad4d64cd7076a7d96ec36512d074b9995fe638de669197391')
        cuda_cccl = @('12.8.90','bd8548fa1ae82f92910bebc3079e14bd58c5a92aa64596d46bd610a478cb39d7')
        cuda_cudart = @('12.8.90','4a39058fd8519444a81cfc7ae055d136f48d1a31ffa41ae255b35b2edd61e13b')
        libcublas = @('12.8.4.1','57a470112cec7e112c95253dde8b3c7184d795dbd92b0bde77a4cb7f8c94c8aa')
    }
    foreach ($key in $packages.Keys) {
        $version,$digest = $packages[$key]
        $zip = Join-Path $target "$key.zip"
        $url = "https://developer.download.nvidia.com/compute/cuda/redist/$key/windows-x86_64/$key-windows-x86_64-$version-archive.zip"
        curl.exe --fail --location --proto '=https' --retry 3 --output $zip $url
        if ($LASTEXITCODE -or (Get-FileHash -LiteralPath $zip).Hash -ne $digest) { throw "Invalid NVIDIA archive: $key" }
        tar.exe -xf $zip --strip-components 1 -C $sdk
        if ($LASTEXITCODE) { throw "NVIDIA extraction failed: $key" }
        if ($key -in @('cuda_cudart','libcublas')) {
            Copy-Item -LiteralPath "$sdk/LICENSE" -Destination "$sdk/$key-LICENSE.txt"
        }
    }
    $env:CUDA_PATH = $sdk
    $vswhere = "${env:ProgramFiles(x86)}/Microsoft Visual Studio/Installer/vswhere.exe"
    $vs = & $vswhere -products '*' -version '[17.14,18.0)' -latest -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath
    if (!$vs) { throw 'CUDA 12.8 requires Visual Studio 2022 on the installer runner.' }
    Import-Module "$vs/Common7/Tools/Microsoft.VisualStudio.DevShell.dll"
    Enter-VsDevShell -VsInstallPath $vs -SkipAutomaticLocation -DevCmdArguments '-arch=x64 -host_arch=x64 -vcvars_ver=14.44'
    if ($env:RUST_RAG_MSVC -and $env:VCToolsVersion -ne $env:RUST_RAG_MSVC) { throw 'CUDA compiler differs from the cache key.' }
    $env:PATH = "$sdk/bin;$vs/Common7/IDE/CommonExtensions/Microsoft/CMake/Ninja;$env:PATH"
    $env:CMAKE_GENERATOR = 'Ninja'
    $env:CUDACXX = "$sdk/bin/nvcc.exe"
    $env:CUDAToolkit_ROOT = $sdk
} else {
    $sdk = $env:CUDA_PATH
}
if (!$sdk -or (& "$sdk/bin/nvcc.exe" --version | Out-String) -notmatch 'V12\.8\.93\b') { throw 'Expected NVIDIA CUDA Toolkit 12.8 Update 1.' }
$env:CARGO_TARGET_DIR = $target
$env:GGML_CPU_REPACK = 'OFF'
$env:GGML_CUDA_COMPRESSION_MODE = 'speed'
$env:CMAKE_CUDA_ARCHITECTURES = if ($LocalSm75) { '75-real' } else { '75-real;80-real;89-real;90-real;100-real;120-real' }
$env:CMAKE_BUILD_PARALLEL_LEVEL = '3'
$env:CARGO_BUILD_JOBS = '4'
$env:LLAMA_BUILD_SHARED_LIBS = '0'
foreach ($name in 'AVX','AVX2','AVX512','F16C','FMA','BMI2','SSE42','NATIVE','BACKEND_DL','OPENMP') {
    [Environment]::SetEnvironmentVariable("GGML_$name",'OFF','Process')
}
$arguments = @('build','--message-format=json-render-diagnostics','--release','--locked','-p','rust-rag-providers','--bin','rust-rag-cuda','--features','cuda-worker')
if ($Offline) { $arguments += '--offline' }
Push-Location $root
try {
    # Restore only the worker and its verification records, never a generated
    # CMake project, compiler, SDK or DLL. Revalidate redistributables on hits.
    $verified = Join-Path $target 'verified-worker'
    $worker = Join-Path $verified 'rust-rag-cuda.exe'
    if ($ReuseWorker) {
        if ((Get-FileHash -LiteralPath $worker).Hash -ne (Get-Content -LiteralPath "$verified/worker.sha256" -Raw).Trim()) {
            throw 'CUDA worker cache checksum mismatch.'
        }
        $cache = "$verified/flags.txt"
    } else {
        $messages = & cargo @arguments | ForEach-Object {
            $entry = ConvertFrom-Json -InputObject $_
            if ($entry.reason -eq 'build-script-executed' -and $entry.package_id -match 'llama-cpp-sys-2[@#]0\.1\.161$') { $entry }
        }
        if ($LASTEXITCODE) { throw 'CUDA worker compilation failed.' }
        if (@($messages).Count -ne 1) { throw 'Expected the pinned llama.cpp FFI build.' }
        $cache = Join-Path $messages.out_dir 'build/CMakeCache.txt'
    }
    $flags = @{
        CMAKE_CUDA_ARCHITECTURES = $env:CMAKE_CUDA_ARCHITECTURES
        GGML_CUDA = 'ON'
        GGML_CUDA_NO_VMM = 'ON'
        GGML_NATIVE = 'OFF'
        GGML_AVX2 = 'OFF'
        GGML_AVX = 'OFF'
        GGML_OPENMP = 'OFF'
        BUILD_SHARED_LIBS = 'OFF'
        GGML_BACKEND_DL = 'OFF'
    }
    $checked = foreach ($key in $flags.Keys) {
        $setting = Select-String -LiteralPath $cache -Pattern "^${key}:[^=]+=$($flags[$key])$"
        if (!$setting) {
            throw "Unexpected CUDA build setting: $key"
        }
        $setting.Line
    }
    if (!$ReuseWorker) {
        $built = "$target/release/rust-rag-cuda.exe"
        if ($PrepareToolkit -and !$LocalSm75) {
            New-Item -Path $verified -ItemType Directory -Force | Out-Null
            Copy-Item -LiteralPath $built -Destination $worker -Force
            (Get-FileHash -LiteralPath $worker).Hash | Set-Content "$verified/worker.sha256"
            $checked | Set-Content "$verified/flags.txt"
        } else {
            $worker = $built
        }
    }
    $stage = Join-Path $root 'apps/desktop/src-tauri/native-cuda'
    New-Item -Path $stage -ItemType Directory -Force | Out-Null
    $runtime = @{
        'cudart64_12.dll' = 'C2C9A9C22A9BCBA90E261825968836787B331038047A26770CFFB7A583C28344'
        'cublas64_12.dll' = '9513540E4EC4C51EE9E7304138C2CC255C29A8C181F9E80C38EFA25738BECD99'
        'cublasLt64_12.dll' = 'B199D1FF892A81B7FD3D57BA1781549609B41500B36008FEF326038393AD46C7'
    }
    foreach ($name in $runtime.Keys) {
        if ((Get-FileHash -LiteralPath "$sdk/bin/$name").Hash -ne $runtime[$name]) { throw "CUDA runtime hash mismatch: $name" }
        Copy-Item -LiteralPath "$sdk/bin/$name" -Destination $stage -Force
    }
    foreach ($component in 'cuda_cudart','libcublas') {
        $notice = if ($PrepareToolkit) { "$sdk/$component-LICENSE.txt" } else { "$sdk/LICENSE" }
        $name = if ($component -eq 'cuda_cudart') { 'NVIDIA-CUDA-LICENSE.txt' } else { 'NVIDIA-CUBLAS-LICENSE.txt' }
        Copy-Item -LiteralPath $notice -Destination "$stage/$name" -Force
    }
    Copy-Item -LiteralPath $worker -Destination $stage -Force
    & (Join-Path $PSScriptRoot 'verify-worker-protocol.ps1') -Worker (Join-Path $stage 'rust-rag-cuda.exe')
} finally { Pop-Location }
