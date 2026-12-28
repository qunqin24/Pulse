# What the sample rail costs while nobody touches it, by thread: the plain sample, no robots, and a robot in
# every ring, flat and fluffy. For CI and test machines. Nothing is judged: the figures are for a person to
# compare, and a machine without a graphics processor draws everything on the ordinary one.
param(
    [Parameter(Mandatory)] [string] $Program,
    [int] $Seconds = 12
)

$ErrorActionPreference = 'Stop'
Add-Type -Namespace Pulse -Name Threads -MemberDefinition @'
[DllImport("user32.dll")] static extern bool SystemParametersInfo(uint action, uint size, IntPtr value, uint keep);
// SPI_SETCLIENTAREAANIMATION, for this session only.
public static bool Animate(bool on) { return SystemParametersInfo(0x1043, 0, (IntPtr)(on ? 1 : 0), 2); }
[DllImport("kernel32.dll")] static extern IntPtr OpenThread(uint access, bool inherit, uint id);
[DllImport("kernel32.dll")] static extern bool CloseHandle(IntPtr handle);
[DllImport("kernel32.dll")] static extern IntPtr LocalFree(IntPtr memory);
[DllImport("kernel32.dll")] static extern int GetThreadDescription(IntPtr thread, out IntPtr text);
public static string Name(uint id) {
    var thread = OpenThread(0x0800, false, id);
    if (thread == IntPtr.Zero) return "";
    try {
        if (GetThreadDescription(thread, out var text) < 0) return "";
        try { return System.Runtime.InteropServices.Marshal.PtrToStringUni(text); } finally { LocalFree(text); }
    } finally { CloseHandle(thread); }
}
'@

# Milliseconds of processor time of each thread, by its number.
function Get-Time([Diagnostics.Process] $Process) {
    $Process.Refresh()
    $times = @{}
    foreach ($thread in $Process.Threads) {
        try { $times[$thread.Id] = $thread.TotalProcessorTime.TotalMilliseconds } catch { }
    }
    $times
}

# Windows Server comes with animations switched off, and then the robots stand still.
if (-not [Pulse.Threads]::Animate($true)) { Write-Warning 'Animations could not be switched on' }
$report = @('### Processor time of the sample rail', '', '| Rail | Whole | Private memory | Threads |', '|---|---|---|---|')
foreach ($robots in 'as it comes', 'off', 'flat', 'fluffy') {
    $arguments = @('--demo') + $(if ($robots -ne 'as it comes') { '--robots', $robots })
    $process = Start-Process $Program -ArgumentList $arguments -PassThru
    try {
        # The meshes of the fluffy ones are built in this time.
        $made = 0
        for ($i = 0; $i -lt $(if ($robots -eq 'fluffy') { 80 } else { 32 }); $i++) {
            Start-Sleep -Milliseconds 250
            $times = Get-Time $process
            foreach ($id in $times.Keys) {
                if ([Pulse.Threads]::Name($id) -eq 'pulse-robot-mesh') { $made = [Math]::Max($made, $times[$id]) }
            }
        }
        $before = Get-Time $process
        $clock = [Diagnostics.Stopwatch]::StartNew()
        Start-Sleep -Seconds $Seconds
        $after = Get-Time $process
        $passed = $clock.Elapsed.TotalMilliseconds
        $busy = foreach ($id in $after.Keys) {
            $share = 100 * ($after[$id] - $(if ($before.ContainsKey($id)) { $before[$id] } else { 0 })) / $passed
            $name = [Pulse.Threads]::Name($id)
            [pscustomobject]@{ Name = $(if ($name) { $name } else { "thread $id" }); Share = $share }
        }
        $whole = ($busy | Measure-Object Share -Sum).Sum
        $most = $busy | Sort-Object Share -Descending | Select-Object -First 5 | Where-Object Share -ge 0.3 |
            ForEach-Object { '{0} {1:N1}%' -f $_.Name, $_.Share }
        $process.Refresh()
        $note = if ($made) { '; meshes took {0:N1} s' -f ($made / 1000) } else { '' }
        $report += '| {0} | {1:N1}% of one core | {2:N0} MB | {3}{4} |' -f $robots, $whole, ($process.PrivateMemorySize64 / 1MB), ($most -join ', '), $note
    }
    finally {
        Stop-Process $process -Force -ErrorAction SilentlyContinue
        $process.WaitForExit()
    }
}
$report | Write-Host
if ($env:GITHUB_STEP_SUMMARY) { $report | Add-Content $env:GITHUB_STEP_SUMMARY }
