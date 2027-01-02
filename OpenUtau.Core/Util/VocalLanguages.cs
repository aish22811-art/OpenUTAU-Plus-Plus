using System;
using System.Collections.Generic;
using System.Linq;
using OpenUtau.Core.DiffSinger;
using OpenUtau.Core.Ustx;
using OpenUtau.Core.Vocaloid6;
using OpenUtau.Core.Vocaloid7;

namespace OpenUtau.Core.Util {
    /// <summary>Shared track/note language options and normalization across multilingual engines.</summary>
    public static class VocalLanguages {
        public readonly struct Option {
            public readonly string Code;
            public readonly string Label;
            public Option(string code, string label) {
                Code = code;
                Label = label;
            }
            public override string ToString() => Label;
        }

        static readonly Option[] SynthVOptions = {
            new("ja", "Japanese"),
            new("en", "English"),
            new("zh", "Mandarin"),
            new("yue", "Cantonese"),
            new("ko", "Korean"),
            new("es", "Spanish"),
            new("fr", "French"),
            new("de", "German"),
            new("it", "Italian"),
            new("pt", "Portuguese"),
            new("vi", "Vietnamese"),
        };

        static readonly Option[] Vocaloid67Options = {
            new("ja", "Japanese"),
            new("en", "English"),
            new("zh", "Chinese"),
        };

        static readonly Dictionary<string, string> KnownLabels = new(StringComparer.OrdinalIgnoreCase) {
            ["ja"] = "Japanese",
            ["jp"] = "Japanese",
            ["japanese"] = "Japanese",
            ["en"] = "English",
            ["english"] = "English",
            ["zh"] = "Chinese / Mandarin",
            ["cn"] = "Chinese / Mandarin",
            ["mandarin"] = "Mandarin",
            ["chinese"] = "Chinese",
            ["yue"] = "Cantonese",
            ["cantonese"] = "Cantonese",
            ["ko"] = "Korean",
            ["korean"] = "Korean",
            ["es"] = "Spanish",
            ["spanish"] = "Spanish",
            ["fr"] = "French",
            ["french"] = "French",
            ["de"] = "German",
            ["german"] = "German",
            ["it"] = "Italian",
            ["italian"] = "Italian",
            ["pt"] = "Portuguese",
            ["portuguese"] = "Portuguese",
            ["vi"] = "Vietnamese",
            ["vietnamese"] = "Vietnamese",
        };

        public static bool SupportsLanguage(USinger? singer) {
            if (singer == null || !singer.Found) {
                return false;
            }
            return singer.SingerType is USingerType.SynthV1 or USingerType.SynthV2 or USingerType.SynthVFlat
                or USingerType.Vocaloid6 or USingerType.Vocaloid7
                || (singer is DiffSingerSinger ds && ds.dsConfig.use_lang_id && ds.languageIds.Count > 0);
        }

        static string ToShortLangCode(string raw) {
            if (string.IsNullOrWhiteSpace(raw)) return string.Empty;
            return raw.Trim().ToLowerInvariant() switch {
                "japanese" or "ja" or "jp" => "ja",
                "english" or "en" => "en",
                "mandarin" or "chinese" or "zh" or "cn" => "zh",
                "cantonese" or "yue" => "yue",
                "korean" or "ko" or "kr" => "ko",
                "spanish" or "es" => "es",
                "french" or "fr" => "fr",
                "german" or "de" => "de",
                "italian" or "it" => "it",
                "portuguese" or "pt" => "pt",
                "vietnamese" or "vi" => "vi",
                var other => other,
            };
        }

