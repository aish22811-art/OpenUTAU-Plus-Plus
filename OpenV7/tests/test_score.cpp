#include <cmath>
#include <string>

#include "check.hpp"
#include "openv7/frame_driver.hpp"
#include "openv7/manifest.hpp"
#include "openv7/score.hpp"
#include "openv7/timing.hpp"
#include "openv7/vsm_pitch.hpp"

using namespace openv7;

namespace {

template <class F>
bool throws(F&& f) {
    try {
        f();
    } catch (const std::exception&) {
        return true;
    }
    return false;
}

void test_manifest() {
    std::string text =
        "Format=\"vocaloid/7/voice-bank-manifest.v1\"\r\n\r\n[[VoiceBank]]\r\nBankName=\"Test\"\r\nVersion=\"7.0.0\"\r\nLanguages=19\r\n\r\n"
        "[[VoiceType]]\r\nVoiceTypeName=\"Normal\"\r\nNModelName=\"Test\"\r\nNIdx=26\r\nPModelName=\"Test\"\r\nPIdx=27\r\n"
        "TModelName=\"../../Model/VOCALOID7\"\r\nParamDyn=4\r\nParamExp=45\r\n[[/VoiceType]]\r\n\r\n"
        "[[VoiceType]]\r\nVoiceTypeName=\"Husky\"\r\nNModelName=\"Test\"\r\nNIdx=59\r\nPModelName=\"Test\"\r\nPIdx=59\r\n"
        "TModelName=\"../../Model/VOCALOID7\"\r\nParamAir=12\r\nParamDyn=-2.5\r\nVibratoGain=0.5\r\n[[/VoiceType]]\r\n\r\n[[/VoiceBank]]";
    auto manifest = Manifest::parse(text + std::string(128, '\x9c'));
    CHECK(manifest.bank_name == "Test" && manifest.version == "7.0.0");
    CHECK(manifest.voice_types.size() == 2);
    const auto& normal = manifest.voice_type("Normal");
    CHECK(normal.timbre_row == 26 && normal.pitch_row == 27 && normal.timing_model == "../../Model/VOCALOID7");
    CHECK(normal.param_dyn == 4.f && normal.param_exp == 45 && normal.param_air == 0 && normal.vibrato_gain == 1.f);
    const auto& husky = manifest.voice_type("Husky");
    CHECK(husky.param_air == 12 && husky.param_dyn == -2.5f && husky.param_exp == 50 && husky.vibrato_gain == 0.5f);
    CHECK(throws([&] { manifest.voice_type("Soft"); }));
    CHECK(throws([] { Manifest::parse("Format=\"something else\"\n[[VoiceType]]\nNIdx=1\n[[/VoiceType]]\n[[/VoiceBank]]"); }));
    CHECK(throws([] { Manifest::parse("Format=\"vocaloid/7/voice-bank-manifest.v1\"\n[[VoiceBank]]\n[[/VoiceBank]]"); }));
}

void test_score() {
    auto score = parse_score(R"({"tempoBpm": 120, "languageId": 0, "take": 3, "notes": [
        {"startTick": 0, "durationTick": 480, "pitch": 60, "phonemes": "k a"},
        {"startTick": 480, "durationTick": 480, "pitch": 62, "phonemes": "a", "vibrato": {"depth": 80, "beginRate": 50}},
        {"startTick": 1440, "durationTick": 480, "pitch": 64, "phonemes": "s a", "aiParams": {"vibratoLeadingDepth": 0.8}}]})");
    validate_score(score);
    CHECK(score.take == 3);
    auto notes = build_notes(score, 60.0 / (120 * 480)).notes;
    CHECK(notes.size() == 6);
    CHECK(notes[0].rest() && notes[3].rest() && notes[5].rest());
    CHECK(notes[1].vibrato.untouched && notes[1].vibrato.depth == 64 && notes[1].vibrato.rate == 64);
    CHECK(!notes[2].vibrato.untouched && notes[2].vibrato.depth == 80 && notes[2].vibrato.begin_rate == 50);
    CHECK(!notes[4].vibrato.untouched);
    CHECK(std::abs(notes[1].start - 0.5) < 1e-12 && std::abs(notes[4].start - 2.0) < 1e-12);

    score.take = 5;
    CHECK(throws([&] { validate_score(score); }));
    score.take = 0;
    score.controllers = std::vector<Controller>{{"S5Attack", {{0, 10}}}};
    CHECK(throws([&] { validate_score(score); }));
}

void test_controls() {
    CHECK(frame_driver::control(50, 0) == 0.f);
    CHECK(std::abs(frame_driver::control(50, 45 * 60 - 3000) + 0.1f) < 1e-6f);
    CHECK(frame_driver::dynamics_gain(64) == 1.f);
    CHECK(std::abs(frame_driver::dynamics_gain(64, 4.f) - std::pow(10.f, 0.2f)) < 1e-6f);
    CHECK(frame_driver::dynamics_gain(127) > frame_driver::dynamics_gain(64));
}

void test_vibrato() {
    int n = 400;
    std::vector<float> residual(n), flat(n, 0.f);
    for (int i = 100; i < n; i++) residual[i] = 30.f * std::sin((i - 100) * 6.2831855f / 36.f);
    AiNoteExpression neutral;

    // An unedited note takes the model's vibrato from its first upward crossing.
    auto kept = flat;
    vsm_pitch::add_vibrato(kept, residual, NoteVibrato{}, 1.f, neutral);
    bool silent_before = true;
    for (int i = 0; i < 100; i++) silent_before = silent_before && kept[i] == 0.f;
    float peak = 0;
    for (int i = 100; i < 300; i++) peak = std::max(peak, std::abs(kept[i]));
    CHECK(silent_before);
    CHECK_MSG(peak > 20.f && peak < 45.f, std::to_string(peak));

    auto halved = flat;
    vsm_pitch::add_vibrato(halved, residual, NoteVibrato{}, 0.5f, neutral);
    float half_peak = 0;
    for (int i = 100; i < 300; i++) half_peak = std::max(half_peak, std::abs(halved[i]));
    CHECK_MSG(std::abs(half_peak - peak * 0.5f) < 1.f, std::to_string(half_peak));

    // Without a model vibrato an unedited note gets none; an edited one falls back to the built-in cycle.
    auto none = flat;
    vsm_pitch::add_vibrato(none, flat, NoteVibrato{}, 1.f, neutral);
    CHECK(std::all_of(none.begin(), none.end(), [](float v) { return v == 0.f; }));
    auto edited = flat;
    vsm_pitch::add_vibrato(edited, flat, NoteVibrato{64, 64, 50, true, false}, 1.f, neutral);
    CHECK(edited[100] == 0.f && std::abs(*std::max_element(edited.begin(), edited.end())) > 30.f);
    auto off = flat;
    vsm_pitch::add_vibrato(off, residual, NoteVibrato{0, 64, 0, true, false}, 1.f, neutral);
    CHECK(std::all_of(off.begin(), off.end(), [](float v) { return v == 0.f; }));
}

}

int main() {
    test_manifest();
    test_score();
    test_controls();
    test_vibrato();
    if (g_failures) {
        std::fprintf(stderr, "%d check(s) failed\n", g_failures);
        return 1;
    }
    std::puts("test_score ok");
    return 0;
}
