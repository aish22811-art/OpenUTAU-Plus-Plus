using OpenUtau.Api;
using OpenUtau.Core.Ustx;

namespace OpenUtau.Core.Vocaloid {
    /// <summary>
    /// The VOCALOID engine does its own lyric-to-phoneme conversion, so this phonemizer just keeps the lyric
    /// (one phoneme per note) so the note shows up in the phoneme lane. Write "lyric[phonemes]" to force phonemes.
    /// </summary>
    [Phonemizer("VOCALOID Phonemizer", "VOCALOID")]
    public class VocaloidPhonemizer : Phonemizer {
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
