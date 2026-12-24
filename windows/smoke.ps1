# Installs the setup program, has the installed Pulse picture every page, updates it while it runs and
# uninstalls it. It changes this user's installation of Pulse, so it is for CI and test machines only.
param(
    [Parameter(Mandatory)] [string] $Setup,
    [Parameter(Mandatory)] [string] $Pictures
)

$ErrorActionPreference = 'Stop'
# A missing runtime then ends the program instead of waiting at a message box.
$env:DOTNET_DISABLE_GUI_ERRORS = '1'
$app = Join-Path $env:LOCALAPPDATA 'Programs\Pulse'
$data = Join-Path $env:LOCALAPPDATA 'Pulse'
$run = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run'
$link = 'HKCU:\Software\Classes\pulse'
$quiet = '/VERYSILENT', '/SUPPRESSMSGBOXES', '/NORESTART', '/SP-'
New-Item $Pictures -ItemType Directory -Force | Out-Null
$Pictures = (Resolve-Path $Pictures).Path

function Invoke-Timed([string] $Program, [string[]] $Arguments, [int] $Seconds) {
    # Not -Wait, which would also wait for the Pulse that Setup starts.
    $process = Start-Process $Program -ArgumentList $Arguments -PassThru
    $null = $process.Handle
    if (-not $process.WaitForExit($Seconds * 1000)) {
        $process.Kill($true)
        throw "$Program did not end within $Seconds seconds"
    }
    if ($process.ExitCode -ne 0) { throw "$Program ended with $($process.ExitCode)" }
}

function Get-Pulse {
    Get-Process -Name Pulse, PulseSettings -ErrorAction SilentlyContinue |
        Where-Object { $_.Path -and $_.Path.StartsWith("$app\", [StringComparison]::OrdinalIgnoreCase) }
}

# What the setup program looks like, for a person to see. Nothing is judged by it.
function Save-Wizard([string] $Language) {
    Add-Type -AssemblyName System.Drawing, System.Windows.Forms
    $process = Start-Process $Setup -ArgumentList "/LANG=$Language", '/SP-' -PassThru
    Start-Sleep -Seconds 6
    $screen = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds
    $picture = [System.Drawing.Bitmap]::new($screen.Width, $screen.Height)
    $canvas = [System.Drawing.Graphics]::FromImage($picture)
    try {
        $canvas.CopyFromScreen($screen.Location, [System.Drawing.Point]::Empty, $screen.Size)
        $picture.Save((Join-Path $Pictures "setup-$Language.png"))
    }
    catch { Write-Warning "No picture of the setup program: $_" }
    finally {
        $canvas.Dispose()
        $picture.Dispose()
        $process.Kill($true)
        $process.WaitForExit()
    }
}

try {
    Save-Wizard 'chinesesimplified'
    Invoke-Timed $Setup ($quiet + '/TASKS=startup' + "/LOG=`"$Pictures\install.log`"") 180
    $written = (Get-ItemProperty $run).Pulse
    if ($written -ne "`"$app\Pulse.exe`"") { throw "The Run value is $written" }
    if ($null -eq (Get-Item $link).GetValue('URL Protocol')) { throw 'pulse:// is not registered' }
    $opens = (Get-Item "$link\shell\open\command").GetValue('')
    if ($opens -ne "`"$app\Pulse.exe`" --link `"%1`"") { throw "A pulse:// link opens $opens" }

    $report = (& (Join-Path $app 'pulse-json.exe') --json) -join "`n"
    if ($LASTEXITCODE -ne 0) { throw "pulse-json ended with $LASTEXITCODE" }
    if (($report | ConvertFrom-Json).PSObject.Properties.Name -notcontains 'accounts') {
        throw 'pulse-json did not print a report'
    }

    Invoke-Timed (Join-Path $app 'Pulse.exe') @('--demo', '--language', 'zh-CN', '--shots', "`"$Pictures`"") 180
    foreach ($kind in 'overview-*.png', 'rail-*.png', 'settings-*.png') {
        if (-not (Get-ChildItem $Pictures -Filter $kind)) { throw "No picture like $kind was made" }
    }

    # Which kind of window can be kept out of screenshots here. Read by a person, so nothing is judged by it.
    try { Invoke-Timed (Join-Path $app 'Pulse.exe') @('--capture-trial', "`"$Pictures`"") 60 }
    catch { Write-Warning "The screenshot trial did not finish: $_" }
    $results = Join-Path $Pictures 'capture-results.txt'
    if (Test-Path $results) { Get-Content $results | Write-Host }

    # An update over a running Pulse closes it, drops files that are gone and starts it again.
    $old = Start-Process (Join-Path $app 'Pulse.exe') -ArgumentList '--demo' -PassThru
    $null = $old.Handle
    Start-Sleep -Seconds 5
    if ($old.HasExited) { throw 'Pulse did not stay running' }
    # A second Pulse hands the link to the running one, which opens its settings.
    Invoke-Timed (Join-Path $app 'Pulse.exe') @('--link', 'pulse://integrations') 30
    for ($i = 0; $i -lt 30 -and -not (Get-Pulse | Where-Object Name -eq 'PulseSettings'); $i++) { Start-Sleep -Seconds 1 }
    if (-not (Get-Pulse | Where-Object Name -eq 'PulseSettings')) { throw 'A pulse:// link did not open the settings' }
    $stale = Join-Path $app 'Settings\left-over.dll'
    Set-Content $stale 'old'
    Invoke-Timed $Setup ($quiet + "/LOG=`"$Pictures\update.log`"") 180
    if (-not $old.HasExited) { throw 'The update left the old Pulse running' }
    # Ended by force it is not 0, and its icon stays beside the clock.
    if ($old.ExitCode -ne 0) { throw "The old Pulse did not quit by itself: $($old.ExitCode)" }
    if (Test-Path $stale) { throw 'The update kept a file that is no longer part of Pulse' }
    Start-Sleep -Seconds 5
    if (-not (Get-Pulse)) { throw 'The update did not start Pulse again' }

    New-Item $data -ItemType Directory -Force | Out-Null
    Set-Content (Join-Path $data 'smoke-marker.txt') 'kept'
    Invoke-Timed (Join-Path $app 'unins000.exe') ($quiet + "/LOG=`"$Pictures\uninstall.log`"") 180
    for ($i = 0; $i -lt 30 -and (Test-Path $app); $i++) { Start-Sleep -Seconds 1 }
    if (Test-Path $app) { throw "Uninstalling left $(Get-ChildItem $app -Recurse -Name)" }
    # The key itself may be gone along with its last value.
    if ((Get-ItemProperty $run -ErrorAction SilentlyContinue).Pulse) { throw 'Uninstalling left the Run value' }
    if (Test-Path $link) { throw 'Uninstalling left pulse:// registered' }
    if (-not (Test-Path (Join-Path $data 'smoke-marker.txt'))) { throw "Uninstalling removed the user's data" }
}
finally {
    Get-Pulse | Stop-Process -Force -ErrorAction SilentlyContinue
    $trouble = Join-Path $env:TEMP 'PulseSettings-error.txt'
    if (Test-Path $trouble) { Copy-Item $trouble (Join-Path $Pictures 'PulseSettings-error-temp.txt') }
    Get-ChildItem $Pictures -Filter 'PulseSettings-error*.txt' | ForEach-Object { Get-Content $_.FullName | Write-Host }
}
