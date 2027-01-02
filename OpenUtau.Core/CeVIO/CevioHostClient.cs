using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.IO;
using System.Text;
using System.Linq;
using System.Runtime.Versioning;
using System.Text.Json.Nodes;
using Microsoft.Win32;
using OpenUtau.Core.Util;
using Serilog;

namespace OpenUtau.Core.CeVIO {
    public class CevioException : Exception {
        public CevioException(string message) : base(message) { }
    }

    /// <summary>
    /// Talks to OpenUtau.CeVIO.Host.exe (a separate, Windows-only x64 .NET Framework process that drives the
    /// installed CeVIO AI song engine). One request at a time; the host is restarted automatically if it dies or hangs.
    /// </summary>
    public class CevioHostClient : SingletonBase<CevioHostClient>, IDisposable {
        readonly object gate = new object();
        Process? proc;

        public CevioHostClient() {
            AppDomain.CurrentDomain.ProcessExit += (_, _) => Dispose();
        }

        public int SampleRate { get; private set; } = 48000;

        static bool IsEngineDir(string? dir) {
            try {
                return !string.IsNullOrWhiteSpace(dir) && File.Exists(Path.Combine(dir, "CeVIO.Song.dll"));
            } catch {
                return false;
            }
        }

        /// <summary>The engine folder if dir, or one of its direct subfolders, contains CeVIO.Song.dll.</summary>
        static string? EngineDirIn(string? dir) {
            try {
                if (string.IsNullOrWhiteSpace(dir) || !Directory.Exists(dir)) return null;
                if (IsEngineDir(dir)) return dir;
                foreach (var sub in Directory.EnumerateDirectories(dir)) {
                    if (IsEngineDir(sub)) return sub;
                }
            } catch { }
            return null;
        }

        [SupportedOSPlatform("windows")]
        static IEnumerable<string> RegistryCandidates() {
            var found = new List<string>();
            foreach (var hive in new[] { RegistryHive.LocalMachine, RegistryHive.CurrentUser }) {
                foreach (var view in new[] { RegistryView.Registry64, RegistryView.Registry32 }) {
                    try {
                        using var baseKey = RegistryKey.OpenBaseKey(hive, view);
                        using var uninstall = baseKey.OpenSubKey(@"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall");
                        if (uninstall == null) continue;
                        foreach (var name in uninstall.GetSubKeyNames()) {
                            using var key = uninstall.OpenSubKey(name);
                            var display = key?.GetValue("DisplayName") as string;
                            if (display == null || !display.Contains("CeVIO", StringComparison.OrdinalIgnoreCase)) continue;
                            foreach (var value in new[] { "InstallLocation", "DisplayIcon", "UninstallString" }) {
                                var raw = (key!.GetValue(value) as string)?.Trim().Trim('"');
                                if (string.IsNullOrEmpty(raw)) continue;
                                // DisplayIcon / UninstallString may carry arguments or an icon index.
                                int exe = raw.IndexOf(".exe", StringComparison.OrdinalIgnoreCase);
                                if (exe > 0) raw = raw.Substring(0, exe + 4).Trim('"');
                                found.Add(raw.EndsWith(".exe", StringComparison.OrdinalIgnoreCase) ? Path.GetDirectoryName(raw) ?? raw : raw);
                            }
                        }
                    } catch { }
                }
            }
            return found;
        }

        static IEnumerable<string> WellKnownCandidates() {
            var roots = new List<string>();
            foreach (var drive in DriveInfo.GetDrives()) {
                try {
                    if (drive.DriveType == DriveType.CDRom || !drive.IsReady) continue;
                    roots.Add(drive.RootDirectory.FullName);
                } catch { }
            }
            foreach (var root in roots) {
                foreach (var rel in new[] { "Program Files", "Program Files (x86)", "" }) {
                    foreach (var product in new[] { @"CeVIO\CeVIO AI", "CeVIO AI", @"CeVIO\CeVIO Creative Studio", "CeVIO Creative Studio" }) {
                        yield return Path.Combine(root, rel, product);
                    }
                }
            }
        }

