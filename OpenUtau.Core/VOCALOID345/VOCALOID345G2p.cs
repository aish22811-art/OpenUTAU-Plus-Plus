using System;
using System.Collections.Generic;
using System.Linq;
using System.Text.RegularExpressions;
using OpenUtau.Core.G2p;
using OpenUtau.Core.Vocaloid3;
using Pinyin;

namespace OpenUtau.Core.VOCALOID345 {
    /// <summary>Languages understood by the native VOCALOID3/4/5 lyric converter.</summary>
    public enum VOCALOID345Language {
        Auto,
        Japanese,
        English,
        Korean,
        Spanish,
        Chinese,
    }

    /// <summary>
    /// Converts lyrics in Japanese, English, Korean, Spanish and Chinese into VOCALOID3/4/5
    /// phoneme symbols. Candidate symbols are resolved against the loaded .ddi bank when
    /// available, so Japanese, English, Chinese and Korean banks with different symbol sets
    /// all work without per-bank configuration.
    /// </summary>
    public static class VOCALOID345G2p {
        /// <summary>Language override for lyric conversion. Auto detects from the lyric's script.</summary>
        public static VOCALOID345Language Language { get; set; } = VOCALOID345Language.Auto;

        static readonly Lazy<ArpabetG2p> english = new(() => new ArpabetG2p());
        static readonly Lazy<SpanishG2p> spanish = new(() => new SpanishG2p());
        static readonly Lazy<KoreanG2p> korean = new(() => new KoreanG2p());

        static readonly Regex langPrefix = new Regex(@"^(ja|en|ko|es|zh):", RegexOptions.IgnoreCase);
        static readonly Regex wordChars = new Regex(@"[^a-z']", RegexOptions.IgnoreCase);

        /// <summary>
        /// Guesses the phonemes of a plain lyric (no [hint]). Returns null when the lyric
        /// cannot be converted. <paramref name="symbolExists"/> lets the caller prefer symbols
        /// that the voicebank actually contains.
        /// </summary>
        public static string[]? Guess(string lyric, Func<string, bool>? symbolExists = null,
            VOCALOID345Language language = VOCALOID345Language.Auto,
            Func<string, string, string>? resolveConsonant = null) {
            if (string.IsNullOrWhiteSpace(lyric)) {
                return null;
            }
            lyric = lyric.Trim();
            var prefix = langPrefix.Match(lyric);
            if (prefix.Success) {
                language = prefix.Groups[1].Value.ToLowerInvariant() switch {
                    "ja" => VOCALOID345Language.Japanese,
                    "en" => VOCALOID345Language.English,
                    "ko" => VOCALOID345Language.Korean,
                    "es" => VOCALOID345Language.Spanish,
                    "zh" => VOCALOID345Language.Chinese,
                    _ => language,
                };
                lyric = lyric.Substring(prefix.Length).Trim();
            } else if (language == VOCALOID345Language.Auto) {
                language = Language == VOCALOID345Language.Auto ? Detect(lyric) : Language;
            }

            string Resolve(string[] candidates) => Pick(candidates, symbolExists);
            switch (language) {
                case VOCALOID345Language.Japanese:
                    return Japanese(lyric, Resolve, resolveConsonant);
                case VOCALOID345Language.English:
                    return Words(lyric, w => EnglishWord(w, Resolve));
                case VOCALOID345Language.Spanish:
                    return Words(lyric, w => SpanishWord(w, Resolve));
                case VOCALOID345Language.Korean:
                    return Korean(lyric, Resolve);
                case VOCALOID345Language.Chinese:
                    return Chinese(lyric, Resolve);
                default:
                    return null;
            }
        }

        /// <summary>Phonemes shown in the piano roll's phoneme lane for a note lyric.</summary>
        public static string Reading(string lyric, Func<string, bool>? symbolExists = null,
            VOCALOID345Language language = VOCALOID345Language.Auto) {
            var (word, hint) = PhonemeHints.Split(lyric);
            if (hint.Length > 0) {
                return hint;
            }
            var phonemes = Guess(word, symbolExists, language);
            return phonemes == null ? string.Empty : string.Join(" ", phonemes);
        }

