using OpenUtau.Api;
using OpenUtau.Core.Ustx;

namespace OpenUtau.Core.Vocaloid7 {
    /// <summary>OpenV7 converts lyrics itself, so this keeps one entry per note.</summary>
    [Phonemizer("VOCALOID7 Phonemizer", "VOCALOID7")]
    public class Vocaloid7Phonemizer : Phonemizer {
        public override void SetSinger(USinger singer) { }

        public override Result Process(Note[] notes, Note? prev, Note? next, Note? prevNeighbour, Note? nextNeighbour, Note[] prevNeighbours) {
            return new Result {
                phonemes = new Phoneme[] { new Phoneme { phoneme = notes[0].lyric } },
            };
        }
    }
}
