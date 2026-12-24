using System.Collections.Generic;
using System.Text;

namespace OpenUtau.Core.CeVIO {
    /// <summary>
    /// Converts romaji lyrics ("ka", "sha", "kka", "n", "sakura") to hiragana for CeVIO's Japanese engine.
    /// Anything that is not a romaji letter (kana, long-vowel mark, symbols) is passed through unchanged,
    /// so kana lyrics keep working.
    /// </summary>
    public static class RomajiToKana {
        static readonly Dictionary<string, string> table = Build();

        static Dictionary<string, string> Build() {
            var t = new Dictionary<string, string>();
            const string vowels = "aiueo";
            void Row(string c, string a, string i, string u, string e, string o) {
                var k = new[] { a, i, u, e, o };
                for (int n = 0; n < 5; n++) {
                    if (k[n].Length > 0) t[c + vowels[n]] = k[n];
                }
            }
            Row("", "あ", "い", "う", "え", "お");
            Row("k", "か", "き", "く", "け", "こ");
            Row("g", "が", "ぎ", "ぐ", "げ", "ご");
            Row("s", "さ", "し", "す", "せ", "そ");
            Row("z", "ざ", "じ", "ず", "ぜ", "ぞ");
            Row("t", "た", "ち", "つ", "て", "と");
            Row("d", "だ", "ぢ", "づ", "で", "ど");
            Row("n", "な", "に", "ぬ", "ね", "の");
            Row("h", "は", "ひ", "ふ", "へ", "ほ");
            Row("b", "ば", "び", "ぶ", "べ", "ぼ");
            Row("p", "ぱ", "ぴ", "ぷ", "ぺ", "ぽ");
            Row("m", "ま", "み", "む", "め", "も");
            Row("r", "ら", "り", "る", "れ", "ろ");
            Row("l", "ら", "り", "る", "れ", "ろ");
            Row("y", "や", "い", "ゆ", "いぇ", "よ");
            Row("w", "わ", "うぃ", "う", "うぇ", "を");
            Row("v", "ゔぁ", "ゔぃ", "ゔ", "ゔぇ", "ゔぉ");
            Row("f", "ふぁ", "ふぃ", "ふ", "ふぇ", "ふぉ");
            Row("j", "じゃ", "じ", "じゅ", "じぇ", "じょ");
            Row("sh", "しゃ", "し", "しゅ", "しぇ", "しょ");
            Row("ch", "ちゃ", "ち", "ちゅ", "ちぇ", "ちょ");
            Row("ts", "つぁ", "つぃ", "つ", "つぇ", "つぉ");
            Row("c", "か", "し", "く", "せ", "こ");
            // y-combinations: kya, gyu, ryo, ... (also "kye" -> きぇ)
            var yStems = new Dictionary<string, string> {
                { "k", "き" }, { "g", "ぎ" }, { "s", "し" }, { "z", "じ" }, { "t", "ち" }, { "d", "ぢ" },
                { "n", "に" }, { "h", "ひ" }, { "b", "び" }, { "p", "ぴ" }, { "m", "み" }, { "r", "り" }, { "l", "り" },
                { "j", "じ" }, { "ch", "ち" }, { "sh", "し" },
            };
            foreach (var kv in yStems) {
                t[kv.Key + "ya"] = kv.Value + "ゃ";
                t[kv.Key + "yu"] = kv.Value + "ゅ";
                t[kv.Key + "yo"] = kv.Value + "ょ";
                t[kv.Key + "ye"] = kv.Value + "ぇ";
            }
            // a few common extras
            t["thi"] = "てぃ"; t["dhi"] = "でぃ"; t["twu"] = "とぅ"; t["dwu"] = "どぅ";
            t["tsu"] = "つ"; t["xtu"] = "っ"; t["ltu"] = "っ"; t["xtsu"] = "っ"; t["ltsu"] = "っ";
            t["xa"] = "ぁ"; t["xi"] = "ぃ"; t["xu"] = "ぅ"; t["xe"] = "ぇ"; t["xo"] = "ぉ";
            t["xya"] = "ゃ"; t["xyu"] = "ゅ"; t["xyo"] = "ょ";
            t["nn"] = "ん"; t["n'"] = "ん";
            return t;
        }

        static bool IsLetter(char c) => c >= 'a' && c <= 'z';
        static bool IsVowel(char c) => c == 'a' || c == 'i' || c == 'u' || c == 'e' || c == 'o';

        /// <summary>True if the text is made only of ASCII letters (and apostrophes), i.e. worth converting.</summary>
        public static bool LooksLikeRomaji(string text) {
            if (string.IsNullOrEmpty(text)) return false;
            foreach (var ch in text) {
                char c = char.ToLowerInvariant(ch);
                if (!IsLetter(c) && c != '\'') return false;
            }
            return true;
        }

        public static string Convert(string text) {
            if (!LooksLikeRomaji(text)) return text;
            string s = text.ToLowerInvariant();
            var sb = new StringBuilder();
            int i = 0;
            while (i < s.Length) {
                char c = s[i];
                // sokuon: doubled consonant (kka -> っか), but not "nn" and not vowels
                if (i + 1 < s.Length && c == s[i + 1] && IsLetter(c) && !IsVowel(c) && c != 'n') {
                    sb.Append('っ');
                    i++;
                    continue;
                }
                // "tch" -> っち
                if (c == 't' && i + 2 < s.Length && s[i + 1] == 'c' && s[i + 2] == 'h') {
                    sb.Append('っ');
                    i++;
                    continue;
                }
                // n before a vowel or y is a normal syllable (na, nya); otherwise it is ん.
                if (c == 'n' && !(i + 1 < s.Length && (IsVowel(s[i + 1]) || s[i + 1] == 'y'))) {
                    sb.Append('ん');
                    i++;
                    if (i < s.Length && s[i] == '\'') i++;
                    continue;
                }
                bool matched = false;
                for (int len = 4; len >= 1 && !matched; len--) {
                    if (i + len > s.Length) continue;
                    if (table.TryGetValue(s.Substring(i, len), out var kana)) {
                        sb.Append(kana);
                        i += len;
                        matched = true;
                    }
                }
                if (!matched) {
                    sb.Append(text[i]);   // unknown letter: leave as typed
                    i++;
                }
            }
            return sb.ToString();
        }
    }
}
