using System;
using System.IO;
using System.Runtime.InteropServices.WindowsRuntime;
using System.Text.Json;
using System.Threading.Tasks;
using Microsoft.UI;
using Microsoft.UI.Windowing;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;
using Microsoft.Web.WebView2.Core;
using Windows.Graphics;
using Windows.Storage.Streams;
using Windows.System;

namespace Pulse.Settings;

/// <summary>
/// The window that plays the year in review, as the Mac's does (YearRecapWindowController.swift). It opens at
/// once and says how far the reading of the records is; the page takes its place when its year has come.
/// The WebView2 has a profile made for this one window and removed with it.
/// </summary>
internal sealed class YearRecapWindow
{
    private readonly Window window = new();
    private readonly WebView2 web = new() { DefaultBackgroundColor = Colors.Black };
    private readonly Grid wait = new() { Background = Kit.Brush(Kit.Ink) };
    private readonly TextBlock heading = Parts.Text("", "SubtitleTextBlockStyle");
    private readonly TextBlock step = Parts.Text("", "Note");
    private readonly TextBlock detail = Parts.Text("", "Note");
    private readonly ProgressBar progress = new() { Width = 220, Maximum = 1 };
    private readonly Button button = new() { HorizontalAlignment = HorizontalAlignment.Center };
    private readonly string profile = Path.Combine(Root, Guid.NewGuid().ToString("N"));
    private readonly TaskCompletionSource<bool> browserGone = new();
    private readonly Action<object> send;
    private readonly Action leaving;
    private readonly Action closed;
    private string state = "";
    private CoreWebView2? core;
    private bool begun;
    private bool broken;
    private bool gone;
    private bool finished;

    private static string Root => Path.Combine(Path.GetTempPath(), "PulseYearInReview");

    /// <summary>The page is up and has its year.</summary>
    public bool Plays { get; private set; }

    /// <param name="send">Takes a command for the core.</param>
    /// <param name="leaving">Called when the window is closed: another may open from then on.</param>
    /// <param name="closed">Called once its browser and its files are gone as well.</param>
    public YearRecapWindow(Action<object> send, Action leaving, Action closed)
    {
        this.send = send;
        this.leaving = leaving;
        this.closed = closed;
        Sweep();
        foreach (var line in new[] { heading, step, detail })
        {
            line.TextAlignment = TextAlignment.Center;
            line.TextWrapping = TextWrapping.Wrap;
        }
        var words = new StackPanel
        {
            Spacing = 10,
            Margin = new Thickness(24),
            HorizontalAlignment = HorizontalAlignment.Center,
            VerticalAlignment = VerticalAlignment.Center,
        };
        words.Children.Add(progress);
        words.Children.Add(heading);
        words.Children.Add(step);
        words.Children.Add(detail);
        words.Children.Add(button);
        button.Click += (_, _) =>
            send(new { @do = "yearRecap", id = state == "failed" ? "retry" : "turnOn", value = "" });
        wait.Children.Add(words);
        // The pages are dark at both ends, and so is the wait for them.
        var root = new Grid { RequestedTheme = ElementTheme.Dark, Background = new SolidColorBrush(Colors.Black) };
        root.Children.Add(web);
        root.Children.Add(wait);
        window.Content = root;
        window.AppWindow.SetIcon(Path.Combine(AppContext.BaseDirectory, "Pulse.ico"));
        window.AppWindow.TitleBar.PreferredTheme = TitleBarTheme.Dark;
        window.AppWindow.Closing += (_, closing) =>
        {
            if (!finished)
            {
                closing.Cancel = true;
                Close();
            }
        };
        Place();
    }

    /// <summary>9 to 16, as the pages are.</summary>
    private void Place()
    {
        var scale = SettingsWindow.Scale(window);
        var area = DisplayArea.GetFromWindowId(window.AppWindow.Id, DisplayAreaFallback.Primary).WorkArea;
        var tall = Math.Min(960, Math.Max(568, area.Height / scale - 80)) * scale;
        window.AppWindow.ResizeClient(new SizeInt32((int)Math.Round(tall * 9 / 16), (int)Math.Round(tall)));
        var size = window.AppWindow.Size;
        window.AppWindow.Move(
            new PointInt32(area.X + (area.Width - size.Width) / 2, area.Y + Math.Max(0, (area.Height - size.Height) / 2)));
        if (window.AppWindow.Presenter is OverlappedPresenter presenter)
        {
            presenter.PreferredMinimumWidth = (int)(324 * scale);
            presenter.PreferredMinimumHeight = (int)Math.Min(576 * scale, area.Height);
        }
    }

    public void Show() => SettingsWindow.Bring(window);

    public void Tell(YearView now)
    {
        if (gone)
        {
            return;
        }
        window.Title = now.Title;
        AutomationProperties.SetName(web, now.Title);
        if (now.State == "ready" && now.Story is { } story && !begun)
        {
            begun = true;
            Say("loading", "", "", "", "", null);
            _ = Play(YearRecapPage.Script(story, now.Language, now.Kept), now);
        }
        else if (!begun)
        {
            Say(now.State, now.Heading, now.Step, now.Detail, now.Button, now.Progress);
        }
    }

