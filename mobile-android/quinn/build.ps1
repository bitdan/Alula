#requires -Version 7.0
param([string]$NdkVersion = '27.1.12297006')
$ErrorActionPreference = 'Stop'
$bin = Join-Path $env:ANDROID_HOME "ndk/$NdkVersion/toolchains/llvm/prebuilt/windows-x86_64/bin"
if (!(Test-Path "$bin/clang.exe")) { throw "Missing NDK: $bin" }
$build = Join-Path $PSScriptRoot '../app/build/quinn'
$manifest = Join-Path $PSScriptRoot 'Cargo.toml'
$abis = @{ 'x86_64-linux-android' = 'x86_64'; 'aarch64-linux-android' = 'arm64-v8a' }
foreach ($target in $abis.Keys) {
    $start = [Diagnostics.ProcessStartInfo]::new('cargo')
    $start.UseShellExecute = $false
    $name = $target.Replace('-', '_')
    $start.Environment["CC_$name"] = "$bin/${target}29-clang.cmd"
    $start.Environment["AR_$name"] = "$bin/llvm-ar.exe"
    $start.Environment["CARGO_TARGET_$($name.ToUpperInvariant())_LINKER"] = $start.Environment["CC_$name"]
    $start.Environment["CARGO_TARGET_$($name.ToUpperInvariant())_RUSTFLAGS"] = '-C link-arg=-Wl,-z,max-page-size=16384'
    foreach ($arg in 'build','--locked','--release','--target',$target,'--manifest-path',$manifest,'--target-dir',"$build/target") {
        $start.ArgumentList.Add($arg)
    }
    $process = [Diagnostics.Process]::Start($start)
    try {
        $process.WaitForExit()
        if ($process.ExitCode) { throw "Build failed: $target" }
    } finally {
        $process.Dispose()
    }
    $dest = Join-Path $build "jniLibs/$($abis[$target])"
    New-Item -ItemType Directory -Force $dest | Out-Null
    Copy-Item "$build/target/$target/release/libalula_quinn.so" $dest
}
