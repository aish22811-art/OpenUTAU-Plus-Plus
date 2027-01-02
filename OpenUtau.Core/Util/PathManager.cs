using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Reflection;
using System.Text.RegularExpressions;
using OpenUtau.Core.Ustx;
using OpenUtau.Core.Util;
using Serilog;

namespace OpenUtau.Core {

    public class PathManager : SingletonBase<PathManager> {
        public PathManager() {
            RootPath = Path.GetDirectoryName(Assembly.GetEntryAssembly().Location);
            if (OS.IsMacOS()) {
                string userHome = Environment.GetFolderPath(Environment.SpecialFolder.UserProfile);
                DataPath = Path.Combine(userHome, "Library", "OpenUtau");
                CachePath = Path.Combine(userHome, "Library", "Caches", "OpenUtau");
                HomePathIsAscii = true;
                try {
                    // Deletes old cache.
                    string oldCache = Path.Combine(DataPath, "Cache");
                    if (Directory.Exists(oldCache)) {
                        Directory.Delete(oldCache, true);
                    }
                } catch { }
            } else if (OS.IsLinux()) {
                string userHome = Environment.GetFolderPath(Environment.SpecialFolder.UserProfile);
                string dataHome = Environment.GetEnvironmentVariable("XDG_DATA_HOME");
                if (string.IsNullOrEmpty(dataHome)) {
                    dataHome = Path.Combine(userHome, ".local", "share");
                }
                DataPath = Path.Combine(dataHome, "OpenUtau");
                string cacheHome = Environment.GetEnvironmentVariable("XDG_CACHE_HOME");
                if (string.IsNullOrEmpty(cacheHome)) {
                    cacheHome = Path.Combine(userHome, ".cache");
                }
                CachePath = Path.Combine(cacheHome, "OpenUtau");
                HomePathIsAscii = true;
                AppImagePath = Environment.GetEnvironmentVariable("APPIMAGE");
                if (File.Exists(AppImagePath)) {
                    IsAppImage = Environment.GetEnvironmentVariable("IS_OPENUTAU_APPIMAGE").Equals("true");
                }
            } else {
                // AppContext.BaseDirectory correctly resolves to the application's output
                // directory in both normal execution (portable/installed mode) and during
                // dotnet test, unlike Process.MainModule which points to testhost.exe
                // during tests.
                string appDir = Path.TrimEndingDirectorySeparator(AppContext.BaseDirectory);
                IsInstalled = File.Exists(Path.Combine(appDir, "installed.txt"));
                // OpenUTAU++: always keep user data under Documents\OpenUTAU++, portable or
                // installed alike, so the app's folders are easy to find and survive the
                // app itself being deleted and re-extracted (as during an update).
                string dataHome = Environment.GetFolderPath(Environment.SpecialFolder.Personal);
                DataPath = Path.Combine(dataHome, "OpenUTAU++");
                CachePath = Path.Combine(DataPath, "Cache");
                HomePathIsAscii = true;
                var etor = StringInfo.GetTextElementEnumerator(DataPath);
                while (etor.MoveNext()) {
                    string s = etor.GetTextElement();
                    if (s.Length != 1 || s[0] >= 128) {
                        HomePathIsAscii = false;
                        break;
                    }
                }
            }
        }

        public string RootPath { get; private set; }
        public string DataPath { get; private set; }
        public string CachePath { get; private set; }
        public bool HomePathIsAscii { get; private set; }
        public bool IsInstalled { get; private set; }
        public bool IsAppImage { get; private set; }
        public string AppImagePath { get; private set; }
        public string SingersPathOld => Path.Combine(DataPath, "Content", "Singers");
        public string SingersPath => Path.Combine(DataPath, "Singers");
        public string AdditionalSingersPath => Preferences.Default.AdditionalSingerPath;
        public string SingersInstallPath => Preferences.Default.InstallToAdditionalSingersPath
            && !string.IsNullOrEmpty(Preferences.Default.AdditionalSingerPath)
                ? AdditionalSingersPath
                : SingersPath;
        public string ResamplersPath => Path.Combine(DataPath, "Resamplers");
        public string WavtoolsPath => Path.Combine(DataPath, "Wavtools");
        public string DependencyPath => Path.Combine(DataPath, "Dependencies");
        public string PluginsPath => Path.Combine(DataPath, "Plugins");
        public string DictionariesPath => Path.Combine(DataPath, "Dictionaries");
        public string TemplatesPath => Path.Combine(DataPath, "Templates");
        public string LogsPath => Path.Combine(DataPath, "Logs");
        public string LogFilePath => Path.Combine(DataPath, "Logs", "log.txt");
        public string PrefsFilePath => Path.Combine(DataPath, "prefs.json");
        public string ThemesPath => Path.Combine(DataPath, "Themes");
        public string NotePresetsFilePath => Path.Combine(DataPath, "notepresets.json");
        public string BackupsPath => Path.Combine(DataPath, "Backups");

