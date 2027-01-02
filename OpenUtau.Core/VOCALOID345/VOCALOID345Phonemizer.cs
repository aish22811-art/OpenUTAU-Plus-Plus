using OpenUtau.Api;

namespace OpenUtau.Core.VOCALOID345 {
    /// <summary>Keeps the lyric; the renderer turns it into the bank's phonemes.</summary>
    [Phonemizer("VOCALOID345 Phonemizer", "VOCALOID345")]
    public class VOCALOID345Phonemizer : Phonemizer {
        public override void SetSinger(Core.Ustx.USinger singer) { }

        public override Result Process(Note[] notes, Note? prev, Note? next, Note? prevNeighbour, Note? nextNeighbour, Note[] prevNeighbours) {
            return new Result {
                phonemes = new[] { new Phoneme { phoneme = string.IsNullOrEmpty(notes[0].phoneticHint)
                    ? notes[0].lyric
                    // Keep typed phonemes: the render cache is keyed on this text.
                    : $"{notes[0].lyric}[{notes[0].phoneticHint}]" } },
            };
        }
    }
}
