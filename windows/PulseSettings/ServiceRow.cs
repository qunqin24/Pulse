using System;
using System.Linq;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Windows.System;

namespace Pulse.Settings;

/// <summary>One provider: its switch, and what it needs from the user once it is on.</summary>
internal sealed class ServiceRow
{
    /// <summary>The width of an expander's arrow, so that all the switches are in one line.</summary>
    private const double Arrow = 44;

    private readonly Action<object> send;
    private Service service;
    private Choice choice;
    private ComboBox? sites;
    private string site = "";
    private string built = "";
    private bool unfolded;
    private string keyDraft = "";
    private string? addressDraft;

    public Border Element { get; } = new();

    public string Id => service.Id;

    public ServiceRow(Picture told, Service service, Action<object> send)
    {
        this.send = send;
        this.service = service;
        choice = new Choice(service.Enabled, Switch);
        Tell(told, service);
    }

    public bool Matches(string search) => service.Name.Contains(search, StringComparison.CurrentCultureIgnoreCase);

    /// <summary>A field in use must stay, so the row is only built again when it has to look different.</summary>
    public void Tell(Picture told, Service now)
    {
        service = now;
        var wanted = string.Join(
            '\n', told.Language, Unfolds, now.Enabled, now.Name, now.Detected, now.Note, now.Saved, now.Address);
        if (wanted != built)
        {
            built = wanted;
            var focused = choice.Toggle.FocusState;
            choice = new Choice(now.Enabled, Switch);
            choice.Name(now.Name);
            Build(told);
            if (focused != FocusState.Unfocused)
            {
                var toggle = choice.Toggle;
                toggle.Loaded += (_, _) => toggle.Focus(focused);
            }
        }
        choice.Tell(now.Enabled);
        TellSite();
    }

    private bool Unfolds => service.Enabled && (service.Needs != "login" || service.Sites.Count > 1);

    private void Switch(bool on)
    {
        // What is missing is asked for at once.
        unfolded = on && service.Saved is null && service.Needs != "login";
        send(new { @do = "enable", id = service.Id, on });
    }

    private void Build(Picture told)
    {
        sites = null;
        var icon = Marks.Draw(service.Icon, 20);
        if (!Unfolds)
        {
            var note = service.Enabled && service.Needs == "login" ? service.Note : service.Detected;
            Element.Child = Parts.Card(
                Parts.Line(icon, service.Name, note, choice.Toggle), new Thickness(16, 12, 16 + Arrow, 12));
            return;
        }
        var line = Parts.Line(icon, service.Name, service.Saved ?? service.Detected, choice.Toggle);
        line.Padding = new Thickness(0, 12, 0, 12);
        var row = new Expander
        {
            Header = line,
            Content = Details(told),
            IsExpanded = unfolded,
            MinHeight = 64,
            HorizontalAlignment = HorizontalAlignment.Stretch,
            HorizontalContentAlignment = HorizontalAlignment.Stretch,
        };
        AutomationProperties.SetName(row, service.Name);
        row.Expanding += (_, _) => unfolded = true;
        row.Collapsed += (_, _) => unfolded = false;
        Element.Child = row;
    }

    private StackPanel Details(Picture told)
    {
        var parts = new StackPanel { Spacing = 12, Margin = new Thickness(36, 0, 0, 0) };
        if (service.Sites.Count > 1)
        {
            sites = new ComboBox { Header = told.Label("Site"), MinWidth = 200 };
            foreach (var choice in service.Sites)
            {
                sites.Items.Add(new ComboBoxItem { Content = choice.Name, Tag = choice.Id });
            }
            TellSite();
            sites.SelectionChanged += (_, _) =>
            {
                if (sites?.SelectedItem is ComboBoxItem { Tag: string chosen } && chosen != site)
                {
                    site = chosen;
                    send(new { @do = "site", id = service.Id, value = chosen });
                }
            };
            parts.Children.Add(sites);
        }
        if (service.Needs == "login")
        {
            parts.Children.Add(Parts.Text(service.Note, "Note"));
            return parts;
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
            Header = told.Label(service.Needs == "cookie" ? "Cookie" : "API key"),
            Password = keyDraft,
        };
        parts.Children.Add(key);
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

    private void TellSite()
    {
        site = service.Site ?? "";
        if (sites is not null)
        {
            sites.SelectedItem = sites.Items.OfType<ComboBoxItem>().FirstOrDefault(item => (string)item.Tag == site);
        }
    }
}
