using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Text;
using System.Text.Json;
using OpenUtau.Classic;
using OpenUtau.Core.Ustx;
using OpenUtau.Core.Util;
using Serilog;

namespace OpenUtau.Core.SynthV {
    /// <summary>A Synthesizer V vocal voice rendered natively by the bundled RynthVX engine.</summary>
    public class SynthVSinger : USinger {
        readonly string id, name, folder;
        readonly USingerType singerType;
        readonly string dll;
        readonly string defaultPhonemizer;
        readonly string? avatarPath;
        readonly string? portraitPath;
        readonly List<USubbank> subbanks = new List<USubbank>();
        byte[]? avatarDataCache;
        bool avatarLoaded;

        /// <summary>Path to the voice file or folder.</summary>
        public readonly string VoicePath;
        /// <summary>Available vocal modes (voice colors) reported by RynthVX for AI1/AI2 voices.</summary>
        public readonly IReadOnlyList<string> VocalModes;
        /// <summary>Languages supported by this specific voicebank (reported by RynthVX).</summary>
        public readonly IReadOnlyList<string> SupportedLanguages;
        /// <summary>Default native language reported by RynthVX for this voicebank.</summary>
        public readonly string DefaultLanguage;
        /// <summary>Name of the bridge DLL this singer uses.</summary>
        public string Dll => dll;

        public SynthVSinger(string id, string name, string voicePath, USingerType singerType,
            string dll, string defaultPhonemizer, string otherInfo,
            IReadOnlyList<string>? vocalModes = null,
            string? avatarPath = null, string? portraitPath = null,
            IReadOnlyList<string>? supportedLanguages = null, string? defaultLanguage = null) {
            this.id = id;
            this.name = name;
            VoicePath = voicePath;
            VocalModes = vocalModes ?? Array.Empty<string>();
            DefaultLanguage = defaultLanguage ?? string.Empty;
            SupportedLanguages = supportedLanguages != null && supportedLanguages.Count > 0
                ? supportedLanguages
                : (!string.IsNullOrWhiteSpace(DefaultLanguage) ? new[] { DefaultLanguage } : Array.Empty<string>());
            this.singerType = singerType;
            this.dll = dll;
            this.defaultPhonemizer = defaultPhonemizer;
            folder = string.IsNullOrEmpty(voicePath) ? string.Empty
                : Directory.Exists(voicePath) ? voicePath : Path.GetDirectoryName(voicePath) ?? string.Empty;
            this.avatarPath = ResolveImageFallback(avatarPath, folder, "profile.png");
            this.portraitPath = ResolveImageFallback(portraitPath, folder, "background.png");
            OtherInfoValue = otherInfo;
            found = true;
            loaded = true;
            subbanks.Add(new USubbank(new Subbank {
                Prefix = string.Empty,
                Suffix = string.Empty,
                ToneRanges = new[] { "C1-B7" },
            }));
        }

        static string? ResolveImageFallback(string? reportedPath, string folder, string fallbackFileName) {
            if (!string.IsNullOrWhiteSpace(reportedPath) && File.Exists(reportedPath)) {
                return reportedPath;
            }
            if (!string.IsNullOrWhiteSpace(folder)) {
                var sibling = Path.Combine(folder, fallbackFileName);
                if (File.Exists(sibling)) {
                    return sibling;
                }
            }
            return null;
        }

        static byte[]? ReadImage(string? path) {
            if (string.IsNullOrWhiteSpace(path) || !File.Exists(path)) {
                return null;
            }
            try {
                return File.ReadAllBytes(path);
            } catch (Exception e) {
                Log.Warning(e, $"Failed to read SynthV image {path}");
                return null;
            }
        }

        string OtherInfoValue { get; }

        public override string Id => id;
        public override string Name => name;
        public override Dictionary<string, string> LocalizedNames => new Dictionary<string, string>();
        public override USingerType SingerType => singerType;
        public override string BasePath => folder;
        public override string Author => "SynthV";
        public override string Voice => name;
        public override string Location => VoicePath;
        public override string Version => singerType.ToString();
        public override string OtherInfo => OtherInfoValue;
        public override IList<string> Errors => new List<string>();
        public override string DefaultPhonemizer => defaultPhonemizer;
        public override Encoding TextFileEncoding => Encoding.UTF8;
        public override IList<USubbank> Subbanks => subbanks;
        public override string Avatar => avatarPath ?? string.Empty;
        public override byte[] AvatarData {
            get {
                if (!avatarLoaded) {
                    avatarLoaded = true;
                    avatarDataCache = ReadImage(avatarPath);
                }
                return avatarDataCache!;
            }
        }
        public override string Portrait => portraitPath ?? string.Empty;
        public override float PortraitOpacity => 0.67f;
        public override int PortraitHeight => 0;
        public override byte[] LoadPortrait() => ReadImage(portraitPath)!;

