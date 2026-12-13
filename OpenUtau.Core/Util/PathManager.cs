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

        public List<string> SingersPaths {
            get {
                var list = new List<string> { SingersPath };
                if (Directory.Exists(SingersPathOld)) {
                    list.Add(SingersPathOld);
                }
                if (Directory.Exists(AdditionalSingersPath)) {
                    list.Add(AdditionalSingersPath);
                }
                return list.Distinct().ToList();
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
        public void AutoDetectLegacySingers() {
            if (Preferences.Default.LegacySingersScanDone) {
                return;
            }
            Preferences.Default.LegacySingersScanDone = true;
            try {
                bool hasOwnSingers = Directory.Exists(SingersPath) && HasAnySubdirectory(SingersPath);
                bool hasAdditional = !string.IsNullOrEmpty(Preferences.Default.AdditionalSingerPath)
                    && Directory.Exists(Preferences.Default.AdditionalSingerPath);
                if (hasOwnSingers || hasAdditional) {
                    return;
                }
                foreach (var candidate in LegacySingersCandidates()) {
                    if (Directory.Exists(candidate) && HasAnySubdirectory(candidate)) {
                        Log.Information($"Found existing singers at {candidate}; using it as the additional singers path.");
                        Preferences.Default.AdditionalSingerPath = candidate;
                        break;
                    }
                }
            } finally {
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

        readonly static string[] sizes = { "B", "KB", "MB", "GB", "TB", "PB", "EB" };
        public string GetCacheSize() {
            if (!Directory.Exists(CachePath)) {
                return "0B";
            }
            var dir = new DirectoryInfo(CachePath);
            double size = dir.GetFiles("*", SearchOption.AllDirectories).Sum(f => f.Length);
            int order = 0;
            while (size >= 1024 && order < sizes.Length - 1) {
                order++;
                size = size / 1024;
            }
            return $"{size:0.##}{sizes[order]}";
        }
    }
}
