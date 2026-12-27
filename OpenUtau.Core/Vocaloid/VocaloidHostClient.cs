using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.IO;
using System.Text;
using System.Text.Json.Nodes;
using OpenUtau.Core.Util;
using Serilog;

namespace OpenUtau.Core.Vocaloid {
    public class VocaloidException : Exception {
        public VocaloidException(string message) : base(message) { }
    }

    /// <summary>
    /// Talks to OpenUtau.Vocaloid.Host.exe (a separate, Windows-only x64 process that drives the installed
    /// VOCALOID engine). One request at a time; the host is restarted automatically if it dies or hangs.
    /// </summary>
    public class VocaloidHostClient : SingletonBase<VocaloidHostClient>, IDisposable {
        const string AppId = "OpenUtauBridge";
        readonly object gate = new object();
        Process? proc;

        public string? EngineVersion { get; private set; }

        public static string[] CandidateInstallDirs => new[] {
            @"C:\Program Files\VOCALOID6\Editor",
            @"C:\Program Files\VOCALOID7\Editor",
        };

        public string? InstallDir {
            get {
                var configured = Preferences.Default.VocaloidInstallDir;
                if (!string.IsNullOrWhiteSpace(configured)) {
                    return Directory.Exists(configured) ? configured : null;
                }
                foreach (var dir in CandidateInstallDirs) {
                    if (Directory.Exists(dir)) {
                        return dir;
                    }
                }
                return null;
            }
        }

        public string HostPath {
            get {
                var configured = Preferences.Default.VocaloidHostPath;
                if (!string.IsNullOrWhiteSpace(configured)) {
                    return configured;
                }
                return Path.Combine(AppContext.BaseDirectory, "Vocaloid", "OpenUtau.Vocaloid.Host.exe");
            }
        }

        /// <summary>True when this machine can run the VOCALOID backend at all.</summary>
        public bool IsAvailable => OperatingSystem.IsWindows() && InstallDir != null && File.Exists(HostPath);

        public string UnavailableReason {
            get {
                if (!OperatingSystem.IsWindows()) return "VOCALOID support needs Windows.";
                if (InstallDir == null) return "VOCALOID install folder not found. Set it in preferences (the folder that contains VOCALOID6Plugin.dll or VOCALOID7Plugin.dll).";
                if (!File.Exists(HostPath)) return $"VOCALOID host not found: {HostPath}";
                return string.Empty;
            }
        }

        void EnsureStarted() {
            if (proc != null && !proc.HasExited) {
                return;
            }
            Kill();
            if (!IsAvailable) {
                throw new VocaloidException(UnavailableReason);
            }
            var psi = new ProcessStartInfo(HostPath) {
                UseShellExecute = false,
                CreateNoWindow = true,
                RedirectStandardInput = true,
                RedirectStandardOutput = true,
                RedirectStandardError = true,
                StandardInputEncoding = new UTF8Encoding(false),
                StandardOutputEncoding = new UTF8Encoding(false),
                WorkingDirectory = Path.GetDirectoryName(HostPath)!,
            };
            Log.Information($"Starting VOCALOID host: {HostPath}");
            proc = Process.Start(psi) ?? throw new VocaloidException("Failed to start the VOCALOID host.");
            proc.ErrorDataReceived += (_, e) => {
                if (!string.IsNullOrWhiteSpace(e.Data)) {
                    Log.Information($"[vocaloid-host] {e.Data}");
                }
            };
            proc.BeginErrorReadLine();

            var init = new JsonObject {
                ["cmd"] = "init",
                ["installDir"] = InstallDir,
                ["appId"] = AppId,
                ["explibDir"] = string.IsNullOrWhiteSpace(Preferences.Default.VocaloidExplibDir) ? null : Preferences.Default.VocaloidExplibDir,
            };
            var reply = Exchange(init, TimeSpan.FromSeconds(60));
            EngineVersion = reply["engine"]?.ToString();
            Log.Information($"VOCALOID engine ready: {EngineVersion}");
        }

        JsonObject Exchange(JsonObject request, TimeSpan timeout) {
            var p = proc ?? throw new VocaloidException("VOCALOID host is not running.");
            try {
                p.StandardInput.WriteLine(request.ToJsonString());
                p.StandardInput.Flush();
                var read = p.StandardOutput.ReadLineAsync();
                if (!read.Wait(timeout)) {
                    Kill();
                    throw new VocaloidException($"The VOCALOID engine did not answer within {timeout.TotalSeconds:0}s and was stopped.");
                }
                var line = read.Result;
                if (line == null) {
                    Kill();
                    throw new VocaloidException("The VOCALOID host exited unexpectedly (see the OpenUTAU++ log).");
                }
                var reply = JsonNode.Parse(line)!.AsObject();
                if (reply["ok"]?.GetValue<bool>() != true) {
                    throw new VocaloidException(reply["error"]?.ToString() ?? "unknown VOCALOID host error");
                }
                return reply;
            } catch (IOException) {
                Kill();
                throw new VocaloidException("Lost connection to the VOCALOID host.");
            }
        }

        public JsonObject Send(JsonObject request, TimeSpan timeout) {
            lock (gate) {
                EnsureStarted();
                return Exchange(request, timeout);
            }
        }

        public List<VocaloidBankInfo> ListBanks(bool includeAi = false) {
            var reply = Send(new JsonObject { ["cmd"] = "list", ["includeAi"] = includeAi }, TimeSpan.FromSeconds(60));
            var banks = new List<VocaloidBankInfo>();
            foreach (var node in reply["banks"]!.AsArray()) {
                banks.Add(VocaloidBankInfo.FromJson(node!.AsObject()));
            }
            return banks;
        }

        void Kill() {
            try {
                if (proc != null && !proc.HasExited) {
                    proc.Kill(true);
                }
            } catch (Exception e) {
                Log.Warning(e, "Failed to stop the VOCALOID host.");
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