        public override bool TryGetOto(string phoneme, out UOto oto) {
            oto = UOto.OfDummy(phoneme);
            return true;
        }

        public override bool TryGetMappedOto(string phoneme, int tone, string color, out UOto oto) {
            oto = UOto.OfDummy(phoneme);
            return true;
        }
    }

    public class SynthV1Singer : SynthVSinger {
        public SynthV1Singer(string id, string name, string voicePath, string? familyLabel = null,
            IReadOnlyList<string>? vocalModes = null, string? avatarPath = null, string? portraitPath = null,
            IReadOnlyList<string>? supportedLanguages = null, string? defaultLanguage = null)
            : base(id, name, voicePath, USingerType.SynthV1, SynthVNative.Sv1Dll,
                "OpenUtau.Core.SynthV.SynthV1Phonemizer",
                string.IsNullOrWhiteSpace(familyLabel) ? "SynthV R1/R2 (RynthVX)" : familyLabel!,
                vocalModes, avatarPath, portraitPath, supportedLanguages, defaultLanguage) { }
    }

    public class SynthV2Singer : SynthVSinger {
        public SynthV2Singer(string id, string name, string voicePath, string? familyLabel = null,
            IReadOnlyList<string>? vocalModes = null, string? avatarPath = null, string? portraitPath = null,
            IReadOnlyList<string>? supportedLanguages = null, string? defaultLanguage = null)
            : base(id, name, voicePath, USingerType.SynthV2, SynthVNative.Sv2Dll,
                "OpenUtau.Core.SynthV.SynthV2Phonemizer",
                string.IsNullOrWhiteSpace(familyLabel) ? "SynthV2 R3 (RynthVX)" : familyLabel!,
                vocalModes, avatarPath, portraitPath, supportedLanguages, defaultLanguage) { }
    }

    public class SynthVFlatSinger : SynthVSinger {
        public SynthVFlatSinger(string id, string name, string voicePath, string? familyLabel = null,
            IReadOnlyList<string>? vocalModes = null, string? avatarPath = null, string? portraitPath = null,
            IReadOnlyList<string>? supportedLanguages = null, string? defaultLanguage = null)
            : base(id, name, voicePath, USingerType.SynthVFlat, SynthVNative.Sv1Dll,
                "OpenUtau.Core.SynthV.SynthVFlatPhonemizer",
                string.IsNullOrWhiteSpace(familyLabel) ? "SynthV Flat (AI1)" : familyLabel!,
                vocalModes, avatarPath, portraitPath, supportedLanguages, defaultLanguage) { }
    }

    /// <summary>Discovers SynthV R1 (STN), R2 (STD/AI1/Flat), and SynthV2 R3 (AI2) vocal voices via RynthVX.</summary>
    public static class SynthVSingerLoader {
        const int scanDepth = 4;
        static readonly HashSet<string> skippedDnniNames = new HashSet<string>(StringComparer.OrdinalIgnoreCase) {
            "f0.dnni", "base_model.dnni", "timing_model.dnni", "pitch_model.dnni", "duration_model.dnni",
        };

        public static IEnumerable<USinger> FindAllSingers() {
            if (!SynthVNative.IsAvailable(SynthVNative.Sv1Dll)
                && !SynthVNative.IsAvailable(SynthVNative.Sv2Dll)) {
                return Array.Empty<USinger>();
            }
            return FindVocalSingers();
        }

        static IEnumerable<string> VoiceRoots() {
            var roots = new List<string>();
            // Only search OpenUTAU++'s own default folders and directories explicitly configured by the user.
            if (!string.IsNullOrWhiteSpace(Preferences.Default.SynthVDir)) {
                roots.Add(Preferences.Default.SynthVDir);
            }
            string[] categories = {
                Preferences.ResourceCategories.SynthVStn,
                Preferences.ResourceCategories.SynthV1,
                Preferences.ResourceCategories.SynthV2,
                Preferences.ResourceCategories.SynthVFlat,
                Preferences.ResourceCategories.SynthV,
            };
            foreach (var category in categories) {
                roots.AddRange(PathManager.Inst.GetAllResourcePaths(category));
            }
            return roots.Where(r => !string.IsNullOrWhiteSpace(r)).Distinct(StringComparer.OrdinalIgnoreCase);
        }

