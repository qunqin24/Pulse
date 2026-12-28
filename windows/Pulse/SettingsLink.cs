using System;
using System.ComponentModel;
using System.Diagnostics;
using System.IO;
using System.IO.Pipes;
using System.Text;
using System.Threading;
using System.Threading.Channels;
using System.Threading.Tasks;
using System.Windows.Threading;

namespace Pulse;

/// <summary>
/// The settings window is a program of its own (windows/PulseSettings), started when it is wanted: WinUI 3
/// takes memory that Pulse should not hold all day. Only this user's programs can open the pipe
/// between them, and its name is new each time.
/// </summary>
internal sealed class SettingsLink
{
    private readonly Core core;
    private readonly Dispatcher dispatcher;
    private readonly Action failed;
    private byte[]? latest;
    private Process? process;
    private Channel<byte[]>? outgoing;
    private long asked;

    /// <param name="failed">The window could not be started, or broke.</param>
    public SettingsLink(Core core, Dispatcher dispatcher, Action failed)
    {
        this.core = core;
        this.dispatcher = dispatcher;
        this.failed = failed;
        // Not kept, as the picture is: a window that opens later asks for it.
        core.Spend = page => dispatcher.BeginInvoke(new Action(() => outgoing?.Writer.TryWrite(page)));
    }

    /// <summary>The settings program is up: its settings, a recap, the year in review or a sign-in window.</summary>
    public bool Running => process is not null;

    public void Tell(byte[] picture)
    {
        latest = picture;
        outgoing?.Writer.TryWrite(picture);
    }

    /// <summary>What only the open page shows. A window that opens later asks for its own.</summary>
    public void Pass(byte[] detail) => outgoing?.Writer.TryWrite(detail);

    public void Open()
    {
        if (process is { } running)
        {
            Native.LetForward(running.Id);
            asked = Environment.TickCount64;
            outgoing?.Writer.TryWrite(Encoding.UTF8.GetBytes(Lines.Front));
            return;
        }
        Start(null, null);
    }

    /// <summary>The first-run window, without the settings when they are not open.</summary>
    public void Setup()
    {
        Alone();
        if (process is not null)
        {
            core.Setup();
        }
    }

    /// <summary>Plays the year in review, without the settings when they are not open.</summary>
    public void Play()
    {
        Alone();
        if (process is not null)
        {
            core.YearRecap();
        }
    }

    /// <summary>The program running, for a window of its own beside the settings.</summary>
    private void Alone()
    {
        if (process is { } running)
        {
            Native.LetForward(running.Id);
        }
        else
        {
            Start(null, null, quiet: true);
        }
    }

    /// <summary>Saves pictures of the settings pages, for checking the design.</summary>
    /// <param name="ended">Told whether the window ran and ended without trouble.</param>
    public void Shoot(string folder, Action<bool> ended) => Start(folder, ended);

    private void Start(string? shots, Action<bool>? ended, bool quiet = false)
    {
        var name = "Pulse.Settings." + Guid.NewGuid().ToString("N");
        var pipe = new NamedPipeServerStream(
            name, PipeDirection.InOut, 1, PipeTransmissionMode.Byte, PipeOptions.Asynchronous | PipeOptions.CurrentUserOnly);
        var start = new ProcessStartInfo(Path.Combine(AppContext.BaseDirectory, "Settings", "PulseSettings.exe"))
        {
            UseShellExecute = false,
        };
        start.ArgumentList.Add("--pipe");
        start.ArgumentList.Add(name);
        if (shots is not null)
        {
            start.ArgumentList.Add("--shots");
            start.ArgumentList.Add(shots);
        }
        if (quiet)
        {
            start.ArgumentList.Add(Lines.Quiet);
        }
        Process? started = null;
        try
        {
            started = Process.Start(start);
        }
        catch (Win32Exception)
        {
            // Said below.
        }
        if (started is null)
        {
            pipe.Dispose();
            if (ended is not null)
            {
                ended(false);
            }
            else
            {
                failed();
            }
            return;
        }
        Native.LetForward(started.Id);
        process = started;
        outgoing = Channel.CreateUnbounded<byte[]>(new UnboundedChannelOptions { SingleReader = true });
        if (latest is not null)
        {
            outgoing.Writer.TryWrite(latest);
        }
        _ = Serve(pipe, outgoing, started, ended);
    }

    /// <summary>Begun on the window's thread, and comes back to it after each wait.</summary>
    private async Task Serve(NamedPipeServerStream pipe, Channel<byte[]> channel, Process started, Action<bool>? ended)
    {
        var exit = started.WaitForExitAsync();
        using (var over = new CancellationTokenSource())
        {
            try
            {
                var join = pipe.WaitForConnectionAsync(over.Token);
                if (await Task.WhenAny(join, exit) == join)
                {
                    await join;
                    await Lines.Carry(pipe, channel.Reader, line => dispatcher.BeginInvoke(new Action(() => core.Send(line))));
                }
            }
            catch (IOException)
            {
                // It was closed in the middle of a line.
            }
            over.Cancel();
        }
        channel.Writer.TryComplete();
        pipe.Dispose();
        await exit;
        process = null;
        outgoing = null;
        core.Unwatch();
        core.NothingIsRecorded();
        core.Send("""{"do":"spend","id":"close"}""");
        core.Send("""{"do":"recap","id":"close"}""");
        core.Send("""{"do":"yearRecap","id":"close"}""");
        core.Send("""{"do":"setup","id":"close"}""");
        core.Send("""{"do":"star","id":"close"}""");
        var broke = started.ExitCode != 0;
        started.Dispose();
        if (ended is null && !broke && asked != 0 && Environment.TickCount64 - asked < 1500)
        {
            // It was already closing when it was asked to come forward.
            asked = 0;
            Start(null, null);
            return;
        }
        if (ended is not null)
        {
            // Nobody is there to close a message.
            ended(!broke);
        }
        else if (broke)
        {
            failed();
        }
    }
}
