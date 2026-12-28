using System;
using System.IO;
using System.Text.Json;

namespace Pulse.Settings;

/// <summary>The year in review as the core sends it (core/crates/pulse-shell/src/service/year_recap.rs).</summary>
internal sealed record YearMessage(YearView Year)
{
    /// <summary>How its line begins.</summary>
    public const string Start = "{\"year\":";
}

internal sealed record YearView(
    int Raised,
    string Title,
    string State,
    string Heading,
    string Detail,
    string Button,
    double? Progress,
    string Step,
    string Missing,
    string Stopped,
    string Language,
    string? Kept,
    JsonElement? Story);

/// <summary>
/// The pages of the year in review: the Mac's own files (Sources/Pulse/YearRecap), copied beside this
/// program with the marks and the robots they draw. Nothing is fetched: every request of the page is
/// answered from that folder or refused, and its policy lets it ask for nothing else.
/// </summary>
internal static class YearRecapPage
{
    /// <summary>A name that no site can have.</summary>
    public const string Site = "https://year.pulse.invalid/";

    public const string Start = Site + "posters/index.html";

    private const string Policy =
        "default-src 'none'; script-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data: blob:; connect-src 'self'";

    private static string Folder => Path.Combine(AppContext.BaseDirectory, "YearRecap");

    /// <summary>The file an address names, or null for anything that is not one of the page's.</summary>
    public static string? File(string address)
    {
        if (!address.StartsWith(Site, StringComparison.Ordinal))
        {
            return null;
        }
        var path = Uri.UnescapeDataString(new Uri(address).AbsolutePath).TrimStart('/');
        foreach (var part in path.Split('/'))
        {
            if (part.Length == 0 || part[0] == '.' || part.AsSpan().ContainsAny('\\', ':'))
            {
                return null;
            }
        }
        var file = Path.Combine(Folder, path);
        return System.IO.File.Exists(file) ? file : null;
    }

    public static string Headers(string file)
    {
        var type = Path.GetExtension(file) switch
        {
            ".html" => "text/html; charset=utf-8",
            ".js" => "text/javascript; charset=utf-8",
            ".css" => "text/css; charset=utf-8",
            ".json" => "application/json",
            ".svg" => "image/svg+xml",
            ".png" => "image/png",
            _ => "application/octet-stream",
        };
        return $"Content-Type: {type}\r\nContent-Security-Policy: {Policy}";
    }

    /// <summary>
    /// Runs before the page's first script. It hands the page its year, and answers it where the pages look
    /// for the app: they were written for the Mac's web view, and here its message handler is made of
    /// WebView2's.
    /// </summary>
    public static string Script(JsonElement story, string language, string? kept) =>
        "globalThis.PULSE_YEAR = Object.assign(" + story.GetRawText() + ", "
        + JsonSerializer.Serialize(new { language, kept }) + ");" + """
        (() => {
          const waiting = new Map(); let last = 0;
          chrome.webview.addEventListener("message", ({ data }) => { waiting.get(data.id)?.(data.done); waiting.delete(data.id); });
          const postMessage = (body) => new Promise((done) => { waiting.set(++last, done); chrome.webview.postMessage({ ...body, id: last }); });
          globalThis.webkit = { messageHandlers: { yearRecap: { postMessage } } };
        })();
        """;

    /// <summary>Whether a link in the letter may be handed to Windows: a web page, or a music app it names.</summary>
    public static bool Opens(Uri link) => link.Scheme is "https" or "orpheus" or "music";
}