        static VOCALOID345Language Detect(string lyric) {
            if (lyric.Any(IsHangul)) {
                return VOCALOID345Language.Korean;
            }
            if (lyric.Any(IsHanzi)) {
                return VOCALOID345Language.Chinese;
            }
            if (lyric.Any(IsKana)) {
                return VOCALOID345Language.Japanese;
            }
            if (lyric.IndexOfAny(new[] { 'ñ', 'Ñ', 'á', 'é', 'í', 'ó', 'ú', 'ü', '¿', '¡' }) >= 0) {
                return VOCALOID345Language.Spanish;
            }
            if (lyric.All(c => char.IsAsciiLetter(c) || c == '\'' || c == '-' || c == ' ')) {
                string lower = lyric.ToLowerInvariant();
                if (Regex.IsMatch(lower,
                    @"\b(hola|gracias|buenos|buenas|noches|dias|amigo|amiga|corazon|mundo|vida|nino|nina|perro|gato|casa|tiempo|siempre|nunca|mucho|poco|pero|porque|como|donde|cuando|quien)\b")
                    || Regex.IsMatch(lower, @"(cion|dad|mente|oso|osa|ito|ita|illo|illa|ando|iendo)$")) {
                    return VOCALOID345Language.Spanish;
                }
                return VOCALOID345Language.English;
            }
            return VOCALOID345Language.Auto;
        }

        static bool IsKana(char c) => c >= 'ぁ' && c <= 'ヿ';
        static bool IsHangul(char c) => c >= '가' && c <= '힣';
        static bool IsHanzi(char c) =>
            c >= '一' && c <= '鿿' || c >= '豈' && c <= '﫿';

        static string Pick(string[] candidates, Func<string, bool>? symbolExists) =>
            symbolExists == null ? candidates[0]
                : candidates.FirstOrDefault(symbolExists) ?? candidates[0];

        static string[]? Words(string lyric, Func<string, string[]?> convert) {
            var result = new List<string>();
            foreach (var word in Regex.Split(lyric, @"[\s,.;:!?()""「」]+")
                .Where(w => w.Length > 0)) {
                var phonemes = convert(word);
                if (phonemes == null) {
                    return null;
                }
                result.AddRange(phonemes);
            }
            return result.Count > 0 ? result.ToArray() : null;
        }

        // ---- Japanese: kana and romaji, using the VOCALOID3/4/5 syllable table ----

        static readonly Dictionary<string, string> romaji = Romaji();

        static Dictionary<string, string> Romaji() {
            var map = new Dictionary<string, string>();
            var rows = "a:あ i:い u:う e:え o:お ka:か ki:き ku:く ke:け ko:こ ga:が gi:ぎ gu:ぐ ge:げ go:ご sa:さ shi:し su:す se:せ so:そ " +
                "za:ざ ji:じ zu:ず ze:ぜ zo:ぞ ta:た chi:ち tsu:つ te:て to:と da:だ de:で do:ど na:な ni:に nu:ぬ ne:ね no:の " +
                "ha:は hi:ひ fu:ふ he:へ ho:ほ ba:ば bi:び bu:ぶ be:べ bo:ぼ pa:ぱ pi:ぴ pu:ぷ pe:ぺ po:ぽ ma:ま mi:み mu:む me:め mo:も " +
                "ya:や yu:ゆ yo:よ ra:ら ri:り ru:る re:れ ro:ろ wa:わ wo:お n:ん";
            foreach (var pair in rows.Split(' ')) {
                var kv = pair.Split(':');
                map[kv[0]] = kv[1];
            }
            return map;
        }

        static string Hiragana(string text) =>
            new string(text.Select(c => c >= 'ァ' && c <= 'ヶ' ? (char)(c - 0x60) : c).ToArray());