    private void Say(string now, string title, string count, string note, string action, double? done)
    {
        state = now;
        progress.Visibility = now == "loading" ? Visibility.Visible : Visibility.Collapsed;
        progress.IsIndeterminate = done is null;
        progress.Value = done ?? 0;
        foreach (var (line, text) in new[] { (heading, title), (step, count), (detail, note) })
        {
            line.Text = text;
            line.Visibility = text == "" ? Visibility.Collapsed : Visibility.Visible;
        }
        button.Content = action;
        button.Visibility = action == "" ? Visibility.Collapsed : Visibility.Visible;
    }

    private async Task Play(string script, YearView words)
    {
        CoreWebView2Environment environment;
        try
        {
            // The story starts with its music, with no press before it.
            var options = new CoreWebView2EnvironmentOptions
            {
                AdditionalBrowserArguments = "--autoplay-policy=no-user-gesture-required",
            };
            environment = await CoreWebView2Environment.CreateWithOptionsAsync("", profile, options);
            environment.BrowserProcessExited += (_, _) => browserGone.TrySetResult(true);
            await web.EnsureCoreWebView2Async(environment);
        }
        catch (Exception)
        {
            // No WebView2 on this PC, or it would not start.
            if (!gone)
            {
                Say("failed", words.Missing, "", "", "", null);
            }
            return;
        }
        if (gone || web.CoreWebView2 is not { } ready)
        {
            return;
        }
        core = ready;
        ready.Settings.AreDevToolsEnabled = false;
        ready.Settings.AreDefaultContextMenusEnabled = false;
        ready.Settings.AreBrowserAcceleratorKeysEnabled = false;
        ready.Settings.AreHostObjectsAllowed = false;
        ready.Settings.IsStatusBarEnabled = false;
        ready.Settings.IsZoomControlEnabled = false;
        ready.AddWebResourceRequestedFilter("*", CoreWebView2WebResourceContext.All);
        ready.WebResourceRequested += async (_, asked) => await Answer(environment, asked);
        // Only the page's own files load here. A link goes to Windows, and only from a click.
        ready.NavigationStarting += (_, going) =>
        {
            if (going.Uri.StartsWith(YearRecapPage.Site, StringComparison.Ordinal))
            {
                return;
            }
            // Another program's address comes back at LaunchingExternalUriScheme.
            if (going.Uri.StartsWith("http", StringComparison.OrdinalIgnoreCase))
            {
                going.Cancel = true;
                Follow(going.Uri, going.IsUserInitiated);
            }
        };
        ready.NewWindowRequested += (_, wanted) =>
        {
            wanted.Handled = true;
            Follow(wanted.Uri, wanted.IsUserInitiated);
        };
        ready.LaunchingExternalUriScheme += (_, launching) =>
        {
            launching.Cancel = true;
            Follow(launching.Uri, launching.IsUserInitiated);
        };
        ready.DownloadStarting += (_, download) => download.Cancel = true;
        ready.PermissionRequested += (_, asked) => asked.State = CoreWebView2PermissionState.Deny;
        ready.ProcessFailed += (_, failed) =>
        {
            if (Trouble.Ended(failed) && !gone)
            {
                broken = true;
                Plays = false;
                web.Visibility = Visibility.Collapsed;
                wait.Visibility = Visibility.Visible;
                Say("failed", words.Stopped, "", "", "", null);
            }
        };
        ready.WebMessageReceived += async (_, told) => await Hear(ready, told);
        ready.NavigationCompleted += (_, end) =>
        {
            if (gone || Plays || broken)
            {
                // A link that was handed to Windows ends here too, as a page that did not load.
                return;
            }
            if (!end.IsSuccess)
            {
                // Its files are missing or damaged.
                Close();
                return;
            }
            wait.Visibility = Visibility.Collapsed;
            web.Focus(FocusState.Programmatic);
            Plays = true;
        };
        await ready.AddScriptToExecuteOnDocumentCreatedAsync(script);
        ready.Navigate(YearRecapPage.Start);
    }

    private static async Task Answer(CoreWebView2Environment environment, CoreWebView2WebResourceRequestedEventArgs asked)
    {
        var address = asked.Request.Uri;
        if (address.StartsWith("data:", StringComparison.Ordinal) || address.StartsWith("blob:", StringComparison.Ordinal))
        {
            // What the page made itself.
            return;
        }
        var deferral = asked.GetDeferral();
        try
        {
            if (YearRecapPage.File(address) is not { } file)
            {
                asked.Response = environment.CreateWebResourceResponse(null, 404, "Not Found", "");
                return;
            }
            var stream = new InMemoryRandomAccessStream();
            await stream.WriteAsync((await File.ReadAllBytesAsync(file)).AsBuffer());
            stream.Seek(0);
            asked.Response = environment.CreateWebResourceResponse(stream, 200, "OK", YearRecapPage.Headers(file));
        }
        catch (Exception)
        {
            // The file is gone, or the window is. The site exists nowhere else, so the page gets nothing.
        }
        finally
        {
            deferral.Complete();
        }
    }

