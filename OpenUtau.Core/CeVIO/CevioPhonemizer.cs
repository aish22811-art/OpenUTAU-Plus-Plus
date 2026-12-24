using OpenUtau.Api;
using OpenUtau.Core.Ustx;

namespace OpenUtau.Core.CeVIO {
    /// <summary>
    /// The CeVIO engine does its own lyric-to-phoneme conversion (kana lyrics), so this phonemizer just keeps the
    /// lyric (one phoneme per note) so the note shows up in the phoneme lane.
    /// </summary>
    [Phonemizer("CeVIO Phonemizer", "CeVIO")]
    public class CevioPhonemizer : Phonemizer {
        public override void SetSinger(USinger singer) { }

        public override Result Process(Note[] notes, Note? prev, Note? next, Note? prevNeighbour, Note? nextNeighbour, Note[] prevNeighbours) {
            // 2nd+ notes are extenders ("+"), which the renderer merges into the first note.
            return new Result {
                phonemes = new Phoneme[] {
                    new Phoneme { phoneme = notes[0].lyric },
                },
            };
        }
    }
}
