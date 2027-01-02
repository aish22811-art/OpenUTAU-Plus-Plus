using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Text;
using System.Text.Json.Serialization;
using OpenUtau.Core.Render;
using Serilog;

namespace OpenUtau.Core.Util {

    public static class Preferences {
        public static SerializablePreferences Default { get; private set; }

        static Preferences() {
            Load();
        }

        public static void Save() {
            try {
                File.WriteAllText(PathManager.Inst.PrefsFilePath,
                    Json.Serialize(Default, Json.WriteIndentedOptions),
                    Encoding.UTF8);
            } catch (Exception e) {
                Log.Error(e, "Failed to save prefs.");
            }
        }

        public static void Reset() {
            Default = new SerializablePreferences();
            try
            {
                string exePath = Path.GetDirectoryName(Process.GetCurrentProcess().MainModule.FileName);
                string shippedPrefsPath = Path.Combine(exePath, "prefs-default.json");
                if (File.Exists(shippedPrefsPath)) {
                    var shippedPrefs = Json.Deserialize<SerializablePreferences>(
                        File.ReadAllText(shippedPrefsPath, Encoding.UTF8));
                    if (shippedPrefs != null) {
                        Default = shippedPrefs;
                    }
                }
            } catch(Exception e){
                Log.Error(e, "failed to load prefs-default.json");
            }
            Save();
        }

        public static List<string> GetSingerSearchPaths() {
            return new List<string>(Default.SingerSearchPaths);
        }

        public static void SetSingerSearchPaths(List<string> paths) {
            Default.SingerSearchPaths = new List<string>(paths);
            Save();
        }

        public static class ResourceCategories {
            public const string Utau = "utau";
            public const string DiffSinger = "diffsinger";
            public const string Voicevox = "voicevox";
            public const string DeepVocal = "deepvocal";
            public const string SynthV = "synthv";
            public const string SynthVStn = "synthv_stn";
            public const string SynthV1 = "synthv1";
            public const string SynthV2 = "synthv2";
            public const string SynthVFlat = "synthv_flat";
            public const string Vocaloid2 = "vocaloid2";
            public const string Vocaloid345 = "vocaloid345";
            public const string Vocaloid6 = "vocaloid6";
            public const string Vocaloid7 = "vocaloid7";
            public const string Vocaloid6Models = "vocaloid6_models";
            public const string Vocaloid7Models = "vocaloid7_models";
            public const string SynthVDurationModels = "synthv_duration_models";
            public const string SynthVFlatModels = "synthv_flat_models";
            public const string SynthVClfData = "synthv_clf_data";
            public const string SynthVClfData2 = "synthv_clf_data2";
            public const string ResamplersWavetools = "resamplers_wavtools";
        }

        private static List<string> GetResourceListRef(string category) {
            return category switch {
                ResourceCategories.Utau => Default.UtauPaths ??= new List<string>(),
                ResourceCategories.DiffSinger => Default.DiffSingerPaths ??= new List<string>(),
                ResourceCategories.Voicevox => Default.VoicevoxPaths ??= new List<string>(),
                ResourceCategories.DeepVocal => Default.DeepVocalPaths ??= new List<string>(),
                ResourceCategories.SynthV => Default.SynthVPaths ??= new List<string>(),
                ResourceCategories.SynthVStn => Default.SynthVStnPaths ??= new List<string>(),
                ResourceCategories.SynthV1 => Default.SynthV1Paths ??= new List<string>(),
                ResourceCategories.SynthV2 => Default.SynthV2Paths ??= new List<string>(),
                ResourceCategories.SynthVFlat => Default.SynthVFlatPaths ??= new List<string>(),
                ResourceCategories.Vocaloid2 => Default.Vocaloid2Paths ??= new List<string>(),
                ResourceCategories.Vocaloid345 => Default.Vocaloid345Paths ??= new List<string>(),
                ResourceCategories.Vocaloid6 => Default.Vocaloid6Paths ??= new List<string>(),
                ResourceCategories.Vocaloid7 => Default.Vocaloid7Paths ??= new List<string>(),
                ResourceCategories.Vocaloid6Models => Default.Vocaloid6ModelPaths ??= new List<string>(),
                ResourceCategories.Vocaloid7Models => Default.Vocaloid7ModelPaths ??= new List<string>(),
                ResourceCategories.SynthVDurationModels => Default.SynthVDurationModelPaths ??= new List<string>(),
                ResourceCategories.SynthVFlatModels => Default.SynthVFlatModelPaths ??= new List<string>(),
                ResourceCategories.SynthVClfData => Default.SynthVClfDataPaths ??= new List<string>(),
                ResourceCategories.SynthVClfData2 => Default.SynthVClfData2Paths ??= new List<string>(),
                ResourceCategories.ResamplersWavetools => Default.ResamplerWavtoolPaths ??= new List<string>(),
                _ => null,
            };
        }

