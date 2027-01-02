#requires -Version 7.0
# Run after installing both debug APKs built with -PquicProbe.
param([string]$Serial = '127.0.0.1:16384')
$ErrorActionPreference = 'Stop'
$adb = Join-Path $env:ANDROID_HOME 'platform-tools/adb.exe'
Push-Location (Split-Path $PSScriptRoot)
try {
    $build = cargo test -p alula-remote --features quic-probe --no-run --message-format=json
    if ($LASTEXITCODE) { throw 'Quinn probe build failed' }
    $binary = $build | ConvertFrom-Json | Where-Object { $_.executable -and $_.target.name -eq 'alula_remote' }
    $start = [Diagnostics.ProcessStartInfo]::new($binary.executable, 'mobile_interop --ignored --nocapture')
    $start.UseShellExecute = $false
    $start.RedirectStandardOutput = $true
    $server = [Diagnostics.Process]::Start($start)
    try {
        $port = $null
        $cert = $null
        $key = $null
        while ($null -ne ($line = $server.StandardOutput.ReadLine())) {
            if ($line -match '^ALULA_QUIC_KEY=([A-Za-z0-9+/=]+)$') { $key = $Matches[1] }
            if ($line -match '^ALULA_QUIC_PORT=(\d+)$') { $port = $Matches[1] }
            if ($line -match '^ALULA_QUIC_CERT=([A-Za-z0-9+/=]+)$') { $cert = $Matches[1]; break }
        }
        if (!$port -or !$cert -or !$key) { throw 'Missing probe endpoint' }
        $result = & $adb -s $Serial shell am instrument -w -e class io.github.bitdan.alula.QuicDeviceTest -e quicPort $port -e quicKey $key -e quicCert $cert io.github.bitdan.alula.dev.quic.test/androidx.test.runner.AndroidJUnitRunner
        $result
        if ($LASTEXITCODE -or !($result -match '^OK \(1 test\)')) { throw 'Android probe failed' }
        if (!$server.WaitForExit(10000)) { throw 'Quinn did not observe shutdown' }
        $server.StandardOutput.ReadToEnd()
        if ($server.ExitCode) { throw 'Quinn probe failed' }
    } finally {
        if (!$server.HasExited) { $server.Kill() }
        $server.Dispose()
    }
} finally {
    Pop-Location
}