        static readonly HashSet<string> skipDirs = new HashSet<string>(StringComparer.OrdinalIgnoreCase) {
            "Windows", "$Recycle.Bin", "System Volume Information", "ProgramData", "node_modules", ".git",
        };

        /// <summary>Bounded search (3 levels) of every drive for a folder named CeVIO*, for installs in custom places.</summary>
        static string? ScanDrives() {
            foreach (var drive in DriveInfo.GetDrives()) {
                try {
                    if (drive.DriveType == DriveType.CDRom || !drive.IsReady) continue;
                    var hit = ScanDir(drive.RootDirectory.FullName, 0);
                    if (hit != null) return hit;
                } catch { }
            }
            return null;
        }

        static string? ScanDir(string dir, int depth) {
            List<string> subs;
            try { subs = Directory.EnumerateDirectories(dir).ToList(); } catch { return null; }
            foreach (var sub in subs) {
                if (Path.GetFileName(sub).StartsWith("CeVIO", StringComparison.OrdinalIgnoreCase)) {
                    var hit = EngineDirIn(sub);
                    if (hit != null) return hit;
                }
            }
            if (depth >= 2) return null;
            foreach (var sub in subs) {
                if (skipDirs.Contains(Path.GetFileName(sub))) continue;
                var hit = ScanDir(sub, depth + 1);
                if (hit != null) return hit;
            }
            return null;
        }

        static string? DetectInstallDir() {
            if (!OperatingSystem.IsWindows()) return null;
            foreach (var c in RegistryCandidates()) {
                var hit = EngineDirIn(c);
                if (hit != null) return hit;
            }
            foreach (var c in WellKnownCandidates()) {
                var hit = EngineDirIn(c);
                if (hit != null) return hit;
            }
            // Last resort: look around the drives (slower, so only when nothing above matched).
            return ScanDrives();
        }

        readonly object detectGate = new object();
        string? detectedDir;
        DateTime detectedAt = DateTime.MinValue;

        /// <summary>Forget the cached auto-detection result (called before singers are re-listed).</summary>
        public void Redetect() {
            lock (detectGate) {
                detectedAt = DateTime.MinValue;
            }
        }

        public string? InstallDir {
            get {
                var configured = Preferences.Default.CevioInstallDir;
                if (!string.IsNullOrWhiteSpace(configured)) {
                    return EngineDirIn(configured);
                }
                lock (detectGate) {
                    // A found install is kept until it disappears; a miss is retried after a minute.
                    if (detectedDir != null && IsEngineDir(detectedDir) && detectedAt != DateTime.MinValue) {
                        return detectedDir;
                    }
                    if (detectedAt == DateTime.MinValue || DateTime.UtcNow - detectedAt > TimeSpan.FromMinutes(1)) {
                        detectedDir = DetectInstallDir();
                        detectedAt = DateTime.UtcNow;
                        if (detectedDir != null) {
                            Log.Information($"CeVIO AI found at {detectedDir}");
                        }
                    }
                    return detectedDir;
                }
            }
        }

        public string HostPath {
            get {
                var configured = Preferences.Default.CevioHostPath;
                if (!string.IsNullOrWhiteSpace(configured)) {
                    return configured;
                }
                return Path.Combine(AppContext.BaseDirectory, "CeVIO", "OpenUtau.CeVIO.Host.exe");
            }
        }

        /// <summary>True when this machine can run the CeVIO backend at all.</summary>
        public bool IsAvailable => OperatingSystem.IsWindows() && InstallDir != null && File.Exists(HostPath);