        public static List<string> GetResourcePaths(string category) {
            var list = GetResourceListRef(category);
            return list == null ? new List<string>() : new List<string>(list);
        }

        public static bool AddResourcePath(string category, string path) {
            if (string.IsNullOrWhiteSpace(path)) {
                return false;
            }
            var list = GetResourceListRef(category);
            if (list == null) {
                return false;
            }
            string normalized = path.Trim();
            var comparer = OS.IsWindows() ? StringComparer.OrdinalIgnoreCase : StringComparer.Ordinal;
            if (list.Contains(normalized, comparer)) {
                return false;
            }
            list.Add(normalized);
            Save();
            return true;
        }

        public static bool RemoveResourcePath(string category, string path) {
            var list = GetResourceListRef(category);
            if (list == null || string.IsNullOrWhiteSpace(path)) {
                return false;
            }
            var comparison = OS.IsWindows() ? StringComparison.OrdinalIgnoreCase : StringComparison.Ordinal;
            int removed = list.RemoveAll(p => string.Equals(p, path, comparison));
            if (removed > 0) {
                Save();
                return true;
            }
            return false;
        }

        public static void AddRecentFileIfEnabled(string filePath){
            //Users can choose adding .ust, .vsqx and .mid files to recent files or not
            string ext = Path.GetExtension(filePath);
            switch(ext){
                case ".oup":
                case ".ustx":
                    AddRecentFile(filePath);
                    break;
                case ".mid":
                case ".midi":
                    if(Preferences.Default.RememberMid){
                        AddRecentFile(filePath);
                    }
                    break;
                case ".ust":
                    if(Preferences.Default.RememberUst){
                        AddRecentFile(filePath);
                    }
                    break;
                case ".vsqx":
                    if(Preferences.Default.RememberVsqx){
                        AddRecentFile(filePath);
                    }
                    break;
                default:
                    break;
            }
        }

        private static void AddRecentFile(string filePath) {
            if (string.IsNullOrEmpty(filePath) || !File.Exists(filePath)) {
                return;
            }
            var recent = Default.RecentFiles;
            recent.RemoveAll(f => f == filePath);
            recent.Insert(0, filePath);
            recent.RemoveAll(f => string.IsNullOrEmpty(f)
                || !File.Exists(f)
                || f.Contains(PathManager.Inst.TemplatesPath));
            if (recent.Count > 16) {
                recent.RemoveRange(16, recent.Count - 16);
            }
            Save();
        }

