using OpenUtau.Api;
using OpenUtau.Core.Ustx;

namespace OpenUtau.Core.Vocaloid6 {
    /// <summary>OpenV6 converts lyrics itself, so this keeps one entry per note.</summary>
    [Phonemizer("VOCALOID6 Phonemizer", "VOCALOID6")]
    public class Vocaloid6Phonemizer : Phonemizer {
        public override void SetSinger(USinger singer) { }

        public override Result Process(Note[] notes, Note? prev, Note? next, Note? prevNeighbour, Note? nextNeighbour, Note[] prevNeighbours) {
            return new Result {
                phonemes = new Phoneme[] { new Phoneme { phoneme = notes[0].lyric } },
            };
        }
    }
}
