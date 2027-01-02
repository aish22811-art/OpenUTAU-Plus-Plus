using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Text;
using OpenUtau.Classic;
using OpenUtau.Core.Ustx;
using OpenUtau.Core.Util;
using Serilog;

namespace OpenUtau.Core.Vocaloid6 {
    /// <summary>One voice type of a VOCALOID6 voicebank, sung by OpenV6.</summary>
    public class Vocaloid6Singer : USinger {
        public readonly string Root;
        public readonly string BankDir;
        public readonly string VoiceType;
        public readonly string TimbreModel, PitchModel;
        /// <summary>Speaker row in the timbre model; -1 when no manifest names it.</summary>
        public readonly int Row;
        public readonly int PitchRow, ParamExp;
        readonly string name;
        readonly List<string> errors = new List<string>();
        readonly List<USubbank> subbanks = new List<USubbank>();

        public Vocaloid6Singer(string root, string bankDir, string name, string voiceType,
            string timbreModel, string pitchModel, int row, int pitchRow, int paramExp, string? error) {
            Root = root;
            BankDir = bankDir;
            VoiceType = voiceType;
            TimbreModel = timbreModel;
            PitchModel = pitchModel;
            Row = row;
            PitchRow = pitchRow;
            ParamExp = paramExp;
            this.name = name;
            if (error != null) {
                errors.Add(error);
            }
            found = true;
            loaded = true;
            subbanks.Add(new USubbank(new Subbank {
                Prefix = string.Empty,
                Suffix = string.Empty,
                ToneRanges = new[] { "C1-B7" },
            }));
        }

        /// <summary>
        /// Finds "avatar" or "portrait" (.png/.jpg/.jpeg/.bmp) for this bank: first in
        /// &lt;Singers&gt;\VOCALOID6\Images\&lt;bank folder&gt;\, which needs no admin rights, then in the bank folder.
        /// </summary>
        string? FindImage(string name) {
            var folders = new[] {
                Path.Combine(PathManager.Inst.SingersPath, "VOCALOID6", "Images", Path.GetFileName(BankDir)),
                BankDir,
            };
            return folders
                .SelectMany(folder => new[] { ".png", ".jpg", ".jpeg", ".bmp" }.Select(ext => Path.Combine(folder, name + ext)))
                .FirstOrDefault(File.Exists);
        }

        static byte[]? ReadImage(string? path) {
            try {
                return path == null ? null : File.ReadAllBytes(path);
            } catch (Exception e) {
                Log.Error(e, $"Failed to read {path}");
                return null;
            }
        }

        public override string Avatar => FindImage("avatar")!;
        public override byte[] AvatarData => ReadImage(Avatar)!;
        public override string Portrait => FindImage("portrait")!;
        public override float PortraitOpacity => 0.67f;
        public override int PortraitHeight => 0;
        public override byte[] LoadPortrait() => ReadImage(Portrait)!;

        public override string Id => $"vocaloid6-{Path.GetFileName(BankDir)}-{VoiceType}";
        public override string Name => name;
        public override Dictionary<string, string> LocalizedNames => new Dictionary<string, string>();
        public override USingerType SingerType => USingerType.Vocaloid6;
        public override string BasePath => BankDir;
        public override string Author => "VOCALOID6";
        public override string Voice => name;
        public override string Location => BankDir;
        public override string Version => "VOCALOID6 (OpenV6)";
        public override string OtherInfo => Row < 0 ? "Speaker row: guessed (no .vmanifest)" : $"Speaker row: {Row}";
        public override IList<string> Errors => errors;
        public override string DefaultPhonemizer => "OpenUtau.Core.Vocaloid6.Vocaloid6Phonemizer";
        public override Encoding TextFileEncoding => Encoding.UTF8;
        public override IList<USubbank> Subbanks => subbanks;

        public override bool TryGetOto(string phoneme, out UOto oto) {
            oto = UOto.OfDummy(phoneme);
            return true;
        }
    }

    public static class Vocaloid6SingerLoader {
        /// <summary>Folders laid out as VoiceBank/&lt;bank&gt;/ next to Model/VOCALOID6.vtmg.</summary>
        static IEnumerable<string> Roots() {
            if (!string.IsNullOrWhiteSpace(Preferences.Default.Vocaloid6Dir)) {
                yield return Preferences.Default.Vocaloid6Dir;
            }
            yield return Path.Combine(PathManager.Inst.SingersPath, "VOCALOID6");
            foreach (var custom in Preferences.GetResourcePaths(Preferences.ResourceCategories.Vocaloid6)) {
                if (!string.IsNullOrWhiteSpace(custom)) {
                    yield return custom;
                }
            }
        }

        /// <summary>Shared files noted while scanning, for voices outside a VOCALOID6 folder.</summary>
        public static string SharedTiming { get; private set; } = string.Empty;
        public static string SharedPitch { get; private set; } = string.Empty;
        public static string EnglishDictionaryFolder { get; private set; } = string.Empty;

