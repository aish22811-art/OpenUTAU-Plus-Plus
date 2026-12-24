using System.Collections.Generic;
using System.Linq;
using System.Text;
using System.Text.Json.Nodes;
using OpenUtau.Classic;
using OpenUtau.Core.Ustx;

namespace OpenUtau.Core.Vocaloid {
    public class VocaloidBankInfo {
        public string CompId = string.Empty;
        public string Name = string.Empty;
        public string? GroupName;
        public bool Ai;
        public int MajorVersion;
        public int NativeLangId;
        public int[] LangIds = new int[0];
        public string? Directory;
        public bool AvailableInSequence;
        public bool Synthesizable;
        public string? License;
        public int TrialDays;
        /// <summary>Banks the engine can cross-synthesize (XSY) this bank with.</summary>
        public List<(string CompId, string Name)> XsyPartners = new List<(string CompId, string Name)>();

        public static VocaloidBankInfo FromJson(JsonObject o) {
            return new VocaloidBankInfo {
                CompId = o["compId"]?.ToString() ?? string.Empty,
                Name = o["name"]?.ToString() ?? string.Empty,
                GroupName = o["groupName"]?.ToString(),
                Ai = o["ai"]?.GetValue<bool>() ?? false,
                MajorVersion = o["majorVersion"]?.GetValue<int>() ?? 0,
                NativeLangId = o["nativeLangId"]?.GetValue<int>() ?? 0,
                LangIds = o["langIds"]?.AsArray().Select(x => x!.GetValue<int>()).ToArray() ?? new int[0],
                Directory = o["directory"]?.ToString(),
                AvailableInSequence = o["availableInSequence"]?.GetValue<bool>() ?? false,
                Synthesizable = o["synthesizable"]?.GetValue<bool>() ?? false,
                License = o["license"]?.ToString(),
                TrialDays = o["trialDays"]?.GetValue<int>() ?? 0,
                XsyPartners = o["xsyPartners"]?.AsArray()
                    .Select(x => (CompId: x!["compId"]?.ToString() ?? string.Empty, Name: x!["name"]?.ToString() ?? string.Empty))
                    .Where(x => x.CompId.Length > 0)
                    .ToList() ?? new List<(string CompId, string Name)>(),
            };
        }
    }

    /// <summary>A voicebank installed in the user's VOCALOID editor (VOCALOID3/4/5 "STN" banks for now).</summary>
    public class VocaloidSinger : USinger {
        public const string IdPrefix = "vocaloid-";

        public override string Id => IdPrefix + info.CompId;
        public override string Name => info.Name;
        public override Dictionary<string, string> LocalizedNames => new Dictionary<string, string>();
        public override USingerType SingerType => USingerType.Vocaloid;
        public override string BasePath => info.Directory ?? string.Empty;
        public override string Author => info.GroupName ?? string.Empty;
        public override string Voice => info.GroupName ?? string.Empty;
        public override string Location => info.Directory ?? string.Empty;
        public override string Version => info.MajorVersion > 0 ? $"VOCALOID{info.MajorVersion}" : string.Empty;
        public override string OtherInfo => $"CompID: {info.CompId}\nLicense: {info.License}" + (info.TrialDays > 0 ? $" ({info.TrialDays} trial days left)" : string.Empty);
        public override IList<string> Errors => errors;
        public override string DefaultPhonemizer => "OpenUtau.Core.Vocaloid.VocaloidPhonemizer";
        public override Encoding TextFileEncoding => Encoding.UTF8;
        public override IList<USubbank> Subbanks => subbanks;

        public VocaloidBankInfo Info => info;
        /// <summary>Engine language id used for the notes (0 = Japanese, 1 = English, ...).</summary>
        public int LangId => info.NativeLangId;

        readonly VocaloidBankInfo info;
        readonly List<string> errors = new List<string>();
        readonly List<USubbank> subbanks = new List<USubbank>();

        public VocaloidSinger(VocaloidBankInfo info) {
            this.info = info;
            found = true;
            loaded = true;
            // Cross-synthesis (XSY) partners are exposed as "voice colors". The blank color is the bank itself;
            // every other color is a bank the engine can blend it with, and its suffix carries that bank's CompID.
            // The renderer reads the secondary color of the "voice color y" expression to pick the XSY partner.
            subbanks.Add(new USubbank(new Subbank {
                Prefix = string.Empty,
                Suffix = string.Empty,
                ToneRanges = new[] { "C1-B7" },
            }));
            var usedColors = new HashSet<string> { string.Empty };
            foreach (var partner in info.XsyPartners) {
                string color = usedColors.Contains(partner.Name) ? $"{partner.Name} ({partner.CompId})" : partner.Name;
                usedColors.Add(color);
                subbanks.Add(new USubbank(new Subbank {
                    Color = color,
                    Prefix = string.Empty,
                    Suffix = partner.CompId,
                    ToneRanges = new[] { "C1-B7" },
                }));
            }
        }

        public override bool TryGetOto(string phoneme, out UOto oto) {
            // The engine converts lyrics itself; any text is acceptable here.
            oto = UOto.OfDummy(phoneme);
            return true;
        }
    }
}
