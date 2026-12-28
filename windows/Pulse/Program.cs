using System;
using System.Globalization;
using System.IO;
using System.Threading;
using System.Windows;

namespace Pulse;

/// <summary>
/// <c>Pulse.exe</c> starts in the tray. <c>--demo</c> shows sample accounts and reads nothing.
/// With it, <c>--robots off|flat|fluffy</c> makes every ring alike, to measure what they cost.
/// <c>--shots folder</c> saves a picture of every page and quits. <c>--language zh-CN</c> overrides
/// the Windows display language. <c>--capture-trial folder</c> tries which windows can be kept out of
/// screenshots, writes what happened and quits. <c>--link pulse://…</c> is how Windows opens a link.
/// </summary>
internal static class Program
{
    [STAThread]
    private static int Main(string[] arguments)
    {
        Trouble.Watch();
        // A link comes from any web page. With it, nothing else on the command line is read, and it
        // counts only when it is the whole of the rest.
        var linked = arguments.Length > 0 && arguments[0] == "--link";
        string? link = null;
        if (linked)
        {
            link = arguments.Length == 2 && arguments[1].Length <= Links.Limit ? arguments[1] : null;
            arguments = Array.Empty<string>();
        }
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
            if (!linked)
            {
                ask.Set();
            }
            else if (link is not null)
            {
                Native.LetForward(-1);
                Links.HandOver(link);
            }
            return 0;
        }

        try
        {
            var app = new Application { ShutdownMode = ShutdownMode.OnExplicitShutdown };
            using var shell = new Shell(app, shots is null ? null : Path.GetFullPath(shots));
            shell.EveryRobot = demo ? After(arguments, "--robots") : null;
            var culture = After(arguments, "--language") ?? CultureInfo.CurrentUICulture.Name;
            // The clock follows the regional format, as the taskbar's does.
            var clock24 = CultureInfo.CurrentCulture.DateTimeFormat.ShortTimePattern.Contains('H');
            // So does the day a week starts on, which the recap's weeks follow; 0 is Sunday.
            var firstWeekday = (int)CultureInfo.CurrentCulture.DateTimeFormat.FirstDayOfWeek;
            if (!shell.Start(culture, clock24, firstWeekday, demo))
            {
                return 1;
            }
            using var links = Links.Listen(url => app.Dispatcher.BeginInvoke(new Action(() => shell.Follow(url))));
            if (link is not null)
            {
                shell.Follow(link);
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
