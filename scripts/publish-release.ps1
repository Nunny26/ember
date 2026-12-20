<#
.SYNOPSIS
   Publishes an Ember release on GitHub, which every install then updates to.

.DESCRIPTION
   Takes phoenix.dll, ember.exe and plugins\*.wasm from -Dist, writes
   ember-update.json with each file's SHA-256 and size (what
   crates/runtime-desktop/src/ember_update.rs reads), zips the folder for new
   installs, and creates release v<VERSION> with the GitHub CLI.

   Build first, copy the new phoenix.dll and ember.exe (phoenix-inject.exe)
   into -Dist, and raise VERSION in ember_update.rs: installs only take a
   release whose version is higher than their own.

.EXAMPLE
   powershell -ExecutionPolicy Bypass -File .\scripts\publish-release.ps1 -Notes "Fixes the user panel button."
#>
param(
   [string]$Dist = (Join-Path $PSScriptRoot '..\..\ember-dist'),
   [string]$Notes = '',
   [string]$Repo = 'Nunny26/ember'
)
$ErrorActionPreference = 'Stop'

$source = Get-Content (Join-Path $PSScriptRoot '..\crates\runtime-desktop\src\ember_update.rs') -Raw
if ($source -notmatch 'pub const VERSION: &str = "([^"]+)"') {
   throw 'VERSION is missing from ember_update.rs.'
}
$version = $Matches[1]
$tag = "v$version"
# gh says "release not found" on stderr, which Windows PowerShell 5.1 would
# treat as a stopping error.
$ErrorActionPreference = 'Continue'
$null = gh release view $tag --repo $Repo 2>&1
$released = $LASTEXITCODE -eq 0
$ErrorActionPreference = 'Stop'
if ($released) {
   throw "$tag is already released. Raise VERSION in ember_update.rs and rebuild first."
}

$out = Join-Path ([IO.Path]::GetTempPath()) "ember-release-$version"
Remove-Item $out -Recurse -Force -ErrorAction SilentlyContinue
New-Item -ItemType Directory $out | Out-Null

$files = New-Object System.Collections.ArrayList
function Add-Asset([string]$Path, [string]$To) {
   $name = Split-Path $Path -Leaf
   Copy-Item $Path (Join-Path $out $name)
   [void]$files.Add([ordered]@{
      asset  = $name
      to     = $To
      sha256 = (Get-FileHash $Path -Algorithm SHA256).Hash.ToLowerInvariant()
      size   = (Get-Item $Path).Length
   })
}
Add-Asset (Join-Path $Dist 'phoenix.dll') 'loader'
Add-Asset (Join-Path $Dist 'ember.exe') 'launcher'
Get-ChildItem (Join-Path $Dist 'plugins') -Filter '*.wasm' | ForEach-Object { Add-Asset $_.FullName 'plugins' }

$manifest = [ordered]@{ version = $version; notes = $Notes; files = $files } | ConvertTo-Json -Depth 4
[IO.File]::WriteAllText((Join-Path $out 'ember-update.json'), $manifest)
Compress-Archive -Path (Join-Path $Dist '*') -DestinationPath (Join-Path $out 'ember-dist.zip')

$title = "Ember $version"
$body = if ($Notes) { $Notes } else { $title }
$assets = Get-ChildItem $out | ForEach-Object { $_.FullName }
gh release create $tag @assets --repo $Repo --title $title --notes $body
if ($LASTEXITCODE -ne 0) { throw 'gh release create failed.' }
Write-Host "Published ${title}: installs pick it up within a few hours, or from About -> Check for Updates."
