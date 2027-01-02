using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Text;
using OpenUtau.Classic;
using OpenUtau.Core.Ustx;
using OpenUtau.Core.Util;
using Serilog;

namespace OpenUtau.Core.Vocaloid7 {
    /// <summary>One VOCALOID7 voicebank (all voice types grouped under one entry), sung by OpenV7.</summary>
    public class Vocaloid7Singer : USinger {
        public readonly string Root;
        public readonly string BankDir;
        public readonly string VoiceType;
        public readonly IReadOnlyList<string> VoiceTypes;
        readonly string name;
        readonly List<string> errors = new List<string>();
        readonly List<USubbank> subbanks = new List<USubbank>();

        public Vocaloid7Singer(string root, string bankDir, string name, IReadOnlyList<string> voiceTypes, IEnumerable<string>? errors = null) {
            Root = root;
            BankDir = bankDir;
            VoiceTypes = voiceTypes.Count > 0 ? voiceTypes.ToArray() : new[] { "Default" };
            VoiceType = VoiceTypes[0];
            this.name = name;
            if (errors != null) {
                this.errors.AddRange(errors);
            }
            found = true;
            loaded = true;
            subbanks.Add(new USubbank(new Subbank {
                Prefix = string.Empty,
                Suffix = string.Empty,
                ToneRanges = new[] { "C1-B7" },
            }));
        }

        public Vocaloid7Singer(string root, string bankDir, string name, string voiceType, string? error)
            : this(root, bankDir, name,
                string.IsNullOrEmpty(voiceType) ? Array.Empty<string>() : new[] { voiceType },
                error != null ? new[] { error } : null) {
        }

        public string ResolveVoiceType(string? requested) {
            if (!string.IsNullOrWhiteSpace(requested)) {
                var match = VoiceTypes.FirstOrDefault(v => string.Equals(v, requested, StringComparison.OrdinalIgnoreCase));
                if (match != null) {
                    return match;
                }
            }
            return VoiceType;
        }

        /// <summary>
        /// Finds "avatar" or "portrait" (.png/.jpg/.jpeg/.bmp) for this bank: first in
        /// &lt;Singers&gt;\VOCALOID7\Images\&lt;bank folder&gt;\, which needs no admin rights, then in the bank folder.
        /// </summary>
        string? FindImage(string name) {
            var folders = new[] {
                Path.Combine(PathManager.Inst.SingersPath, "VOCALOID7", "Images", Path.GetFileName(BankDir)),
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

        public override string Id => $"vocaloid7-{Path.GetFileName(BankDir)}";
        public override string Name => name;
        public override Dictionary<string, string> LocalizedNames => new Dictionary<string, string>();
        public override USingerType SingerType => USingerType.Vocaloid7;
        public override string BasePath => BankDir;
        public override string Author => "VOCALOID7";
        public override string Voice => name;
        public override string Location => BankDir;
        public override string Version => "VOCALOID7 (OpenV7)";
        public override string OtherInfo => VoiceTypes.Count > 1
            ? $"Voice types: {string.Join(", ", VoiceTypes)}"
            : $"Voice type: {VoiceType}";
        public override IList<string> Errors => errors;
        public override string DefaultPhonemizer => "OpenUtau.Core.Vocaloid7.Vocaloid7Phonemizer";
        public override Encoding TextFileEncoding => Encoding.UTF8;
        public override IList<USubbank> Subbanks => subbanks;

        public override bool TryGetOto(string phoneme, out UOto oto) {
            oto = UOto.OfDummy(phoneme);
            return true;
        }
    }

    public static class Vocaloid7SingerLoader {
        /// <summary>Folders laid out as VoiceBank/&lt;bank&gt;/ next to Model/VOCALOID7.vtmg.</summary>
        static IEnumerable<string> Roots() {
            if (!string.IsNullOrWhiteSpace(Preferences.Default.Vocaloid7Dir)) {
                yield return Preferences.Default.Vocaloid7Dir;
            }
            yield return Path.Combine(PathManager.Inst.SingersPath, "VOCALOID7");
            foreach (var custom in Preferences.GetResourcePaths(Preferences.ResourceCategories.Vocaloid7)) {
                if (!string.IsNullOrWhiteSpace(custom)) {
                    yield return custom;
                }
            }
        }

        public static IEnumerable<USinger> FindAllSingers() {
            var singers = new List<USinger>();
            foreach (var root in Roots()) {
                var banks = Path.Combine(root, "VoiceBank");
                if (!Directory.Exists(banks)) {
                    continue;
                }
                foreach (var bank in Directory.GetDirectories(banks)) {
                    try {
                        var singer = Load(root, bank);
                        if (singer != null) {
                            singers.Add(singer);
                        }
                    } catch (Exception e) {
                        Log.Error(e, $"Failed to read the VOCALOID7 bank in {bank}");
                    }
                }
            }
            return singers;
        }

        static Vocaloid7Singer? Load(string root, string bankDir) {
            var manifest = Directory.GetFiles(bankDir, "*.vmanifest").FirstOrDefault();
            if (manifest == null) {
                return null;
            }
            string bankName = Path.GetFileName(bankDir);
            var types = new List<Dictionary<string, string>>();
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
            var voiceTypes = new List<string>();
            var errors = new List<string>();
            foreach (var t in types) {
                t.TryGetValue("VoiceTypeName", out var typeName);
                if (!string.IsNullOrWhiteSpace(typeName) && !voiceTypes.Contains(typeName, StringComparer.OrdinalIgnoreCase)) {
                    voiceTypes.Add(typeName);
                }
                if (t.TryGetValue("TModelName", out var model)) {
                    var path = Path.GetFullPath(Path.Combine(bankDir, model + ".vtmg"));
                    bool foundInCustomModelDir = Preferences.GetResourcePaths(Preferences.ResourceCategories.Vocaloid7Models)
                        .Any(m => File.Exists(Path.Combine(m, model + ".vtmg")) || File.Exists(Path.Combine(m, "VOCALOID7.vtmg")));
                    if (!File.Exists(path) && !foundInCustomModelDir) {
                        var err = $"Missing timing model: {path}";
                        errors.Add(err);
                        Log.Warning(err);
                    }
                }
            }
            return new Vocaloid7Singer(root, bankDir, bankName, voiceTypes, errors);
        }
    }
}
