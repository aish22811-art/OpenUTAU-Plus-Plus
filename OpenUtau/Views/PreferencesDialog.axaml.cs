using System;
using System.IO;
using System.Linq;
using System.Threading.Tasks;
using Avalonia.Controls;
using Avalonia.Input;
using Avalonia.Interactivity;
using Avalonia.Layout;
using Avalonia.Media;
using Avalonia.Platform.Storage;
using OpenUtau.Classic;
using OpenUtau.Core.Util;
using OpenUtau.App.ViewModels;
using OpenUtau.Colors;
using OpenUtau.Core;

namespace OpenUtau.App.Views {
    public partial class PreferencesDialog : Window {
        private PreferencesViewModel? viewModel => this.DataContext as PreferencesViewModel;   

        public PreferencesDialog() {
            InitializeComponent();
            AddHandler(KeyDownEvent, OnShortcutKeyDown, RoutingStrategies.Tunnel);
            BuildShortcutList();
            BuildResourceList();
        }

        // The action waiting for a key press, if any.
        private string? capturing;

        private void BuildShortcutList() {
            ShortcutList.Children.Clear();
            foreach (var action in Shortcuts.Actions) {
                var id = action.Id;
                var row = new Grid { ColumnDefinitions = new ColumnDefinitions("*,150,Auto,Auto") };
                var label = new TextBlock { Text = ThemeManager.GetString(action.LabelKey) };
                var keys = new Button {
                    Content = capturing == id
                        ? ThemeManager.GetString("prefs.shortcuts.press")
                        : Shortcuts.Get(id)?.ToString() ?? "-",
                    HorizontalAlignment = Avalonia.Layout.HorizontalAlignment.Stretch,
                    Focusable = false,
                };
                keys.Click += (_, _) => { capturing = id; ShortcutStatus.Text = string.Empty; BuildShortcutList(); };
                var clear = new Button { Content = ThemeManager.GetString("prefs.shortcuts.clear"), Focusable = false };
                clear.Click += (_, _) => { capturing = null; Shortcuts.Set(id, null); BuildShortcutList(); };
                var reset = new Button { Content = ThemeManager.GetString("button.reset"), Focusable = false };
                reset.Click += (_, _) => { capturing = null; ShowDisplaced(Shortcuts.Reset(id)); BuildShortcutList(); };
                Grid.SetColumn(keys, 1);
                Grid.SetColumn(clear, 2);
                Grid.SetColumn(reset, 3);
                row.Children.Add(label);
                row.Children.Add(keys);
                row.Children.Add(clear);
                row.Children.Add(reset);
                ShortcutList.Children.Add(row);
            }
        }

        private void ShowDisplaced(string? labelKey) {
            ShortcutStatus.Text = labelKey == null
                ? string.Empty
                : string.Format(ThemeManager.GetString("prefs.shortcuts.moved"), ThemeManager.GetString(labelKey));
        }

        private void OnShortcutKeyDown(object? sender, KeyEventArgs e) {
            if (capturing == null) {
                return;
            }
            e.Handled = true;
            if (e.Key is Key.LeftCtrl or Key.RightCtrl or Key.LeftShift or Key.RightShift
                or Key.LeftAlt or Key.RightAlt or Key.LWin or Key.RWin or Key.None) {
                return; // Wait for the main key.
            }
            if (e.Key != Key.Escape) {
                ShowDisplaced(Shortcuts.Set(capturing, new KeyGesture(e.Key, e.KeyModifiers)));
            }
            capturing = null;
            BuildShortcutList();
        }

        void ResetAllShortcuts(object? sender, RoutedEventArgs e) {
            capturing = null;
            Shortcuts.ResetAll();
            ShortcutStatus.Text = string.Empty;
            BuildShortcutList();
        }

        void OnMetronomeSliderPointerPressed(object? sender, PointerPressedEventArgs e) {
            if (sender is not Slider slider || viewModel == null) {
                return;
            }
            var point = e.GetCurrentPoint(slider);
            if (!point.Properties.IsRightButtonPressed) {
                return;
            }
            switch (slider.Tag as string) {
                case "MetronomeVolume":
                    viewModel.ResetMetronomeVolume();
                    break;
                case "MetronomeHighFrequency":
                    viewModel.ResetMetronomeHighFrequency();
                    break;
                case "MetronomeLowFrequency":
                    viewModel.ResetMetronomeLowFrequency();
                    break;
            }
            e.Handled = true;
        }