        const int scanDepth = 8;
        static readonly HashSet<string> skipFolders = new HashSet<string>(StringComparer.OrdinalIgnoreCase) {
            "Windows", "$Recycle.Bin", "System Volume Information", "Recovery", "node_modules", ".git",
            "proc", "sys", "dev",
        };

        public static IEnumerable<USinger> FindAllSingers() {
            SharedTiming = SharedPitch = EnglishDictionaryFolder = string.Empty;
            var scanned = Preferences.Default.Vocaloid6ScanDrives ? Scan(ScanRoots()) : new List<string>();
            var singers = new List<USinger>();
            var seen = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
            foreach (var root in Roots()) {
                var banks = Path.Combine(root, "VoiceBank");
                if (!Directory.Exists(banks)) {
                    continue;
                }
                foreach (var bank in Directory.GetDirectories(banks)) {
                    if (seen.Add(Path.GetFullPath(bank))) {
                        foreach (var model in Directory.GetFiles(bank, "*.vtb2")) {
                            seen.Add(Copy(model));
                        }
                        TryLoad(singers, root, bank, Path.GetFileName(bank));
                    }
                }
            }
            foreach (var bank in scanned) {
                // Installed voicebanks carry a .vmanifest; the drive scan leaves them to the official editor.
                if (seen.Add(bank) && !Directory.EnumerateFiles(bank, "*.vmanifest").Any()) {
                    var model = Directory.GetFiles(bank, "*.vtb2").First();
                    // The same model saved in two places is listed once.
                    if (!seen.Add(Copy(model))) {
                        continue;
                    }
                    var parent = Path.GetDirectoryName(bank);
                    bool inBankLayout = parent != null && Path.GetFileName(parent).Equals("VoiceBank", StringComparison.OrdinalIgnoreCase);
                    // Outside a VoiceBank folder the folder name says little, so the model names the voice.
                    TryLoad(singers, inBankLayout ? Path.GetDirectoryName(parent)! : bank, bank,
                        inBankLayout ? Path.GetFileName(bank) : Path.GetFileNameWithoutExtension(model).Replace('_', ' '));
                }
            }
            return singers;
        }

        static string Copy(string model) => $"{Path.GetFileName(model)}|{new FileInfo(model).Length}";

        static void TryLoad(List<USinger> singers, string root, string bank, string bankName) {
            try {
                singers.AddRange(Load(root, bank, bankName));
            } catch (Exception e) {
                Log.Error(e, $"Failed to read the VOCALOID6 bank in {bank}");
            }
        }

        static IEnumerable<string> ScanRoots() {
            // Custom VOCALOID6 model folders first so shared timing/pitch models are discovered.
            foreach (var modelDir in Preferences.GetResourcePaths(Preferences.ResourceCategories.Vocaloid6Models)) {
                if (!string.IsNullOrWhiteSpace(modelDir)) {
                    yield return modelDir;
                }
            }
            // The user's own folder first, so its copy of a voice wins.
            yield return Environment.GetFolderPath(Environment.SpecialFolder.UserProfile);
            foreach (var path in PathManager.Inst.SingersPaths) {
                yield return path;
            }
            foreach (var drive in DriveInfo.GetDrives()) {
                string? root = null;
                try {
                    if (drive.IsReady && (drive.DriveType == DriveType.Fixed || drive.DriveType == DriveType.Removable)) {
                        root = drive.RootDirectory.FullName;
                    }
                } catch (Exception e) {
                    Log.Warning(e, $"Skipping drive {drive.Name}");
                }
                if (root != null) {
                    yield return root;
                }
            }
        }

        /// <summary>Returns every folder holding a .vtb2, and notes the shared files on the way.</summary>
        public static List<string> Scan(IEnumerable<string> roots) {
            var watch = System.Diagnostics.Stopwatch.StartNew();
            var banks = new List<string>();
            var visited = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
            var options = new EnumerationOptions { IgnoreInaccessible = true };
            foreach (var start in roots.Where(Directory.Exists)) {
                var queue = new Queue<(string, int)>();
                queue.Enqueue((Path.GetFullPath(start), 0));
                while (queue.Count > 0) {
                    var (folder, depth) = queue.Dequeue();
                    if (!visited.Add(folder)) {
                        continue;
                    }
                    try {
                        bool hasModel = false;
                        foreach (var file in Directory.EnumerateFiles(folder, "*", options)) {
                            var name = Path.GetFileName(file);
                            if (name.EndsWith(".vtb2", StringComparison.OrdinalIgnoreCase)) {
                                hasModel = true;
                            } else if (SharedTiming.Length == 0 && name.Equals("VOCALOID6.vtmg", StringComparison.OrdinalIgnoreCase)) {
                                SharedTiming = file;
                            } else if (SharedPitch.Length == 0 && name.Equals("VOCALOID6.vpit", StringComparison.OrdinalIgnoreCase)) {
                                SharedPitch = file;
                            } else if (EnglishDictionaryFolder.Length == 0 && name.Equals("G2PAManager_ENG.dll", StringComparison.OrdinalIgnoreCase)) {
                                EnglishDictionaryFolder = folder;
                            }
                        }
                        if (hasModel) {
                            banks.Add(folder);
                        }
                        if (depth < scanDepth) {
                            foreach (var child in Directory.EnumerateDirectories(folder, "*", options)) {
                                if (!skipFolders.Contains(Path.GetFileName(child))) {
                                    queue.Enqueue((child, depth + 1));
                                }
                            }
                        }
                    } catch (Exception e) {
                        Log.Debug(e, $"Could not search {folder}");
                    }
                }
            }
            Log.Information($"VOCALOID6 scan: {banks.Count} model folders in {visited.Count} folders, {watch.Elapsed}");
            return banks;
        }

