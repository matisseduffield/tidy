# Puts the finished program in a package for the Microsoft Store. The Store signs it.
#   store\pack.ps1 -Exe target\release\charge.exe -Out out
# Everything in this folder is the same in every app, but for identity.json, steps.ps1 and the pictures.
param([Parameter(Mandatory)] [string] $Exe, [Parameter(Mandatory)] [string] $Out)
$ErrorActionPreference = 'Stop'
$here = $PSScriptRoot
$who = Get-Content "$here\identity.json" -Raw | ConvertFrom-Json

# The Store wants four numbers, the first not 0 and the last 0. So 0.8.0 is 1.8.0.0, and 1.0.0 will be 2.0.0.0.
if ((Get-Content "$here\..\Cargo.toml" -Raw) -notmatch '(?m)^version = "(\d+)\.(\d+)\.(\d+)"') { throw 'No version in Cargo.toml' }
$version = "$([int]$Matches[1] + 1).$($Matches[2]).$($Matches[3]).0"

$tools = Get-ChildItem "${env:ProgramFiles(x86)}\Windows Kits\10\bin\10.*\x64\makeappx.exe" | Sort-Object { [version]$_.Directory.Parent.Name } | Select-Object -Last 1
if (-not $tools) { throw 'The Windows SDK is missing' }
$tools = $tools.DirectoryName

$inside = Join-Path $Out 'inside'
Remove-Item $inside -Recurse -Force -ErrorAction Ignore
New-Item $inside -ItemType Directory -Force | Out-Null
Copy-Item $Exe "$inside\$($who.Name).exe"
Copy-Item "$here\..\LICENSE", "$here\..\THIRD-PARTY.txt" $inside
Copy-Item "$here\pictures" "$inside\pictures" -Recurse

$text = Get-Content "$here\AppxManifest.xml" -Raw
foreach ($name in 'Name', 'Identity', 'Publisher', 'Title', 'Maker', 'Description') { $text = $text.Replace("{{$name}}", [Security.SecurityElement]::Escape($who.$name)) }
$text = $text.Replace('{{Version}}', $version)
if ($text -match '\{\{') { throw 'Something in the manifest was not filled in' }
[IO.File]::WriteAllText("$inside\AppxManifest.xml", $text)

# So that Windows finds the picture of the right size.
Push-Location $inside
try {
    & "$tools\makepri.exe" createconfig /cf ..\pri.xml /dq en-US /o | Out-Null
    if ($LASTEXITCODE) { throw 'makepri createconfig' }
    & "$tools\makepri.exe" new /pr . /cf ..\pri.xml /mn AppxManifest.xml /of resources.pri /o
    if ($LASTEXITCODE) { throw 'makepri new' }
} finally { Pop-Location }

$package = Join-Path $Out "$($who.Name)_${version}_x64.msix"
& "$tools\makeappx.exe" pack /d $inside /p $package /o
if ($LASTEXITCODE) { throw 'makeappx pack' }
Write-Host "$package  $((Get-FileHash $package).Hash)"