        public string UnavailableReason {
            get {
                if (!OperatingSystem.IsWindows()) return "CeVIO support needs Windows.";
                if (InstallDir == null) return "CeVIO AI was not found on this computer (looked in the registry and on all drives for CeVIO.Song.dll). Set CevioInstallDir in prefs.json to its folder.";
                if (!File.Exists(HostPath)) return $"CeVIO host not found: {HostPath}";
                return string.Empty;
            }
        }

        void EnsureStarted() {
            if (proc != null && !proc.HasExited) {
                return;
            }
            Kill();
            if (!IsAvailable) {
                throw new CevioException(UnavailableReason);
            }
            var psi = new ProcessStartInfo(HostPath) {
                UseShellExecute = false,
                CreateNoWindow = true,
                RedirectStandardInput = true,
                RedirectStandardOutput = true,
                RedirectStandardError = true,
                StandardInputEncoding = new UTF8Encoding(false),
                StandardOutputEncoding = new UTF8Encoding(false),
                StandardErrorEncoding = new UTF8Encoding(false),
                WorkingDirectory = Path.GetDirectoryName(HostPath)!,
            };
            Log.Information($"Starting CeVIO host: {HostPath}");
            proc = Process.Start(psi) ?? throw new CevioException("Failed to start the CeVIO host.");
            proc.ErrorDataReceived += (_, e) => {
                if (!string.IsNullOrWhiteSpace(e.Data)) {
                    Log.Information($"[cevio-host] {e.Data}");
                }
            };
            proc.BeginErrorReadLine();

            var init = new JsonObject {
                ["cmd"] = "init",
                ["installDir"] = InstallDir,
            };
            var reply = Exchange(init, TimeSpan.FromSeconds(60));
            SampleRate = reply["sampleRate"]?.GetValue<int>() ?? 48000;
            Log.Information($"CeVIO engine ready ({SampleRate} Hz)");
        }

        JsonObject Exchange(JsonObject request, TimeSpan timeout) {
            var p = proc ?? throw new CevioException("CeVIO host is not running.");
            try {
                p.StandardInput.WriteLine(request.ToJsonString());
                p.StandardInput.Flush();
                var read = p.StandardOutput.ReadLineAsync();
                if (!read.Wait(timeout)) {
                    Kill();
                    throw new CevioException($"The CeVIO engine did not answer within {timeout.TotalSeconds:0}s and was stopped.");
                }
                var line = read.Result;
                if (line == null) {
                    Kill();
                    throw new CevioException("The CeVIO host exited unexpectedly (see the OpenUtau log).");
                }
                var reply = JsonNode.Parse(line)!.AsObject();
                if (reply["ok"]?.GetValue<bool>() != true) {
                    throw new CevioException(reply["error"]?.ToString() ?? "unknown CeVIO host error");
                }
                return reply;
            } catch (IOException) {
                Kill();
                throw new CevioException("Lost connection to the CeVIO host.");
            }
        }

        public JsonObject Send(JsonObject request, TimeSpan timeout) {
            lock (gate) {
                EnsureStarted();
                return Exchange(request, timeout);
            }
        }

        public List<CevioVoiceInfo> ListVoices() {
            var reply = Send(new JsonObject { ["cmd"] = "list" }, TimeSpan.FromSeconds(60));
            var voices = new List<CevioVoiceInfo>();
            foreach (var node in reply["voices"]!.AsArray()) {
                voices.Add(CevioVoiceInfo.FromJson(node!.AsObject()));
            }
            return voices;
        }

        void Kill() {
            try {
                if (proc != null && !proc.HasExited) {
                    proc.Kill(true);
                }
            } catch (Exception e) {
                Log.Warning(e, "Failed to stop the CeVIO host.");
            }
            proc?.Dispose();
            proc = null;
        }

        public void Dispose() {
            lock (gate) {
                if (proc != null && !proc.HasExited) {
                    try {
                        proc.StandardInput.WriteLine("{\"cmd\":\"quit\"}");
                        proc.WaitForExit(2000);
                    } catch { }
                }
                Kill();
            }
        }
    }
}
