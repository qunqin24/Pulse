using System;
using System.IO;
using System.Text;
using System.Threading.Channels;
using System.Threading.Tasks;

namespace Pulse;

/// <summary>
/// What Pulse and its settings window say to each other: one line of JSON at a time. Pulse sends the
/// picture as the core made it, or <see cref="Front"/>; the settings window sends commands for the core.
/// </summary>
internal static class Lines
{
    /// <summary>Asks a settings window that is already open to come forward.</summary>
    public const string Front = "front";

    /// <summary>Starts the program for the year in review alone: the settings stay hidden until asked for.</summary>
    public const string Quiet = "--quiet";

    /// <summary>
    /// How a message about the open page begins, which is not the picture (core/crates/pulse-shell/src/detail.rs).
    /// </summary>
    public const string Detail = "{\"detail\":";

    /// <summary>Carries both directions until either side ends.</summary>
    /// <param name="incoming">Called on any thread.</param>
    public static async Task Carry(Stream stream, ChannelReader<byte[]> outgoing, Action<string> incoming)
    {
        await (await Task.WhenAny(Read(), Write()).ConfigureAwait(false)).ConfigureAwait(false);

        async Task Read()
        {
            using var reader = new StreamReader(stream, new UTF8Encoding(false), false, 4096, leaveOpen: true);
            while (await reader.ReadLineAsync().ConfigureAwait(false) is { } line)
            {
                incoming(line);
            }
        }

        async Task Write()
        {
            var end = new[] { (byte)'\n' };
            await foreach (var text in outgoing.ReadAllAsync().ConfigureAwait(false))
            {
                await stream.WriteAsync(text).ConfigureAwait(false);
                await stream.WriteAsync(end).ConfigureAwait(false);
            }
        }
    }
}