        /// <summary>Kana or romaji to one VOCALOID syllable (consonant + vowel, or a nasal).</summary>
        public static string[]? Japanese(string lyric, Func<string[], string> resolve,
            Func<string, string, string>? resolveConsonant = null) {
            lyric = lyric.Trim();
            if (romaji.TryGetValue(lyric.ToLowerInvariant(), out var kana)) {
                lyric = kana;
            }
            lyric = Hiragana(lyric);
            if (lyric == "ん") {
                return new[] { resolve(new[] { "N\\", "N", "n" }) };
            }
            if (lyric == "を") {
                lyric = "お";
            }
            string vowels = "あいうえお";
            if (lyric.Length == 1 && vowels.Contains(lyric[0])) {
                return new[] { new[] { "a", "i", "M", "e", "o" }[vowels.IndexOf(lyric[0])] };
            }
            foreach (var (k, consonants, vowel) in Vocaloid3Importer.Syllables) {
                if (k == lyric) {
                    string c = resolveConsonant != null
                        ? resolveConsonant(consonants, vowel)
                        : resolve(consonants.Split('|'));
                    return new[] { c, vowel };
                }
            }
            return null;
        }

        // ---- English: CMUdict / ARPABET G2P mapped to VOCALOID phonemes ----

        // First symbol: the VOCALOID English one (also shown when no bank is known).
        // The rest are fallbacks for banks that do not have it. Each entry is ONE sound:
        // two-part vowels such as "aI" are a single VOCALOID symbol.
        static readonly Dictionary<string, string[]> englishMap = new Dictionary<string, string[]> {
            ["aa"] = new[] { "Q", "A", "a" }, ["ae"] = new[] { "{", "a" }, ["ah"] = new[] { "V", "a" },
            ["ao"] = new[] { "O:", "O", "o" }, ["aw"] = new[] { "aU", "a" }, ["ay"] = new[] { "aI", "a" },
            ["eh"] = new[] { "e", "E" }, ["er"] = new[] { "@r", "3", "@" }, ["ey"] = new[] { "eI", "e" },
            ["ih"] = new[] { "I", "i" }, ["iy"] = new[] { "i:", "i" }, ["ow"] = new[] { "@U", "o" },
            ["oy"] = new[] { "OI", "O", "o" }, ["uh"] = new[] { "U", "M" }, ["uw"] = new[] { "u:", "u", "M" },
            ["b"] = new[] { "b" }, ["ch"] = new[] { "tS", "C", "t'|t" }, ["d"] = new[] { "d" },
            ["dh"] = new[] { "D", "d" }, ["f"] = new[] { "f", "p\\" }, ["g"] = new[] { "g" },
            ["hh"] = new[] { "h" }, ["jh"] = new[] { "dZ", "J", "d'|d" }, ["k"] = new[] { "k" },
            ["l"] = new[] { "l", "4" }, ["m"] = new[] { "m" }, ["n"] = new[] { "n" },
            ["ng"] = new[] { "N", "N\\", "ng" }, ["p"] = new[] { "p" }, ["r"] = new[] { "r", "4" },
            ["s"] = new[] { "s" }, ["sh"] = new[] { "S" }, ["t"] = new[] { "t" },
            ["th"] = new[] { "T", "t" }, ["v"] = new[] { "v", "b|v" }, ["w"] = new[] { "w" },
            ["y"] = new[] { "j", "y" }, ["z"] = new[] { "z" }, ["zh"] = new[] { "Z", "dZ", "S" },
        };

        /// <summary>Plosives that start a syllable are breathy ("kite"), unlike after s ("sky").</summary>
        static readonly Dictionary<string, string> aspirated = new Dictionary<string, string> {
            ["p"] = "ph", ["t"] = "th", ["k"] = "kh", ["b"] = "bh", ["d"] = "dh", ["g"] = "gh",
        };

