using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using Avalonia;
using Avalonia.Controls;
using Avalonia.Input;
using Avalonia.Interactivity;
using Avalonia.Layout;
using Avalonia.Markup.Xaml.MarkupExtensions;
using Avalonia.Media;
using Avalonia.Media.Imaging;
using Avalonia.Platform;
using Avalonia.Platform.Storage;
using Avalonia.Styling;
using Avalonia.Threading;
using OpenUtau.App.ViewModels;
using OpenUtau.App.Views;
using OpenUtau.Core;
using OpenUtau.Core.Breaths;
using OpenUtau.Core.DiffSinger;
using OpenUtau.Core.Format;
using OpenUtau.Core.SignalChain;
using OpenUtau.Core.SynthV;
using OpenUtau.Core.Ustx;
using OpenUtau.Core.Util;
using OpenUtau.Core.Vocaloid6;
using OpenUtau.Core.Vocaloid7;
using Serilog;

namespace OpenUtau.App.Controls {
    /// <summary>Left icon rail with the Voice and Render panels, Product Manager and Settings.</summary>
    public class SidePanel : UserControl, ICmdSubscriber {
        /// <summary>Raised by the gear button; MainWindow opens Preferences.</summary>
        public event EventHandler? SettingsRequested;

        readonly Border drawer = new Border { IsVisible = false, BorderBrush = Brushes.Black, BorderThickness = new Thickness(1, 0) };
        readonly ScrollViewer scroller = new ScrollViewer { AllowAutoHide = false, HorizontalScrollBarVisibility = Avalonia.Controls.Primitives.ScrollBarVisibility.Disabled };
        readonly HashSet<string> collapsed = new HashSet<string>();
        readonly HashSet<string> expandedVocalModes = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
        readonly AudioExportOptions export = new AudioExportOptions();
        readonly HashSet<UTrack> exportTracks = new HashSet<UTrack>();
        bool exportMixdown = true, exporting;
        string? open;
        int trackNo;
        string folder = string.Empty, fileName = string.Empty;
        string projFolder = string.Empty, projFileName = string.Empty;
        int projFormatIndex;

        const double MinPanelWidth = 220, MaxPanelWidth = 480;

        static UProject Project => DocManager.Inst.Project;
        UTrack? Track => trackNo < Project.tracks.Count ? Project.tracks[trackNo] : Project.tracks.FirstOrDefault();

        public SidePanel() {
            var rail = new StackPanel { Width = 40, Spacing = 6, Margin = new Thickness(0, 8) };
            rail.Children.Add(Icon("Voice", "M9,2 h2 a3,3 0 0 1 3,3 v5 a3,3 0 0 1 -3,3 h-2 a3,3 0 0 1 -3,-3 v-5 a3,3 0 0 1 3,-3 M3,10 a7,7 0 0 0 14,0 M10,17 v3", () => Toggle("voice")));
            rail.Children.Add(Icon("Render", "M10,13 V2 M5,7 L10,2 L15,7 M3,13 v5 h14 v-5", () => Toggle("render")));
            rail.Children.Add(Icon("Product Manager", "M2,3 h16 v14 h-16 z M2,7 h16 M7,12 h6", ShowProducts));
            rail.Children.Add(Icon("Settings", "M8.5,1 h3 l0.5,2.6 1.6,0.7 2.2,-1.5 2.1,2.1 -1.5,2.2 0.7,1.6 2.6,0.5 v3 l-2.6,0.5 -0.7,1.6 1.5,2.2 -2.1,2.1 -2.2,-1.5 -1.6,0.7 -0.5,2.6 h-3 l-0.5,-2.6 -1.6,-0.7 -2.2,1.5 -2.1,-2.1 1.5,-2.2 -0.7,-1.6 -2.6,-0.5 v-3 l2.6,-0.5 0.7,-1.6 -1.5,-2.2 2.1,-2.1 2.2,1.5 1.6,-0.7 z M10,7 a3,3 0 1 0 0.01,0", () => SettingsRequested?.Invoke(this, EventArgs.Empty)));
            // The right edge of the panel can be dragged to resize it.
            drawer.Width = Math.Clamp(Preferences.Default.SidePanelWidth, MinPanelWidth, MaxPanelWidth);
            var grip = new Border { Width = 6, Background = Brushes.Transparent, Cursor = new Cursor(StandardCursorType.SizeWestEast) };
            grip.PointerPressed += (_, e) => {
                if (e.GetCurrentPoint(grip).Properties.IsLeftButtonPressed) {
                    e.Pointer.Capture(grip);
                    e.Handled = true;
                }
            };
            grip.PointerMoved += (_, e) => {
                if (e.Pointer.Captured == grip) {
                    drawer.Width = Math.Clamp(e.GetPosition(this).X - rail.Width, MinPanelWidth, MaxPanelWidth);
                }
            };
            grip.PointerReleased += (_, e) => {
                if (e.Pointer.Captured == grip) {
                    e.Pointer.Capture(null);
                    Preferences.Default.SidePanelWidth = drawer.Width;
                    Preferences.Save();
                }
            };
            var content = new DockPanel();
            DockPanel.SetDock(grip, Dock.Right);
            content.Children.Add(grip);
            content.Children.Add(scroller);
            drawer.Child = content;

            // The singer picker's popup needs the same style the track list gives it.
            Styles.Add(new Style(x => x.OfType<FlyoutPresenter>().Class("singerFlyout")) {
                Setters = {
                    new Setter(MaxWidthProperty, 10000d),
                    new Setter(MaxHeightProperty, 10000d),
                    new Setter(Avalonia.Controls.Primitives.TemplatedControl.BackgroundProperty, new DynamicResourceExtension("SystemControlBackgroundAltHighBrush")),
                    new Setter(Avalonia.Controls.Primitives.TemplatedControl.BorderBrushProperty, new DynamicResourceExtension("MenuFlyoutPresenterBorderBrush")),
                },
            });
            var root = new DockPanel();
            DockPanel.SetDock(rail, Dock.Left);
            root.Children.Add(rail);
            root.Children.Add(drawer);
            Content = root;
            DocManager.Inst.AddSubscriber(this);
        }

        public void OnNext(UCommand cmd, bool isUndo) {
            if (isUndo || cmd is LoadProjectNotification || cmd is TrackCommand) {
                Dispatcher.UIThread.Post(Rebuild);
            }
        }

        static Button Icon(string tip, string path, Action click) {
            var shape = new Avalonia.Controls.Shapes.Path { Data = Geometry.Parse(path), StrokeThickness = 1.4, Width = 20, Height = 20 };
            shape.Bind(Avalonia.Controls.Shapes.Shape.StrokeProperty, shape.GetResourceObservable("SystemControlForegroundBaseHighBrush"));
            var button = new Button { Content = shape, Width = 36, Height = 36, Padding = new Thickness(7), Background = Brushes.Transparent, HorizontalAlignment = HorizontalAlignment.Center };
            ToolTip.SetTip(button, tip);
            button.Click += (_, _) => click();
            return button;
        }

