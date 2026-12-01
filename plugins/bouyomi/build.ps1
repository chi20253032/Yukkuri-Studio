# Builds Plugin_YukkuriStudio.dll and YukkuriBridge.exe with the in-box .NET Framework compiler.
param([string]$Out = "out", [string]$BouyomiExe = "")
$ErrorActionPreference = "Stop"
$csc = "$env:WINDIR\Microsoft.NET\Framework\v4.0.30319\csc.exe"
New-Item -ItemType Directory -Force $Out | Out-Null
if (-not $BouyomiExe -or -not (Test-Path $BouyomiExe)) {
  & $csc /nologo /target:library /out:"$Out\Bouyomichan.dll" stub\BouyomichanStub.cs
  $BouyomiExe = "$Out\Bouyomichan.dll"
}
& $csc /nologo /target:library /platform:x86 /optimize+ /r:"$BouyomiExe" /out:"$Out\Plugin_YukkuriStudio.dll" Plugin_YukkuriStudio.cs BridgeCore.cs
if ($LASTEXITCODE -ne 0) { throw "plugin build failed" }
& $csc /nologo /target:exe /platform:x86 /optimize+ /out:"$Out\YukkuriBridge.exe" YukkuriBridge.cs BridgeCore.cs
if ($LASTEXITCODE -ne 0) { throw "bridge build failed" }
Remove-Item -ErrorAction SilentlyContinue "$Out\Bouyomichan.dll"
