using System;
using System.IO;
using Microsoft.Web.WebView2.Core;

namespace Pulse.Settings;

/// <summary>
/// An exception that reaches WinUI ends the program with 0xC000027B and nothing else, so what went wrong
/// is written down first: beside the pictures with <c>--shots</c>, otherwise in the temporary folder.
/// </summary>
internal static class Trouble
{
    private const string Name = "PulseSettings-error.txt";

    public static string Folder { get; set; } = Path.GetTempPath();

    /// <summary>Does something, or ends the program so that Pulse can say it failed.</summary>
    public static void Watch(string step, Action act)
    {
        try
        {
            act();
        }
        catch (Exception problem)
        {
            End(step, problem);
        }
    }

    /// <summary>Whether a web page is gone for good. WebView2 starts its other helpers again by itself.</summary>
    public static bool Ended(CoreWebView2ProcessFailedEventArgs failed) => failed.ProcessFailedKind
        is CoreWebView2ProcessFailedKind.BrowserProcessExited or CoreWebView2ProcessFailedKind.RenderProcessExited;

    public static void End(string step, Exception problem)
    {
        try
        {
            Directory.CreateDirectory(Folder);
            File.WriteAllText(
                Path.Combine(Folder, Name),
                $"{step}\n{Environment.OSVersion}\n0x{problem.HResult:X8}\n{problem}\n");
        }
        catch (Exception unwritten) when (unwritten is IOException or UnauthorizedAccessException)
        {
            // There is nowhere else to say it.
        }
        Environment.Exit(1);
    }
}
