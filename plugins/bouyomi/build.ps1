# Builds Plugin_YukkuriStudio.dll and YukkuriBridge.exe targeting .NET Framework 3.5 (CLR 2.0),
# the runtime BouyomiChan uses. Requires the .NET SDK (reference assemblies come from NuGet).
param([string]$Out = "out", [string]$BouyomiExe = "")
$ErrorActionPreference = "Stop"
New-Item -ItemType Directory -Force $Out | Out-Null
$ref = $BouyomiExe
if (-not $ref -or -not (Test-Path $ref)) {
  dotnet build stub/Bouyomichan.csproj -c Release -nologo
  if ($LASTEXITCODE -ne 0) { throw "stub build failed" }
  $ref = (Resolve-Path "stub/bin/Bouyomichan.dll").Path
}
dotnet build Plugin_YukkuriStudio.csproj -c Release -nologo -o "$Out/plugin" "-p:BouyomiRef=$ref"
if ($LASTEXITCODE -ne 0) { throw "plugin build failed" }
dotnet build bridge/YukkuriBridge.csproj -c Release -nologo -o "$Out/bridge"
if ($LASTEXITCODE -ne 0) { throw "bridge build failed" }
Copy-Item "$Out/plugin/Plugin_YukkuriStudio.dll" $Out
Copy-Item "$Out/bridge/YukkuriBridge.exe" $Out
Remove-Item -Recurse -Force "$Out/plugin", "$Out/bridge"
# Verify the plugin targets CLR 2.0 (v2.0.50727), otherwise BouyomiChan cannot load it.
$asm = [System.Reflection.AssemblyName]::GetAssemblyName((Resolve-Path "$Out/Plugin_YukkuriStudio.dll").Path)
$bytes = [System.IO.File]::ReadAllBytes((Resolve-Path "$Out/Plugin_YukkuriStudio.dll").Path)
$text = [System.Text.Encoding]::ASCII.GetString($bytes)
if ($text -notmatch "v2\.0\.50727") { throw "plugin is not built for CLR 2.0" }
Write-Host "OK: $($asm.FullName) targets CLR v2.0.50727"
