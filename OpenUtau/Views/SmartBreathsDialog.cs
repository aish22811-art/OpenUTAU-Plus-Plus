using System;
using System.Linq;
using Avalonia;
using Avalonia.Controls;
using Avalonia.Layout;
using Avalonia.Media;
using Avalonia.Styling;
using OpenUtau.Core;
using OpenUtau.Core.Breaths;
using OpenUtau.Core.Ustx;

namespace OpenUtau.App.Views {
    /// <summary>
    /// Breath settings for one track. Changes show in the piano roll at once;
    /// closing the box records them as a single undo step.
    /// </summary>
    public class SmartBreathsDialog : Window {
        public SmartBreathsDialog(UTrack track) {
            Title = $"Smart Breaths - {track.TrackName}";
            Width = 280;
            SizeToContent = SizeToContent.Height;
            CanResize = false;
            WindowStartupLocation = WindowStartupLocation.CenterOwner;
            RequestedThemeVariant = ThemeVariant.Dark;
            Background = new SolidColorBrush(Color.Parse("#1F2028"));

            var before = (voice: track.BreathVoice, frequency: track.BreathFrequency, strength: track.BreathStrength);
            var choices = new[] { "Female", "Male" }
                .SelectMany(v => TrackBreaths.Frequencies.Select(f => $"{v} - {f}"))
                .ToArray();
            string current = $"{(before.voice == "" ? "Female" : before.voice)} - {before.frequency}";

            var enabled = new CheckBox { Content = "BREATH", IsChecked = before.voice != "" };
            var choice = new ComboBox {
                ItemsSource = choices,
                SelectedIndex = Math.Max(0, Array.IndexOf(choices, current)),
                HorizontalAlignment = HorizontalAlignment.Stretch,
            };
            var strength = new Slider {
                Minimum = 0, Maximum = 10, Value = before.strength,
                TickFrequency = 1, IsSnapToTickEnabled = true,
            };
            var number = new TextBlock { HorizontalAlignment = HorizontalAlignment.Center };
            void Apply() {
                var parts = ((string)choice.SelectedItem!).Split(" - ");
                bool on = enabled.IsChecked == true;
                track.BreathVoice = on ? parts[0] : "";
                track.BreathFrequency = parts[1];
                track.BreathStrength = (int)Math.Round(strength.Value);
                number.Text = $"{track.BreathStrength}";
                choice.IsEnabled = strength.IsEnabled = on;
                TrackBreaths.NotifyChanged();
            }
            Apply();
            enabled.IsCheckedChanged += (_, __) => Apply();
            choice.SelectionChanged += (_, __) => Apply();
            strength.ValueChanged += (_, __) => Apply();

            var softHard = new Grid { ColumnDefinitions = new ColumnDefinitions("Auto,*,Auto") };
            var soft = new TextBlock { Text = "SOFT", VerticalAlignment = VerticalAlignment.Center };
            var hard = new TextBlock { Text = "HARD", VerticalAlignment = VerticalAlignment.Center };
            Grid.SetColumn(strength, 1);
            Grid.SetColumn(hard, 2);
            softHard.Children.Add(soft);
            softHard.Children.Add(strength);
            softHard.Children.Add(hard);

            KeyDown += (_, e) => {
                if (e.Key == Avalonia.Input.Key.Escape) {
                    Close();
                }
            };
            Closed += (_, __) => {
                var after = (voice: track.BreathVoice, frequency: track.BreathFrequency, strength: track.BreathStrength);
                track.BreathVoice = before.voice;
                track.BreathFrequency = before.frequency;
                track.BreathStrength = before.strength;
                if (after != before) {
                    DocManager.Inst.StartUndoGroup("command.track.setting");
                    DocManager.Inst.ExecuteCmd(new ChangeTrackBreathCommand(
                        DocManager.Inst.Project, track, after.voice, after.frequency, after.strength));
                    DocManager.Inst.EndUndoGroup();
                }
            };

            var panel = new StackPanel { Margin = new Thickness(14, 10), Spacing = 6 };
            panel.Children.Add(enabled);
            panel.Children.Add(choice);
            panel.Children.Add(new TextBlock { Text = "EXHALATION", Margin = new Thickness(0, 8, 0, 0) });
            panel.Children.Add(softHard);
            panel.Children.Add(number);
            Content = panel;
        }
    }
}
