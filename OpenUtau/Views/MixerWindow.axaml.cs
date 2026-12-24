using System;
using System.Collections.Generic;
using Avalonia;
using Avalonia.Controls;
using Avalonia.Threading;
using OpenUtau.App.ViewModels;
using OpenUtau.Core.Util;
using ReactiveUI;
using ReactiveUI.Primitives;
using ReactiveUI.Primitives.Disposables;

namespace OpenUtau.App.Views {
    /// <summary>
    /// The mixer: a master strip and one strip per track with pan, fader, level meter, mute, solo and effects.
    /// It is a window of its own, like the detached piano roll: it keeps its size and position, and closing it
    /// only hides it.
    /// </summary>
    public partial class MixerWindow : Window {
        private readonly Func<IReadOnlyList<TrackHeaderViewModel>> source;
        private readonly MixerViewModel viewModel = new MixerViewModel();
        private readonly MultipleDisposable disposable = new();
        private readonly DispatcherTimer meterTimer;
        private bool forceClose;

        public MixerWindow() : this(() => Array.Empty<TrackHeaderViewModel>()) { }

        public MixerWindow(Func<IReadOnlyList<TrackHeaderViewModel>> source) {
            InitializeComponent();
            this.source = source;
            DataContext = viewModel;

            var saved = Preferences.Default.MixerWindowSize;
            Width = saved.Width;
            Height = saved.Height;
            if (saved.TryGetPosition(out int x, out int y)) {
                Position = new PixelPoint(x, y);
            } else {
                WindowStartupLocation = WindowStartupLocation.CenterScreen;
            }
            WindowState = (WindowState)saved.State;

            Refresh();
            // Tracks added, removed or reordered, or a new project opened.
            MessageBus.Current.Listen<TracksRefreshEvent>()
                .Subscribe(_ => Dispatcher.UIThread.Post(Refresh))
                .DisposeWith(disposable);
            Activated += (_, _) => Refresh();

            meterTimer = new DispatcherTimer { Interval = TimeSpan.FromMilliseconds(33) };
            meterTimer.Tick += (_, _) => {
                if (IsVisible) {
                    viewModel.UpdateMeters();
                }
            };
            meterTimer.Start();
        }

        private void Refresh() {
            viewModel.SetStrips(source());
        }

        public void WindowClosing(object? sender, WindowClosingEventArgs e) {
            Preferences.Default.MixerWindowSize.Set(Width, Height, Position.X, Position.Y, (int)WindowState);
            Preferences.Save();
            if (!forceClose) {
                Hide();
                e.Cancel = true;
            } else {
                meterTimer.Stop();
                disposable.Dispose();
            }
        }

        /// <summary>Really closes the window (used when the app exits).</summary>
        public void ForceClose() {
            forceClose = true;
            Close();
        }
    }
}