    private static async void Follow(string address, bool clicked)
    {
        if (!clicked || !Uri.TryCreate(address, UriKind.Absolute, out var link) || !YearRecapPage.Opens(link))
        {
            return;
        }
        try
        {
            // Not Windows' offer to look for an app: the page has a link to the song's own page as well.
            if (link.Scheme == "https"
                || await Launcher.QueryUriSupportAsync(link, LaunchQuerySupportType.Uri) == LaunchQuerySupportStatus.Available)
            {
                await Launcher.LaunchUriAsync(link);
            }
        }
        catch (Exception)
        {
            // Nothing opens it.
        }
    }

    /// <summary>What the page asks for: a picture of itself on the clipboard, or a line kept for next year.</summary>
    private async Task Hear(CoreWebView2 page, CoreWebView2WebMessageReceivedEventArgs told)
    {
        if (!told.Source.StartsWith(YearRecapPage.Site, StringComparison.Ordinal))
        {
            return;
        }
        using var message = JsonDocument.Parse(told.WebMessageAsJson);
        var body = message.RootElement;
        string Text(string name) =>
            body.TryGetProperty(name, out var value) && value.ValueKind == JsonValueKind.String ? value.GetString() ?? "" : "";
        var done = false;
        switch (Text("act"))
        {
            case "image":
                try
                {
                    await RecapPictures.Copy(Convert.FromBase64String(Text("picture")));
                    done = true;
                }
                catch (Exception)
                {
                    // Not a picture, or another program holds the clipboard. The page says so.
                }
                break;
            case "keep":
                send(new { @do = "yearRecap", id = "keep", value = Text("line") });
                done = true;
                break;
        }
        if (!gone && body.TryGetProperty("id", out var id) && id.TryGetInt64(out var number))
        {
            page.PostWebMessageAsJson(JsonSerializer.Serialize(new { id = number, done }));
        }
    }

    public void Close() => _ = Finish();

    /// <summary>The page and its sound end first. Its profile goes once the browser has let go of it.</summary>
    private async Task Finish()
    {
        if (gone)
        {
            return;
        }
        gone = true;
        Plays = false;
        window.AppWindow.Hide();
        leaving();
        var started = core is not null;
        core = null;
        web.Close();
        if (started)
        {
            await Task.WhenAny(browserGone.Task, Task.Delay(TimeSpan.FromSeconds(5)));
        }
        Delete(profile);
        finished = true;
        window.Close();
        closed();
    }

    /// <summary>Profiles left by a window that could not remove its own, as when Pulse was quit.</summary>
    private static void Sweep()
    {
        if (Directory.Exists(Root))
        {
            foreach (var left in Directory.GetDirectories(Root))
            {
                Delete(left);
            }
        }
    }

    private static void Delete(string folder)
    {
        try
        {
            if (Directory.Exists(folder))
            {
                Directory.Delete(folder, true);
            }
        }
        catch (Exception problem) when (problem is IOException or UnauthorizedAccessException)
        {
            // A browser process still holds it; the next sweep takes it.
        }
    }

    // ---- Pictures of the pages, for checking the design

    /// <summary>Some of the pages, each a moment before its end, and one sheet of the letter.</summary>
    public async Task Shoot(string folder)
    {
        var page = core ?? throw new InvalidOperationException("The year in review does not play.");
        for (var tries = 0; await page.ExecuteScriptAsync("typeof demo") != "\"object\""; tries++)
        {
            if (tries == 100)
            {
                throw new InvalidOperationException("The pages of the year in review did not start.");
            }
            await Task.Delay(100);
        }
        // The page and this window can hear each other.
        await page.ExecuteScriptAsync(
            "webkit.messageHandlers.yearRecap.postMessage({ act: 'keep', line: 'Sample' }).then((done) => { globalThis.answered = done; })");
        await Task.Delay(500);
        if (await page.ExecuteScriptAsync("globalThis.answered === true") != "true")
        {
            throw new InvalidOperationException("The year in review had no answer from Pulse.");
        }
        var last = int.Parse(await page.ExecuteScriptAsync("demo.last"));
        foreach (var at in new[] { 0, 1, last / 2, last - 1, last })
        {
            await page.ExecuteScriptAsync($"demo.seek({at}, demo.times[{at}] - .3)");
            await Capture($"year-{at + 1:00}.png");
        }
        await page.ExecuteScriptAsync("demo.letter?.seek(1, 60)");
        await Capture("year-letter.png");

        async Task Capture(string name)
        {
            await Task.Delay(700);
            using var stream = new InMemoryRandomAccessStream();
            await page.CapturePreviewAsync(CoreWebView2CapturePreviewImageFormat.Png, stream);
            stream.Seek(0);
            using var file = File.Create(Path.Combine(folder, name));
            await stream.AsStreamForRead().CopyToAsync(file);
        }
    }
}
