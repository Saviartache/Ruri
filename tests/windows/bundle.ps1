param([Parameter(Mandatory)][string]$Bundle)

$ErrorActionPreference = 'Stop'
$documents = [Environment]::GetFolderPath('MyDocuments', 'DoNotVerify')
$local = [Environment]::GetFolderPath('LocalApplicationData', 'DoNotVerify')
$project = "Saviartache's Projects\k7m4q9x2"
foreach ($directory in $documents, $local) {
    $path = Join-Path $directory $project
    if (Test-Path -LiteralPath $path) {
        throw 'Run this test in a clean Windows profile to protect settings, index and private data'
    }
}
$index = Join-Path $documents "$project\files\index-v1.sqlite"
$root = (Get-Item -LiteralPath "$PSScriptRoot/../..").FullName
$plugins = @(Get-Content -LiteralPath "$root/scripts/windows-plugins.txt")
if ($plugins.Count -ne 10 -or ($plugins | Sort-Object -Unique).Count -ne 10) {
    throw 'Expected ten distinct Windows plugins'
}
$Bundle = (Get-Item -LiteralPath $Bundle).FullName
$files = @(Get-ChildItem -LiteralPath $Bundle -File -Recurse -Force)
if ($files.Count -ne 11 -or !(Test-Path -LiteralPath "$Bundle/ruri.exe" -PathType Leaf)) {
    throw 'Unexpected Windows package contents'
}

foreach ($plugin in $plugins) {
    if ($plugin -cnotmatch '^[a-z][a-z0-9_]*$') { throw 'Invalid plugin name' }
    $dll = "$Bundle\plugins\ruri-$plugin.dll"
    if (!(Test-Path -LiteralPath $dll -PathType Leaf)) { throw "Missing $plugin DLL" }
    $manifest = Get-Content -LiteralPath "$root/plugins/$plugin/manifest.json" -Raw | ConvertFrom-Json
    if ($manifest.id -ne "ruri.$plugin" -or $manifest.entrypoint.windows -ne "ruri-$plugin.dll") {
        throw "Unexpected identity for $plugin"
    }
    $settings = @{}
    foreach ($field in $manifest.settings) { $settings[$field.id] = [string]$field.default }
    # Do not scan the user's profile, access the clipboard or launch any actions.
    switch ($plugin) {
        'applications' { $settings.start_menu = 'false'; $settings.auto_quit = 'false' }
        'clipboard' { $settings.record = 'false' }
        'files' {
            foreach ($key in 'applications', 'desktop', 'documents', 'downloads', 'media') {
                $settings[$key] = 'false'
            }
        }
    }
    $request = @{
        jsonrpc = '2.0'; id = 0; method = 'initialize'
        params = @{ protocol_version = 1; settings = $settings }
    } | ConvertTo-Json -Compress -Depth 4
    $start = [Diagnostics.ProcessStartInfo]::new("$Bundle\ruri.exe")
    $start.UseShellExecute = $false
    $start.CreateNoWindow = $true
    $start.RedirectStandardInput = $true
    $start.RedirectStandardOutput = $true
    $start.StandardInputEncoding = [Text.UTF8Encoding]::new($false)
    $start.ArgumentList.Add('--plugin-host')
    $start.ArgumentList.Add($dll)
    $worker = [Diagnostics.Process]::Start($start)
    try {
        $read = $worker.StandardOutput.ReadToEndAsync()
        $worker.StandardInput.WriteLine($request)
        $worker.StandardInput.WriteLine('{"jsonrpc":"2.0","id":1,"method":"shutdown"}')
        $worker.StandardInput.Close()
        if (!$worker.WaitForExit(10000)) { throw "$plugin worker did not exit" }
        if ($worker.ExitCode -ne 0) { throw "$plugin worker failed with exit code $($worker.ExitCode)" }
        $frames = $read.GetAwaiter().GetResult().Trim() -split '\r?\n'
        if ($frames.Count -ne 2) { throw "Unexpected number of messages from $plugin" }
        $ready = $frames[0] | ConvertFrom-Json
        $done = $frames[1] | ConvertFrom-Json
        if ($ready.id -ne 0 -or $ready.result.ready.protocol_version -ne 1) { throw "$plugin initialization failed" }
        if ($done.id -ne 1 -or $done.result -ne 'none') { throw "$plugin shutdown failed" }
        Write-Host "Verified $plugin"
    } finally {
        if (!$worker.HasExited) { $worker.Kill($true) }
        $worker.Dispose()
    }
}
if (!(Test-Path -LiteralPath $index -PathType Leaf)) { throw 'Missing index in Documents' }