        void OpenSingersFolder(object sender, RoutedEventArgs e) {
            try {
                Directory.CreateDirectory(viewModel!.SingerPath);
                OS.OpenFolder(viewModel!.SingerPath);
            } catch (Exception ex) {
                DocManager.Inst.ExecuteCmd(new ErrorMessageNotification(ex));
            }
        }

        void OpenAddlSingersFolder(object sender, RoutedEventArgs e) {
            try {
                if (Directory.Exists(viewModel!.AdditionalSingersPath)) {
                    OS.OpenFolder(viewModel!.AdditionalSingersPath);
                }
            } catch (Exception ex) {
                DocManager.Inst.ExecuteCmd(new ErrorMessageNotification(ex));
            }
        }

        void ResetAddlSingersPath(object sender, RoutedEventArgs e) {
            viewModel!.SetAddlSingersPath(string.Empty);
        }

        async void SelectAddlSingersPath(object sender, RoutedEventArgs e) {
            var path = await FilePicker.OpenFolderAboutSinger(this, "prefs.paths.addlsinger");
            if (string.IsNullOrEmpty(path)) {
                return;
            }
            if (Directory.Exists(path)) {
                viewModel!.SetAddlSingersPath(path);
            }
        }

        async void ReloadSingers(object sender, RoutedEventArgs e) {
            LoadingWindow.BeginLoading(this);
            await Task.Run(() => {
                SingerManager.Inst.SearchAllSingers();
            });
            DocManager.Inst.ExecuteCmd(new SingersRefreshedNotification());
            LoadingWindow.EndLoading();
        }

        void ResetVLabelerPath(object sender, RoutedEventArgs e) {
            viewModel!.SetVLabelerPath(string.Empty);
        }

        async void SelectVLabelerPath(object sender, RoutedEventArgs e) {
            var type = OS.IsWindows() ? FilePicker.EXE : OS.IsMacOS() ? FilePicker.APP : FilePickerFileTypes.All;
            var path = await FilePicker.OpenFile(this, "prefs.advanced.vlabelerpath", type);
            if (string.IsNullOrEmpty(path)) {
                return;
            }
            if (OS.AppExists(path)) {
                viewModel!.SetVLabelerPath(path);
            }
        }

        void ResetSetParamPath(object sender, RoutedEventArgs e) {
            viewModel!.SetSetParamPath(string.Empty);
        }

        async void SelectSetParamPath(object sender, RoutedEventArgs e) {
            var path = await FilePicker.OpenFile(this, "prefs.otoeditor.setparampath", FilePicker.EXE);
            if (string.IsNullOrEmpty(path)) {
                return;
            }
            if (File.Exists(path)) {
                viewModel!.SetSetParamPath(path);
            }
        }

        async void SelectUiFont(object sender, RoutedEventArgs e) {
            var path = await FilePicker.OpenFile(this, "prefs.appearance.customfont.select", FilePicker.FontFiles);
            if (!string.IsNullOrEmpty(path) && UiFontManager.IsSupportedFontPath(path)) {
                viewModel!.SetUiFontPath(path);
            }
        }

        void ResetUiFont(object sender, RoutedEventArgs e) {
            viewModel!.ResetUiFont();
        }
        
        void ResetWinePath(object sender, RoutedEventArgs e) {
            ((PreferencesViewModel)DataContext!).SetWinePath(string.Empty);
        }

        async void SelectWinePath(object sender, RoutedEventArgs e) {
            var path = await FilePicker.OpenFile(this, "prefs.advanced.winepath", FilePicker.UnixExecutable);
            if (string.IsNullOrEmpty(path)) {
                return;
            }
            if (File.Exists(path)) {
                ((PreferencesViewModel)DataContext!).SetWinePath(path);
            }
        }

        void DetectWinePath(object sender, RoutedEventArgs e) {
            string[] wineNames = { "wine", "wine64", "wine32", "wine32on64" };
            string winePath = string.Empty;

            foreach (string wineName in wineNames) {
                winePath = OS.WhereIs(wineName);
                if (!string.IsNullOrEmpty(winePath)) {
                    break;
                }
            }

            if (string.IsNullOrEmpty(winePath)) {
                return;
            }

            ((PreferencesViewModel)DataContext!).SetWinePath(winePath);
        }