        internal static string[] DurationModelDirs() =>
            PathManager.Inst.GetAllResourcePaths(Preferences.ResourceCategories.SynthVDurationModels)
                .Where(Directory.Exists)
                .ToArray();

        static IEnumerable<USinger> FindVocalSingers() {
            SynthVNative.SyncResourceEnv();
            var candidates = new List<string>();
            var seen = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
            foreach (var root in VoiceRoots()) {
                if (!Directory.Exists(root)) {
                    continue;
                }
                foreach (var path in Search(root, 0)) {
                    if (seen.Add(path)) {
                        candidates.Add(path);
                    }
                }
            }
            var singers = new List<USinger>();
            var ids = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
            var durationDirs = DurationModelDirs();
            foreach (var path in candidates) {
                try {
                    string request = JsonSerializer.Serialize(new {
                        action = "list",
                        voice_path = path,
                        duration_dirs = durationDirs,
                    });
                    string dll = SynthVNative.IsAvailable(SynthVNative.Sv2Dll)
                        ? SynthVNative.Sv2Dll : SynthVNative.Sv1Dll;
                    using var doc = JsonDocument.Parse(SynthVNative.Call(dll, request).InfoJson);
                    var root = doc.RootElement;
                    string family = root.TryGetProperty("family", out var f) ? f.GetString() ?? string.Empty : string.Empty;
                    string familyLabel = root.TryGetProperty("familyLabel", out var fl) ? fl.GetString() ?? string.Empty : string.Empty;
                    string name = root.TryGetProperty("name", out var n) ? n.GetString() ?? string.Empty : string.Empty;
                    string databaseId = root.TryGetProperty("databaseId", out var d) ? d.GetString() ?? string.Empty : string.Empty;
                    string? iconPath = root.TryGetProperty("iconPath", out var ip) ? ip.GetString() : null;
                    string? portraitPath = root.TryGetProperty("portraitPath", out var pp) ? pp.GetString() : null;
                    string defaultLanguage = root.TryGetProperty("defaultLanguage", out var dl) ? dl.GetString() ?? string.Empty : string.Empty;
                    var supportedLanguages = new List<string>();
                    if (root.TryGetProperty("languages", out var ls) && ls.ValueKind == JsonValueKind.Array) {
                        foreach (var item in ls.EnumerateArray()) {
                            var lang = item.GetString();
                            if (!string.IsNullOrWhiteSpace(lang) && !supportedLanguages.Contains(lang, StringComparer.OrdinalIgnoreCase)) {
                                supportedLanguages.Add(lang);
                            }
                        }
                    }
                    if (!string.IsNullOrWhiteSpace(defaultLanguage) && !supportedLanguages.Contains(defaultLanguage, StringComparer.OrdinalIgnoreCase)) {
                        supportedLanguages.Insert(0, defaultLanguage);
                    }
                    var vocalModes = new List<string>();
                    if (root.TryGetProperty("vocalModes", out var vm) && vm.ValueKind == JsonValueKind.Array) {
                        foreach (var item in vm.EnumerateArray()) {
                            var mode = item.GetString();
                            if (!string.IsNullOrWhiteSpace(mode)) {
                                vocalModes.Add(mode);
                            }
                        }
                    }
                    if (string.IsNullOrEmpty(name)) {
                        name = FallbackName(path);
                    }
                    bool isFlat = databaseId.StartsWith("flat:", StringComparison.OrdinalIgnoreCase);
                    if (isFlat && (string.IsNullOrWhiteSpace(familyLabel) || !familyLabel.Contains("Flat", StringComparison.OrdinalIgnoreCase))) {
                        familyLabel = "SynthV Flat (AI1)";
                    }
                    bool isSv2 = !isFlat && family.Contains("Sv2", StringComparison.OrdinalIgnoreCase);
                    if (!isFlat && !isSv2
                        && path.EndsWith(".nofs", StringComparison.OrdinalIgnoreCase)
                        && (supportedLanguages.Count <= 1 || vocalModes.Count == 0)) {
                        ReadNofsMetadataFallback(path, supportedLanguages, vocalModes);
                    }
                    string engineDll = isSv2 ? SynthVNative.Sv2Dll : SynthVNative.Sv1Dll;
                    if (!SynthVNative.IsAvailable(engineDll)) {
                        continue;
                    }
                    var key = $"{family}:{databaseId}:{path}";
                    if (!ids.Add(key)) {
                        continue;
                    }
                    string id = IdFromPath(path);
                    if (isFlat) {
                        singers.Add(new SynthVFlatSinger($"svflat-{id}", name, path, familyLabel, vocalModes, iconPath, portraitPath, supportedLanguages, defaultLanguage));
                    } else if (isSv2) {
                        singers.Add(new SynthV2Singer($"synthv2-{id}", name, path, familyLabel, vocalModes, iconPath, portraitPath, supportedLanguages, defaultLanguage));
                    } else {
                        singers.Add(new SynthV1Singer($"synthv1-{id}", name, path, familyLabel, vocalModes, iconPath, portraitPath, supportedLanguages, defaultLanguage));
                    }
                } catch (Exception e) {
                    Log.Warning(e, $"Failed to inspect SynthV voice {path}");
                }
            }
            return singers;
        }

