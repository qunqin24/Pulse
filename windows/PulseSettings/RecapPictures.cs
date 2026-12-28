using System;
using System.Collections.Generic;
using System.IO;
using System.Runtime.InteropServices.WindowsRuntime;
using System.Threading.Tasks;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Media.Imaging;
using Windows.ApplicationModel.DataTransfer;
using Windows.Graphics.Imaging;
using Windows.Storage;
using Windows.Storage.Pickers;
using Windows.Storage.Streams;

namespace Pulse.Settings;

/// <summary>A drawn card, as pixels.</summary>
internal sealed record RecapPicture(byte[] Pixels, int Width, int Height);

/// <summary>Cards as PNG files of 1080 × 1920, and on the clipboard. A picture holds the card alone.</summary>
internal static class RecapPictures
{
    public static async Task<RecapPicture> Draw(FrameworkElement card)
    {
        // Drawn at the screen's scale, so as large as the card or larger; the encoder brings it to the
        // card's own size.
        var bitmap = new RenderTargetBitmap();
        await bitmap.RenderAsync(card);
        var pixels = (await bitmap.GetPixelsAsync()).ToArray();
        return new RecapPicture(pixels, bitmap.PixelWidth, bitmap.PixelHeight);
    }

    private static async Task Encode(RecapPicture picture, IRandomAccessStream stream)
    {
        var encoder = await BitmapEncoder.CreateAsync(BitmapEncoder.PngEncoderId, stream);
        encoder.SetPixelData(
            BitmapPixelFormat.Bgra8, BitmapAlphaMode.Premultiplied,
            (uint)picture.Width, (uint)picture.Height, 96, 96, picture.Pixels);
        encoder.BitmapTransform.ScaledWidth = (uint)RecapCards.Width;
        encoder.BitmapTransform.ScaledHeight = (uint)RecapCards.Height;
        encoder.BitmapTransform.InterpolationMode = BitmapInterpolationMode.Fant;
        await encoder.FlushAsync();
    }

    private static async Task Write(StorageFile file, RecapPicture picture)
    {
        using var stream = await file.OpenAsync(FileAccessMode.ReadWrite);
        stream.Size = 0;
        await Encode(picture, stream);
    }

    public static async Task Write(StorageFolder folder, string name, RecapPicture picture)
    {
        var file = await folder.CreateFileAsync(name, CreationCollisionOption.ReplaceExisting);
        await Write(file, picture);
    }

    /// <summary>For the pictures of the design, at a path.</summary>
    public static async Task Write(string path, RecapPicture picture)
    {
        using var stream = new InMemoryRandomAccessStream();
        await Encode(picture, stream);
        stream.Seek(0);
        using var file = File.Create(path);
        await stream.AsStreamForRead().CopyToAsync(file);
    }

    private static void Own(Window window, object picker) => WinRT.Interop.InitializeWithWindow.Initialize(
        picker, WinRT.Interop.WindowNative.GetWindowHandle(window));

    /// <returns>False when the dialog was cancelled.</returns>
    public static async Task<bool> Save(Window window, RecapCard card, RecapPicture picture)
    {
        var picker = new FileSavePicker
        {
            SuggestedStartLocation = PickerLocationId.PicturesLibrary,
            SuggestedFileName = Path.GetFileNameWithoutExtension(card.File),
        };
        picker.FileTypeChoices.Add("PNG", new List<string> { ".png" });
        Own(window, picker);
        if (await picker.PickSaveFileAsync() is not { } file)
        {
            return false;
        }
        await Write(file, picture);
        return true;
    }

    public static async Task<StorageFolder?> Folder(Window window)
    {
        var picker = new FolderPicker { SuggestedStartLocation = PickerLocationId.PicturesLibrary };
        picker.FileTypeFilter.Add("*");
        Own(window, picker);
        return await picker.PickSingleFolderAsync();
    }

    public static Task Copy(RecapPicture picture) => Copy(stream => Encode(picture, stream));

    /// <summary>A picture that is a PNG already.</summary>
    public static Task Copy(byte[] png) => Copy(async stream =>
    {
        await stream.WriteAsync(png.AsBuffer());
        stream.Seek(0);
        // Refuses what is not a picture before the clipboard is emptied for it.
        await BitmapDecoder.CreateAsync(stream);
    });

    private static async Task Copy(Func<IRandomAccessStream, Task> write)
    {
        // Not closed here: the clipboard reads it when it takes the content over.
        var stream = new InMemoryRandomAccessStream();
        await write(stream);
        stream.Seek(0);
        var content = new DataPackage();
        content.SetBitmap(RandomAccessStreamReference.CreateFromStream(stream));
        Clipboard.SetContent(content);
        // So that it is still there when the window has gone.
        Clipboard.Flush();
    }
}