        void Toggle(string panel) {
            open = open == panel ? null : panel;
            Rebuild();
        }

        void Rebuild() {
            drawer.IsVisible = open != null;
            if (open == null) {
                return;
            }
            var stack = new StackPanel { Spacing = 6, Margin = new Thickness(12, 8, 16, 40) };
            if (open == "voice") {
                BuildVoice(stack);
            } else {
                BuildRender(stack);
            }
            // Keeping the same ScrollViewer keeps the scroll position when the panel refreshes.
            scroller.Content = stack;
        }

        /// <summary>A heading that folds its contents away, remembered while the app is open.</summary>
        StackPanel Section(StackPanel stack, string title) {
            var body = new StackPanel { Spacing = 6, IsVisible = !collapsed.Contains(title) };
            string Label() => $"{(body.IsVisible ? "▼" : "▶")}  {title}";
            var header = new Button {
                Content = Label(), FontWeight = FontWeight.Bold, Background = Brushes.Transparent,
                Padding = new Thickness(0, 4), HorizontalAlignment = HorizontalAlignment.Stretch,
            };
            header.Click += (_, _) => {
                body.IsVisible = !body.IsVisible;
                if (body.IsVisible) {
                    collapsed.Remove(title);
                } else {
                    collapsed.Add(title);
                }
                header.Content = Label();
            };
            stack.Children.Add(new Border { Height = 1, Background = Brushes.Gray, Opacity = 0.35, Margin = new Thickness(0, 4, 0, 0) });
            stack.Children.Add(header);
            stack.Children.Add(body);
            return body;
        }

        /// <summary>Runs commit once the user lets go of a slider.</summary>
        static void OnRelease(Control control, Action commit) {
            void Later() => Dispatcher.UIThread.Post(commit);
            control.AddHandler(PointerReleasedEvent, (_, _) => Later(), RoutingStrategies.Bubble | RoutingStrategies.Tunnel, true);
            control.AddHandler(PointerWheelChangedEvent, (_, _) => Later(), RoutingStrategies.Bubble, true);
            control.AddHandler(KeyUpEvent, (_, _) => Later(), RoutingStrategies.Bubble, true);
        }

        void BuildUnison(StackPanel stack, UTrack track) {
            var body = Section(stack, "Unison");
            int savedCount = track.UnisonCount;
            double savedSpacing = track.UnisonSpacing;
            var stage = new UnisonStage { MaxWidth = 170, HorizontalAlignment = HorizontalAlignment.Center };
            var count = new Slider {
                Minimum = UnisonSource.MinCount, Maximum = UnisonSource.MaxCount,
                Value = savedCount, TickFrequency = 1, IsSnapToTickEnabled = true,
            };
            var spacing = new Slider {
                Minimum = 0, Maximum = UnisonSource.MaxSpacing,
                Value = savedSpacing, TickFrequency = 0.05, IsSnapToTickEnabled = true,
            };
            var countLabel = Text(string.Empty);
            var spacingLabel = Text(string.Empty);
            // Applied at once, so it is heard while playing.
            void Apply() {
                track.UnisonCount = (int)Math.Round(count.Value);
                track.UnisonSpacing = Math.Round(spacing.Value, 2);
                countLabel.Text = $"Singers: {track.UnisonCount}";
                spacingLabel.Text = $"Spacing: {track.UnisonSpacing:0.00} m";
                stage.Update(track.UnisonCount, track.UnisonSpacing);
            }
            // One undo step per drag.
            void Commit() {
                int newCount = track.UnisonCount;
                double newSpacing = track.UnisonSpacing;
                if (newCount == savedCount && newSpacing == savedSpacing) {
                    return;
                }
                track.UnisonCount = savedCount;
                track.UnisonSpacing = savedSpacing;
                savedCount = newCount;
                savedSpacing = newSpacing;
                DocManager.Inst.StartUndoGroup("command.track.setting");
                DocManager.Inst.ExecuteCmd(new ChangeTrackUnisonCommand(Project, track, newCount, newSpacing));
                DocManager.Inst.EndUndoGroup();
            }
            count.ValueChanged += (_, _) => Apply();
            spacing.ValueChanged += (_, _) => Apply();
            Apply();
            OnRelease(count, Commit);
            OnRelease(spacing, Commit);
            body.Children.Add(stage);
            body.Children.Add(countLabel);
            body.Children.Add(count);
            body.Children.Add(spacingLabel);
            body.Children.Add(spacing);
        }

        void BuildBreaths(StackPanel stack, UTrack track) {
            var body = Section(stack, "Smart Breaths");
            var saved = (voice: track.BreathVoice, frequency: track.BreathFrequency, strength: track.BreathStrength);
            var choices = new[] { "Female", "Male" }
                .SelectMany(v => TrackBreaths.Frequencies.Select(f => $"{v} - {f}"))
                .ToArray();
            string current = $"{(saved.voice == "" ? "Female" : saved.voice)} - {saved.frequency}";
            var (enabledRow, enabled) = Check("Add breaths", saved.voice != "", _ => { });
            var choice = new ComboBox {
                ItemsSource = choices, SelectedIndex = Math.Max(0, Array.IndexOf(choices, current)),
                HorizontalAlignment = HorizontalAlignment.Stretch,
            };
            var strength = new Slider { Minimum = 0, Maximum = 10, Value = saved.strength, TickFrequency = 1, IsSnapToTickEnabled = true };
            var label = Text(string.Empty);
            void Apply() {
                if (choice.SelectedItem is not string selected) {
                    return;
                }
                var parts = selected.Split(" - ");
                bool on = enabled.IsChecked == true;
                track.BreathVoice = on ? parts[0] : "";
                track.BreathFrequency = parts[1];
                track.BreathStrength = (int)Math.Round(strength.Value);
                label.Text = $"Exhalation (soft to hard): {track.BreathStrength}";
                choice.IsEnabled = strength.IsEnabled = on;
                TrackBreaths.NotifyChanged();
            }
            void Commit() {
                var after = (voice: track.BreathVoice, frequency: track.BreathFrequency, strength: track.BreathStrength);
                if (after == saved) {
                    return;
                }
                (track.BreathVoice, track.BreathFrequency, track.BreathStrength) = saved;
                saved = after;
                DocManager.Inst.StartUndoGroup("command.track.setting");
                DocManager.Inst.ExecuteCmd(new ChangeTrackBreathCommand(Project, track, after.voice, after.frequency, after.strength));
                DocManager.Inst.EndUndoGroup();
            }
            Apply();
            enabled.IsCheckedChanged += (_, _) => { Apply(); Commit(); };
            choice.SelectionChanged += (_, _) => { Apply(); Commit(); };
            strength.ValueChanged += (_, _) => Apply();
            OnRelease(strength, Commit);
            body.Children.Add(enabledRow);
            body.Children.Add(choice);
            body.Children.Add(label);
            body.Children.Add(strength);
        }