        // OpenUTAU++ Resources tab default folder paths
        public string DiffSingerDefaultPath => Path.Combine(SingersPath, "DiffSinger");
        public string VoicevoxDefaultPath => Path.Combine(SingersPath, "VOICEVOX");
        public string DeepVocalDefaultPath => Path.Combine(SingersPath, "DeepVocal");
        public string SynthVDefaultPath => Path.Combine(SingersPath, "SynthV");
        public string SynthVStnDefaultPath => Path.Combine(SingersPath, "SynthV (STN)");
        public string SynthV1DefaultPath => Path.Combine(SingersPath, "SynthV1");
        public string SynthV2DefaultPath => Path.Combine(SingersPath, "SynthV2");
        public string SynthVFlatDefaultPath => Path.Combine(SingersPath, "SynthV Flat");
        public string Vocaloid2DefaultPath => Path.Combine(SingersPath, "VOCALOID2");
        public string Vocaloid345DefaultPath => Path.Combine(SingersPath, "VOCALOID345");
        public string Vocaloid6DefaultPath => Path.Combine(SingersPath, "VOCALOID6");
        public string Vocaloid7DefaultPath => Path.Combine(SingersPath, "VOCALOID7");
        public string Vocaloid6ModelsDefaultPath => Path.Combine(Vocaloid6DefaultPath, "Model");
        public string Vocaloid7ModelsDefaultPath => Path.Combine(Vocaloid7DefaultPath, "Model");
        public string SynthVDurationModelsDefaultPath => Path.Combine(DataPath, "Models", "Duration");
        public string SynthVFlatModelsDefaultPath => Path.Combine(DataPath, "Models", "SynthV Flat");
        public string SynthVClfDataDefaultPath => Path.Combine(DataPath, "Models", "clf-data");
        public string SynthVClfData2DefaultPath => Path.Combine(DataPath, "Models", "clf-data2");

        public List<string> GetResourceDefaultPaths(string category) {
            return category switch {
                Preferences.ResourceCategories.Utau => new List<string> { SingersPath },
                Preferences.ResourceCategories.DiffSinger => new List<string> { DiffSingerDefaultPath },
                Preferences.ResourceCategories.Voicevox => new List<string> { VoicevoxDefaultPath },
                Preferences.ResourceCategories.DeepVocal => new List<string> { DeepVocalDefaultPath },
                Preferences.ResourceCategories.SynthV => new List<string> { SynthVDefaultPath },
                Preferences.ResourceCategories.SynthVStn => new List<string> { SynthVStnDefaultPath },
                Preferences.ResourceCategories.SynthV1 => new List<string> { SynthV1DefaultPath },
                Preferences.ResourceCategories.SynthV2 => new List<string> { SynthV2DefaultPath },
                Preferences.ResourceCategories.SynthVFlat => new List<string> { SynthVFlatDefaultPath },
                Preferences.ResourceCategories.Vocaloid2 => new List<string> { Vocaloid2DefaultPath },
                Preferences.ResourceCategories.Vocaloid345 => new List<string> { Vocaloid345DefaultPath },
                Preferences.ResourceCategories.Vocaloid6 => new List<string> { Vocaloid6DefaultPath },
                Preferences.ResourceCategories.Vocaloid7 => new List<string> { Vocaloid7DefaultPath },
                Preferences.ResourceCategories.Vocaloid6Models => new List<string> { Vocaloid6ModelsDefaultPath },
                Preferences.ResourceCategories.Vocaloid7Models => new List<string> { Vocaloid7ModelsDefaultPath },
                Preferences.ResourceCategories.SynthVDurationModels => new List<string> { SynthVDurationModelsDefaultPath },
                Preferences.ResourceCategories.SynthVFlatModels => new List<string> { SynthVFlatModelsDefaultPath },
                Preferences.ResourceCategories.SynthVClfData => new List<string> { SynthVClfDataDefaultPath },
                Preferences.ResourceCategories.SynthVClfData2 => new List<string> { SynthVClfData2DefaultPath },
                Preferences.ResourceCategories.ResamplersWavetools => new List<string> { ResamplersPath, WavtoolsPath },
                _ => new List<string>(),
            };
        }

