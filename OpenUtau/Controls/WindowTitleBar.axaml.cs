using System;
using System.Runtime.CompilerServices;
using Avalonia;
using Avalonia.Controls;
using Avalonia.Input;
using Avalonia.Interactivity;
using Avalonia.Media;
using OpenUtau.App.Views;

namespace OpenUtau.App.Controls {
    /// <summary>
    /// The title bar of every window, placed by the shared window template in Styles.axaml.
    /// Windows only: macOS and Linux keep their own title bars.
    /// </summary>
    public partial class WindowTitleBar : UserControl {
        private const double BarHeight = 32;
        private static readonly ConditionalWeakTable<Window, object> resized = new();
        private Window? window;

        public WindowTitleBar() {
            InitializeComponent();
            IsVisible = false;
        }

        protected override void OnAttachedToVisualTree(VisualTreeAttachmentEventArgs e) {
            base.OnAttachedToVisualTree(e);
            if (!OS.IsWindows() || TopLevel.GetTopLevel(this) is not Window host
                || host is SplashWindow || host is LoadingWindow) {
                return;
            }
            window = host;
            window.ExtendClientAreaToDecorationsHint = true;
            window.ExtendClientAreaTitleBarHeightHint = -1;
            window.WindowDecorations = Avalonia.Controls.WindowDecorations.BorderOnly;
            MakeRoom(window);
            window.PropertyChanged += OnWindowPropertyChanged;
            Refresh();
        }

        protected override void OnDetachedFromVisualTree(VisualTreeAttachmentEventArgs e) {
            if (window != null) {
                window.PropertyChanged -= OnWindowPropertyChanged;
                window = null;
            }
            base.OnDetachedFromVisualTree(e);
        }

        // Dialogs with a fixed height grow by the bar's height, so their bottom is not cut off.
        // The main window and piano roll remember their own size, so they are left alone.
        private static void MakeRoom(Window host) {
            if (host is MainWindow || host is PianoRollDetachedWindow || resized.TryGetValue(host, out _)) {
                return;
            }
            resized.Add(host, new object());
            bool autoHeight = host.SizeToContent == SizeToContent.Height
                || host.SizeToContent == SizeToContent.WidthAndHeight;
            if (host.MinHeight > 0) {
                host.MinHeight += BarHeight;
            }
            if (!autoHeight && !double.IsNaN(host.Height)) {
                host.Height += BarHeight;
            }
        }

        private void OnWindowPropertyChanged(object? sender, AvaloniaPropertyChangedEventArgs e) {
            if (e.Property == Window.TitleProperty || e.Property == Window.WindowStateProperty
                || e.Property == Window.CanResizeProperty) {
                Refresh();
            }
        }

        private void Refresh() {
            if (window == null) {
                return;
            }
            IsVisible = window.WindowState != WindowState.FullScreen;
            TitleText.Text = window.Title;
            MinimizeButton.IsVisible = window.CanMinimize;
            MaximizeButton.IsVisible = window.CanResize && window.CanMaximize;
            // Same space on both sides keeps the title in the middle.
            int buttons = 1 + (MinimizeButton.IsVisible ? 1 : 0) + (MaximizeButton.IsVisible ? 1 : 0);
            double side = Math.Max(buttons * 46, 30) + 4;
            TitleText.Margin = new Thickness(side, 0);
            MaximizeIcon.Data = Geometry.Parse(window.WindowState == WindowState.Maximized
                ? "M0.5,2.5 H8.5 V10.5 H0.5 Z M2.5,2.5 V0.5 H10.5 V8.5 H8.5"
                : "M0.5,0.5 H10.5 V10.5 H0.5 Z");
        }

        private void OnBarPressed(object? sender, PointerPressedEventArgs args) {
            if (window == null || !args.GetCurrentPoint(this).Properties.IsLeftButtonPressed) {
                return;
            }
            if (args.ClickCount == 2 && MaximizeButton.IsVisible) {
                ToggleMaximize();
            } else {
                window.BeginMoveDrag(args);
            }
            args.Handled = true;
        }

        private void ToggleMaximize() {
            if (window != null) {
                window.WindowState = window.WindowState == WindowState.Maximized
                    ? WindowState.Normal
                    : WindowState.Maximized;
            }
        }

        private void OnMinimizeClick(object? sender, RoutedEventArgs args) {
            if (window != null) {
                window.WindowState = WindowState.Minimized;
            }
        }

        private void OnMaximizeClick(object? sender, RoutedEventArgs args) => ToggleMaximize();
        private void OnCloseClick(object? sender, RoutedEventArgs args) => window?.Close();
    }
}
