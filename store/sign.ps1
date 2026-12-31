# Signs the package with a made-up signer, which a machine that's thrown away afterwards then trusts. Never on a real PC. Says where it is.
param([Parameter(Mandatory)] [string] $Out)
$ErrorActionPreference = 'Stop'
if (-not $env:CI) { throw 'Only for a machine that is thrown away' }
$who = Get-Content "$PSScriptRoot\identity.json" -Raw | ConvertFrom-Json
$package = (Get-Item "$Out\*.msix").FullName
$signtool = (Get-ChildItem "${env:ProgramFiles(x86)}\Windows Kits\10\bin\10.*\x64\signtool.exe" | Select-Object -Last 1).FullName

$signer = New-SelfSignedCertificate -Type Custom -Subject $who.Publisher -KeyUsage DigitalSignature -CertStoreLocation Cert:\LocalMachine\My -TextExtension '2.5.29.37={text}1.3.6.1.5.5.7.3.3', '2.5.29.19={text}'
Export-Certificate -Cert $signer -FilePath "$env:TEMP\signer.cer" | Out-Null
Import-Certificate "$env:TEMP\signer.cer" -CertStoreLocation Cert:\LocalMachine\TrustedPeople | Out-Null
Import-Certificate "$env:TEMP\signer.cer" -CertStoreLocation Cert:\LocalMachine\Root | Out-Null
$signed = "$env:TEMP\signed.msix"
Copy-Item $package $signed
& $signtool sign /fd SHA256 /sm /sha1 $signer.Thumbprint $signed | Out-Host
if ($LASTEXITCODE) { throw 'signtool' }
$signed
