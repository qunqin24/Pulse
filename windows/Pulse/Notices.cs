using System;
using System.Collections.Generic;
using System.Windows.Threading;
using Forms = System.Windows.Forms;

namespace Pulse;

/// <summary>
/// Posts the core's notifications through the tray icon, which Windows 10 and 11 show as ordinary
/// notifications, with the usual sound. What is worth saying, and what it says, is the core's.
/// </summary>
internal sealed class Notices
{
    private const int LongestTitle = 63;
    private const int LongestText = 255;

    private readonly Forms.NotifyIcon tray;
    private readonly Queue<Notice> waiting = new();
    private readonly DispatcherTimer next;
    private string recap = "";

    /// <param name="open">Given the month a recap's notification is about, or "".</param>
    public Notices(Forms.NotifyIcon tray, Action<string> open)
    {
        this.tray = tray;
        tray.BalloonTipClicked += (_, _) => open(recap);
        // An icon has one notification at a time: posted at once, the second would take the first one's place.
        next = new DispatcherTimer { Interval = TimeSpan.FromSeconds(6) };
        next.Tick += (_, _) => Post();
    }

    public void Add(List<Notice> notices)
    {
        foreach (var notice in notices)
        {
            waiting.Enqueue(notice);
        }
        if (!next.IsEnabled)
        {
            Post();
        }
    }

    private void Post()
    {
        if (!waiting.TryDequeue(out var notice))
        {
            next.Stop();
            return;
        }
        next.Start();
        recap = notice.Recap;
        tray.ShowBalloonTip(5000, Cut(notice.Title, LongestTitle), Cut(notice.Text, LongestText), Forms.ToolTipIcon.None);
    }

    private static string Cut(string text, int longest)
    {
        if (text.Length <= longest)
        {
            return text;
        }
        var end = longest - 1;
        if (char.IsHighSurrogate(text[end - 1]))
        {
            end--;
        }
        return text[..end] + "…";
    }
}