        private static void Load() {
            try {
                if (File.Exists(PathManager.Inst.PrefsFilePath)) {
                    Default = Json.Deserialize<SerializablePreferences>(
                        File.ReadAllText(PathManager.Inst.PrefsFilePath, Encoding.UTF8));
                    if(Default == null) {
                        Reset();
                        return;
                    }

                    if (!ValidString(new Action(() => CultureInfo.GetCultureInfo(Default.Language)))) Default.Language = string.Empty;
                    if (!ValidString(new Action(() => CultureInfo.GetCultureInfo(Default.SortingOrder)))) Default.SortingOrder = string.Empty;
                    if (Default.Beta) {
                        Default.Channel = "beta";
                        Default.Beta = false;
                    }
                    if (!new[] { "stable", "beta", "alpha" }.Contains(Default.Channel)) Default.Channel = "stable";
                    if (Default.DefaultRenderer == "Classic") Default.DefaultRenderer = Renderers.CLASSIC;
                    if (!Renderers.getRendererOptions().Contains(Default.DefaultRenderer)) Default.DefaultRenderer = string.Empty;
                    if (!Onnx.getRunnerOptions().Contains(Default.OnnxRunner)) Default.OnnxRunner = string.Empty;
                    if (OS.IsWindows()) Default.WinePath = string.Empty;
                    if (Default.Theme != null) {
                        Default.ThemeName = Default.Theme switch {
                            1 => "Dark",
                            _ => "Light"
                        };
                        Default.Theme = null;
                    }
                    if (Default.PreferPortAudio != null) {
                        Default.AudioBackEnd = Default.PreferPortAudio switch {
                            false => 0,
                            true => 1
                        };
                        Default.PreferPortAudio = null;
                    }
                    if (Default.UiScale < 0.75 || Default.UiScale > 2.0) {
                        Default.UiScale = 1.0;
                    }
                    Default.MigrateRealTimePitchMode();
                    Default.RecentSingers = Default.RecentSingers?
                        .Where(s => !string.IsNullOrWhiteSpace(s))
                        .ToList()
                        ?? new List<string>();
                    Default.FavoriteSingers = Default.FavoriteSingers?
                        .Where(s => !string.IsNullOrWhiteSpace(s))
                        .ToList()
                        ?? new List<string>();
                    var pathComparer = OS.IsWindows() ? StringComparer.OrdinalIgnoreCase : StringComparer.Ordinal;
                    static List<string> CleanPaths(List<string> items, StringComparer comparer) =>
                        items?.Where(s => !string.IsNullOrWhiteSpace(s))
                            .Select(s => s.Trim())
                            .Distinct(comparer)
                            .ToList()
                        ?? new List<string>();
                    Default.UtauPaths = CleanPaths(Default.UtauPaths, pathComparer);
                    Default.DiffSingerPaths = CleanPaths(Default.DiffSingerPaths, pathComparer);
                    Default.VoicevoxPaths = CleanPaths(Default.VoicevoxPaths, pathComparer);
                    Default.DeepVocalPaths = CleanPaths(Default.DeepVocalPaths, pathComparer);
                    Default.SynthVPaths = CleanPaths(Default.SynthVPaths, pathComparer);
                    Default.SynthVStnPaths = CleanPaths(Default.SynthVStnPaths, pathComparer);
                    Default.SynthV1Paths = CleanPaths(Default.SynthV1Paths, pathComparer);
                    Default.SynthV2Paths = CleanPaths(Default.SynthV2Paths, pathComparer);
                    Default.SynthVFlatPaths = CleanPaths(Default.SynthVFlatPaths, pathComparer);
                    Default.SynthVDurationModelPaths = CleanPaths(Default.SynthVDurationModelPaths, pathComparer);
                    Default.SynthVFlatModelPaths = CleanPaths(Default.SynthVFlatModelPaths, pathComparer);
                    Default.SynthVClfDataPaths = CleanPaths(Default.SynthVClfDataPaths, pathComparer);
                    Default.SynthVClfData2Paths = CleanPaths(Default.SynthVClfData2Paths, pathComparer);
                    Default.Vocaloid2Paths = CleanPaths(Default.Vocaloid2Paths, pathComparer);
                    Default.Vocaloid345Paths = CleanPaths(Default.Vocaloid345Paths, pathComparer);
                    Default.Vocaloid6Paths = CleanPaths(Default.Vocaloid6Paths, pathComparer);
                    Default.Vocaloid7Paths = CleanPaths(Default.Vocaloid7Paths, pathComparer);
                    Default.Vocaloid6ModelPaths = CleanPaths(Default.Vocaloid6ModelPaths, pathComparer);
                    Default.Vocaloid7ModelPaths = CleanPaths(Default.Vocaloid7ModelPaths, pathComparer);
                    Default.ResamplerWavtoolPaths = CleanPaths(Default.ResamplerWavtoolPaths, pathComparer);
                } else {
                    Reset();
                }
            } catch (Exception e) {
                Log.Error(e, "Failed to load prefs.");
                Default = new SerializablePreferences();
            }
        }

