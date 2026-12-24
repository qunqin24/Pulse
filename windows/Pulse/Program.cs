using System;
using System.Globalization;
using System.IO;
using System.Threading;
using System.Windows;

namespace Pulse;

/// <summary>
/// <c>Pulse.exe</c> starts in the tray. <c>--demo</c> shows sample accounts and reads nothing.
/// <c>--shots folder</c> saves a picture of every page and quits. <c>--language zh-CN</c> overrides
/// the Windows display language. <c>--capture-trial folder</c> tries which windows can be kept out of
/// screenshots, writes what happened and quits.
/// </summary>
internal static class Program
{
    [STAThread]
    private static int Main(string[] arguments)
    {
        if (After(arguments, "--capture-trial") is { } trial)
        {
            return CaptureTrial.Run(Path.GetFullPath(trial));
        }
        var shots = After(arguments, "--shots");
        var demo = Array.IndexOf(arguments, "--demo") >= 0;

        // One Pulse at a time: a second start opens the first one's panel.
        using var single = new Mutex(false, @"Local\Pulse.Windows");
        using var ask = new EventWaitHandle(false, EventResetMode.AutoReset, @"Local\Pulse.Windows.Open");
        // Set by the installer (windows/installer/Pulse.iss). A Pulse that is ended by force leaves its
        // icon beside the clock until the pointer goes over it.
        using var quit = new EventWaitHandle(false, EventResetMode.AutoReset, @"Local\Pulse.Windows.Quit");
        bool first;
        try
        {
            first = single.WaitOne(0);
        }
        catch (AbandonedMutexException)
        {
            first = true;
        }
        if (!first)
        {
            ask.Set();
            return 0;
        }

        try
        {
            var app = new Application { ShutdownMode = ShutdownMode.OnExplicitShutdown };
            using var shell = new Shell(app, shots is null ? null : Path.GetFullPath(shots));
            var culture = After(arguments, "--language") ?? CultureInfo.CurrentUICulture.Name;
            // The clock follows the regional format, as the taskbar's does.
            var clock24 = CultureInfo.CurrentCulture.DateTimeFormat.ShortTimePattern.Contains('H');
            if (!shell.Start(culture, clock24, demo))
            {
                return 1;
            }
            var waiting = ThreadPool.RegisterWaitForSingleObject(
                ask, (_, _) => app.Dispatcher.BeginInvoke(new Action(shell.Open)), null, Timeout.Infinite, false);
            var leaving = ThreadPool.RegisterWaitForSingleObject(
                quit, (_, _) => app.Dispatcher.BeginInvoke(new Action(app.Shutdown)), null, Timeout.Infinite, true);
            var result = app.Run();
            waiting.Unregister(null);
            leaving.Unregister(null);
            return result;
        }
        finally
        {
            single.ReleaseMutex();
        }
    }

    private static string? After(string[] arguments, string name)
    {
        var at = Array.IndexOf(arguments, name);
        return at >= 0 && at + 1 < arguments.Length ? arguments[at + 1] : null;
    }
}