        static TextBlock Text(string text, bool heading = false) => new TextBlock {
            Text = text, TextWrapping = TextWrapping.Wrap,
            FontWeight = heading ? FontWeight.Bold : FontWeight.Normal,
            Margin = new Thickness(0, heading ? 8 : 0, 0, 0),
        };

        static Button Btn(string text, Action click) {
            var button = new Button { Content = text, HorizontalAlignment = HorizontalAlignment.Stretch, HorizontalContentAlignment = HorizontalAlignment.Center };
            button.Click += (_, _) => click();
            return button;
        }

        static Image? Avatar(USinger? singer, double size) {
            try {
                if (singer?.AvatarData == null) {
                    return null;
                }
                using var stream = new MemoryStream(singer.AvatarData);
                return new Image { Source = Bitmap.DecodeToWidth(stream, 128), Width = size, Height = size };
            } catch (Exception e) {
                Log.Error(e, "Failed to load avatar");
                return null;
            }
        }

        /// <summary>
        /// Square picture, voice name and engine. A Border rather than a Button, because the
        /// app's Button style is only 20 pixels tall.
        /// </summary>
        Control VoiceCard(USinger? singer) {
            bool found = singer?.Found == true;
            Control picture = Avatar(found ? singer : null, 48) ?? (Control)new Border {
                Width = 48, Height = 48,
                Child = Glyph("M9,2 h2 a3,3 0 0 1 3,3 v5 a3,3 0 0 1 -3,3 h-2 a3,3 0 0 1 -3,-3 v-5 a3,3 0 0 1 3,-3 M3,10 a7,7 0 0 0 14,0 M10,17 v3", 20),
            };
            var names = new StackPanel { VerticalAlignment = VerticalAlignment.Center, Margin = new Thickness(10, 0), Spacing = 2 };
            names.Children.Add(new TextBlock {
                Text = found ? singer!.LocalizedName : "Select a Voice…",
                FontWeight = FontWeight.SemiBold, TextTrimming = TextTrimming.CharacterEllipsis,
            });
            if (found) {
                names.Children.Add(new TextBlock {
                    Text = SingerTypeUtils.SingerTypeNames.TryGetValue(singer!.SingerType, out var engine) ? engine : singer.SingerType.ToString(),
                    FontSize = 10, Opacity = 0.65,
                });
            }
            var arrow = Glyph("M1,1 L6,6 L11,1", 12);
            var row = new DockPanel();
            DockPanel.SetDock(picture, Dock.Left);
            DockPanel.SetDock(arrow, Dock.Right);
            row.Children.Add(picture);
            row.Children.Add(arrow);
            row.Children.Add(names);
            var card = new Border {
                Child = row, Padding = new Thickness(6), CornerRadius = new CornerRadius(6),
                Background = new SolidColorBrush(Color.FromArgb(40, 128, 128, 160)),
                Cursor = new Cursor(StandardCursorType.Hand),
            };
            ToolTip.SetTip(card, "Change voice");
            // On release, so the same click doesn't close the picker again.
            card.PointerReleased += (_, e) => {
                if (e.InitialPressMouseButton == MouseButton.Left) {
                    e.Handled = true;
                    ShowSingerPicker(card);
                }
            };
            return card;
        }

        /// <summary>The same singer picker the track list uses.</summary>
        void ShowSingerPicker(Control anchor) {
            var track = Track;
            if (track == null) {
                return;
            }
            try {
                var header = new TrackHeaderViewModel(track);
                var viewModel = new SingerFlyoutViewModel(() => track.Singer, header.SelectSingerCommand);
                var picker = new SingerFlyout { DataContext = viewModel };
                var flyout = new Flyout {
                    Content = picker,
                    Placement = PlacementMode.BottomEdgeAlignedLeft,
                    ShowMode = FlyoutShowMode.Standard,
                };
                flyout.FlyoutPresenterClasses.Add("singerFlyout");
                viewModel.CloseRequested += flyout.Hide;
                flyout.Opened += (_, _) => DocManager.Inst.AddSubscriber(viewModel);
                flyout.Closed += (_, _) => DocManager.Inst.RemoveSubscriber(viewModel);
                picker.FitToScreen(anchor);
                flyout.ShowAt(anchor);
            } catch (Exception e) {
                DocManager.Inst.ExecuteCmd(new ErrorMessageNotification(e));
            }
        }

        static Avalonia.Controls.Shapes.Path Glyph(string data, double size) {
            var shape = new Avalonia.Controls.Shapes.Path {
                Data = Geometry.Parse(data), StrokeThickness = 1.4, Width = size, Height = size, Stretch = Stretch.Uniform,
                HorizontalAlignment = HorizontalAlignment.Center, VerticalAlignment = VerticalAlignment.Center,
            };
            shape.Bind(Avalonia.Controls.Shapes.Shape.StrokeProperty, shape.GetResourceObservable("SystemControlForegroundBaseHighBrush"));
            return shape;
        }