        private static bool ValidString(Action action) {
            try {
                action();
                return true;
            } catch {
                return false;
            }
        }

        [Serializable]
        public class SerializablePreferences {
            public WindowSize MainWindowSize = new WindowSize();
            public double SidePanelWidth = 260;
            public WindowSize PianorollWindowSize = new WindowSize();
            public WindowSize MixerWindowSize = new WindowSize();
            public int UndoLimit = 100;
            public List<string> SingerSearchPaths = new List<string>();
            // OpenUTAU++ Resources tab: user-added custom folder paths (multiple allowed per category).
            public List<string> UtauPaths = new List<string>();
            public List<string> DiffSingerPaths = new List<string>();
            public List<string> VoicevoxPaths = new List<string>();
            public List<string> DeepVocalPaths = new List<string>();
            public List<string> SynthVPaths = new List<string>();
            public List<string> SynthVStnPaths = new List<string>();
            public List<string> SynthV1Paths = new List<string>();
            public List<string> SynthV2Paths = new List<string>();
            public List<string> SynthVFlatPaths = new List<string>();
            public List<string> Vocaloid2Paths = new List<string>();
            public List<string> Vocaloid345Paths = new List<string>();
            public List<string> Vocaloid6Paths = new List<string>();
            public List<string> Vocaloid7Paths = new List<string>();
            public List<string> Vocaloid6ModelPaths = new List<string>();
            public List<string> Vocaloid7ModelPaths = new List<string>();
            public List<string> SynthVDurationModelPaths = new List<string>();
            public List<string> SynthVFlatModelPaths = new List<string>();
            public List<string> SynthVClfDataPaths = new List<string>();
            public List<string> SynthVClfData2Paths = new List<string>();
            public List<string> ResamplerWavtoolPaths = new List<string>();
            public string PlaybackDevice = string.Empty;
            public int PlaybackDeviceNumber;
            public int? PlaybackDeviceIndex;
            public bool ShowPrefs = true;
            public bool ShowTips = true;
            public string ThemeName = "Light";
            public double PortraitOpacity = 0.67;
            public string UiFontPath = string.Empty;
            public string UiFontFamily = string.Empty;
            public bool UseUiFontForNotes = false;
            public int DegreeStyle;
            public bool UseTrackColor = false;
            public bool ClearCacheOnQuit = false;
            /// <summary>Maximum disk cache size in MB (0 = unlimited). Oldest files are removed first when full.</summary>
            public int MaxCacheSizeMB = 2048;
            public bool PreRender = true;
            public int NumRenderThreads = 2;
            public string DefaultRenderer = string.Empty;
            public int WorldlineR = 0;
            public string OnnxRunner = string.Empty;
            /// <summary>CeVIO AI install folder (contains CeVIO.Song.dll). Empty = auto-detect.</summary>
            public string CevioInstallDir = string.Empty;
            /// <summary>Path to OpenUtau.CeVIO.Host.exe. Empty = &lt;app&gt;\CeVIO\OpenUtau.CeVIO.Host.exe.</summary>
            public string CevioHostPath = string.Empty;
            /// <summary>Extra folder holding VoiceBank\ and Model\ for VOCALOID7. &lt;Singers&gt;\VOCALOID7 is always searched.</summary>
            public string Vocaloid7Dir = string.Empty;
            /// <summary>Folder holding G2PAManager_ENG.dll, for English lyrics. Empty = the VOCALOID7 folder above the bank.</summary>
            public string Vocaloid7NativeDir = string.Empty;
            /// <summary>Extra folder holding VoiceBank\ and Model\ for VOCALOID6. &lt;Singers&gt;\VOCALOID6 is always searched.</summary>
            public string Vocaloid6Dir = string.Empty;
            /// <summary>Folder holding G2PAManager_ENG.dll, for English lyrics. Empty = the VOCALOID6 folder above the bank.</summary>
            public string Vocaloid6NativeDir = string.Empty;
            /// <summary>Search every drive for VOCALOID6 voices without a .vmanifest at startup (off by default).</summary>
            public bool Vocaloid6ScanDrives = false;
            /// <summary>Extra folder of SynthV voices. &lt;Singers&gt;\SynthV is always searched.</summary>
            public string SynthVDir = string.Empty;
            // OpenUTAU++: set once AutoDetectLegacySingers() has run, so it only scans once.
            public bool LegacySingersScanDone = false;
            public int OnnxGpu = 0;
            public float MergePhrasesSec = 0;
            /// <summary>
            /// GAME MIDI extractor backend preference: "onnx" (default) or "ggml".
            /// Affects which inference engine Game uses; see GameBackendFactory.
            /// </summary>
            public string GameBackend = "onnx";
            public double DiffSingerDepth = 1.0;
            public int DiffSingerSteps = 20;
            public int DiffSingerStepsVariance = 20;
            public int DiffSingerStepsPitch = 10;
            public bool DiffSingerTensorCache = true;
            public bool DiffSingerVarianceLocalPitchPatch = false;
            public bool DiffSingerLangCodeHide = false;
            /// <summary>
            /// Auto-merge nearby DiffSinger phrases (piano roll toggle). Off by
            /// default: it changes how the model segments a passage and is still
            /// being tuned.
            /// </summary>
            public bool DiffSingerMergeNearbyPhrases = false;
            public bool Metronome = false;
            public bool SkipRenderingMutedTracks = false;
            public string Language = string.Empty;
            public string? SortingOrder = null;
            public List<string> RecentFiles = new List<string>();
            public string SkipUpdate = string.Empty;
            public string AdditionalSingerPath = string.Empty;
            public bool InstallToAdditionalSingersPath = true;
            public bool LoadDeepFolderSinger = true;
            public bool PreferCommaSeparator = false;
            public bool ResamplerLogging = false;
            public List<string> RecentSingers = new List<string>();
            public List<string> FavoriteSingers = new List<string>();
            public Dictionary<string, string> SingerPhonemizers = new Dictionary<string, string>();
            public List<string> RecentPhonemizers = new List<string>();
            public uint AudioBackEnd = 0; // 0 = Automatic, 1 = MiniAudio, 2 = SDL
            public bool UseSystemDefaultAudioDevice = true;
            public double PlayPosMarkerMargin = 0.9;
            public int MetronomeVolume = 60;
            public int MetronomeHighFrequency = 2200;
            public int MetronomeLowFrequency = 1320;
            public int LockStartTime = 0;
            public int PlaybackAutoScroll = 2;
            public bool ReverseLogOrder = true;
            public bool ShowPortrait = true;
            public bool ShowIcon = true;
            public bool ShowGhostNotes = true;
            public bool NoteHoverGlow = true;
            public bool ReduceAnimations = false;
            public bool ShowPlaybackNoteHighlight = true;
            public bool ShowPlaybackNoteBounce = false;
            public EditTool EditTool = new EditTool();
            public bool PlayTone = true;
            public bool PlaySineWhenNoSinger = true;
            /// <summary>Legacy; migrated to <see cref="RealTimePitchMode"/> on load.</summary>
            public bool RealTimePitchGeneration = false;
            public int RealTimePitchMode = (int)LivePitchMode.Off;
            public bool ShowVibrato = true;
            public bool ShowPitch = true;
            public bool ShowFinalPitch = true;
            public bool ShowWaveform = true;
            public bool ShowPhoneme = true;
            public bool ShowExpressions = true;
            public bool ShowPhonemizerTags = true;
            public bool ShowNoteParams = true;
            public Dictionary<string, string> DefaultResamplers = new Dictionary<string, string>();
            public Dictionary<string, string> DefaultWavtools = new Dictionary<string, string>();
            public string LyricHelper = string.Empty;
            public bool LyricsHelperBrackets = false;
            public bool RenderStatusInTrackBar = true;
            public int OtoEditor = 0;
            public string VLabelerPath = string.Empty;
            public string SetParamPath = string.Empty;
            public bool Beta = false; // deprecated, migrated to Channel
            /// <summary>
            /// Release channel for the auto updater: "stable", "beta" or "alpha".
            /// </summary>
            public string Channel = "stable";
            public bool RememberMid = false;
            public bool RememberUst = true;
            public bool RememberVsqx = true;
            public string WinePath = string.Empty;
            public bool UseWayland  = Environment.GetEnvironmentVariable("WAYLAND_DISPLAY") != null
                                         || Environment.GetEnvironmentVariable("XDG_SESSION_TYPE") == "wayland"; //Check for Wayland
            public bool DefaultSnapCurve = true;
            public string PhoneticAssistant = string.Empty;
            public string RecentOpenSingerDirectory = string.Empty;
            public string RecentOpenProjectDirectory = string.Empty;
            public bool LockUnselectedNotesPitch = true;
            public bool LockUnselectedNotesVibrato = true;
            public bool LockUnselectedNotesExpressions = true;
            public bool LyricLivePreview = true;
            public bool LyricApplySelectionOnly = true;
            public bool VoicebankPublishUseIgnore = true;
            public string VoicebankPublishIgnores = """
                #Adobe Audition
                *.pkf

                #UTAU Engines
                *.ctspec
                *.d4c
                *.dio
                *.frc
                *.frt
                #*.frq
                *.harvest
                *.lessaudio
                *.llsm
                *.mrq
                *.pitchtier
                *.pkf
                *.platinum
                *.pmk
                *.sc.npz
                *.star
                *.uspec
                *.vs4ufrq

                #UTAU related tools
                \$read
                *.setParam-Scache
                *.lbp
                *.lbp.caches/*

                #OpenUtau
                errors.txt
                """;
            public string RecoveryPath = string.Empty;
            public bool DetachPianoRoll = true;
            // Keyboard shortcuts the user changed, by action id. An empty value means "no shortcut".
            public Dictionary<string, string> Shortcuts = new Dictionary<string, string>();