        void OpenCustomThemeEditor(object sender, RoutedEventArgs e) {
            if (CustomTheme.IsPackageTheme(viewModel!.ThemeName)) return;
            ThemeEditorWindow.Show(CustomTheme.Themes[viewModel!.ThemeName]);
        }

        void OnCustomThemeCreate(object sender, RoutedEventArgs e) {
            var dialog = new TypeInDialog {
                Title = ThemeManager.GetString("prefs.appearance.customtheme.create.title")
            };
            dialog.SetPrompt(ThemeManager.GetString("prefs.appearance.customtheme.create.prompt"));
            dialog.onFinish = s => {
                if (string.IsNullOrEmpty(s)) {
                    MessageBox.ShowModal(this, 
                        ThemeManager.GetString("prefs.appearance.customtheme.create.empty"),
                        ThemeManager.GetString("prefs.appearance.customtheme.create.title"));
                    return;
                }

                string filename = string.Join("", s.Where(c => Char.IsLetterOrDigit(c) || c == ' '))
                                        .Replace(" ", "-").ToLower() + ".yaml";

                var themeYaml = new CustomTheme.ThemeYaml { Name = s };

                File.WriteAllText(Path.Join(PathManager.Inst.ThemesPath, filename),
                    Yaml.DefaultSerializer.Serialize(themeYaml));
                viewModel!.RefreshThemes();
            };
            dialog.ShowDialog(this);
        }

        async void OnCustomThemeDelete(object sender, RoutedEventArgs e) {
            if (CustomTheme.IsPackageTheme(viewModel!.ThemeName)) return;
            var result = await MessageBox.Show(
                this,
                ThemeManager.GetString("prefs.appearance.customtheme.delete.message"),
                ThemeManager.GetString("prefs.appearance.customtheme.delete.title"),
                MessageBox.MessageBoxButtons.YesNo);
            if (result == MessageBox.MessageBoxResult.Yes) {
                string previousTheme = viewModel!.ThemeItems.TakeWhile(x => x != viewModel!.ThemeName).LastOrDefault()!;
                File.Delete(CustomTheme.Themes[viewModel!.ThemeName]);
                viewModel!.RefreshThemes();
                viewModel!.ThemeName = previousTheme;
            }
        }

        private void BuildResourceList() {
            if (ResourceList == null) {
                return;
            }
            ResourceList.Children.Clear();

            AddResourceCategory("prefs.resources.utau", Preferences.ResourceCategories.Utau);
            AddResourceCategory("prefs.resources.diffsinger", Preferences.ResourceCategories.DiffSinger);
            AddResourceCategory("prefs.resources.voicevox", Preferences.ResourceCategories.Voicevox);
            AddResourceCategory("prefs.resources.deepvocal", Preferences.ResourceCategories.DeepVocal);
            AddResourceCategory("prefs.resources.synthvstn", Preferences.ResourceCategories.SynthVStn);
            AddResourceCategory("prefs.resources.synthv1", Preferences.ResourceCategories.SynthV1);
            AddResourceCategory("prefs.resources.synthv2", Preferences.ResourceCategories.SynthV2);
            AddResourceCategory("prefs.resources.synthvflat", Preferences.ResourceCategories.SynthVFlat);
            AddResourceCategory("prefs.resources.vocaloid2", Preferences.ResourceCategories.Vocaloid2);
            AddResourceCategory("prefs.resources.vocaloid345", Preferences.ResourceCategories.Vocaloid345);
            AddResourceCategory("prefs.resources.vocaloid6", Preferences.ResourceCategories.Vocaloid6);
            AddResourceCategory("prefs.resources.vocaloid7", Preferences.ResourceCategories.Vocaloid7);

            AddResourceSeparator();

            ResourceList.Children.Add(new TextBlock {
                Text = ThemeManager.GetString("prefs.resources.models"),
                FontWeight = FontWeight.Bold,
                FontSize = 14,
                Margin = new Avalonia.Thickness(0, 2, 0, 2),
            });

            AddResourceCategory("prefs.resources.vocaloid6", Preferences.ResourceCategories.Vocaloid6Models);
            AddResourceCategory("prefs.resources.vocaloid7", Preferences.ResourceCategories.Vocaloid7Models);
            AddResourceCategory("prefs.resources.synthvdurationmodels", Preferences.ResourceCategories.SynthVDurationModels);
            AddResourceCategory("prefs.resources.synthvflatmodels", Preferences.ResourceCategories.SynthVFlatModels);
            AddResourceCategory("prefs.resources.synthvclfdata", Preferences.ResourceCategories.SynthVClfData);
            AddResourceCategory("prefs.resources.synthvclfdata2", Preferences.ResourceCategories.SynthVClfData2);

            AddResourceSeparator();

            AddResourceCategory("prefs.resources.resamplerswavetools", Preferences.ResourceCategories.ResamplersWavetools);

            AddResourceSeparator();
        }