        public List<string> GetAllResourcePaths(string category) {
            var comparer = OS.IsWindows() ? StringComparer.OrdinalIgnoreCase : StringComparer.Ordinal;
            var list = new List<string>(GetResourceDefaultPaths(category));
            if (category == Preferences.ResourceCategories.Vocaloid6
                && !string.IsNullOrWhiteSpace(Preferences.Default.Vocaloid6Dir)) {
                list.Add(Preferences.Default.Vocaloid6Dir);
            } else if (category == Preferences.ResourceCategories.Vocaloid7
                && !string.IsNullOrWhiteSpace(Preferences.Default.Vocaloid7Dir)) {
                list.Add(Preferences.Default.Vocaloid7Dir);
            } else if (category == Preferences.ResourceCategories.SynthV
                && !string.IsNullOrWhiteSpace(Preferences.Default.SynthVDir)) {
                list.Add(Preferences.Default.SynthVDir);
            }
            list.AddRange(Preferences.GetResourcePaths(category));
            return list.Where(p => !string.IsNullOrWhiteSpace(p)).Distinct(comparer).ToList();
        }

        public List<string> ResamplersPaths {
            get {
                var comparer = OS.IsWindows() ? StringComparer.OrdinalIgnoreCase : StringComparer.Ordinal;
                var list = new List<string> { ResamplersPath };
                foreach (var p in Preferences.GetResourcePaths(Preferences.ResourceCategories.ResamplersWavetools)) {
                    if (Directory.Exists(p)) {
                        list.Add(p);
                    }
                }
                return list.Distinct(comparer).ToList();
            }
        }

        public List<string> WavtoolsPaths {
            get {
                var comparer = OS.IsWindows() ? StringComparer.OrdinalIgnoreCase : StringComparer.Ordinal;
                var list = new List<string> { WavtoolsPath };
                foreach (var p in Preferences.GetResourcePaths(Preferences.ResourceCategories.ResamplersWavetools)) {
                    if (Directory.Exists(p)) {
                        list.Add(p);
                    }
                }
                return list.Distinct(comparer).ToList();
            }
        }

        public List<string> SingersPaths {
            get {
                var comparer = OS.IsWindows() ? StringComparer.OrdinalIgnoreCase : StringComparer.Ordinal;
                var list = new List<string> { SingersPath };
                if (Directory.Exists(SingersPathOld)) {
                    list.Add(SingersPathOld);
                }
                if (Directory.Exists(AdditionalSingersPath)) {
                    list.Add(AdditionalSingersPath);
                }
                string[] singerCategories = {
                    Preferences.ResourceCategories.Utau,
                    Preferences.ResourceCategories.DiffSinger,
                    Preferences.ResourceCategories.Voicevox,
                    Preferences.ResourceCategories.DeepVocal,
                    Preferences.ResourceCategories.SynthV,
                    Preferences.ResourceCategories.SynthVStn,
                    Preferences.ResourceCategories.SynthV1,
                    Preferences.ResourceCategories.SynthV2,
                    Preferences.ResourceCategories.SynthVFlat,
                    Preferences.ResourceCategories.Vocaloid2,
                    Preferences.ResourceCategories.Vocaloid345,
                    Preferences.ResourceCategories.Vocaloid6,
                    Preferences.ResourceCategories.Vocaloid7,
                };
                foreach (var cat in singerCategories) {
                    foreach (var p in Preferences.GetResourcePaths(cat)) {
                        if (Directory.Exists(p)) {
                            list.Add(p);
                        }
                    }
                }
                return list.Distinct(comparer).ToList();
            }
        }

        Regex invalid = new Regex("[\\x00-\\x1f<>:\"/\\\\|?*]|^(CON|PRN|AUX|NUL|COM[0-9]|LPT[0-9]|CLOCK\\$)(\\.|$)|[\\.]$", RegexOptions.IgnoreCase);

