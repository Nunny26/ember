<#
.SYNOPSIS
   Publishes an Ember release on GitHub, which every install then updates to.

.DESCRIPTION
   Zips -Dist into ember-dist.zip and creates release v<VERSION> with it, using
   the GitHub CLI. The zip is a release's only file: new installs unpack it, and
   Ember's updater (crates/runtime-desktop/src/ember_update.rs) takes the
   version from the tag and the zip's SHA-256 from GitHub.

   Raise VERSION in ember_update.rs first, since installs only take a release
   whose version is higher than their own, then build and copy the new
   phoenix.dll into -Dist. Replace ember.exe (phoenix-inject.exe) only when the
   launcher changed: a new file starts from nothing with antivirus. When -Dist
   has no ember.exe, the newest release's one is kept.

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

$loader = [IO.File]::ReadAllBytes((Join-Path $Dist 'phoenix.dll'))
if (-not [Text.Encoding]::GetEncoding(28591).GetString($loader).Contains($version)) {
   throw "phoenix.dll in $Dist isn't version $version. Rebuild it and copy it there."
}

Add-Type -AssemblyName System.IO.Compression, System.IO.Compression.FileSystem
$Dist = (Resolve-Path $Dist).Path.TrimEnd('\')
$out = Join-Path ([IO.Path]::GetTempPath()) "ember-release-$version"
New-Item -ItemType Directory -Force $out | Out-Null
$zip = Join-Path $out 'ember-dist.zip'
Remove-Item $zip -Force -ErrorAction SilentlyContinue

$archive = [IO.Compression.ZipFile]::Open($zip, 'Create')
try {
   foreach ($file in Get-ChildItem $Dist -Recurse -File) {
      $name = $file.FullName.Substring($Dist.Length + 1).Replace('\', '/')
      [void][IO.Compression.ZipFileExtensions]::CreateEntryFromFile($archive, $file.FullName, $name)
   }
   if (-not (Test-Path (Join-Path $Dist 'ember.exe'))) {
      Write-Host "No ember.exe in ${Dist}: keeping the newest release's launcher."
      $old = Join-Path $out 'previous'
      New-Item -ItemType Directory -Force $old | Out-Null
      gh release download --repo $Repo --pattern 'ember-dist.zip' --dir $old --clobber
      if ($LASTEXITCODE -ne 0) { throw "Couldn't download the newest release." }
      $previous = [IO.Compression.ZipFile]::OpenRead((Join-Path $old 'ember-dist.zip'))
      $from = $previous.GetEntry('ember.exe')
      if (-not $from) { throw 'The newest release has no ember.exe either.' }
      $entry = $archive.CreateEntry('ember.exe')
      $entry.LastWriteTime = $from.LastWriteTime
      $read = $from.Open(); $write = $entry.Open()
      $read.CopyTo($write)
      $write.Dispose(); $read.Dispose(); $previous.Dispose()
   }
} finally {
   $archive.Dispose()
}

$title = "Ember $version"
$body = if ($Notes) { $Notes } else { $title }
gh release create $tag $zip --repo $Repo --title $title --notes $body
if ($LASTEXITCODE -ne 0) { throw 'gh release create failed.' }
Write-Host "Published ${title}: installs pick it up within a few hours, or from About -> Check for Updates."