        /// <summary>Returns the selectable languages for a singer (excluding Auto/Default).</summary>
        public static Option[] GetOptions(USinger? singer) {
            if (singer == null) {
                return Array.Empty<Option>();
            }
            if (singer is SynthV.SynthVSinger sv) {
                if (sv.SupportedLanguages.Count > 0) {
                    var seen = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
                    var filtered = new List<Option>();
                    foreach (var raw in sv.SupportedLanguages) {
                        string code = ToShortLangCode(raw);
                        if (string.IsNullOrEmpty(code) || !seen.Add(code)) {
                            continue;
                        }
                        var known = SynthVOptions.FirstOrDefault(o => string.Equals(o.Code, code, StringComparison.OrdinalIgnoreCase));
                        string label = !string.IsNullOrEmpty(known.Label)
                            ? known.Label
                            : (KnownLabels.TryGetValue(raw, out var lbl) ? lbl : raw);
                        filtered.Add(new Option(code, label));
                    }
                    if (filtered.Count > 0) {
                        return filtered.ToArray();
                    }
                }
                return SynthVOptions;
            }
            if (singer.SingerType is USingerType.SynthV1 or USingerType.SynthV2 or USingerType.SynthVFlat) {
                return SynthVOptions;
            }
            if (singer.SingerType is USingerType.Vocaloid6 or USingerType.Vocaloid7) {
                return Vocaloid67Options;
            }
            if (singer is DiffSingerSinger ds && ds.dsConfig.use_lang_id && ds.languageIds.Count > 0) {
                return ds.languageIds.Keys
                    .Where(k => !string.IsNullOrWhiteSpace(k))
                    .OrderBy(k => k, StringComparer.OrdinalIgnoreCase)
                    .Select(k => new Option(k, KnownLabels.TryGetValue(k, out var label) ? $"{label} ({k})" : k))
                    .ToArray();
            }
            return Array.Empty<Option>();
        }

        /// <summary>Maps a language code or name to RynthVX's `languageOverride` string.</summary>
        public static string? ToSynthVLanguage(string? code) {
            if (string.IsNullOrWhiteSpace(code)) {
                return null;
            }
            return code.Trim().ToLowerInvariant() switch {
                "ja" or "jp" or "japanese" => "japanese",
                "en" or "english" => "english",
                "zh" or "cn" or "mandarin" or "chinese" => "mandarin",
                "yue" or "cantonese" => "cantonese",
                "ko" or "korean" => "korean",
                "es" or "spanish" => "spanish",
                "fr" or "french" => "french",
                "de" or "german" => "german",
                "it" or "italian" => "italian",
                "pt" or "portuguese" => "portuguese",
                "vi" or "vietnamese" => "vietnamese",
                var other => other,
            };
        }

        /// <summary>Maps a language code or name to VOCALOID6/7's numeric languageId (0=JA, 1=EN, 4=ZH).</summary>
        public static int ToVocaloidLanguageId(string? code) {
            if (string.IsNullOrWhiteSpace(code)) {
                return 0;
            }
            return code.Trim().ToLowerInvariant() switch {
                "en" or "english" => 1,
                "zh" or "cn" or "mandarin" or "chinese" => 4,
                _ => 0,
            };
        }

        /// <summary>Finds a DiffSinger language ID for a note/track code, matching exact or alias keys.</summary>
        public static long? ToDiffSingerLangId(IReadOnlyDictionary<string, int> languageIds, string? code) {
            if (languageIds == null || languageIds.Count == 0 || string.IsNullOrWhiteSpace(code)) {
                return null;
            }
            var trimmed = code.Trim();
            if (languageIds.TryGetValue(trimmed, out int exact)) {
                return exact;
            }
            var lower = trimmed.ToLowerInvariant();
            foreach (var kv in languageIds) {
                if (string.Equals(kv.Key, lower, StringComparison.OrdinalIgnoreCase)) {
                    return kv.Value;
                }
            }
            // Match common aliases (e.g. "ja" <-> "jp").
            if (lower == "ja" && languageIds.TryGetValue("jp", out int jp)) {
                return jp;
            }
            if (lower == "jp" && languageIds.TryGetValue("ja", out int ja)) {
                return ja;
            }
            return null;
        }
    }
}
