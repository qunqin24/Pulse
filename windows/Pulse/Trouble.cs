using System;
using System.IO;
using System.Reflection;

namespace Pulse;

/// <summary>
/// What ended Pulse, written down before it goes, since a program beside the clock leaves nothing on the
/// screen. The settings program has a file of its own (PulseSettings/Trouble.cs), and so that a report can
/// be read by anyone, neither is sent anywhere.
/// </summary>
internal static class Trouble
{
    /// <summary>In the temporary folder. The core adds to the same file (pulse-shell/src/ffi.rs).</summary>
    private const string Name = "Pulse-error.txt";

    public static void Watch() => AppDomain.CurrentDomain.UnhandledException += (_, trouble) =>
    {
        var version = typeof(Trouble).Assembly.GetCustomAttribute<AssemblyInformationalVersionAttribute>();
        try
        {
            File.WriteAllText(
                Path.Combine(Path.GetTempPath(), Name),
                $"Pulse {version?.InformationalVersion}\n{Environment.OSVersion}\n{DateTime.UtcNow:u}\n"
                + $"{trouble.ExceptionObject}\n");
        }
        catch (Exception unwritten) when (unwritten is IOException or UnauthorizedAccessException)
        {
            // There is nowhere else to say it.
        }
    };
}