        public string GetPartSavePath(string exportPath, string partName, int partNo) {
            var dir = Path.GetDirectoryName(exportPath);
            Directory.CreateDirectory(dir);
            var filename = Path.GetFileNameWithoutExtension(exportPath);
            var name = invalid.Replace(partName, "_");
            if (DocManager.Inst.Project.parts.FindAll(p => p is UVoicePart).Count(p => p.DisplayName == partName) > 1) {
                name += $"_{partNo:D2}";
            }
            return Path.Combine(dir, $"{filename}_{name}.ust");
        }

        public string GetExportPath(string exportPath, UTrack track) {
            var dir = Path.GetDirectoryName(exportPath);
            Directory.CreateDirectory(dir);
            var filename = Path.GetFileNameWithoutExtension(exportPath);
            var trackName = invalid.Replace(track.TrackName, "_");
            if (DocManager.Inst.Project.tracks.Count(t => t.TrackName == track.TrackName) > 1) {
                trackName += $"_{track.TrackNo:D2}";
            }
            return Path.Combine(dir, $"{filename}_{trackName}.wav");
        }

        public void ClearCache() {
            var files = Directory.GetFiles(CachePath);
            foreach (var file in files) {
                try {
                    File.Delete(file);
                } catch (Exception e) {
                    Log.Error(e, $"Failed to delete file {file}");
                }
            }
            var dirs = Directory.GetDirectories(CachePath);
            foreach (var dir in dirs) {
                try {
                    Directory.Delete(dir, true);
                } catch (Exception e) {
                    Log.Error(e, $"Failed to delete dir {dir}");
                }
            }
            OpenUtau.Core.PlaybackManager.Inst.StopPlayback();
            // Drop the slot registry's cache and session: everything below is re-rendered.
            OpenUtau.Core.PlaybackManager.Inst.MixPlanner.Clear();
            OpenUtau.Core.DocManager.Inst.ExecuteCmd(new OpenUtau.Core.WaveformReadyNotification());
        }

        // OpenUTAU++: on first run, if this install has no singers of its own yet,
        // look for an existing OpenUtau (or OpenUTAU++) singers folder elsewhere on
        // this PC and, if one with actual voicebanks in it is found, point the
        // "additional singers" path at it. This makes singers already installed for
        // another OpenUtau build show up here too, with nothing copied or moved and
        // nothing for the user to set up by hand. Runs once; the result (found or
        // not) is remembered in prefs.json so it never has to scan again.
        // OpenUTAU++: automatic external singer scanning has been removed so voicebanks
        // only load from OpenUTAU++'s default folder or directories explicitly configured by the user.
        public void AutoDetectLegacySingers() {
            if (!Preferences.Default.LegacySingersScanDone) {
                Preferences.Default.LegacySingersScanDone = true;
                Preferences.Save();
            }
        }

        IEnumerable<string> LegacySingersCandidates() {
            var candidates = new List<string>();
            try {
                string documents = Environment.GetFolderPath(Environment.SpecialFolder.Personal);
                // The upstream (or a previous) OpenUtau installed data folder.
                candidates.Add(Path.Combine(documents, "OpenUtau", "Singers"));
                // A portable copy of OpenUtau/OpenUTAU++ sitting next to this one, e.g.
                // "...\OpenUtau\Singers" beside "...\OpenUTAU++\Singers".
                string parent = !string.IsNullOrEmpty(RootPath) ? Directory.GetParent(RootPath)?.FullName : null;
                if (!string.IsNullOrEmpty(parent)) {
                    foreach (var dir in SafeEnumerateDirectories(parent)) {
                        candidates.Add(Path.Combine(dir, "Singers"));
                    }
                }
                if (OS.IsWindows()) {
                    foreach (var special in new[] { Environment.SpecialFolder.ProgramFiles, Environment.SpecialFolder.ProgramFilesX86 }) {
                        string pf = Environment.GetFolderPath(special);
                        if (!string.IsNullOrEmpty(pf)) {
                            candidates.Add(Path.Combine(pf, "OpenUtau", "Singers"));
                        }
                    }
                }
            } catch (Exception e) {
                Log.Error(e, "Failed to build legacy singers candidate list.");
            }
            return candidates.Distinct();
        }

        static IEnumerable<string> SafeEnumerateDirectories(string path) {
            try {
                return Directory.EnumerateDirectories(path);
            } catch {
                return Enumerable.Empty<string>();
            }
        }

        static bool HasAnySubdirectory(string path) {
            try {
                return Directory.EnumerateDirectories(path).Any();
            } catch {
                return false;
            }
        }