        void BuildVoice(StackPanel stack) {
            stack.Children.Add(Text("Voice", true));
            var track = Track;
            if (track == null) {
                stack.Children.Add(Text("No track."));
                return;
            }
            var tracks = new ComboBox { ItemsSource = Project.tracks.Select(t => t.TrackName).ToList(), SelectedIndex = Project.tracks.IndexOf(track), HorizontalAlignment = HorizontalAlignment.Stretch };
            tracks.SelectionChanged += (_, _) => {
                if (tracks.SelectedIndex >= 0) {
                    trackNo = tracks.SelectedIndex;
                    Rebuild();
                }
            };
            stack.Children.Add(tracks);
            var singer = track.Singer;
            stack.Children.Add(VoiceCard(singer));

            if (singer is Vocaloid7Singer v7) {
                var vtBody = Section(stack, "VOICE TYPE");
                var types = v7.VoiceTypes.ToList();
                string activeType = v7.ResolveVoiceType(track.VoiceType);
                var vtBox = new ComboBox {
                    ItemsSource = types,
                    SelectedIndex = Math.Max(0, types.FindIndex(t => string.Equals(t, activeType, StringComparison.OrdinalIgnoreCase))),
                    HorizontalAlignment = HorizontalAlignment.Stretch,
                };
                vtBox.SelectionChanged += (_, _) => {
                    if (vtBox.SelectedItem is string picked && !string.Equals(picked, track.VoiceType, StringComparison.OrdinalIgnoreCase)) {
                        DocManager.Inst.StartUndoGroup("command.track.setting");
                        DocManager.Inst.ExecuteCmd(new ChangeTrackVoiceTypeCommand(Project, track, picked));
                        DocManager.Inst.EndUndoGroup();
                    }
                };
                vtBody.Children.Add(vtBox);
            }

            if (VocalLanguages.SupportsLanguage(singer)) {
                var langBody = Section(stack, "Language");
                var options = new List<VocalLanguages.Option> { new("", "Auto / Default") };
                options.AddRange(VocalLanguages.GetOptions(singer));
                string currentLang = track.Language ?? string.Empty;
                int selIdx = options.FindIndex(o => string.Equals(o.Code, currentLang, StringComparison.OrdinalIgnoreCase));
                var langBox = new ComboBox {
                    ItemsSource = options,
                    SelectedIndex = selIdx >= 0 ? selIdx : 0,
                    HorizontalAlignment = HorizontalAlignment.Stretch,
                };
                langBox.SelectionChanged += (_, _) => {
                    if (langBox.SelectedItem is VocalLanguages.Option picked && !string.Equals(picked.Code, track.Language ?? string.Empty, StringComparison.OrdinalIgnoreCase)) {
                        DocManager.Inst.StartUndoGroup("command.track.setting");
                        DocManager.Inst.ExecuteCmd(new ChangeTrackLanguageCommand(Project, track, picked.Code));
                        DocManager.Inst.EndUndoGroup();
                    }
                };
                langBody.Children.Add(langBox);
            }

            BuildUnison(stack, track);
            BuildBreaths(stack, track);

            stack.Children.Add(Text("Vocal Mode", true));
            var renderer = track.RendererSettings.Renderer;
            var suggested = (singer != null && renderer != null)
                ? renderer.GetSuggestedExpressions(singer, track.RendererSettings)
                : Array.Empty<UExpressionDescriptor>();
            if (singer is SynthVSinger sv && sv.VocalModes.Count > 0) {
                bool isSv2 = singer is SynthV2Singer;
                var listStack = new StackPanel { Spacing = 6, HorizontalAlignment = HorizontalAlignment.Stretch };
                foreach (var modeName in sv.VocalModes) {
                    if (string.IsNullOrWhiteSpace(modeName)) {
                        continue;
                    }
                    bool expanded = isSv2 && expandedVocalModes.Contains(modeName);
                    string abbr = SynthVRenderer.VocalModeAbbr(modeName);
                    var descriptor = Project.expressions.TryGetValue(abbr, out var existing)
                        ? existing
                        : new UExpressionDescriptor(modeName, abbr, 0, 150, 0) { type = UExpressionType.Curve };

                    var card = new StackPanel { Spacing = 6, HorizontalAlignment = HorizontalAlignment.Stretch };
                    var header = new DockPanel { HorizontalAlignment = HorizontalAlignment.Stretch };
                    if (isSv2) {
                        var toggle = new Button {
                            Content = expanded ? "−" : "+",
                            Width = 22, Height = 20, Padding = new Thickness(0),
                            Background = Brushes.Transparent,
                            HorizontalContentAlignment = HorizontalAlignment.Center,
                            VerticalContentAlignment = VerticalAlignment.Center,
                        };
                        ToolTip.SetTip(toggle, expanded ? "Hide Pitch/Timbre/Pronun." : "Show Pitch/Timbre/Pronun.");
                        toggle.Click += (_, _) => {
                            if (!expandedVocalModes.Add(modeName)) {
                                expandedVocalModes.Remove(modeName);
                            }
                            Rebuild();
                        };
                        DockPanel.SetDock(toggle, Dock.Right);
                        header.Children.Add(toggle);
                    }
                    header.Children.Add(new TextBlock {
                        Text = modeName,
                        FontWeight = FontWeight.SemiBold,
                        VerticalAlignment = VerticalAlignment.Center,
                        TextTrimming = TextTrimming.CharacterEllipsis,
                    });
                    card.Children.Add(header);

                    var compData = new (string label, string abbr)[] {
                        ("Pitch", SynthVRenderer.VocalModePitchAbbr(modeName)),
                        ("Timbre", SynthVRenderer.VocalModeTimbreAbbr(modeName)),
                        ("Pronun.", SynthVRenderer.VocalModePronunAbbr(modeName)),
                    };
                    double SampleAvg(string cAbbr) {
                        var parts = Project.parts.OfType<UVoicePart>().Where(p => p.trackNo == Project.tracks.IndexOf(track)).ToList();
                        var vals = parts.SelectMany(p => {
                            var c = p.curves.FirstOrDefault(x => string.Equals(x.abbr, cAbbr, StringComparison.OrdinalIgnoreCase));
                            return c == null ? new[] { 0 } : c.xs.Where(x => x >= 0 && x <= p.Duration).Append(0).Append(p.Duration).Select(x => c.Sample(x)).ToArray();
                        }).Distinct().ToList();
                        return vals.Count == 1 ? Math.Clamp(vals[0], 0, 150) : 0;
                    }

                    // Main row: rectangular card with knob + 3 concentric semicircular arcs (Pitch/Timbre/Pronun.) for SV2.
                    var mainRow = new StackPanel { Spacing = 4, HorizontalAlignment = HorizontalAlignment.Stretch };
                    var knob = new Knob {
                        Width = isSv2 ? 48 : 52, Height = isSv2 ? 48 : 52,
                        Minimum = descriptor.min, Maximum = descriptor.max, DefaultValue = descriptor.defaultValue,
                        ShowTicks = !isSv2,
                        HorizontalAlignment = HorizontalAlignment.Center, VerticalAlignment = VerticalAlignment.Center,
                    };
                    if (isSv2) {
                        knob.CapBrush = new SolidColorBrush(Color.Parse("#323236"));
                        knob.PointerBrush = new SolidColorBrush(Color.Parse("#F0F0F5"));
                    }
                    VocalModeArcs? arcs = null;
                    Control knobHost;
                    if (isSv2) {
                        arcs = new VocalModeArcs(
                            SampleAvg(compData[0].abbr),
                            SampleAvg(compData[1].abbr),
                            SampleAvg(compData[2].abbr));
                        var ringGrid = new Grid { Width = 78, Height = 78, HorizontalAlignment = HorizontalAlignment.Center, VerticalAlignment = VerticalAlignment.Center };
                        ringGrid.Children.Add(arcs);
                        ringGrid.Children.Add(knob);
                        ToolTip.SetTip(ringGrid, "Arcs: Outer = Pitch, Middle = Timbre, Inner = Pronun. (0–150%)");
                        knobHost = ringGrid;
                    } else {
                        knobHost = knob;
                    }
                    mainRow.Children.Add(knobHost);
                    var valueHost = new StackPanel { HorizontalAlignment = HorizontalAlignment.Center, Spacing = 0 };
                    mainRow.Children.Add(valueHost);
                    Wire(knob, valueHost, track, descriptor);
                    card.Children.Add(mainRow);

                    if (expanded) {
                        // SynthV2 expanded view: Pitch, Timbre, Pronun. knobs side by side (0 to 150% only).
                        var row = new Grid { ColumnDefinitions = new ColumnDefinitions("*,*,*"), HorizontalAlignment = HorizontalAlignment.Stretch, Margin = new Thickness(0, 4, 0, 0) };
                        for (int ci = 0; ci < compData.Length; ci++) {
                            int compIdx = ci;
                            var (compLabel, compAbbr) = compData[ci];
                            var compDesc = Project.expressions.TryGetValue(compAbbr, out var existingComp) && existingComp.min >= 0
                                ? existingComp
                                : new UExpressionDescriptor($"{modeName} ({compLabel})", compAbbr, 0, 150, 0) { type = UExpressionType.Curve };
                            var compKnob = new Knob {
                                Width = 44, Height = 44, Minimum = 0, Maximum = 150, DefaultValue = 0,
                                ShowTicks = false,
                                CapBrush = new SolidColorBrush(Color.Parse("#323236")),
                                PointerBrush = new SolidColorBrush(Color.Parse("#F0F0F5")),
                            };
                            if (arcs != null) {
                                compKnob.ValueChanged += (_, _) => arcs.SetValue(compIdx, compKnob.Value);
                            }
                            var compCol = new StackPanel { Spacing = 2, HorizontalAlignment = HorizontalAlignment.Center };
                            compCol.Children.Add(compKnob);
                            compCol.Children.Add(new TextBlock { Text = compLabel, FontSize = 11, TextAlignment = TextAlignment.Center });
                            Wire(compKnob, compCol, track, compDesc);
                            Grid.SetColumn(compCol, ci);
                            row.Children.Add(compCol);
                        }
                        card.Children.Add(row);
                    }

                    listStack.Children.Add(new Border {
                        Child = card,
                        HorizontalAlignment = HorizontalAlignment.Stretch,
                        Padding = new Thickness(10, 8),
                        CornerRadius = new CornerRadius(5),
                        BorderThickness = new Thickness(1),
                        BorderBrush = new SolidColorBrush(Color.FromArgb(90, 160, 160, 175)),
                    });
                }
                stack.Children.Add(listStack);
            } else if (singer is Vocaloid6Singer || singer is Vocaloid7Singer) {
                var styleModes = suggested.Where(d => d.abbr is Vocaloid6Renderer.EXPRESSION or Vocaloid6Renderer.AIR or Vocaloid6Renderer.CHARACTER
                    or Vocaloid7Renderer.AIR or Vocaloid7Renderer.CHARACTER).ToList();
                if (styleModes.Count > 0) {
                    var wrap = new WrapPanel { Orientation = Orientation.Horizontal };
                    foreach (var mode in styleModes) {
                        var descriptor = Project.expressions.TryGetValue(mode.abbr, out var existing) ? existing : mode;
                        var knob = new Knob { Width = 56, Height = 56, Minimum = descriptor.min, Maximum = descriptor.max, DefaultValue = descriptor.defaultValue };
                        var card = new StackPanel { Spacing = 4, Width = 84, HorizontalAlignment = HorizontalAlignment.Center };
                        string title = descriptor.name.Replace(" (curve)", "");
                        card.Children.Add(new TextBlock { Text = title, TextAlignment = TextAlignment.Center, TextTrimming = TextTrimming.CharacterEllipsis });
                        card.Children.Add(knob);
                        wrap.Children.Add(new Border { Child = card, Padding = new Thickness(6), Margin = new Thickness(0, 0, 6, 6), CornerRadius = new CornerRadius(4), BorderThickness = new Thickness(1), BorderBrush = Brushes.Gray });
                        Wire(knob, card, track, descriptor);
                    }
                    stack.Children.Add(wrap);
                }
                stack.Children.Add(Text("Per-voice VOCALOID vocal mode lists are not exported by the native VOCALOID6/7 libraries."));
            } else if (singer is DiffSingerSinger ds && ds.dsConfig.speakers != null && renderer != null) {
                var modes = suggested
                    .Where(d => d.abbr.StartsWith("cl") && int.TryParse(d.abbr.Substring(2), out _));
                foreach (var mode in modes) {
                    var knob = new Knob { Width = 56, Height = 56, Minimum = 0, Maximum = 100, DefaultValue = 0 };
                    var card = new StackPanel { Spacing = 4 };
                    card.Children.Add(Text(mode.name.Replace("voice color ", "")));
                    card.Children.Add(knob);
                    stack.Children.Add(new Border { Child = card, Padding = new Thickness(8), CornerRadius = new CornerRadius(4), BorderThickness = new Thickness(1), BorderBrush = Brushes.Gray });
                    Wire(knob, card, track, mode);
                }
            } else {
                stack.Children.Add(Text("This voice has no vocal modes."));
            }

            stack.Children.Add(Text("Parameters", true));
            var paramList = new (string label, string abbr)[] {
                ("Loudness", Core.Format.Ustx.DYN),
                ("Tension", Core.Format.Ustx.TENC),
                ("Breathiness", Core.Format.Ustx.BREC),
                ("Gender", Core.Format.Ustx.GENC),
                ("Voicing", Core.Format.Ustx.VOIC),
                ("Tone Shift", Core.Format.Ustx.SHFC),
                ("Mouth Opening", "opec"),
                ("Opening", Core.Format.Ustx.OPE),
                ("Brightness", Core.Format.Ustx.BRIC),
                ("Clearness", Core.Format.Ustx.CLRC),
                ("Growl", Core.Format.Ustx.GRWC),
            };
            foreach (var (label, abbr) in paramList) {
                var descriptor = Project.expressions.TryGetValue(abbr, out var exp)
                    ? exp
                    : suggested.FirstOrDefault(d => string.Equals(d.abbr, abbr, StringComparison.OrdinalIgnoreCase));
                if (descriptor != null && renderer?.SupportsExpression(descriptor) == true) {
                    var slider = new Slider { Minimum = descriptor.min, Maximum = descriptor.max };
                    var row = new StackPanel();
                    row.Children.Add(Text(label));
                    row.Children.Add(slider);
                    stack.Children.Add(row);
                    Wire(slider, row, track, descriptor);
                }
            }

            stack.Children.Add(Text("Defaults", true));
            stack.Children.Add(Btn("Pitch transition and vibrato…", () => {
                if (TopLevel.GetTopLevel(this) is Window window) {
                    new NoteDefaultsDialog().ShowDialog(window);
                }
            }));
        }

