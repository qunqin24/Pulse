using System;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Windows.System;

namespace Pulse.Settings;

/// <summary>One account of a provider: its settings, the key, address or cookie it needs once it is on, and signing in.</summary>
internal sealed class ProviderPage
{
    private readonly Action<object> send;
    private readonly SectionList settings;
    private readonly StackPanel connection = new() { Spacing = 4 };
    private readonly SectionList accounts;
    private readonly TextBlock title;
    private Service service;
    private string built = "";
    private string keyDraft = "";
    private string? addressDraft;
    private PasswordBox? keyField;
    private TextBox? addressField;

    public Grid Element { get; }

    /// <summary>The usage curve, the diagnostics and the service's status.</summary>
    public InsightSections Insight { get; }

    /// <param name="watch">What the page wants to be told has changed.</param>
    public ProviderPage(Service service, Action<object> send, Action watch)
    {
        this.send = send;
        this.service = service;
        settings = new SectionList(send);
        accounts = new SectionList(send);
        title = Parts.Text(service.Name, "TitleTextBlockStyle");
        var head = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 12 };
        head.Children.Add(Marks.Draw(service.Icon, 28));
        head.Children.Add(title);
        Insight = new InsightSections(service.Id, send, Focus, watch);
        Element = Parts.Page(head, settings.Element, connection, Insight.Element, accounts.Element);
    }

    private void Focus(string field)
    {
        Control? wanted = field == "editAddress" ? addressField : keyField;
        wanted?.Focus(FocusState.Programmatic);
    }

    /// <summary>A field in use must stay, so the connection is only built again when it has to look different.</summary>
    public void Tell(Picture told, Service now)
    {
        service = now;
        title.Text = now.Name;
        settings.Tell(new[] { new Section(null, now.Rows) });
        accounts.Tell(now.Groups);
        var wanted = string.Join('\n', told.Language, now.Enabled, now.Needs, now.Note, now.Saved, now.Address, now.Web?.Url);
        if (wanted == built)
        {
            return;
        }
        built = wanted;
        connection.Children.Clear();
        (keyField, addressField) = (null, null);
        // Where Pulse signs in itself there is nothing to type, nor for an extension's program.
        if (now.Enabled && now.Needs is not ("signIn" or "extension"))
        {
            connection.Children.Add(Parts.Heading(told.Label("Connection")));
            connection.Children.Add(Parts.Card(Details(told), new Thickness(16)));
        }
    }

    private StackPanel Details(Picture told)
    {
        var parts = new StackPanel { Spacing = 12 };
        if (service.Needs == "login")
        {
            parts.Children.Add(Parts.Text(service.Note, "Note"));
            return parts;
        }
        if (service.Saved is not null)
        {
            parts.Children.Add(Parts.Text(service.Saved, "BodyTextBlockStyle"));
        }

        if (service.Web is { } offer)
        {
            var signIn = new Button { Content = offer.Button };
            signIn.Click += (_, _) =>
            {
                if (service.Web is { } now)
                {
                    SignInWindow.Show(now, service.Id, send);
                }
            };
            parts.Children.Add(signIn);
            parts.Children.Add(Parts.Text(offer.Note, "Note"));
        }

        TextBox? address = null;
        if (service.Needs == "keyAndAddress")
        {
            address = new TextBox
            {
                Header = told.Label("Server address"),
                Text = addressDraft ?? service.Address,
                IsSpellCheckEnabled = false,
            };
            parts.Children.Add(address);
        }
        var key = new PasswordBox
        {
            Header = service.KeyName,
            Password = keyDraft,
        };
        parts.Children.Add(key);
        (keyField, addressField) = (key, address);
        parts.Children.Add(Parts.Text(
            service.Saved is null ? service.Note : told.Label("Paste a new one to replace what is saved."), "Note"));

        var save = new Button { Content = told.Label("Save"), Style = Parts.Look("AccentButtonStyle") };

        bool Changed() => key.Password.Trim() != "" || (address is not null && address.Text.Trim() != service.Address);

        void Save()
        {
            if (address is not null && address.Text.Trim() != service.Address)
            {
                send(new { @do = "address", id = service.Id, value = address.Text });
            }
            if (key.Password.Trim() != "")
            {
                send(new { @do = "key", id = service.Id, value = key.Password });
            }
            addressDraft = null;
            key.Password = "";
            save.IsEnabled = false;
        }

        save.IsEnabled = Changed();
        if (address is not null)
        {
            address.TextChanged += (_, _) =>
            {
                addressDraft = address.Text;
                save.IsEnabled = Changed();
            };
        }
        key.PasswordChanged += (_, _) =>
        {
            keyDraft = key.Password;
            save.IsEnabled = Changed();
        };
        key.KeyDown += (_, pressed) =>
        {
            if (pressed.Key == VirtualKey.Enter && Changed())
            {
                pressed.Handled = true;
                Save();
            }
        };
        save.Click += (_, _) => Save();

        var buttons = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 8 };
        buttons.Children.Add(save);
        if (service.Saved is not null)
        {
            var remove = new Button { Content = told.Label("Remove") };
            remove.Click += (_, _) => send(new { @do = "key", id = service.Id, value = "" });
            buttons.Children.Add(remove);
        }
        parts.Children.Add(buttons);
        return parts;
    }
}