        readonly object cacheTrimLock = new object();
        int cacheWriteCounter;
        static readonly HashSet<string> tempCacheFileNames = new HashSet<string>(StringComparer.OrdinalIgnoreCase) {
            "temp.bat", "temp_helper.bat", "temp.tmp",
        };

        /// <summary>Marks a cached file as recently used so LRU eviction keeps active projects longer.</summary>
        public void TouchCacheFile(string path) {
            if (string.IsNullOrWhiteSpace(path) || !File.Exists(path)) {
                return;
            }
            try {
                File.SetLastWriteTimeUtc(path, DateTime.UtcNow);
            } catch {
                // Best-effort touch; ignore if file is briefly locked by another reader.
            }
        }

        /// <summary>Called when a new render cache file is written; trims periodically on a background thread.</summary>
        public void NotifyCacheFileWritten() {
            if (Preferences.Default.MaxCacheSizeMB <= 0) {
                return;
            }
            if (System.Threading.Interlocked.Increment(ref cacheWriteCounter) % 10 == 0) {
                System.Threading.Tasks.Task.Run(() => EnforceCacheLimit());
            }
        }

        /// <summary>Removes oldest cached files until total cache size is at or below the configured limit.</summary>
        public void EnforceCacheLimit(long? overrideMaxBytes = null, string? cacheDirOverride = null) {
            string targetDir = string.IsNullOrWhiteSpace(cacheDirOverride) ? CachePath : cacheDirOverride;
            long maxBytes = overrideMaxBytes ?? (Preferences.Default.MaxCacheSizeMB <= 0
                ? 0L
                : Preferences.Default.MaxCacheSizeMB * 1024L * 1024L);
            if (maxBytes <= 0 || !Directory.Exists(targetDir)) {
                return;
            }
            lock (cacheTrimLock) {
                try {
                    var cutoff = DateTime.UtcNow.AddSeconds(-30);
                    var dir = new DirectoryInfo(targetDir);
                    var files = new List<FileInfo>();
                    long totalBytes = 0;
                    foreach (var file in dir.EnumerateFiles("*", SearchOption.AllDirectories)) {
                        try {
                            long len = file.Length;
                            totalBytes += len;
                            if (!tempCacheFileNames.Contains(file.Name) && file.LastWriteTimeUtc < cutoff) {
                                files.Add(file);
                            }
                        } catch {
                            // File disappeared mid-scan.
                        }
                    }
                    if (totalBytes <= maxBytes) {
                        return;
                    }
                    files.Sort((a, b) => {
                        int cmp = a.LastWriteTimeUtc.CompareTo(b.LastWriteTimeUtc);
                        return cmp != 0 ? cmp : a.CreationTimeUtc.CompareTo(b.CreationTimeUtc);
                    });
                    int removed = 0;
                    foreach (var file in files) {
                        if (totalBytes <= maxBytes) {
                            break;
                        }
                        try {
                            long len = file.Length;
                            file.Delete();
                            totalBytes -= len;
                            removed++;
                        } catch {
                            // Skip locked files.
                        }
                    }
                    foreach (var sub in dir.EnumerateDirectories("*", SearchOption.AllDirectories)
                        .OrderByDescending(d => d.FullName.Length)) {
                        try {
                            if (!sub.EnumerateFileSystemInfos().Any()) {
                                sub.Delete();
                            }
                        } catch { }
                    }
                    if (removed > 0) {
                        Log.Information($"Cache limit enforced: removed {removed} oldest file(s), remaining {FormatSize(totalBytes)}");
                    }
                } catch (Exception e) {
                    Log.Warning(e, "Failed to enforce cache size limit.");
                }
            }
        }

        public long GetCacheSizeBytes() {
            if (!Directory.Exists(CachePath)) {
                return 0;
            }
            long total = 0;
            var dir = new DirectoryInfo(CachePath);
            foreach (var file in dir.EnumerateFiles("*", SearchOption.AllDirectories)) {
                try {
                    total += file.Length;
                } catch { }
            }
            return total;
        }

        readonly static string[] sizes = { "B", "KB", "MB", "GB", "TB", "PB", "EB" };
        public static string FormatSize(double bytes) {
            int order = 0;
            while (bytes >= 1024 && order < sizes.Length - 1) {
                order++;
                bytes /= 1024;
            }
            return $"{bytes:0.##}{sizes[order]}";
        }

        public string GetCacheSize() => FormatSize(GetCacheSizeBytes());
    }
}
