# Builds Pulse for Windows and packs it. Needs the .NET 10 SDK, Rust, Python 3, and for -Step Pack Inno Setup 7.
# See Docs/windows-packaging.md.
#
#   windows\package.ps1 -Step Stage          the program's files, in dist\stage\Pulse
#   windows\package.ps1 -Step Pack -Iscc ... Setup.exe and Portable.zip from those files
#
# The version is the one in VERSION unless -Version names another, the same for both steps.
param(
    [ValidateSet('Stage', 'Pack')] [string] $Step = 'Stage',
    [string] $Output = (Join-Path $PSScriptRoot 'dist'),
    [string] $Iscc = 'ISCC.exe',
    [string] $Version
)

$ErrorActionPreference = 'Stop'
if (-not $Version) { $Version = (Get-Content (Join-Path $PSScriptRoot '..\VERSION') -Raw).Trim() }
$app = Join-Path $Output 'stage\Pulse'

function Invoke-Checked([string] $Program, [string[]] $Arguments) {
    & $Program @Arguments
    if ($LASTEXITCODE -ne 0) { throw "$Program ended with $LASTEXITCODE" }
}

function Get-Megabytes($Files) {
    '{0:N1} MB, {1} files' -f (($Files | Measure-Object Length -Sum).Sum / 1MB), @($Files).Count
}

if ($Step -eq 'Stage') {
    # The C runtime goes into our own library, so nothing has to be installed first.
    $env:RUSTFLAGS = "$env:RUSTFLAGS -C target-feature=+crt-static".Trim()
    # What Pulse compares with the version in a newer installer's name. The project files read it too.
    $env:PULSE_WINDOWS_VERSION = $version

    # From this folder, so that global.json picks the SDK.
    Push-Location $PSScriptRoot
    try {
        $published = Join-Path $PSScriptRoot 'Pulse\bin\Release\net10.0-windows\publish'
        if (Test-Path $published) { Remove-Item $published -Recurse -Force }
        Invoke-Checked dotnet @('publish', 'Pulse\Pulse.csproj', '-c', 'Release',
            '-p:PulsePrivateRuntime=true', '-p:TreatWarningsAsErrors=true', '--nologo')
    }
    finally { Pop-Location }

    if (Test-Path $app) { Remove-Item $app -Recurse -Force }
    New-Item $app -ItemType Directory -Force | Out-Null
    Copy-Item (Join-Path $published '*') $app -Recurse

    # One .NET for both programs, taken from the SDK's own installation.
    $dotnet = Split-Path (Get-Command dotnet).Source
    foreach ($part in 'host\fxr', 'shared\Microsoft.NETCore.App', 'shared\Microsoft.WindowsDesktop.App') {
        $newest = Get-ChildItem (Join-Path $dotnet $part) -Directory |
            Where-Object Name -match '^10\.\d+\.\d+$' |
            Sort-Object { [version] $_.Name } |
            Select-Object -Last 1
        if (-not $newest) { throw "No .NET 10 in $dotnet\$part" }
        $into = Join-Path $app "dotnet\$part"
        New-Item $into -ItemType Directory -Force | Out-Null
        Copy-Item $newest.FullName $into -Recurse
    }
    # Its licence and notices travel with it.
    Get-ChildItem $dotnet -File -Filter *.txt | Copy-Item -Destination (Join-Path $app 'dotnet')

    # WinUI's own words come in some ninety languages. Keep Pulse's six; English is the fallback.
    $keep = 'en-us', 'zh-CN', 'zh-TW', 'ja-JP', 'ko-KR', 'ru-RU'
    Get-ChildItem (Join-Path $app 'Settings') -Directory |
        Where-Object {
            $files = @(Get-ChildItem $_.FullName -Recurse -File)
            $files.Count -gt 0 -and -not ($files | Where-Object Extension -ne '.mui') -and $keep -notcontains $_.Name
        } |
        Remove-Item -Recurse -Force
    Get-ChildItem $app -Recurse -File -Filter *.pdb | Remove-Item -Force

    # What Pulse is made of asks for its notice in every copy, installed or portable.
    $root = Split-Path $PSScriptRoot
    Copy-Item (Join-Path $root 'LICENSE') (Join-Path $app 'LICENSE.txt')
    Copy-Item (Join-Path $root 'THIRD_PARTY_NOTICES.md') $app
    Invoke-Checked python @((Join-Path $root 'Scripts\library-licences.py'), 'windows', (Join-Path $app 'THIRD_PARTY_LICENSES.txt'),
        '--nuget', (Join-Path $PSScriptRoot 'PulseSettings\obj\project.assets.json'))

    foreach ($needed in 'LICENSE.txt', 'THIRD_PARTY_NOTICES.md', 'THIRD_PARTY_LICENSES.txt', 'Pulse.exe', 'pulse_shell.dll', 'pulse-json.exe', 'Settings\PulseSettings.exe', 'Settings\resources.pri') {
        if (-not (Test-Path (Join-Path $app $needed))) { throw "$needed is missing" }
    }
    $core = [System.Text.Encoding]::ASCII.GetString([System.IO.File]::ReadAllBytes((Join-Path $app 'pulse_shell.dll')))
    if ($core -match 'VCRUNTIME140') { throw 'pulse_shell.dll needs the Visual C++ runtime; crt-static did not apply' }
    return
}

$setup = "Pulse-Windows-$version-x64-Setup"
$portable = Join-Path $Output "Pulse-Windows-$version-x64-Portable.zip"
Invoke-Checked $Iscc @("/DVersion=$version", "/DNumbers=$($version.Split('-')[0])", "/DSource=$app", "/O$Output", "/F$setup",
    (Join-Path $PSScriptRoot 'installer\Pulse.iss'))
if (Test-Path $portable) { Remove-Item $portable }
Compress-Archive -Path $app -DestinationPath $portable -CompressionLevel Optimal

$all = Get-ChildItem $app -Recurse -File
$report = @(
    "### Pulse $version for Windows"
    ''
    '| What | Size |'
    '|---|---|'
    "| Setup.exe | $(Get-Megabytes (Get-Item (Join-Path $Output "$setup.exe"))) |"
    "| Portable.zip | $(Get-Megabytes (Get-Item $portable)) |"
    "| Installed | $(Get-Megabytes $all) |"
    "| Installed: dotnet | $(Get-Megabytes (Get-ChildItem (Join-Path $app 'dotnet') -Recurse -File)) |"
    "| Installed: Settings | $(Get-Megabytes (Get-ChildItem (Join-Path $app 'Settings') -Recurse -File)) |"
    ''
    'Largest files:'
    ''
    $all | Sort-Object Length -Descending | Select-Object -First 25 |
        ForEach-Object { '- {0} ({1:N1} MB)' -f $_.FullName.Substring($app.Length + 1), ($_.Length / 1MB) }
)
$report | Write-Host
if ($env:GITHUB_STEP_SUMMARY) { $report | Add-Content $env:GITHUB_STEP_SUMMARY }
