using System;
using System.IO;
using System.Security;
using Microsoft.Win32;

namespace Pulse.Settings;

/// <summary>
/// Whether Windows starts Pulse when the user signs in. Windows keeps that itself, so the list in Task
/// Manager and this window always agree.
/// </summary>
internal static class Login
{
    private const string Run = @"Software\Microsoft\Windows\CurrentVersion\Run";
    private const string Approved = @"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";
    private const string Name = "Pulse";

    public static bool On
    {
        get
        {
            try
            {
                using var run = Registry.CurrentUser.OpenSubKey(Run);
                if (run?.GetValue(Name) is not string)
                {
                    return false;
                }
                // Task Manager leaves the entry and notes here that it is off: the first byte is then odd.
                using var approved = Registry.CurrentUser.OpenSubKey(Approved);
                return approved?.GetValue(Name) is not byte[] { Length: > 0 } state || state[0] % 2 == 0;
            }
            catch (Exception problem) when (problem is SecurityException or IOException or UnauthorizedAccessException)
            {
                return false;
            }
        }
    }

    public static void Set(bool on)
    {
        try
        {
            using var run = Registry.CurrentUser.CreateSubKey(Run);
            if (!on)
            {
                run.DeleteValue(Name, throwOnMissingValue: false);
                return;
            }
            // This program is in a folder inside Pulse's.
            var pulse = Path.GetFullPath(Path.Combine(AppContext.BaseDirectory, "..", "Pulse.exe"));
            if (!File.Exists(pulse))
            {
                return;
            }
            run.SetValue(Name, $"\"{pulse}\"");
            using var approved = Registry.CurrentUser.OpenSubKey(Approved, writable: true);
            approved?.DeleteValue(Name, throwOnMissingValue: false);
        }
        catch (Exception problem) when (problem is SecurityException or IOException or UnauthorizedAccessException)
        {
            // The switch goes back to what Windows says.
        }
    }
}
