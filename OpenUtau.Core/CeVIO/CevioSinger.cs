using System.Collections.Generic;
using System.Text;
using System.Text.Json.Nodes;
using OpenUtau.Classic;
using OpenUtau.Core.Ustx;

namespace OpenUtau.Core.CeVIO {
    public class CevioVoiceInfo {
        public string Id = string.Empty;
        public string Name = string.Empty;
        /// <summary>Engine language code, e.g. ja_JP.</summary>
        public string Language = "ja_JP";
        public string? TsnVoice;

        public static CevioVoiceInfo FromJson(JsonObject o) {
            return new CevioVoiceInfo {
                Id = o["id"]?.ToString() ?? string.Empty,
                Name = o["name"]?.ToString() ?? string.Empty,
                Language = o["language"]?.ToString() ?? "ja_JP",
                TsnVoice = o["tsnvoice"]?.ToString(),
            };
        }
    }

    /// <summary>A song voice installed in the user's CeVIO AI.</summary>
    public class CevioSinger : USinger {
        public const string IdPrefix = "cevio-";

        public override string Id => IdPrefix + info.Id;
        public override string Name => info.Name;
        public override Dictionary<string, string> LocalizedNames => new Dictionary<string, string>();
        public override USingerType SingerType => USingerType.CeVIO;
        public override string BasePath => System.IO.Path.GetDirectoryName(info.TsnVoice ?? string.Empty) ?? string.Empty;
        public override string Author => "CeVIO";
        public override string Voice => info.Name;
        public override string Location => BasePath;
        public override string Version => "CeVIO AI";
        public override string OtherInfo => $"Voice ID: {info.Id}\nLanguage: {info.Language}";
        public override IList<string> Errors => errors;
        public override string DefaultPhonemizer => "OpenUtau.Core.CeVIO.CevioPhonemizer";
        public override Encoding TextFileEncoding => Encoding.UTF8;
        public override IList<USubbank> Subbanks => subbanks;

        public CevioVoiceInfo Info => info;

        readonly CevioVoiceInfo info;
        readonly List<string> errors = new List<string>();
        readonly List<USubbank> subbanks = new List<USubbank>();

        public CevioSinger(CevioVoiceInfo info) {
            this.info = info;
            found = true;
            loaded = true;
            subbanks.Add(new USubbank(new Subbank {
                Prefix = string.Empty,
                Suffix = string.Empty,
                ToneRanges = new[] { "C1-B7" },
            }));
        }

        public override bool TryGetOto(string phoneme, out UOto oto) {
            // The engine converts lyrics itself; any text is acceptable here.
            oto = UOto.OfDummy(phoneme);
            return true;
        }
    }
}