        private void AddResourceSeparator() {
            ResourceList.Children.Add(new Separator {
                Margin = new Avalonia.Thickness(0, 6, 0, 6),
                Height = 1,
                Opacity = 0.5,
            });
        }

        private void AddResourceCategory(string labelKey, string category) {
            var title = ThemeManager.GetString(labelKey);
            var header = new Grid {
                ColumnDefinitions = new ColumnDefinitions("*,Auto"),
                Margin = new Avalonia.Thickness(0, 4, 0, 0),
            };
            var label = new TextBlock {
                Text = title,
                FontWeight = FontWeight.SemiBold,
                VerticalAlignment = VerticalAlignment.Center,
            };
            var addButton = new Button {
                Content = ThemeManager.GetString("prefs.resources.addfolder"),
                HorizontalAlignment = HorizontalAlignment.Right,
            };
            addButton.Click += async (_, _) => await AddResourceFolder(title, category);
            Grid.SetColumn(label, 0);
            Grid.SetColumn(addButton, 1);
            header.Children.Add(label);
            header.Children.Add(addButton);
            ResourceList.Children.Add(header);

            foreach (var defaultPath in PathManager.Inst.GetResourceDefaultPaths(category)) {
                AddResourcePathRow(defaultPath, category, isCustom: false);
            }
            foreach (var customPath in Preferences.GetResourcePaths(category)) {
                AddResourcePathRow(customPath, category, isCustom: true);
            }
        }

        private void AddResourcePathRow(string path, string category, bool isCustom) {
            var row = new Grid {
                ColumnDefinitions = isCustom
                    ? new ColumnDefinitions("*,6,Auto,6,Auto")
                    : new ColumnDefinitions("*,6,Auto"),
                Margin = new Avalonia.Thickness(8, 0, 0, 0),
            };
            var box = new TextBox {
                Text = path,
                FontSize = 11,
                TextWrapping = TextWrapping.Wrap,
                IsReadOnly = true,
                Focusable = false,
            };
            box.Classes.Add("no-input");

            var openButton = new Button {
                Content = ThemeManager.GetString("button.open"),
            };
            openButton.Click += (_, _) => {
                try {
                    if (!isCustom) {
                        Directory.CreateDirectory(path);
                    }
                    if (Directory.Exists(path)) {
                        OS.OpenFolder(path);
                    }
                } catch (Exception ex) {
                    DocManager.Inst.ExecuteCmd(new ErrorMessageNotification(ex));
                }
            };

            Grid.SetColumn(box, 0);
            Grid.SetColumn(openButton, 2);
            row.Children.Add(box);
            row.Children.Add(openButton);

            if (isCustom) {
                var removeButton = new Button {
                    Content = ThemeManager.GetString("button.remove"),
                };
                removeButton.Click += (_, _) => {
                    Preferences.RemoveResourcePath(category, path);
                    BuildResourceList();
                };
                Grid.SetColumn(removeButton, 4);
                row.Children.Add(removeButton);
            }

            ResourceList.Children.Add(row);
        }

        private async Task AddResourceFolder(string title, string category) {
            var folders = await StorageProvider.OpenFolderPickerAsync(new FolderPickerOpenOptions {
                Title = title,
                AllowMultiple = true,
            });
            if (folders == null || folders.Count == 0) {
                return;
            }
            bool changed = false;
            foreach (var folder in folders) {
                var localPath = folder.TryGetLocalPath();
                if (!string.IsNullOrWhiteSpace(localPath) && Directory.Exists(localPath)) {
                    changed |= Preferences.AddResourcePath(category, localPath);
                }
            }
            if (changed) {
                BuildResourceList();
            }
        }

        async void ReloadResources(object sender, RoutedEventArgs e) {
            LoadingWindow.BeginLoading(this);
            await Task.Run(() => {
                SingerManager.Inst.SearchAllSingers();
                ToolsManager.Inst.Initialize();
            });
            DocManager.Inst.ExecuteCmd(new SingersRefreshedNotification());
            LoadingWindow.EndLoading();
        }
    }
}
