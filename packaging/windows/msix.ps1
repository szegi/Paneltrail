# Makes an MSIX package for the Microsoft Store from a folder that pack.ps1 made, such as
# target/publish/Paneltrail-Store-v0.5.0-windows-x64.
#
# Without the identity from Partner Center (Product identity) it uses stand-ins: such a package
# is only for trying out. -TestSign signs it with a certificate made on the spot and puts the
# certificate (.cer) beside it; import that into "Trusted People" of the local machine to install
# the package. The Store signs packages itself, so the real one is sent unsigned.
param(
    [Parameter(Mandatory)] [string]$Dir,
    [string]$Name = 'Paneltrail.Test',
    [string]$Publisher = 'CN=Paneltrail Test',
    [string]$PublisherDisplayName = 'Paneltrail (test)',
    [switch]$TestSign
)
$ErrorActionPreference = 'Stop'
Set-Location "$PSScriptRoot\..\.."
Add-Type -AssemblyName System.Drawing

$version = [regex]::Match((Get-Content Cargo.toml -Raw), '(?m)^version = "(.+?)"').Groups[1].Value
# The Store wants four numbers, the last one 0.
$packageVersion = (($version -split '[.-]')[0..2] -join '.') + '.0'
$test = $Name -eq 'Paneltrail.Test'
$Dir = (Resolve-Path $Dir).Path
$stage = "$Dir-msix"
if (Test-Path $stage) { Remove-Item -Recurse -Force $stage }
Copy-Item -Recurse $Dir $stage
# The text of the zip on unpacking it does not fit an installed program.
Remove-Item -ErrorAction SilentlyContinue (Join-Path $stage 'README.txt')

# The icon of the program in the sizes the Store asks for.
$assets = New-Item -ItemType Directory -Force (Join-Path $stage 'Assets')
$icon = [System.Drawing.Image]::FromFile((Resolve-Path 'assets\icon\paneltrail-256.png').Path)
foreach ($logo in @(
        @{ Name = 'Square44x44Logo.png'; Size = 44 },
        @{ Name = 'Square150x150Logo.png'; Size = 150 },
        @{ Name = 'StoreLogo.png'; Size = 50 })) {
    $size = $logo.Size
    $bitmap = New-Object System.Drawing.Bitmap $size, $size
    $graphics = [System.Drawing.Graphics]::FromImage($bitmap)
    $graphics.InterpolationMode = 'HighQualityBicubic'
    $graphics.PixelOffsetMode = 'HighQuality'
    $graphics.DrawImage($icon, 0, 0, $size, $size)
    $bitmap.Save((Join-Path $assets $logo.Name), [System.Drawing.Imaging.ImageFormat]::Png)
    $graphics.Dispose()
    $bitmap.Dispose()
}
$icon.Dispose()

$escape = { param($text) [System.Security.SecurityElement]::Escape($text) }
$manifest = @"
<?xml version="1.0" encoding="utf-8"?>
<Package
  xmlns="http://schemas.microsoft.com/appx/manifest/foundation/windows10"
  xmlns:uap="http://schemas.microsoft.com/appx/manifest/uap/windows10"
  xmlns:rescap="http://schemas.microsoft.com/appx/manifest/foundation/windows10/restrictedcapabilities"
  IgnorableNamespaces="uap rescap">
  <Identity Name="$(& $escape $Name)" Publisher="$(& $escape $Publisher)" Version="$packageVersion" ProcessorArchitecture="x64" />
  <Properties>
    <DisplayName>Paneltrail</DisplayName>
    <PublisherDisplayName>$(& $escape $PublisherDisplayName)</PublisherDisplayName>
    <Logo>Assets\StoreLogo.png</Logo>
  </Properties>
  <Dependencies>
    <TargetDeviceFamily Name="Windows.Desktop" MinVersion="10.0.17763.0" MaxVersionTested="10.0.26100.0" />
  </Dependencies>
  <Resources>
    <Resource Language="en-us" />
  </Resources>
  <Applications>
    <Application Id="Paneltrail" Executable="paneltrail.exe" EntryPoint="Windows.FullTrustApplication">
      <uap:VisualElements DisplayName="Paneltrail" Description="Comic reader for CBZ, CBR and CB7 files"
        BackgroundColor="transparent" Square150x150Logo="Assets\Square150x150Logo.png" Square44x44Logo="Assets\Square44x44Logo.png" />
      <Extensions>
        <uap:Extension Category="windows.fileTypeAssociation">
          <uap:FileTypeAssociation Name="comics">
            <uap:DisplayName>Comic archive</uap:DisplayName>
            <uap:SupportedFileTypes>
              <uap:FileType>.cbz</uap:FileType>
              <uap:FileType>.cbr</uap:FileType>
              <uap:FileType>.cb7</uap:FileType>
            </uap:SupportedFileTypes>
          </uap:FileTypeAssociation>
        </uap:Extension>
      </Extensions>
    </Application>
  </Applications>
  <Capabilities>
    <rescap:Capability Name="runFullTrust" />
  </Capabilities>
</Package>
"@
Set-Content -Encoding UTF8 -Path (Join-Path $stage 'AppxManifest.xml') -Value $manifest

# The newest Windows SDK has the tools.
$kit = Get-ChildItem "${env:ProgramFiles(x86)}\Windows Kits\10\bin\*\x64\makeappx.exe" |
    Sort-Object { [version]$_.Directory.Parent.Name } | Select-Object -Last 1
if (-not $kit) { throw 'makeappx.exe not found: install the Windows SDK' }
$tools = $kit.Directory.FullName

$suffix = if ($test) { '-test' } else { '' }
$msix = "$Dir$suffix.msix"
& "$tools\makeappx.exe" pack /o /d $stage /p $msix
if ($LASTEXITCODE -ne 0) { throw "makeappx failed with $LASTEXITCODE" }

if ($TestSign) {
    $certificate = New-SelfSignedCertificate -Type Custom -Subject $Publisher -KeyUsage DigitalSignature `
        -FriendlyName 'Paneltrail test package' -CertStoreLocation 'Cert:\CurrentUser\My' `
        -TextExtension @('2.5.29.37={text}1.3.6.1.5.5.7.3.3', '2.5.29.19={text}')
    $password = ConvertTo-SecureString -String ([guid]::NewGuid().ToString()) -Force -AsPlainText
    $pfx = Join-Path $env:TEMP 'paneltrail-test.pfx'
    Export-PfxCertificate -Cert $certificate -FilePath $pfx -Password $password | Out-Null
    Export-Certificate -Cert $certificate -FilePath "$Dir$suffix.cer" | Out-Null
    $plain = [System.Net.NetworkCredential]::new('', $password).Password
    & "$tools\signtool.exe" sign /fd SHA256 /f $pfx /p $plain $msix
    $code = $LASTEXITCODE
    Remove-Item $pfx
    Remove-Item "Cert:\CurrentUser\My\$($certificate.Thumbprint)"
    if ($code -ne 0) { throw "signtool failed with $code" }
}
Remove-Item -Recurse -Force $stage
$msix