        /// <summary>A vowel followed by r is one sound in VOCALOID English ("star" = s t Q@).</summary>
        static readonly Dictionary<string, string> rVowels = new Dictionary<string, string> {
            ["aa"] = "Q@", ["ao"] = "O@", ["eh"] = "e@", ["ih"] = "I@", ["iy"] = "I@", ["uh"] = "U@",
        };

        static bool IsArpabetVowel(string p) => p.Length > 0 && "aeiou".IndexOf(p[0]) >= 0;

        static string[]? EnglishWord(string word, Func<string[], string> resolve) {
            word = wordChars.Replace(word.ToLowerInvariant(), string.Empty);
            if (word.Length == 0) {
                return null;
            }
            var phonemes = english.Value.Query(word);
            if (phonemes == null || phonemes.Length == 0) {
                return null;
            }
            return EnglishSymbols(phonemes, resolve);
        }

        /// <summary>Turns one word's ARPABET sounds into VOCALOID English symbols.</summary>
        static string[] EnglishSymbols(string[] phonemes, Func<string[], string> resolve) {
            var result = new List<string>();
            for (int i = 0; i < phonemes.Length; i++) {
                string p = phonemes[i];
                string next = i + 1 < phonemes.Length ? phonemes[i + 1] : string.Empty;
                string after = i + 2 < phonemes.Length ? phonemes[i + 2] : string.Empty;
                var candidates = englishMap.TryGetValue(p, out var mapped) ? mapped : new[] { p };
                if (next == "r" && !IsArpabetVowel(after) && rVowels.TryGetValue(p, out var coloured)) {
                    string symbol = resolve(new[] { coloured, candidates[0] });
                    result.Add(symbol);
                    if (symbol == coloured) {
                        i++; // the r is part of this vowel
                    }
                    continue;
                }
                if (p == "ah" && next.Length == 0) {
                    candidates = new[] { "@", "V", "a" }; // "the", "sofa"
                } else if (aspirated.TryGetValue(p, out var breathy)
                    && (IsArpabetVowel(next) || next is "l" or "r" or "w" or "y")
                    && !(i > 0 && phonemes[i - 1] == "s")) {
                    candidates = new[] { breathy, p };
                } else if (p == "l" && IsArpabetVowel(next)
                    && !(i > 0 && phonemes[i - 1] is "p" or "b")) {
                    candidates = new[] { "l0", "l", "4" };
                }
                result.Add(resolve(candidates));
            }
            return result.ToArray();
        }

        // ---- Spanish: built-in Spanish G2P mapped to VOCALOID phonemes ----

        static readonly Dictionary<string, string[]> spanishMap = new Dictionary<string, string[]> {
            ["a"] = new[] { "a" }, ["e"] = new[] { "e" }, ["i"] = new[] { "i", "I" },
            ["o"] = new[] { "o" }, ["u"] = new[] { "u", "U", "M" },
            ["I"] = new[] { "i", "I" }, ["U"] = new[] { "u", "U", "M" },
            ["b"] = new[] { "b" }, ["B"] = new[] { "b", "v", "b|v" },
            ["ch"] = new[] { "tS", "C" }, ["d"] = new[] { "d" }, ["D"] = new[] { "D", "d" },
            ["f"] = new[] { "f", "p\\" }, ["g"] = new[] { "g" }, ["G"] = new[] { "g", "h" },
            ["gn"] = new[] { "J", "n", "N\\" }, ["k"] = new[] { "k" },
            ["l"] = new[] { "l", "4" }, ["ll"] = new[] { "j", "y", "l" },
            ["m"] = new[] { "m" }, ["n"] = new[] { "n" }, ["p"] = new[] { "p" },
            ["r"] = new[] { "r", "4" }, ["rr"] = new[] { "r", "4" },
            ["s"] = new[] { "s" }, ["t"] = new[] { "t" }, ["x"] = new[] { "h", "k", "S" },
            ["y"] = new[] { "j", "y" }, ["Y"] = new[] { "j", "y" }, ["z"] = new[] { "T", "s", "z" },
        };

