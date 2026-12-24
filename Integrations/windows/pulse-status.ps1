# Cached usage for a PowerShell prompt or a Windows Terminal tab title. It prints
# what Pulse has saved and never asks a provider.
#
#   .\pulse-status.ps1                    one line of usage
#   .\pulse-status.ps1 -Title             puts the line in the tab title
#   .\pulse-status.ps1 -Account codex     one account
#
# In a prompt, add this to your PowerShell profile with the script's own path:
#   function prompt { "$(& 'C:\path\pulse-status.ps1')`nPS $($PWD.Path)> " }
#
# PULSE_BIN names another pulse-json.exe.
param(
    [switch]$Title,
    [string]$Account = $env:PULSE_ACCOUNT,
    # A reading older than this many seconds is marked "old".
    [int]$MaxAge = 1800
)

$program = if ($env:PULSE_BIN) { $env:PULSE_BIN } else { '__PULSE_JSON__' }
if (-not (Test-Path -LiteralPath $program)) {
    Write-Error 'Pulse: pulse-json.exe was not found. Set PULSE_BIN to its path.'
    exit 1
}

# The report is UTF-8, which Windows PowerShell does not expect of a program.
$before = [Console]::OutputEncoding
try {
    [Console]::OutputEncoding = New-Object System.Text.UTF8Encoding $false
    $output = (& $program --json) -join "`n"
}
finally {
    [Console]::OutputEncoding = $before
}
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
$report = $output | ConvertFrom-Json

$parts = @(foreach ($one in $report.accounts) {
    if ($Account -and $one.id -ne $Account) { continue }
    $headline = $one.headline
    $value = if ($headline -and $null -ne $headline.usedPercent) {
        $window = $one.windows | Where-Object { $_.id -eq $headline.windowId } | Select-Object -First 1
        $mark = if ($window.estimated) { [string][char]0x2248 } else { '' }
        "$mark$($headline.usedPercent)% used"
    }
    elseif ($one.creditBalance) { $one.creditBalance }
    else { [string][char]0x2014 }
    $note = if ($null -eq $one.observedAt -or $null -eq $one.ageSeconds) { ' (no reading)' }
    elseif ($one.ageSeconds -ge $MaxAge) { ' (old)' }
    else { '' }
    $name = if ($one.label) { $one.label } else { $one.name }
    "${name}: $value$note" -replace '[\x00-\x1f\x7f]', ' '
})

$line = if ($parts.Count) { $parts -join " $([char]0x00B7) " } else { "Pulse $([char]0x2014)" }
if ($Title) { $Host.UI.RawUI.WindowTitle = $line } else { Write-Output $line }