        /// <summary>A control that holds one value over every voice part of the track.</summary>
        void Wire(Avalonia.Controls.Primitives.RangeBase control, Panel row, UTrack track, UExpressionDescriptor descriptor) {
            var parts = Project.parts.OfType<UVoicePart>().Where(p => p.trackNo == Project.tracks.IndexOf(track)).ToList();
            var values = parts.SelectMany(p => {
                var curve = p.curves.FirstOrDefault(c => c.abbr == descriptor.abbr);
                return curve == null
                    ? new[] { (int)descriptor.defaultValue }
                    : curve.xs.Where(x => x >= 0 && x <= p.Duration).Append(0).Append(p.Duration).Select(x => curve.Sample(x)).ToArray();
            }).Distinct().ToList();
            double shown = values.Count == 1 ? values[0] : descriptor.defaultValue;
            control.Value = shown;
            control.IsEnabled = parts.Count > 0;
            var readout = Text($"{shown:0}");
            row.Children.Add(readout);
            control.ValueChanged += (_, _) => readout.Text = $"{control.Value:0}";

            void Commit() {
                int value = (int)Math.Round(control.Value);
                if (value == (int)Math.Round(shown)) {
                    return;
                }
                shown = value;
                DocManager.Inst.StartUndoGroup("command.track.setting");
                if (!Project.expressions.ContainsKey(descriptor.abbr)) {
                    DocManager.Inst.ExecuteCmd(new ConfigureExpressionsCommand(Project, Project.expressions.Values.Append(descriptor).ToArray()));
                }
                foreach (var part in parts) {
                    DocManager.Inst.ExecuteCmd(new SetCurveCommand(Project, part, descriptor.abbr, part.Duration, value, 0, value));
                }
                DocManager.Inst.EndUndoGroup();
            }
            void Later() => Dispatcher.UIThread.Post(Commit);
            control.AddHandler(PointerReleasedEvent, (_, _) => Later(), RoutingStrategies.Bubble | RoutingStrategies.Tunnel, true);
            control.AddHandler(PointerWheelChangedEvent, (_, _) => Later(), RoutingStrategies.Bubble, true);
            control.AddHandler(KeyUpEvent, (_, _) => Later(), RoutingStrategies.Bubble, true);
            control.AddHandler(DoubleTappedEvent, (_, _) => Later(), RoutingStrategies.Bubble, true);
        }

