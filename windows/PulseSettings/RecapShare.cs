using System;
using System.IO;
using System.Runtime.InteropServices;
using System.Threading.Tasks;
using Microsoft.UI.Xaml;
using Windows.ApplicationModel.DataTransfer;
using Windows.Storage;
using Windows.Storage.Streams;

namespace Pulse.Settings;

/// <summary>The share sheet of a window that is not a UWP view, which is asked for by the window's
/// handle.</summary>
[ComImport]
[Guid("3A3DCD6C-3EAB-43DC-BCDE-45671CE800C8")]
[InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
internal interface IDataTransferManagerInterop
{
    IntPtr GetForWindow([In] IntPtr appWindow, [In] ref Guid riid);

    void ShowShareUIForWindow(IntPtr appWindow);
}

/// <summary>
/// A card handed to the Windows share sheet, as a PNG file and as a picture. Each share writes its own
/// folder under the temporary folder, since the program it went to may still be reading it when the next
/// is made; all of them go when the recap window closes.
/// </summary>
internal sealed class RecapShare
{
    private static readonly string Root = Path.Combine(Path.GetTempPath(), "Pulse Recap");
    private readonly Window window;
    private DataTransferManager? manager;
    private StorageFile? file;
    private string title = "";

    public RecapShare(Window window) => this.window = window;

    public static bool Supported => DataTransferManager.IsSupported();

    /// <param name="title">The share sheet refuses content without one.</param>
    /// <param name="name">The name the picture would be saved under.</param>
    public async Task Show(string title, string name, RecapPicture picture)
    {
        var folder = Path.Combine(Root, Guid.NewGuid().ToString("N"));
        Directory.CreateDirectory(folder);
        var path = Path.Combine(folder, name);
        await RecapPictures.Write(path, picture);
        file = await StorageFile.GetFileFromPathAsync(path);
        this.title = title;

        var handle = WinRT.Interop.WindowNative.GetWindowHandle(window);
        var interop = DataTransferManager.As<IDataTransferManagerInterop>();
        if (manager is null)
        {
            // The IID of IDataTransferManager.
            var iid = new Guid("A5CAEE9B-8708-49D1-8D36-67D25A8DA00C");
            manager = WinRT.MarshalInterface<DataTransferManager>.FromAbi(interop.GetForWindow(handle, ref iid));
            manager.DataRequested += Give;
        }
        interop.ShowShareUIForWindow(handle);
    }

    private void Give(DataTransferManager sender, DataRequestedEventArgs asked)
    {
        if (file is not { } card)
        {
            return;
        }
        var data = asked.Request.Data;
        data.Properties.Title = title;
        data.SetStorageItems(new IStorageItem[] { card });
        data.SetBitmap(RandomAccessStreamReference.CreateFromFile(card));
    }

    public static void Forget()
    {
        try
        {
            if (Directory.Exists(Root))
            {
                Directory.Delete(Root, true);
            }
        }
        catch (Exception problem) when (problem is IOException or UnauthorizedAccessException)
        {
            // Held by the program it was shared with; Windows clears the temporary folder itself.
        }
    }
}
