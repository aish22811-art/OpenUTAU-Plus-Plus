using System;
using System.Diagnostics;
using System.Reflection;
using System.Threading;
using System.Threading.Tasks;
using Avalonia;
using Avalonia.Controls;
using Avalonia.Controls.ApplicationLifetimes;
using Avalonia.Input;
using Avalonia.Threading;
using OpenUtau.Classic;
using OpenUtau.Core;
using OpenUtau.Core.Util;
using ReactiveUI;
using ReactiveUI.Primitives;
using ReactiveUI.Primitives.Disposables;
using Serilog;

namespace OpenUtau.App.Views {
    public partial class SplashWindow : Window, IDisposable {
        public SplashWindow() {
            InitializeComponent();
            this.Cursor = new Cursor(StandardCursorType.AppStarting);
            // Screens are not populated yet when Opened fires on X11 and
            // Wayland, so retry on activation changes until they are. This
            // fires several times per launch (GetObservable also pushes the
            // current value on subscribe), so Start() is guarded to run once.
            this.GetObservable(Window.IsActiveProperty)
                .Subscribe(_ => SplashWindow_Opened())
                .DisposeWith(disposable);
        }

        private readonly MultipleDisposable disposable = new();
        private bool started;

        public void Dispose() {
            disposable.Dispose();
        }

        private void SplashWindow_Opened() {
            if (started || (Screens.Primary == null && Screens.ScreenCount == 0)) {
                return;
            }
            started = true;

            Start();
        }

        private readonly Stopwatch moduleTime = new();
        private string module = string.Empty;

        private void ShowModule(string name) {
            module = name;
            moduleTime.Restart();
            UpdateStatus();
        }

        private void UpdateStatus() {
            if (module.Length > 0) {
                StatusText.Text = $"Initializing Modules ({module})... {moduleTime.Elapsed.TotalSeconds:0.0} s";
            }
        }

        private async Task LetScreenDraw() {
            for (var i = 0; i < 2; i++) {
                var frame = new TaskCompletionSource();
                RequestAnimationFrame(_ => frame.TrySetResult());
                // The time limit stops startup hanging if no frame is ever reported.
                await Task.WhenAny(frame.Task, Task.Delay(500));
            }
            await Task.Delay(50);
        }

        private async void Start() {
            var mainThread = Thread.CurrentThread;
            var mainScheduler = TaskScheduler.FromCurrentSynchronizationContext();
            var version = Assembly.GetEntryAssembly()?.GetName().Version;
            VersionText.Text = $"Version {version}";

            // Counts up while a module is still working, so a slow one is visible.
            var ticker = new DispatcherTimer { Interval = TimeSpan.FromMilliseconds(100) };
            ticker.Tick += (_, _) => UpdateStatus();
            ticker.Start();
            StartupProgress.Begin(name => Dispatcher.UIThread.Post(() => ShowModule(name)));

            try {
                // Startup can be faster than the first paint on a slow PC, so paint first.
                await LetScreenDraw();
                Log.Information("Splash screen painted.");
                await Task.Run(() => {
                    Log.Information("Initializing OpenUtau.");
                    StartupProgress.Step("Resamplers and wavtools");
                    ToolsManager.Inst.Initialize();
                    // Before the singer search, so the warnings it raises can be published.
                    DocManager.Inst.Initialize(mainThread, mainScheduler);
                    DocManager.Inst.PostOnUIThread = action => Dispatcher.UIThread.Post(action);
                    SingerManager.Inst.Initialize();
                    OpenUtau.Core.Breaths.BreathLibrary.InstallStock();
                    Log.Information("Initialized OpenUtau.");
                    StartupProgress.Step("Audio engine");
                    InitAudio();
                });
                if (Application.Current?.ApplicationLifetime is IClassicDesktopStyleApplicationLifetime desktop) {
                    StartupProgress.Step("Main window");
                    // Building the window blocks the screen, so let the text be drawn first.
                    await LetScreenDraw();
                    var mainWindow = new MainWindow();
                    mainWindow.Show();
                    desktop.MainWindow = mainWindow;
                    mainWindow.InitProject();
                    LoadingWindow.InitializeLoadingWindow();
                    Close();
                }
            } catch (Exception e) {
                Log.Error(e, "Failed to Start.");
                await MessageBox.ShowError(this, e, "Failed to Start " + AppInfo.Name);
                Close();
            } finally {
                StartupProgress.Finish();
                ticker.Stop();
            }
        }

        private static void InitAudio() {
            Log.Information("Initializing audio.");
            if (OS.IsWindows() && Core.Util.Preferences.Default.AudioBackEnd == 0) {
                try {
                    PlaybackManager.Inst.AudioOutput = new NAudioOutput();
                } catch (Exception e0) {
                    Log.Error(e0, "Failed to init NAudio");
                }
            } else {
                switch (Core.Util.Preferences.Default.AudioBackEnd) {
                    case 0:
                    case 1:
                        try {
                            PlaybackManager.Inst.AudioOutput = new Audio.MiniAudioOutput();
                        } catch (Exception e1) {
                            Log.Error(e1, "Failed to init MiniAudio");
                        }
                        break;
                    case 2:
                        try {
                            PlaybackManager.Inst.AudioOutput = new Audio.SDL3AudioOutput();
                        } catch (Exception e2) {
                            Log.Error(e2, "Failed to init SDL3 Audio");
                        }
                        break;
                }
            }
            Log.Information("Initialized audio.");
        }
    }
}
