using System;
using System.Diagnostics;
using Serilog;

namespace OpenUtau.Core.Util {
    /// <summary>
    /// Tells the splash screen which module is starting, and logs how long each one took.
    /// Does nothing once startup is over.
    /// </summary>
    public static class StartupProgress {
        private static Action<string>? listener;
        private static string? current;
        private static readonly Stopwatch stopwatch = new Stopwatch();

        public static void Begin(Action<string> onModule) {
            listener = onModule;
        }

        public static void Step(string module) {
            if (listener == null) {
                return;
            }
            LogCurrent();
            current = module;
            stopwatch.Restart();
            listener(module);
        }

        public static void Finish() {
            LogCurrent();
            current = null;
            listener = null;
        }

        private static void LogCurrent() {
            if (current != null) {
                Log.Information($"Startup module '{current}' took {stopwatch.Elapsed.TotalSeconds:0.000} s");
            }
        }
    }
}
