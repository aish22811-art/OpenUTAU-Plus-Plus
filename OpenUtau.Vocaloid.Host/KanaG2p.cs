// Built-in lyric -> VOCALOID phoneme (X-SAMPA) conversion for Japanese kana and simple romaji.
// Needed because the engine does NOT convert lyrics itself: InsertNote with empty phonemes fails with "InvalidPhoneme".
using System;
using System.Collections.Generic;
using System.Linq;
using System.Text;

namespace OpenUtau.Vocaloid.Host;

static class KanaG2p {
    static readonly string[] Vowels = { "a", "i", "M", "e", "o" };

    // consonant (null = none) + vowel index for each hiragana in the a/i/u/e/o rows
    static readonly Dictionary<char, string> Base = Build();
    static Dictionary<char, string> Build() {
        var d = new Dictionary<char, string>();
        void Row(string kana, params string[] cons) {   // kana: 5 chars (a i u e o), cons: 5 consonants
            for (int i = 0; i < 5; i++) if (kana[i] != '\0') d[kana[i]] = (cons[i] == "" ? "" : cons[i] + " ") + Vowels[i];
        }
        Row("あいうえお", "", "", "", "", "");
        Row("かきくけこ", "k", "k'", "k", "k", "k");
        Row("がぎぐげご", "g", "g'", "g", "g", "g");
        Row("さしすせそ", "s", "S", "s", "s", "s");
        Row("ざじずぜぞ", "dz", "dZ", "dz", "dz", "dz");
        Row("たちつてと", "t", "tS", "ts", "t", "t");
        Row("だぢづでど", "d", "dZ", "dz", "d", "d");
        Row("なにぬねの", "n", "J", "n", "n", "n");
        Row("はひふへほ", "h", "C", "p\\", "h", "h");
        Row("ばびぶべぼ", "b", "b'", "b", "b", "b");
        Row("ぱぴぷぺぽ", "p", "p'", "p", "p", "p");
        Row("まみむめも", "m", "m'", "m", "m", "m");
        Row("や\0ゆ\0よ", "j", "", "j", "", "j");
        Row("らりるれろ", "4", "4'", "4", "4", "4");
        Row("わ\0\0\0を", "w", "", "", "", "");
        d['を'] = "o";
        d['ん'] = "N";
        d['ゔ'] = "b M";
        // small vowels
        d['ぁ'] = "a"; d['ぃ'] = "i"; d['ぅ'] = "M"; d['ぇ'] = "e"; d['ぉ'] = "o";
        return d;
    }

    static char ToHira(char c) => (c >= '\u30A1' && c <= '\u30F6') ? (char)(c - 0x60) : c;

    static int VowelIndex(char small) => "ぁぃぅぇぉ".IndexOf(small);

    static string[] Split(string ph) => ph.Split(' ', StringSplitOptions.RemoveEmptyEntries);

    static string Palatal(string cons) => cons switch {
        "k" => "k'", "g" => "g'", "n" => "J", "h" => "C", "b" => "b'", "p" => "p'", "m" => "m'", "4" => "4'",
        _ => cons,
    };

    /// <summary>Converts a lyric to space-separated phonemes, or null if it cannot be converted.</summary>
    public static string? Convert(string lyric, int langId) {
        lyric = lyric.Trim();
        if (lyric.Length == 0) return null;
        if (lyric.All(c => c < 128)) return Romaji(lyric.ToLowerInvariant());
        return Kana(lyric);
    }

