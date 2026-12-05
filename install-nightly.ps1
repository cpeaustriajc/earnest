$ErrorActionPreference = 'Stop'

$nightlyVersion = 'v0.4.0-nightly'
$installScriptUrl = 'https://raw.githubusercontent.com/cpeaustriajc/earnest/main/install.ps1'

if (-not $env:EARNEST_VERSION) {
    $env:EARNEST_VERSION = $nightlyVersion
}
Invoke-RestMethod -Uri $installScriptUrl | Invoke-Expression