        static ComboBox Choice<T>(StackPanel stack, string label, (string name, T value)[] items, T current, Action<T> picked) {
            var box = new ComboBox {
                ItemsSource = items.Select(i => i.name).ToArray(),
                SelectedIndex = Math.Max(0, Array.FindIndex(items, i => Equals(i.value, current))),
                HorizontalAlignment = HorizontalAlignment.Stretch,
            };
            box.SelectionChanged += (_, _) => {
                if (box.SelectedIndex >= 0) {
                    picked(items[box.SelectedIndex].value);
                }
            };
            stack.Children.Add(Text(label));
            stack.Children.Add(box);
            return box;
        }

        // The app's CheckBox style is only as big as the square, so the label is a separate text.
        static (Control row, CheckBox box) Check(string text, bool value, Action<bool> changed) {
            var box = new CheckBox { IsChecked = value };
            box.IsCheckedChanged += (_, _) => changed(box.IsChecked == true);
            var label = new TextBlock {
                Text = text, TextWrapping = TextWrapping.Wrap, VerticalAlignment = VerticalAlignment.Center,
                Margin = new Thickness(8, 0, 0, 0), Background = Brushes.Transparent,
            };
            label.PointerPressed += (_, _) => box.IsChecked = box.IsChecked != true;
            var row = new DockPanel();
            DockPanel.SetDock(box, Dock.Left);
            row.Children.Add(box);
            row.Children.Add(label);
            return (row, box);
        }

        void BuildRender(StackPanel stack) {
            stack.Children.Add(Text("Render", true));

            // Section 1: Audio (kept unchanged)
            var audioSection = Section(stack, "Audio");
            BuildRenderAudio(audioSection);

            // Section 2: Project File (all importable formats, preserving pitch & tuning)
            var projectSection = Section(stack, "Project File");
            BuildRenderProjectFile(projectSection);
        }

        void BuildRenderProjectFile(StackPanel stack) {
            if (projFolder.Length == 0 && !string.IsNullOrEmpty(Project.FilePath)) {
                projFolder = Path.GetDirectoryName(Project.FilePath) ?? string.Empty;
                projFileName = Path.GetFileNameWithoutExtension(Project.FilePath);
            }
            var folderBox = new TextBox { Text = projFolder, PlaceholderText = "Destination folder" };
            var nameBox = new TextBox { Text = projFileName.Length == 0 ? "untitled" : projFileName, PlaceholderText = "File name" };
            folderBox.TextChanged += (_, _) => projFolder = folderBox.Text ?? string.Empty;
            nameBox.TextChanged += (_, _) => projFileName = nameBox.Text ?? string.Empty;

            stack.Children.Add(Text("Destination Folder"));
            var folderRow = new DockPanel();
            var browse = new Button { Content = "📁", Margin = new Thickness(4, 0, 0, 0) };
            ToolTip.SetTip(browse, "Browse");
            browse.Click += async (_, _) => {
                var picked = await TopLevel.GetTopLevel(this)!.StorageProvider.OpenFolderPickerAsync(new FolderPickerOpenOptions());
                if (picked.Count > 0) {
                    folderBox.Text = picked[0].Path.LocalPath;
                }
            };
            DockPanel.SetDock(browse, Dock.Right);
            folderRow.Children.Add(browse);
            folderRow.Children.Add(folderBox);
            stack.Children.Add(folderRow);

            stack.Children.Add(Text("File Name"));
            stack.Children.Add(nameBox);

            stack.Children.Add(Text("File Type"));
            var formatBox = new ComboBox {
                ItemsSource = ProjectExport.Options,
                SelectedIndex = Math.Clamp(projFormatIndex, 0, ProjectExport.Options.Length - 1),
                HorizontalAlignment = HorizontalAlignment.Stretch,
            };
            formatBox.SelectionChanged += (_, _) => {
                if (formatBox.SelectedIndex >= 0) {
                    projFormatIndex = formatBox.SelectedIndex;
                }
            };
            stack.Children.Add(formatBox);

            var status = Text(string.Empty);
            var exportBtn = Btn("Export Project File", () => {
                var dir = folderBox.Text?.Trim() ?? string.Empty;
                var name = nameBox.Text?.Trim() ?? string.Empty;
                if (string.IsNullOrEmpty(dir) || string.IsNullOrEmpty(name)) {
                    status.Text = "Choose a folder and a file name.";
                    return;
                }
                var option = ProjectExport.Options[Math.Clamp(projFormatIndex, 0, ProjectExport.Options.Length - 1)];
                try {
                    string savedPath = ProjectExport.Export(Project, dir, name, option);
                    status.Text = $"Saved: {Path.GetFileName(savedPath)}";
                } catch (Exception e) {
                    Log.Error(e, "Project export failed");
                    status.Text = e.Message;
                }
            });
            stack.Children.Add(exportBtn);
            stack.Children.Add(status);
        }

