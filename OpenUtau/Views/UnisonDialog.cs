using System;
using Avalonia;
using Avalonia.Controls;
using Avalonia.Media;
using Avalonia.Styling;
using OpenUtau.App.Controls;
using OpenUtau.Core;
using OpenUtau.Core.SignalChain;
using OpenUtau.Core.Ustx;

namespace OpenUtau.App.Views {
    /// <summary>
    /// Singers and spacing for one track. Changes are heard live while playing;
    /// closing the box records them as a single undo step.
    /// </summary>
    public class UnisonDialog : Window {
        public UnisonDialog(UTrack track) {
            Title = $"{ThemeManager.GetString("tracks.unison")} - {track.TrackName}";
            Width = 250;
            RequestedThemeVariant = ThemeVariant.Dark;
            Background = new SolidColorBrush(Color.Parse("#1F2028"));
            SizeToContent = SizeToContent.Height;
            CanResize = false;
            WindowStartupLocation = WindowStartupLocation.CenterOwner;

            int oldCount = track.UnisonCount;
            double oldSpacing = track.UnisonSpacing;
            var stage = new UnisonStage();
            var count = new Slider {
                Minimum = UnisonSource.MinCount, Maximum = UnisonSource.MaxCount,
                Value = oldCount, TickFrequency = 1, IsSnapToTickEnabled = true,
            };
            var spacing = new Slider {
                Minimum = 0, Maximum = UnisonSource.MaxSpacing,
                Value = oldSpacing, TickFrequency = 0.05, IsSnapToTickEnabled = true,
            };
            void Apply() {
                track.UnisonCount = (int)Math.Round(count.Value);
                track.UnisonSpacing = Math.Round(spacing.Value, 2);
                ToolTip.SetTip(count, $"{track.UnisonCount}");
                ToolTip.SetTip(spacing, $"{track.UnisonSpacing:0.00} m");
                stage.Update(track.UnisonCount, track.UnisonSpacing);
            }
            count.ValueChanged += (_, __) => Apply();
            spacing.ValueChanged += (_, __) => Apply();
            Apply();

            KeyDown += (_, e) => {
                if (e.Key == Avalonia.Input.Key.Escape) {
                    Close();
                }
            };
            Closed += (_, __) => {
                int newCount = track.UnisonCount;
                double newSpacing = track.UnisonSpacing;
                track.UnisonCount = oldCount;
                track.UnisonSpacing = oldSpacing;
                if (newCount != oldCount || newSpacing != oldSpacing) {
                    DocManager.Inst.StartUndoGroup("command.track.setting");
                    DocManager.Inst.ExecuteCmd(new ChangeTrackUnisonCommand(
                        DocManager.Inst.Project, track, newCount, newSpacing));
                    DocManager.Inst.EndUndoGroup();
                }
            };

            var panel = new StackPanel { Margin = new Thickness(14, 10), Spacing = 6 };
            panel.Children.Add(new TextBlock { Text = "▼ Unison", FontWeight = FontWeight.Bold });
            panel.Children.Add(stage);
            panel.Children.Add(new TextBlock { Text = "Singers", Margin = new Thickness(0, 8, 0, 0) });
            panel.Children.Add(count);
            panel.Children.Add(new TextBlock { Text = "Spacing" });
            panel.Children.Add(spacing);
            Content = panel;
        }
    }
}
