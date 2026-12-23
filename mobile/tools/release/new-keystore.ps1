<#
.SYNOPSIS
  生成安卓版 Alula 的正式签名密钥库，备份到指定的文件夹，再存进 GitHub。
.DESCRIPTION
  只需要运行一次；中途失败可以用同一个文件夹再运行，不会换掉已经生成的密钥。密钥丢了，以后的版本就不能覆盖安装，所以文件夹要选离线的地方，比如 U 盘。
  密码是随机生成的，写在备份里，不会显示出来。
.EXAMPLE
  .\mobile\tools\release\new-keystore.ps1 -Backup E:\alula-android-key
#>
param(
  [Parameter(Mandatory)] [string] $Backup,
  [string] $Repository = 'bitdan/Alula',
  # JDK 里的 keytool。不写就用 JAVA_HOME 或 PATH 里的。
  [string] $Keytool,
  # 只生成，不存进 GitHub。
  [switch] $LocalOnly
)
$ErrorActionPreference = 'Stop'

function Invoke-Checked([string] $What, [scriptblock] $Run) {
  # keytool 把进度写到错误输出，Windows PowerShell 会当成出错；是否成功看退出码。
  $ErrorActionPreference = 'Continue'
  $output = & $Run
  if ($LASTEXITCODE -ne 0) { throw "$What 失败（退出码 $LASTEXITCODE）" }
  $output
}

if (-not $Keytool) {
  $Keytool = if ($env:JAVA_HOME) { Join-Path $env:JAVA_HOME 'bin\keytool.exe' } else { (Get-Command keytool).Source }
}
if (-not (Test-Path $Keytool)) { throw "找不到 keytool：$Keytool" }
if (-not $LocalOnly) { Invoke-Checked 'gh auth status' { gh auth status } | Out-Null }

$Backup = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($Backup)
$store = Join-Path $Backup 'alula.p12'
$passwordFile = Join-Path $Backup 'password.txt'
$isNew = -not (Test-Path $store)
if ($isNew) {
  if (Test-Path $passwordFile) { throw "$Backup 里只有密码，没有密钥库。请换一个空文件夹。" }
  New-Item -ItemType Directory -Force $Backup | Out-Null
  $bytes = New-Object byte[] 24
  [Security.Cryptography.RandomNumberGenerator]::Create().GetBytes($bytes)
  $env:ALULA_NEW_PASSWORD = [BitConverter]::ToString($bytes).Replace('-', '').ToLowerInvariant()
} else {
  Write-Host "$store 已经存在，不再生成，接着用它。"
  $env:ALULA_NEW_PASSWORD = [IO.File]::ReadAllText($passwordFile)
}
$encoded = Join-Path ([IO.Path]::GetTempPath()) ([IO.Path]::GetRandomFileName())
try {
  if ($isNew) {
    # 先存密码。没有结尾的换行：文件的内容就是密码。
    [IO.File]::WriteAllText($passwordFile, $env:ALULA_NEW_PASSWORD)
    Invoke-Checked 'keytool' {
      & $Keytool -genkeypair -storetype PKCS12 -keystore $store -alias alula -keyalg RSA -keysize 4096 -sigalg SHA256withRSA `
        -validity 36500 -dname 'CN=Alula' -storepass:env ALULA_NEW_PASSWORD 2>$null
    } | Out-Null
  }
  $certificate = Join-Path $Backup 'certificate.der'
  Invoke-Checked 'keytool' {
    & $Keytool -exportcert -keystore $store -alias alula -file $certificate -storepass:env ALULA_NEW_PASSWORD 2>$null
  } | Out-Null
  $fingerprint = (Get-FileHash -Algorithm SHA256 $certificate).Hash.ToLowerInvariant()

  if (-not $LocalOnly) {
    [IO.File]::WriteAllText($encoded, [Convert]::ToBase64String([IO.File]::ReadAllBytes($store)))
    # 从文件读，值不会出现在命令行里。
    Invoke-Checked 'gh secret set' { cmd /c "gh secret set ALULA_ANDROID_KEYSTORE -R $Repository < `"$encoded`"" } | Out-Null
    Invoke-Checked 'gh secret set' { cmd /c "gh secret set ALULA_ANDROID_KEYSTORE_PASSWORD -R $Repository < `"$passwordFile`"" } | Out-Null
    Invoke-Checked 'gh variable set' { gh variable set ALULA_ANDROID_CERT_SHA256 -R $Repository --body $fingerprint } | Out-Null
  }
} finally {
  Remove-Item Env:\ALULA_NEW_PASSWORD
  if (Test-Path $encoded) { Remove-Item $encoded }
}

Write-Host "密钥库和密码在 $Backup，请再复制一份到别的离线地方。"
Write-Host "证书指纹（可以公开）：$fingerprint"
if (-not $LocalOnly) { Write-Host "已经存进 $Repository 的 Secret 和 Variable。" }
