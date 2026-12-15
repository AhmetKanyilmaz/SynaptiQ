param([Parameter(Mandatory = $true)][string]$Worker)
$ErrorActionPreference = 'Stop'
$path = (Resolve-Path -LiteralPath $Worker).Path
$info = [System.Diagnostics.ProcessStartInfo]::new()
$info.FileName = $path
$info.Arguments = '--stdio-v1'
$info.WorkingDirectory = Split-Path -Parent $path
$info.UseShellExecute = $false
$info.CreateNoWindow = $true
$info.RedirectStandardInput = $true
$info.RedirectStandardOutput = $true
$process = [System.Diagnostics.Process]::new()
$process.StartInfo = $info
$timeout = [System.Threading.CancellationTokenSource]::new([TimeSpan]::FromSeconds(15))
$started = $false
try {
    if (!$process.Start()) { throw 'Worker failed to start.' }
    $started = $true
    $stream = $process.StandardOutput.BaseStream
    function Read-Exact([int]$length) {
        $buffer = [byte[]]::new($length)
        $offset = 0
        while ($offset -lt $length) {
            $count = $stream.ReadAsync($buffer, $offset, $length - $offset, $timeout.Token).GetAwaiter().GetResult()
            if ($count -eq 0) { throw 'Worker closed before protocol handshake.' }
            $offset += $count
        }
        return ,$buffer
    }
    $header = Read-Exact 4
    $length = [BitConverter]::ToUInt32($header, 0)
    if ($length -eq 0 -or $length -gt 4096) { throw 'Invalid worker handshake length.' }
    $reply = [Text.Encoding]::UTF8.GetString((Read-Exact ([int]$length))) | ConvertFrom-Json
    if ($reply.Ready -ne 2) { throw 'Worker protocol version 2 is required.' }
    Write-Host "Worker protocol 2 verified: $(Split-Path -Leaf $path)"
} finally {
    $timeout.Dispose()
    if ($started -and !$process.HasExited) { $process.Kill(); $process.WaitForExit() }
    $process.Dispose()
}
