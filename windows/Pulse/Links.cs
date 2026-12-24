using System;
using System.Diagnostics;
using System.IO;
using System.IO.Pipes;
using System.Text;
using System.Threading;
using System.Threading.Tasks;

namespace Pulse;

/// <summary>
/// Windows starts <c>Pulse.exe --link pulse://…</c> for a link (windows/installer/Pulse.iss). A second
/// Pulse hands it to the running one over a pipe that only this user's programs can open. What a link
/// may do is decided by the core; here it is only carried.
/// </summary>
internal static class Links
{
    /// <summary>Longer than any link the core takes.</summary>
    public const int Limit = 512;

    // One for each Windows session, as the mutex in Program.cs is.
    private static string Name
    {
        get
        {
            using var me = Process.GetCurrentProcess();
            return $"Pulse.Windows.Link.{Environment.UserName}.{me.SessionId}";
        }
    }

    public static void HandOver(string link)
    {
        try
        {
            using var pipe = new NamedPipeClientStream(".", Name, PipeDirection.Out, PipeOptions.CurrentUserOnly);
            pipe.Connect(3000);
            var bytes = Encoding.UTF8.GetBytes(link);
            pipe.Write(bytes, 0, bytes.Length);
            pipe.Flush();
        }
        catch (Exception problem) when (problem is IOException or TimeoutException or UnauthorizedAccessException)
        {
            // The link is dropped: the other Pulse is closing or did not answer.
        }
    }

    /// <param name="heard">Given each link, on a thread of its own.</param>
    public static IDisposable Listen(Action<string> heard)
    {
        var over = new CancellationTokenSource();
        var token = over.Token;
        _ = Task.Run(() => Serve(heard, token));
        return new Listening(over);
    }

    private static async Task Serve(Action<string> heard, CancellationToken over)
    {
        while (!over.IsCancellationRequested)
        {
            try
            {
                using var pipe = new NamedPipeServerStream(
                    Name, PipeDirection.In, 1, PipeTransmissionMode.Byte,
                    PipeOptions.Asynchronous | PipeOptions.CurrentUserOnly);
                await pipe.WaitForConnectionAsync(over);
                // One that connects and says nothing must not keep the others out.
                using var patience = CancellationTokenSource.CreateLinkedTokenSource(over);
                patience.CancelAfter(TimeSpan.FromSeconds(2));
                var bytes = new byte[Limit + 1];
                var length = 0;
                int read;
                while (length < bytes.Length
                    && (read = await pipe.ReadAsync(bytes.AsMemory(length), patience.Token)) > 0)
                {
                    length += read;
                }
                if (length <= Limit)
                {
                    heard(Encoding.UTF8.GetString(bytes, 0, length));
                }
            }
            catch (OperationCanceledException)
            {
                // Too slow, or Pulse is closing.
            }
            catch (Exception problem) when (problem is IOException or UnauthorizedAccessException)
            {
                await Task.Delay(1000);
            }
        }
    }

    private sealed class Listening : IDisposable
    {
        private readonly CancellationTokenSource over;

        public Listening(CancellationTokenSource over) => this.over = over;

        public void Dispose()
        {
            over.Cancel();
            over.Dispose();
        }
    }
}