        void BuildRenderAudio(StackPanel stack) {
            if (folder.Length == 0 && !string.IsNullOrEmpty(Project.FilePath)) {
                folder = Path.Combine(Path.GetDirectoryName(Project.FilePath)!, "Export");
                fileName = Path.GetFileNameWithoutExtension(Project.FilePath);
            }
            var folderBox = new TextBox { Text = folder, PlaceholderText = "Destination folder" };
            var nameBox = new TextBox { Text = fileName.Length == 0 ? "untitled" : fileName, PlaceholderText = "File name" };
            folderBox.TextChanged += (_, _) => folder = folderBox.Text ?? string.Empty;
            nameBox.TextChanged += (_, _) => fileName = nameBox.Text ?? string.Empty;
            stack.Children.Add(Text("Destination Folder"));
            var folderRow = new DockPanel();
            var browse = new Button { Content = "📁", Margin = new Thickness(4, 0, 0, 0) };
            ToolTip.SetTip(browse, "Browse");
            browse.Click += async (_, _) => {
                var picked = await TopLevel.GetTopLevel(this)!.StorageProvider.OpenFolderPickerAsync(new FolderPickerOpenOptions());
                if (picked.Count > 0) {
                    folderBox.Text = picked[0].Path.LocalPath;
                }
            };
            DockPanel.SetDock(browse, Dock.Right);
            folderRow.Children.Add(browse);
            folderRow.Children.Add(folderBox);
            stack.Children.Add(folderRow);
            stack.Children.Add(Text("File Name"));
            stack.Children.Add(nameBox);
            stack.Children.Add(Check("Bypass gain and panning", export.BypassGainAndPan, v => export.BypassGainAndPan = v).row);
            stack.Children.Add(Check("Bypass effects", export.BypassEffects, v => export.BypassEffects = v).row);

            var status = Text(string.Empty);
            var button = Btn("Export to Files", () => { });
            button.IsEnabled = !exporting;
            button.Click += async (_, _) => {
                var dir = folderBox.Text?.Trim();
                var name = nameBox.Text?.Trim();
                if (string.IsNullOrEmpty(dir) || string.IsNullOrEmpty(name)) {
                    status.Text = "Choose a folder and a file name.";
                    return;
                }
                var tracks = Project.tracks.Where(exportTracks.Contains).ToList();
                if (!exportMixdown && tracks.Count == 0) {
                    status.Text = "Tick the mixdown or at least one track.";
                    return;
                }
                exporting = true;
                button.IsEnabled = false;
                status.Text = "Exporting…";
                try {
                    Directory.CreateDirectory(dir);
                    var path = Path.Combine(dir, name + export.Extension);
                    bool ok = true;
                    if (exportMixdown) {
                        ok &= await PlaybackManager.Inst.ExportAudio(Project, path, export);
                    }
                    foreach (var track in tracks) {
                        var trackPath = Path.ChangeExtension(PathManager.Inst.GetExportPath(path, track), export.Extension);
                        ok &= await PlaybackManager.Inst.ExportAudio(Project, trackPath, export, Project.tracks.IndexOf(track));
                    }
                    status.Text = ok ? "Done." : "Something failed to export.";
                } catch (Exception e) {
                    Log.Error(e, "Export failed");
                    status.Text = e.Message;
                } finally {
                    exporting = false;
                    button.IsEnabled = true;
                }
            };
            stack.Children.Add(button);
            stack.Children.Add(status);

            var trackList = Section(stack, "Tracks");
            var mixdownBox = Check("Export Mixdown", exportMixdown, v => exportMixdown = v);
            trackList.Children.Add(mixdownBox.row);
            var boxes = new List<CheckBox> { mixdownBox.box };
            foreach (var track in Project.tracks) {
                var item = Check($"{Project.tracks.IndexOf(track) + 1}.  {track.TrackName}", exportTracks.Contains(track), v => {
                    if (v) {
                        exportTracks.Add(track);
                    } else {
                        exportTracks.Remove(track);
                    }
                });
                boxes.Add(item.box);
                trackList.Children.Add(item.row);
            }
            var buttons = new Grid { ColumnDefinitions = new ColumnDefinitions("*,8,*") };
            var all = Btn("Select All", () => boxes.ForEach(b => b.IsChecked = true));
            var none = Btn("Unselect All", () => boxes.ForEach(b => b.IsChecked = false));
            Grid.SetColumn(none, 2);
            buttons.Children.Add(all);
            buttons.Children.Add(none);
            trackList.Children.Add(buttons);

            var format = Section(stack, "Format");
            Choice(format, "File format", new[] { ("WAV", false), ("MP3", true) }, export.Mp3, v => {
                export.Mp3 = v;
                if (v && export.SampleRate > 48000) {
                    export.SampleRate = 48000;
                }
                // Posted so the list that raised this can close before it is replaced.
                Dispatcher.UIThread.Post(Rebuild);
            });
            Choice(format, "Channels", new[] { ("Mono", 1), ("Stereo", 2) }, export.Channels, v => export.Channels = v);
            if (export.Mp3) {
                Choice(format, "Bit Rate", new[] { 128, 160, 192, 256, 320 }.Select(k => ($"{k} kbps", k)).ToArray(), export.Mp3Bitrate, v => export.Mp3Bitrate = v);
            } else {
                Choice(format, "Bit Depth", new[] { ("16-bit", AudioBitDepth.Int16), ("24-bit", AudioBitDepth.Int24), ("32-bit", AudioBitDepth.Int32), ("32-bit float", AudioBitDepth.Float32) }, export.BitDepth, v => export.BitDepth = v);
            }
            var rates = export.Mp3 ? new[] { 44100, 48000 } : new[] { 44100, 48000, 96000 };
            Choice(format, "Sample Rate", rates.Select(r => ($"{r} Hz", r)).ToArray(), export.SampleRate, v => export.SampleRate = v);
        }

