using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using OpenUtau.Core;
using OpenUtau.Core.Util;
using Serilog;

namespace OpenUtau.Classic {
    public class ToolsManager : SingletonBase<ToolsManager> {
        static object _locker = new object();

        private readonly List<IResampler> resamplers = new List<IResampler>();
        private readonly List<IWavtool> wavtools = new List<IWavtool>();
        private readonly Dictionary<string, IResampler> resamplersMap
            = new Dictionary<string, IResampler>();
        private readonly Dictionary<string, IWavtool> wavtoolsMap
            = new Dictionary<string, IWavtool>();

        public List<IResampler> Resamplers {
            get {
                lock (_locker) {
                    return resamplers.ToList();
                }
            }
        }

        public List<IWavtool> Wavtools {
            get {
                lock (_locker) {
                    return wavtools.ToList();
                }
            }
        }

        IResampler LoadResampler(string filePath, string basePath) {
            if (!File.Exists(filePath)) {
                return null;
            }
            string ext = Path.GetExtension(filePath).ToLower();
            if ((OS.IsWindows() || !string.IsNullOrEmpty(Preferences.Default.WinePath)) && (ext == ".exe" || ext == ".bat")) {
                return new ExeResampler(filePath, basePath);
            } 
            if (!OS.IsWindows() && (ext == ".sh" || string.IsNullOrEmpty(ext))) {
                return new ExeResampler(filePath, basePath);
            }
            return null;
        }

        IWavtool LoadWavtool(string filePath, string basePath) {
            if (!File.Exists(filePath)) {
                return null;
            }
            string ext = Path.GetExtension(filePath).ToLower();
            if ((OS.IsWindows() || !string.IsNullOrEmpty(Preferences.Default.WinePath)) && (ext == ".exe" || ext == ".bat")) {
                return new ExeWavtool(filePath, basePath);
            } 
            if (!OS.IsWindows() && (ext == ".sh" || string.IsNullOrEmpty(ext))) {
                return new UnixWavtool(filePath, basePath);
            }
            return null;
        }

        public void Initialize() {
            lock (_locker) {
                SearchResamplers();
                SearchWavtools();
            }
        }

        public void SearchResamplers() {
            resamplers.Clear();
            resamplersMap.Clear();
            resamplers.Add(new WorldlineResampler());
            resamplers.Add(new HifisamplerResampler());
            var builtInNames = resamplers.Select(r => r.ToString()).ToHashSet();
            var seenFiles = new HashSet<string>(OS.IsWindows() ? StringComparer.OrdinalIgnoreCase : StringComparer.Ordinal);
            Directory.CreateDirectory(PathManager.Inst.ResamplersPath);
            foreach (string basePath in PathManager.Inst.ResamplersPaths) {
                if (!Directory.Exists(basePath)) {
                    continue;
                }
                try {
                    foreach (var file in Directory.EnumerateFiles(basePath, "*", new EnumerationOptions() {
                        RecurseSubdirectories = true
                    })) {
                        if (!seenFiles.Add(Path.GetFullPath(file))) {
                            continue;
                        }
                        var driver = LoadResampler(file, basePath);
                        if (driver == null) {
                            continue;
                        }
                        // A file named like a built-in resampler would replace it in resamplersMap.
                        if (builtInNames.Contains(driver.ToString())) {
                            Log.Warning($"Skipped resampler {file}: name conflict.");
                            continue;
                        }
                        resamplers.Add(driver);
                    }
                } catch (Exception e) {
                    Log.Error(e, $"Failed to search resamplers in {basePath}.");
                }
            }
            foreach (var resampler in resamplers) {
                resamplersMap[resampler.ToString()] = resampler;
            }
        }

        public void SearchWavtools() {
            wavtools.Clear();
            wavtoolsMap.Clear();
            wavtools.Add(new SharpWavtool(true));
            wavtools.Add(new SharpWavtool(false));
            var seenFiles = new HashSet<string>(OS.IsWindows() ? StringComparer.OrdinalIgnoreCase : StringComparer.Ordinal);
            Directory.CreateDirectory(PathManager.Inst.WavtoolsPath);
            foreach (string basePath in PathManager.Inst.WavtoolsPaths) {
                if (!Directory.Exists(basePath)) {
                    continue;
                }
                try {
                    foreach (var file in Directory.EnumerateFiles(basePath, "*", new EnumerationOptions() {
                        RecurseSubdirectories = true
                    })) {
                        if (!seenFiles.Add(Path.GetFullPath(file))) {
                            continue;
                        }
                        var driver = LoadWavtool(file, basePath);
                        if (driver != null) {
                            wavtools.Add(driver);
                        }
                    }
                } catch (Exception e) {
                    Log.Error(e, $"Failed to search wavtools in {basePath}.");
                }
            }
            foreach (var wavtool in wavtools) {
                wavtoolsMap[wavtool.ToString()] = wavtool;
            }
        }

        public IResampler GetResampler(string name) {
            lock (_locker) {
                if (name != null && resamplersMap.TryGetValue(name, out var resampler)) {
                    return resampler;
                } else {
                    return resamplersMap[WorldlineResampler.name];
                }
            }
        }

        public IWavtool GetWavtool(string name) {
            lock (_locker) {
                if (name != null && wavtoolsMap.TryGetValue(name, out var wavtool)) {
                    return wavtool;
                } else {
                    return wavtoolsMap[SharpWavtool.nameConvergence];
                }
            }
        }
    }
}