        static string[]? SpanishWord(string word, Func<string[], string> resolve) {
            word = Regex.Replace(word.Trim(), @"[^\p{L}']", string.Empty);
            if (word.Length == 0) {
                return null;
            }
            var phonemes = spanish.Value.Query(word);
            if (phonemes == null || phonemes.Length == 0) {
                return null;
            }
            return phonemes.Select(p => spanishMap.TryGetValue(p, out var candidates)
                ? resolve(candidates) : p).ToArray();
        }

        // ---- Korean: built-in Hangul G2P mapped to VOCALOID phonemes ----

        static readonly Dictionary<string, string[]> koreanMap = new Dictionary<string, string[]> {
            ["a"] = new[] { "a" }, ["e"] = new[] { "e" }, ["i"] = new[] { "i", "I" },
            ["o"] = new[] { "o" }, ["u"] = new[] { "u", "U", "M" },
            ["eo"] = new[] { "@", "o", "3" }, ["eu"] = new[] { "@", "M", "u" },
            ["K"] = new[] { "k" }, ["P"] = new[] { "p" }, ["T"] = new[] { "t" },
            ["NG"] = new[] { "N", "N\\", "ng" }, ["L"] = new[] { "l", "4" },
            ["g"] = new[] { "g" }, ["kk"] = new[] { "k" }, ["k"] = new[] { "k" },
            ["d"] = new[] { "d" }, ["tt"] = new[] { "t" }, ["t"] = new[] { "t" },
            ["b"] = new[] { "b" }, ["pp"] = new[] { "p" }, ["p"] = new[] { "p" },
            ["m"] = new[] { "m" }, ["n"] = new[] { "n" }, ["ng"] = new[] { "N", "N\\", "ng" },
            ["s"] = new[] { "s" }, ["ss"] = new[] { "s" }, ["h"] = new[] { "h" },
            ["j"] = new[] { "dZ", "J" }, ["jj"] = new[] { "dZ", "J" }, ["ch"] = new[] { "tS", "C" },
            ["r"] = new[] { "4", "l", "r" }, ["w"] = new[] { "w" }, ["y"] = new[] { "j", "y" },
        };

        static string[]? Korean(string lyric, Func<string[], string> resolve) {
            lyric = Regex.Replace(lyric.Trim(), @"[^\p{IsHangulSyllables}]", string.Empty);
            if (lyric.Length == 0) {
                return null;
            }
            var phonemes = korean.Value.Query(lyric);
            if (phonemes == null || phonemes.Length == 0) {
                return null;
            }
            return phonemes.Select(p => koreanMap.TryGetValue(p, out var candidates)
                ? resolve(candidates) : p).ToArray();
        }

        // ---- Chinese: Hanzi to pinyin (or plain pinyin), then pinyin to phonemes ----

        static readonly string[] pinyinInitials = {
            "zh", "ch", "sh", "b", "p", "m", "f", "d", "t", "n", "l", "g", "k", "h",
            "j", "q", "x", "r", "z", "c", "s", "y", "w",
        };

        static readonly Dictionary<string, string[]> pinyinInitialMap = new Dictionary<string, string[]> {
            ["zh"] = new[] { "dZ", "z", "tS" }, ["ch"] = new[] { "tS", "C" }, ["sh"] = new[] { "S", "s" },
            ["j"] = new[] { "dZ", "J", "tS" }, ["q"] = new[] { "tS", "C", "t'|t" },
            ["x"] = new[] { "S", "C", "h" }, ["r"] = new[] { "4", "r", "l" },
            ["c"] = new[] { "ts", "s" }, ["z"] = new[] { "dz", "z" },
        };

