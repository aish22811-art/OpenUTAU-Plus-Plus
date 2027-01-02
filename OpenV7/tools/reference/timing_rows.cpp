// Writes the note rows the engine's timing call takes (0x88 bytes each) for a score, as input for `s5 timing`.
//   openv7_timing_rows <score.json> <rows.bin> [native-dir]
#include <cfloat>
#include <cstdio>
#include <cstring>
#include <fstream>

#include "openv7/phonemizer.hpp"
#include "openv7/score.hpp"

using namespace openv7;

int main(int argc, char** argv) {
    if (argc < 3) {
        std::fprintf(stderr, "usage: openv7_timing_rows <score.json> <rows.bin> [native-dir]\n");
        return 2;
    }
    Score score = parse_score(read_text(argv[1]));
    phonemizer::phonemize_score(score, argc > 3 ? argv[3] : "");
    std::ofstream out(argv[2], std::ios::binary);
    for (const auto& note : build_notes(score, 60.0 / (score.tempoBpm * 480)).notes) {
        char row[0x88] = {0};
        float pitch = note.rest() ? -FLT_MAX : *note.pitch;
        int beats = note.meter, unit = 4, count = static_cast<int>(note.phonemes.size());
        std::memcpy(row, &note.start, 8);
        std::memcpy(row + 8, &note.end, 8);
        std::memcpy(row + 0x10, &pitch, 4);
        std::memcpy(row + 0x14, &note.position, 4);
        std::memcpy(row + 0x18, &beats, 4);
        std::memcpy(row + 0x1c, &unit, 4);
        row[0x20] = note.rest();
        row[0x21] = note.flag;
        std::memcpy(row + 0x24, &count, 4);
        for (int k = 0; k < count; k++) {
            std::strncpy(row + 0x28 + 8 * k, note.phonemes[k].c_str(), 7);
            std::memcpy(row + 0x68 + 4 * k, &note.language, 4);
        }
        out.write(row, sizeof row);
    }
    return 0;
}