        static List<string> Search(string folder, int depth) {
            var results = new List<string>();
            try {
                // SynthV R1 (STN) voicebanks contain master.s5l + *.s5d.
                if (File.Exists(Path.Combine(folder, "master.s5l"))) {
                    results.Add(folder);
                    return results;
                }
                if (File.Exists(Path.Combine(folder, "voice.nofs"))) {
                    results.Add(Path.Combine(folder, "voice.nofs"));
                    return results;
                }
                // SynthV Flat voicebanks installed from `.sfpk` packages contain info.nofs.
                if (File.Exists(Path.Combine(folder, "info.nofs"))) {
                    results.Add(Path.Combine(folder, "info.nofs"));
                    return results;
                }
                bool isRevision = int.TryParse(Path.GetFileName(folder), out _)
                    && Directory.GetFiles(folder, "*.dnni").Length > 0;
                if (isRevision
                    || File.Exists(Path.Combine(folder, "base_model.dnni"))
                    || File.Exists(Path.Combine(folder, "manifest.json"))) {
                    results.Add(folder);
                    return results;
                }
                foreach (var file in Directory.GetFiles(folder)) {
                    var ext = Path.GetExtension(file).ToLowerInvariant();
                    var fileName = Path.GetFileName(file);
                    if (ext == ".nofs") {
                        results.Add(file);
                    } else if (ext == ".dnni"
                        && !skippedDnniNames.Contains(fileName)
                        && !fileName.StartsWith("duration_", StringComparison.OrdinalIgnoreCase)) {
                        results.Add(file);
                    }
                }
                if (depth < scanDepth) {
                    foreach (var child in Directory.GetDirectories(folder)) {
                        string dirName = Path.GetFileName(child);
                        if (dirName.StartsWith("clf-data", StringComparison.OrdinalIgnoreCase)
                            || dirName.Equals("models", StringComparison.OrdinalIgnoreCase)) {
                            continue;
                        }
                        results.AddRange(Search(child, depth + 1));
                    }
                }
            } catch (Exception e) {
                Log.Warning(e, $"Failed to search {folder} for SynthV voices");
            }
            return results;
        }

        static string FallbackName(string path) {
            var name = Path.GetFileName(path);
            if (name.Equals("voice.nofs", StringComparison.OrdinalIgnoreCase)) {
                name = Path.GetFileName(Path.GetDirectoryName(path) ?? path);
            }
            return Path.GetFileNameWithoutExtension(name);
        }

        static string IdFromPath(string path) =>
            path.Replace('\\', '/').TrimStart('/').Replace(':', '_');

        static readonly byte[] NofsMagic = { 0x80, 0xf5, 0, 0, 0x0a, 0, 0, 0 };
        const int NofsIndexStart = 16;
        const int NofsIndexBytes = 4096;
        const int NofsRecordsStart = NofsIndexStart + NofsIndexBytes;
        const int NofsIndexEntriesStart = NofsIndexStart + 6;
        const int NofsIndexFooter = NofsRecordsStart - 4;
        const int NofsMaxMetadataBytes = 64 * 1024;

