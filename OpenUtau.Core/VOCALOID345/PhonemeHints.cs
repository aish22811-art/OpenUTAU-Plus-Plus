using System;
using OpenUtau.Core.Ustx;

namespace OpenUtau.Core.VOCALOID345 {
    /// <summary>The "word[phonemes]" lyric form used by the VOCALOID renderers.</summary>
    public static class PhonemeHints {
        /// <summary>Set from the piano roll's Edit menu. False means lyric editing.</summary>
        public static bool PhonemeMode { get; set; }

        public static bool Supports(USinger? singer) => singer != null && (
            singer.SingerType == USingerType.Vocaloid6 ||
            singer.SingerType == USingerType.Vocaloid7 ||
            singer.SingerType == USingerType.VOCALOID345);

        public static (string word, string hint) Split(string lyric) {
            int open = lyric.IndexOf('[');
            return open >= 0 && lyric.EndsWith("]")
                ? (lyric.Substring(0, open), lyric.Substring(open + 1, lyric.Length - open - 2).Trim())
                : (lyric, string.Empty);
        }

        public static string Join(string word, string hint) {
            hint = hint.Trim().Trim('[', ']').Trim();
            return hint.Length == 0 ? word : $"{(word.Length == 0 ? "a" : word)}[{hint}]";
        }

        /// <summary>Phonemes the note shows: typed phonemes, else the language G2P reading.</summary>
        public static string Of(string lyric) => VOCALOID345G2p.Reading(lyric);
    }
}