            // ----- Mix FX (post-processing) -----
            // Per-track FX state lives in UTrack.MixFx and the project ustx.
            // Preferences only stores the global "apply on mixdown export" toggle
            // and the user preset library (named full-rack snapshots).
            public bool MixFxApplyOnExportMixdown = true;
            public List<MixFxUserPreset> MixFxUserPresets = new List<MixFxUserPreset>();

            /// <summary>Connect DAW plugin instances as soon as they are advertised.</summary>
            public bool DawAutoConnect = false;

            // Legacy
            [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
            public int? Theme;
            public bool? PreferPortAudio = false;
            public double UiScale = 1.0;

            public void MigrateRealTimePitchMode() {
                if (RealTimePitchGeneration && RealTimePitchMode == (int)LivePitchMode.Off) {
                    RealTimePitchMode = (int)LivePitchMode.Normal;
                }
                RealTimePitchGeneration = false;
                if (RealTimePitchMode < (int)LivePitchMode.Off
                    || RealTimePitchMode > (int)LivePitchMode.Fast) {
                    RealTimePitchMode = (int)LivePitchMode.Off;
                }
            }
        }

        /// <summary>
        /// Named full-rack FX snapshot (EQ + Comp + Reverb together).
        /// Persisted in Preferences so users can save and recall their own presets.
        /// </summary>
        public class MixFxUserPreset {
            public string Name { get; set; } = string.Empty;
            public Ustx.UMixFx Fx { get; set; } = new Ustx.UMixFx();
        }
    }
}