        static IEnumerable<USinger> Load(string root, string bankDir, string bankName) {
            var types = new List<Dictionary<string, string>>();
            var manifest = Directory.GetFiles(bankDir, "*.vmanifest").FirstOrDefault();
            if (manifest != null) {
                Dictionary<string, string>? type = null;
                foreach (var raw in File.ReadLines(manifest)) {
                    var line = raw.Trim();
                    if (line == "[[VoiceType]]") {
                        types.Add(type = new Dictionary<string, string>());
                    } else if (line == "[[/VoiceType]]") {
                        type = null;
                    }
                    int eq = line.IndexOf('=');
                    if (eq <= 0 || line.StartsWith("[")) {
                        continue;
                    }
                    var key = line.Substring(0, eq);
                    var value = line.Substring(eq + 1).Trim('"');
                    if (key == "BankName") {
                        bankName = value;
                    } else if (type != null) {
                        type[key] = value;
                    }
                }
            }
            if (types.Count == 0) {
                // No manifest: every timbre model in the folder is a voice.
                var models = Directory.GetFiles(bankDir, "*.vtb2");
                foreach (var model in models) {
                    var stem = Path.GetFileNameWithoutExtension(model);
                    var voice = new Dictionary<string, string> { ["NModelName"] = stem };
                    if (models.Length > 1) {
                        voice["VoiceTypeName"] = stem;
                    }
                    types.Add(voice);
                }
            }
            foreach (var t in types) {
                string Get(string key) => t.TryGetValue(key, out var v) ? v : string.Empty;
                int Number(string key, int fallback) => int.TryParse(Get(key), out var v) ? v : fallback;

                var typeName = Get("VoiceTypeName");
                var timbre = Get("NModelName");
                if (timbre.Length == 0) {
                    timbre = Get("TModelName");
                }
                if (timbre.Length == 0) {
                    timbre = Path.GetFileNameWithoutExtension(Directory.GetFiles(bankDir, "*.vtb2").FirstOrDefault() ?? bankName);
                }
                var pitch = Get("PModelName");
                if (pitch.Length == 0) {
                    pitch = File.Exists(Path.Combine(bankDir, timbre + ".vpit"))
                        ? timbre
                        : Path.GetFileNameWithoutExtension(Directory.GetFiles(bankDir, "*.vpit").FirstOrDefault() ?? timbre);
                }
                // V6 counts ParamExp around 3000; a V7-style 0..100 value does not apply.
                int paramExp = Number("ParamExp", 3000);
                if (paramExp < 1000) {
                    paramExp = 3000;
                }

                string? error = null;
                var timbrePath = Path.Combine(bankDir, timbre + ".vtb2");
                if (!File.Exists(timbrePath)) {
                    error = $"Missing timbre model: {timbrePath}";
                } else if (!File.Exists(Path.Combine(bankDir, timbre + ".vtmg")) && !File.Exists(Path.Combine(bankDir, "VOCALOID6.vtmg"))
                    && !File.Exists(Path.Combine(root, "Model", "VOCALOID6.vtmg"))
                    && !Preferences.GetResourcePaths(Preferences.ResourceCategories.Vocaloid6Models)
                        .Any(m => File.Exists(Path.Combine(m, "VOCALOID6.vtmg")))
                    && SharedTiming.Length == 0) {
                    error = $"Missing timing model: {Path.Combine(root, "Model", "VOCALOID6.vtmg")}";
                }
                if (error != null) {
                    Log.Warning(error);
                }
                var display = types.Count > 1 ? $"{bankName} ({typeName})" : bankName;
                yield return new Vocaloid6Singer(root, bankDir, display, typeName, timbre, pitch,
                    Number("NIdx", -1), Number("PIdx", 0), paramExp, error);
            }
        }
    }
}
