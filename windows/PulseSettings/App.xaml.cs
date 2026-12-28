using System;
using System.Diagnostics;
using System.IO;
using System.IO.Pipes;
using System.Text.Json;
using System.Threading.Channels;
using System.Threading.Tasks;
using Microsoft.UI.Dispatching;
using Microsoft.UI.Xaml;

namespace Pulse.Settings;

/// <summary>
/// The settings window, a program that Pulse starts (windows/Pulse/SettingsLink.cs). It keeps nothing: it
/// draws the picture Pulse sends, sends commands back, and ends when Pulse does.
/// </summary>
public partial class App : Application
{
    private static readonly JsonSerializerOptions Json = new(JsonSerializerDefaults.Web);

    private readonly Channel<byte[]> outgoing = Channel.CreateUnbounded<byte[]>();
    private SettingsWindow? window;

    public App()
    {
        if (After("--shots") is { } folder)
        {
            Trouble.Folder = folder;
        }
        UnhandledException += (_, trouble) => Trouble.End("running", trouble.Exception);
        Trouble.Watch("reading App.xaml", InitializeComponent);
    }

    protected override void OnLaunched(LaunchActivatedEventArgs launch) => Trouble.Watch("opening", Begin);

    private void Begin()
    {
        if (After("--pipe") is not { } name)
        {
            // Opened by hand. Pulse is one folder up, and shows itself when it is already running.
            StartPulse();
            Exit();
            return;
        }
        window = new SettingsWindow(
            command => outgoing.Writer.TryWrite(JsonSerializer.SerializeToUtf8Bytes(command, command.GetType())),
            After("--shots"),
            Array.IndexOf(Environment.GetCommandLineArgs(), Lines.Quiet) >= 0,
            // The program goes on for a moment, in which Pulse may still send a picture. WinUI throws when a
            // closed window is changed.
            () => window = null);
        var queue = DispatcherQueue.GetForCurrentThread();
        _ = Task.Run(async () =>
        {
            try
            {
                using var pipe = new NamedPipeClientStream(
                    ".", name, PipeDirection.InOut, PipeOptions.Asynchronous | PipeOptions.CurrentUserOnly);
                await pipe.ConnectAsync(5000);
                await Lines.Carry(pipe, outgoing.Reader, line => Hear(queue, line));
            }
            catch (Exception problem) when (problem is IOException or TimeoutException or UnauthorizedAccessException)
            {
                // Pulse is gone.
            }
            queue.TryEnqueue(() => Exit());
        });
    }

    private void Hear(DispatcherQueue queue, string line)
    {
        if (line == Lines.Front)
        {
            queue.TryEnqueue(() => Trouble.Watch("coming forward", () => window?.ComeForward()));
        }
        else if (line.StartsWith(Lines.Detail, StringComparison.Ordinal))
        {
            if (JsonSerializer.Deserialize<PageDetail>(line, Json) is { } detail)
            {
                queue.TryEnqueue(() => Trouble.Watch("drawing", () => window?.Tell(detail)));
            }
        }
        else if (line.StartsWith(SpendMessage.Start, StringComparison.Ordinal))
        {
            if (JsonSerializer.Deserialize<SpendMessage>(line, Json) is { } page)
            {
                queue.TryEnqueue(() => Trouble.Watch("drawing the Token spend page", () => window?.Tell(page.Spend)));
            }
        }
        else if (line.StartsWith(RecapMessage.Start, StringComparison.Ordinal))
        {
            if (JsonSerializer.Deserialize<RecapMessage>(line, Json) is { } page)
            {
                queue.TryEnqueue(() => Trouble.Watch("drawing the recap", () => window?.Tell(page.Recap)));
            }
        }
        else if (line.StartsWith(YearMessage.Start, StringComparison.Ordinal))
        {
            if (JsonSerializer.Deserialize<YearMessage>(line, Json) is { } page)
            {
                queue.TryEnqueue(() => Trouble.Watch("drawing the year in review", () => window?.Tell(page.Year)));
            }
        }
        else if (line.StartsWith(SetupMessage.Start, StringComparison.Ordinal))
        {
            if (JsonSerializer.Deserialize<SetupMessage>(line, Json) is { } page)
            {
                queue.TryEnqueue(() => Trouble.Watch("drawing the first-run window", () => window?.Tell(page.Setup)));
            }
        }
        else if (JsonSerializer.Deserialize<Picture>(line, Json) is { } told)
        {
            queue.TryEnqueue(() => Trouble.Watch("drawing", () => window?.Tell(told)));
        }
    }

    private static void StartPulse()
    {
        var pulse = Path.GetFullPath(Path.Combine(AppContext.BaseDirectory, "..", "Pulse.exe"));
        if (File.Exists(pulse))
        {
            Process.Start(new ProcessStartInfo(pulse) { UseShellExecute = false })?.Dispose();
        }
    }

    private static string? After(string name)
    {
        var arguments = Environment.GetCommandLineArgs();
        var at = Array.IndexOf(arguments, name);
        return at >= 0 && at + 1 < arguments.Length ? arguments[at + 1] : null;
    }
}