        /// <summary>
        /// Reads authoritative `.language`, `.multi`, and `.timbre_styles` metadata directly
        /// from an SV1 NOFS archive index when the bundled catalog list omits them.
        /// </summary>
        internal static void ReadNofsMetadataFallback(string path, List<string> supportedLanguages, List<string> vocalModes) {
            if (string.IsNullOrWhiteSpace(path) || !File.Exists(path)) {
                return;
            }
            try {
                using var stream = new FileStream(path, FileMode.Open, FileAccess.Read, FileShare.ReadWrite);
                long fileLength = stream.Length;
                if (fileLength < NofsRecordsStart) {
                    return;
                }
                var header = new byte[NofsRecordsStart];
                ReadExact(stream, header, 0, header.Length);
                for (int i = 0; i < NofsMagic.Length; i++) {
                    if (header[i] != NofsMagic[i]) {
                        return;
                    }
                }
                if (BitConverter.ToUInt64(header, 8) != (ulong)fileLength) {
                    return;
                }
                if (BitConverter.ToUInt32(header, NofsIndexStart) != NofsIndexBytes
                    || BitConverter.ToUInt16(header, NofsIndexStart + 4) != 0x1000
                    || BitConverter.ToUInt32(header, NofsIndexFooter) != NofsIndexBytes) {
                    return;
                }
                var offsets = new List<long>();
                for (int pos = NofsIndexEntriesStart; pos + 12 <= NofsIndexFooter; pos += 12) {
                    bool allZero = true;
                    for (int j = 0; j < 12; j++) {
                        if (header[pos + j] != 0) {
                            allZero = false;
                            break;
                        }
                    }
                    if (allZero) {
                        break;
                    }
                    ulong recOffset = BitConverter.ToUInt64(header, pos + 4);
                    if (recOffset >= (ulong)NofsRecordsStart && recOffset < (ulong)fileLength) {
                        offsets.Add((long)recOffset);
                    }
                }
                string? defaultLang = null;
                string? multiLangs = null;
                string? styles = null;
                var recHeader = new byte[8];
                var lenBuf = new byte[4];
                foreach (long offset in offsets) {
                    if (fileLength - offset < 16) {
                        continue;
                    }
                    stream.Position = offset;
                    ReadExact(stream, recHeader, 0, 8);
                    uint recordBytes = BitConverter.ToUInt32(recHeader, 0);
                    ushort kind = BitConverter.ToUInt16(recHeader, 4);
                    ushort keyLength = BitConverter.ToUInt16(recHeader, 6);
                    if (kind != 1 || keyLength == 0 || keyLength > 64 || recordBytes < 16u + keyLength || recordBytes > (ulong)(fileLength - offset)) {
                        continue;
                    }
                    var keyBytes = new byte[keyLength];
                    ReadExact(stream, keyBytes, 0, keyLength);
                    if (keyBytes[0] != (byte)'.') {
                        continue;
                    }
                    string key = Encoding.UTF8.GetString(keyBytes);
                    if (key != ".language" && key != ".multi" && key != ".timbre_styles") {
                        continue;
                    }
                    ReadExact(stream, lenBuf, 0, 4);
                    uint valueLength = BitConverter.ToUInt32(lenBuf, 0);
                    if (valueLength > NofsMaxMetadataBytes || recordBytes != 16u + keyLength + valueLength) {
                        continue;
                    }
                    var valBytes = new byte[valueLength];
                    ReadExact(stream, valBytes, 0, (int)valueLength);
                    string val = Encoding.UTF8.GetString(valBytes);
                    if (key == ".language") {
                        defaultLang = val;
                    } else if (key == ".multi") {
                        multiLangs = val;
                    } else if (key == ".timbre_styles") {
                        styles = val;
                    }
                }
                if (!string.IsNullOrWhiteSpace(defaultLang)
                    && !supportedLanguages.Contains(defaultLang.Trim(), StringComparer.OrdinalIgnoreCase)) {
                    supportedLanguages.Insert(0, defaultLang.Trim());
                }
                if (!string.IsNullOrWhiteSpace(multiLangs)) {
                    foreach (var lang in multiLangs.Split((char[]?)null, StringSplitOptions.RemoveEmptyEntries)) {
                        if (!supportedLanguages.Contains(lang, StringComparer.OrdinalIgnoreCase)) {
                            supportedLanguages.Add(lang);
                        }
                    }
                }
                if (vocalModes.Count == 0 && !string.IsNullOrWhiteSpace(styles)) {
                    foreach (var mode in styles.Split((char[]?)null, StringSplitOptions.RemoveEmptyEntries)) {
                        if (!vocalModes.Contains(mode, StringComparer.OrdinalIgnoreCase)) {
                            vocalModes.Add(mode);
                        }
                    }
                }
            } catch (Exception e) {
                Log.Debug(e, $"NOFS metadata fallback skipped for {path}");
            }
        }

        static void ReadExact(Stream stream, byte[] buffer, int offset, int count) {
            int total = 0;
            while (total < count) {
                int read = stream.Read(buffer, offset + total, count - total);
                if (read <= 0) {
                    throw new EndOfStreamException();
                }
                total += read;
            }
        }
    }
}