        void ShowProducts() {
            if (TopLevel.GetTopLevel(this) is not Window owner) {
                return;
            }
            var window = new Window { Title = "OpenUTAU++ Product Manager", Width = 640, Height = 520, WindowStartupLocation = WindowStartupLocation.CenterOwner };
            var list = new StackPanel { Spacing = 8, Margin = new Thickness(16) };
            using (var logo = AssetLoader.Open(new Uri("avares://OpenUtau/Assets/openutau-plus.png"))) {
                list.Children.Add(new Image { Source = new Bitmap(logo), Height = 48, HorizontalAlignment = HorizontalAlignment.Left });
            }
            list.Children.Add(Text("Product Manager", true));
            foreach (var group in SingerManager.Inst.SingerGroups.OrderBy(g => g.Key.ToString())) {
                var voices = new StackPanel { Spacing = 4 };
                var expander = new Expander {
                    Header = $"{(SingerTypeUtils.SingerTypeNames.TryGetValue(group.Key, out var name) ? name : group.Key.ToString())} ({group.Value.Count})",
                    Content = voices, HorizontalAlignment = HorizontalAlignment.Stretch,
                };
                // Rows are made when a group is first opened, so large libraries stay quick.
                expander.Expanding += (_, _) => {
                    if (voices.Children.Count > 0) {
                        return;
                    }
                    foreach (var singer in group.Value) {
                        var row = new DockPanel();
                        var load = Btn("Load Voice", () => {
                            Load(singer);
                            window.Close();
                        });
                        load.Width = 100;
                        load.IsEnabled = Track != null;
                        DockPanel.SetDock(load, Dock.Right);
                        row.Children.Add(load);
                        var info = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 10 };
                        if (Avatar(singer, 40) is Image avatar) {
                            info.Children.Add(avatar);
                        }
                        info.Children.Add(Text(singer.LocalizedName));
                        row.Children.Add(info);
                        voices.Children.Add(row);
                    }
                };
                list.Children.Add(expander);
            }
            window.Content = new ScrollViewer { Content = list };
            window.ShowDialog(owner);
        }

        /// <summary>Puts the singer on the panel's track, with its phonemizer and renderer.</summary>
        void Load(USinger singer) {
            var track = Track;
            if (track == null) {
                return;
            }
            try {
                singer.EnsureLoaded();
                DocManager.Inst.StartUndoGroup("command.track.singer");
                DocManager.Inst.ExecuteCmd(new TrackChangeSingerCommand(Project, track, singer));
                if (!Preferences.Default.SingerPhonemizers.TryGetValue(singer.Id, out var phonemizerName)) {
                    phonemizerName = singer.DefaultPhonemizer;
                }
                var phonemizer = string.IsNullOrEmpty(phonemizerName) ? null : OpenUtau.Api.PhonemizerFactory.Get(phonemizerName)?.Create();
                if (phonemizer != null) {
                    DocManager.Inst.ExecuteCmd(new TrackChangePhonemizerCommand(Project, track, phonemizer));
                }
                if (track.RendererSettings.Renderer?.SingerType != singer.SingerType) {
                    DocManager.Inst.ExecuteCmd(new TrackChangeRenderSettingCommand(Project, track,
                        new URenderSettings { renderer = Core.Render.Renderers.GetDefaultRenderer(singer.SingerType) }));
                }
            } catch (Exception e) {
                Log.Error(e, $"Failed to load singer {singer.Name}");
            } finally {
                DocManager.Inst.EndUndoGroup();
            }
        }
    }

    /// <summary>
    /// Draws three concentric semicircular progress arcs (0% to 150%, sweeping clockwise from 7:30 to 4:30)
    /// around a SynthV2 vocal mode knob: outer = Pitch, middle = Timbre, inner = Pronunciation.
    /// </summary>
    sealed class VocalModeArcs : Control {
        const double StartDegrees = 135.0; // 7:30 in Avalonia's +X right, +Y down angle convention
        const double SweepDegrees = 270.0; // clockwise to 4:30
        double pitch;
        double timbre;
        double pronun;

        public VocalModeArcs(double pitch, double timbre, double pronun) {
            this.pitch = Math.Clamp(pitch, 0, 150);
            this.timbre = Math.Clamp(timbre, 0, 150);
            this.pronun = Math.Clamp(pronun, 0, 150);
            IsHitTestVisible = false;
        }

        public void SetValue(int index, double value) {
            double clamped = Math.Clamp(value, 0, 150);
            switch (index) {
                case 0: pitch = clamped; break;
                case 1: timbre = clamped; break;
                case 2: pronun = clamped; break;
            }
            InvalidateVisual();
        }

        public override void Render(DrawingContext context) {
            double size = Math.Min(Bounds.Width, Bounds.Height);
            if (size <= 24) {
                return;
            }
            var center = new Point(Bounds.Width / 2, Bounds.Height / 2);
            var trackBrush = new SolidColorBrush(Color.FromArgb(65, 220, 220, 228));
            var fillBrush = new SolidColorBrush(Color.FromArgb(235, 238, 238, 244));
            double stroke = 2.6;

            DrawArc(context, center, size / 2 - 2.5, pitch / 150.0, trackBrush, fillBrush, stroke);  // Outer: Pitch
            DrawArc(context, center, size / 2 - 7.5, timbre / 150.0, trackBrush, fillBrush, stroke); // Middle: Timbre
            DrawArc(context, center, size / 2 - 12.5, pronun / 150.0, trackBrush, fillBrush, stroke); // Inner: Pronun.
        }

        static void DrawArc(DrawingContext context, Point center, double radius, double fraction,
            IBrush trackBrush, IBrush fillBrush, double stroke) {
            if (radius <= 2) {
                return;
            }
            var trackPen = new Pen(trackBrush, stroke) { LineCap = PenLineCap.Flat };
            context.DrawGeometry(null, trackPen, BuildArcGeometry(center, radius, StartDegrees, SweepDegrees));
            double f = Math.Clamp(fraction, 0, 1);
            if (f > 0.002) {
                var fillPen = new Pen(fillBrush, stroke) { LineCap = PenLineCap.Flat };
                context.DrawGeometry(null, fillPen, BuildArcGeometry(center, radius, StartDegrees, SweepDegrees * f));
            }
        }

        static StreamGeometry BuildArcGeometry(Point center, double radius, double startDeg, double sweepDeg) {
            var geo = new StreamGeometry();
            using var ctx = geo.Open();
            double startRad = startDeg * Math.PI / 180.0;
            double endRad = (startDeg + sweepDeg) * Math.PI / 180.0;
            var start = new Point(center.X + Math.Cos(startRad) * radius, center.Y + Math.Sin(startRad) * radius);
            var end = new Point(center.X + Math.Cos(endRad) * radius, center.Y + Math.Sin(endRad) * radius);
            ctx.BeginFigure(start, false);
            ctx.ArcTo(end, new Size(radius, radius), 0, sweepDeg > 180.0, SweepDirection.Clockwise);
            ctx.EndFigure(false);
            return geo;
        }
    }
}
