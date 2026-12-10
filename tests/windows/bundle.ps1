param([Parameter(Mandatory)][string]$Bundle)

$ErrorActionPreference = 'Stop'
if (Test-Path (Join-Path $env:LOCALAPPDATA 'ruri/files/index-v1.sqlite')) {
    throw 'Run this test in a clean Windows profile to protect the existing file index'
}
$Bundle = (Get-Item -LiteralPath $Bundle).FullName
$files = Get-ChildItem -LiteralPath $Bundle -File -Recurse
if ($files.Count -ne 2) { throw 'Unexpected Windows package contents' }

$start = [Diagnostics.ProcessStartInfo]::new("$Bundle\ruri.exe")
$start.UseShellExecute = $false
$start.CreateNoWindow = $true
$start.RedirectStandardInput = $true
$start.RedirectStandardOutput = $true
$start.StandardInputEncoding = [Text.UTF8Encoding]::new($false)
$start.ArgumentList.Add('--plugin-host')
$start.ArgumentList.Add("$Bundle\plugins\ruri-files.dll")
$worker = [Diagnostics.Process]::Start($start)
try {
    $read = $worker.StandardOutput.ReadToEndAsync()
    $worker.StandardInput.WriteLine('{"jsonrpc":"2.0","id":0,"method":"initialize","params":{"protocol_version":1,"settings":{}}}')
    $worker.StandardInput.WriteLine('{"jsonrpc":"2.0","id":1,"method":"shutdown"}')
    $worker.StandardInput.Close()
    if (!$worker.WaitForExit(10000)) { throw 'Worker did not exit' }
    if ($worker.ExitCode -ne 0) { throw "Worker failed with exit code $($worker.ExitCode)" }
    $frames = $read.GetAwaiter().GetResult().Trim() -split '\r?\n'
    if ($frames.Count -ne 2) { throw 'Unexpected number of JSON-RPC messages' }
    $ready = $frames[0] | ConvertFrom-Json
    $done = $frames[1] | ConvertFrom-Json
    if ($ready.id -ne 0 -or $ready.result.ready.protocol_version -ne 1) { throw 'Initialization failed' }
    if ($done.id -ne 1 -or $done.result -ne 'none') { throw 'Shutdown failed' }
} finally {
    if (!$worker.HasExited) { $worker.Kill($true) }
    $worker.Dispose()
}