    static string? Kana(string lyric) {
        var outp = new List<string>();
        string hira = new string(lyric.Select(ToHira).ToArray());
        for (int i = 0; i < hira.Length; i++) {
            char c = hira[i];
            if (c == 'っ') continue;                         // geminate: no phoneme of its own
            if (c == 'ー') { var lastV = outp.LastOrDefault(p => Vowels.Contains(p)); if (lastV != null) outp.Add(lastV); continue; }
            if (!Base.TryGetValue(c, out var ph)) continue; // skip unknown chars (spaces, punctuation)
            var toks = Split(ph).ToList();
            char next = i + 1 < hira.Length ? hira[i + 1] : '\0';
            if (next is 'ゃ' or 'ゅ' or 'ょ') {
                // i-row consonant + ya/yu/yo vowel (きゃ -> k' a, しゃ -> S a, ちゃ -> tS a)
                string cons = toks.Count > 1 ? toks[0] : "";
                string v = next == 'ゃ' ? "a" : next == 'ゅ' ? "M" : "o";
                toks = cons == "" ? new List<string> { "j", v } : new List<string> { cons, v };
                i++;
            } else if (VowelIndex(next) >= 0 && c != 'ん' && !(c is 'ぁ' or 'ぃ' or 'ぅ' or 'ぇ' or 'ぉ')) {
                // consonant + small vowel (ふぁ -> p\ a, てぃ -> t' i)
                string cons = toks.Count > 1 ? toks[0] : "";
                string v = Vowels[VowelIndex(next)];
                if (c is 'て' && next == 'ぃ') cons = "t'";
                if (c is 'で' && next == 'ぃ') cons = "d'";
                toks = cons == "" ? new List<string> { v } : new List<string> { cons, v };
                i++;
            }
            outp.AddRange(toks);
        }
        return outp.Count == 0 ? null : string.Join(' ', outp);
    }

    // ---- simple romaji (Hepburn-ish) ----
    static readonly (string rom, string cons)[] RomCons = {
        ("sh", "S"), ("ch", "tS"), ("ts", "ts"), ("ny", "J"), ("dz", "dz"),
        ("k", "k"), ("g", "g"), ("s", "s"), ("z", "dz"), ("j", "dZ"), ("t", "t"), ("d", "d"), ("n", "n"),
        ("h", "h"), ("f", "p\\"), ("b", "b"), ("p", "p"), ("m", "m"), ("r", "4"), ("y", "j"), ("w", "w"),
    };

    static string? Romaji(string s) {
        var outp = new List<string>();
        int i = 0;
        while (i < s.Length) {
            char c = s[i];
            int vi = "aiueo".IndexOf(c);
            if (vi >= 0) { outp.Add(Vowels[vi]); i++; continue; }
            if (c == 'n' && (i + 1 == s.Length || ("aiueoy".IndexOf(s[i + 1]) < 0 && s[i + 1] != 'n'))) { outp.Add("N"); i++; continue; }
            if (c == 'n' && i + 1 < s.Length && s[i + 1] == 'n') { outp.Add("N"); i++; continue; }
            // double consonant (kka) -> skip the first
            if (i + 1 < s.Length && s[i] == s[i + 1] && "aiueon".IndexOf(c) < 0) { i++; continue; }
            bool matched = false;
            foreach (var (rom, cons0) in RomCons) {
                if (string.CompareOrdinal(s, i, rom, 0, rom.Length) != 0) continue;
                int j = i + rom.Length;
                string cons = cons0;
                // palatal: kya, nya (handled by "ny"), hya ...
                if (j < s.Length && s[j] == 'y' && rom.Length == 1 && "kgnhbpmr".Contains(rom)) { cons = Palatal(cons); j++; if (j < s.Length && "auo".Contains(s[j])) { outp.Add(cons); outp.Add(s[j] == 'a' ? "a" : s[j] == 'u' ? "M" : "o"); i = j + 1; matched = true; break; } else { i = j; matched = true; break; } }
                if (j < s.Length && "aiueo".Contains(s[j])) {
                    int v = "aiueo".IndexOf(s[j]);
                    // i-row palatalization (ki, gi, hi, bi, pi, mi, ri)
                    if (v == 1 && rom.Length == 1 && "kgbpmr".Contains(rom)) cons = Palatal(cons);
                    if (v == 1 && rom == "h") cons = "C";
                    if (v == 1 && rom == "n") cons = "J";
                    if (v == 1 && rom == "t") cons = "t'";
                    if (v == 1 && rom == "d") cons = "d'";
                    outp.Add(cons); outp.Add(Vowels[v]);
                    i = j + 1; matched = true; break;
                }
                // sh/ch/j + y? (sha etc. use the vowel above); lone consonant -> invalid
                break;
            }
            if (!matched) return null;
        }
        return outp.Count == 0 ? null : string.Join(' ', outp);
    }

    /// <summary>Last vowel of a phoneme string; used as a fallback when a consonant is rejected.</summary>
    public static string? VowelOnly(string? phonemes) =>
        phonemes == null ? null : Split(phonemes).LastOrDefault(p => Vowels.Contains(p));
}