        /// <summary>Mandarin finals as an ordered sequence of phonemes, each with candidate symbols.</summary>
        static readonly Dictionary<string, string> pinyinFinals = new Dictionary<string, string> {
            ["a"] = "a|A", ["o"] = "o|O", ["e"] = "e|E|@", ["i"] = "i|I",
            ["u"] = "u|U|M", ["v"] = "u|U|M", ["ii"] = "3|@|M|i",
            ["ai"] = "a|A I|i", ["ei"] = "e|E I|i", ["ao"] = "a|A U|u", ["ou"] = "o|O U|u",
            ["an"] = "a|A n", ["en"] = "e|E n", ["ang"] = "a|A N|N\\|ng",
            ["eng"] = "e|E N|N\\|ng", ["ong"] = "o|O N|N\\|ng", ["er"] = "3|@|r",
            ["ia"] = "i|I a|A", ["ie"] = "i|I e|E", ["iao"] = "i|I a|A U|u", ["iu"] = "i|I U|u",
            ["ian"] = "i|I e|E n", ["in"] = "i|I n", ["iang"] = "i|I a|A N|N\\|ng",
            ["ing"] = "i|I N|N\\|ng", ["iong"] = "i|I o|O N|N\\|ng",
            ["ua"] = "u|U a|A", ["uo"] = "u|U o|O", ["uai"] = "u|U a|A I|i", ["ui"] = "u|U e|E I|i",
            ["uan"] = "u|U a|A n", ["un"] = "u|U e|E n", ["uang"] = "u|U a|A N|N\\|ng",
            ["ueng"] = "u|U e|E N|N\\|ng", ["ve"] = "u|U e|E", ["van"] = "u|U e|E n", ["vn"] = "u|U n",
        };

        static string[]? Chinese(string lyric, Func<string[], string> resolve) {
            var result = new List<string>();
            foreach (var token in Regex.Split(lyric.Trim(), @"[\s,.;:!?()""「」]+")) {
                if (token.Length == 0) {
                    continue;
                }
                if (token.All(IsHanzi)) {
                    foreach (char c in token) {
                        var pinyin = Pinyin.Pinyin.Instance.GetDefaultPinyin(c.ToString(), ManTone.Style.NORMAL, false, false);
                        string syllable = new string((pinyin?.ToArray().FirstOrDefault() ?? string.Empty)
                            .Where(char.IsAsciiLetter).ToArray()).ToLowerInvariant();
                        if (syllable.Length == 0) {
                            return null;
                        }
                        var phonemes = PinyinSyllable(syllable, resolve);
                        if (phonemes == null) {
                            return null;
                        }
                        result.AddRange(phonemes);
                    }
                } else if (token.All(c => char.IsAsciiLetter(c) || c == 'ü' || c == '\'' || c == '-')) {
                    // Already romanized: one pinyin syllable per note.
                    var phonemes = PinyinSyllable(token.Replace("'", string.Empty).Replace("-", string.Empty), resolve);
                    if (phonemes == null) {
                        return null;
                    }
                    result.AddRange(phonemes);
                } else {
                    return null;
                }
            }
            return result.Count > 0 ? result.ToArray() : null;
        }

        static string[]? PinyinSyllable(string syllable, Func<string[], string> resolve) {
            syllable = syllable.Replace("ü", "v");
            if (syllable.Length == 0) {
                return null;
            }
            string initial = pinyinInitials.FirstOrDefault(i => syllable.StartsWith(i)) ?? string.Empty;
            string final = syllable.Substring(initial.Length);
            // Apical "i" after zh/ch/sh/r/z/c/s is a syllabic consonant, not /i/.
            if (final == "i" && (initial == "zh" || initial == "ch" || initial == "sh" ||
                initial == "r" || initial == "z" || initial == "c" || initial == "s")) {
                final = "ii";
            }
            if (final.Length == 0 && initial.Length == 0) {
                return null;
            }
            var result = new List<string>();
            if (initial.Length > 0) {
                result.Add(resolve(pinyinInitialMap.TryGetValue(initial, out var ic) ? ic : new[] { initial }));
            }
            if (final.Length == 0) {
                return result.ToArray();
            }
            if (!pinyinFinals.TryGetValue(final, out var sequence)) {
                return null;
            }
            foreach (var token in sequence.Split(' ')) {
                result.Add(resolve(token.Split('|')));
            }
            return result.ToArray();
        }
    }
}
