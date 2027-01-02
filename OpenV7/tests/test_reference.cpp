// Compares each stage with output of the editor's own S5API.dll, stored by tools/reference/make.sh.
#include <cfloat>
#include <cmath>
#include <cstring>
#include <fstream>
#include <sstream>
#include <string>
#include <vector>

#include "check.hpp"
#include "openv7/frame_synth.hpp"
#include "openv7/model_file.hpp"
#include "openv7/networks.hpp"
#include "openv7/phonemizer.hpp"
#include "openv7/score.hpp"
#include "openv7/score_features.hpp"
#include "openv7/style_pitch.hpp"
#include "openv7/timing.hpp"
#include "openv7/vtmg_model.hpp"

using namespace openv7;

namespace {

std::string dir;

std::vector<float> floats(const std::string& name) {
    auto raw = read_file(dir + name);
    std::vector<float> values(raw.size() / 4);
    std::memcpy(values.data(), raw.data(), values.size() * 4);
    return values;
}

struct Rows {
    int frames, stride;
    std::vector<float> values;
};

Rows native_rows() {
    auto raw = read_file(dir + "frames.f32");
    Rows rows;
    std::memcpy(&rows.frames, raw.data(), 4);
    std::memcpy(&rows.stride, raw.data() + 4, 4);
    rows.values.resize(static_cast<size_t>(rows.frames) * rows.stride);
    std::memcpy(rows.values.data(), raw.data() + 8, rows.values.size() * 4);
    return rows;
}

void test_frontend(const ModelFile& timbre, const Rows& native) {
    auto frontend = timbre.root().get_property("6dbe9f75292d82b3cc6c57bd65089b20");
    auto table = score_features::table(frontend);
    std::vector<Phoneme> phonemes;
    std::istringstream lines(read_text(dir + "phonemes.tsv"));
    Phoneme p{};
    while (lines >> p.start >> p.end >> p.name >> p.cls) {
        if (table.contains("4") && p.name == "r" && p.cls == 0) p.name = "4";
        p.cls = p.cls == 0 ? 1 : p.cls == 1 ? 0 : p.cls;
        phonemes.push_back(p);
    }
    int frames, width;
    auto rows = score_features::frame_rows(frontend, phonemes, frames, width);
    auto encoded = GatedStack(frontend.get_property(keys::Encoder), width, 64, 40).run_aligned(rows, frames);
    auto records = score_features::frame_records(table, phonemes);
    CHECK(frames == native.frames);
    float worst = 0, header = 0;
    for (int f = 0; f < std::min(frames, native.frames); f++) {
        for (int c = 0; c < 40; c++) worst = std::max(worst, std::abs(encoded[f * 40 + c] - native.values[static_cast<size_t>(f) * native.stride + 7 + c]));
        for (int c = 0; c < 7; c++)
            header = std::max(header, std::abs(records[static_cast<size_t>(f) * 3 * score_features::RecordWidth + c] - native.values[static_cast<size_t>(f) * native.stride + c]));
    }
    std::printf("frontend: features differ by %.2g, records by %.2g\n", worst, header);
    CHECK(worst < 2e-3f);
    CHECK(header == 0);
}

void test_synthesis(const FrameSynth& synth, const Rows& native, int speaker, const char* cents_file, const char* output, float control, float warp,
                    float breath) {
    auto cents = floats(cents_file);
    int frames = native.frames;
    std::vector<float> vectors(static_cast<size_t>(frames) * FrameSynth::VectorWidth), controls(frames, control), warps(frames, warp), breaths(frames, breath);
    for (int f = 0; f < frames; f++)
        std::copy_n(native.values.begin() + static_cast<size_t>(f) * native.stride, FrameSynth::VectorWidth, vectors.begin() + static_cast<size_t>(f) * FrameSynth::VectorWidth);
    cents.resize(frames, cents.back());
    auto out = synth.run({vectors, cents, controls, warps, breaths, cents[0]}, speaker);

    auto raw = read_file(dir + output);
    int per_frame, latency, total;
    std::memcpy(&per_frame, raw.data(), 4);
    std::memcpy(&latency, raw.data() + 4, 4);
    std::memcpy(&total, raw.data() + 8, 4);
    const float* blocks = reinterpret_cast<const float*>(raw.data() + 12);
    CHECK(per_frame == FrameSynth::Hop);
    for (int channel = 0; channel < 2; channel++) {
        const auto& mine = channel ? out.aperiodic : out.harmonic;
        double error = 0, energy = 0;
        int n = std::min<int>(mine.size(), total * per_frame - latency);
        for (int i = 0; i < n; i++) {
            int j = i + latency;
            double reference = blocks[static_cast<size_t>(j / per_frame) * 3 * per_frame + channel * per_frame + j % per_frame];
            error += (mine[i] - reference) * (mine[i] - reference);
            energy += reference * reference;
        }
        double relative = std::sqrt(error / energy);
        std::printf("%s channel %d: relative error %.2g\n", output, channel, relative);
        CHECK_MSG(energy > 0 && relative < 0.02, std::string(output) + " channel " + std::to_string(channel) + ": " + std::to_string(relative));
    }
}

void test_pitch() {
    StylePitch pitch(ModelFile::load(dir + "voice.vpit").root());
    std::vector<Phoneme> phonemes;
    std::istringstream lines(read_text(dir + "pitch.txt"));
    Phoneme p{};
    int note_start, nucleus;
    while (lines >> p.start >> p.end >> p.pitch >> note_start >> nucleus >> p.name >> p.cls) {
        p.note_start = note_start;
        p.nucleus = nucleus;
        phonemes.push_back(p);
    }
    auto native = floats("pitch.f32");
    int frames = static_cast<int>(phonemes.back().end / StylePitch::Period);
    CHECK(native.size() == static_cast<size_t>(pitch.styles()) * frames * 2);
    float worst = 0;
    for (int style = 0; style < pitch.styles(); style++) {
        auto curves = pitch.run(phonemes, style);
        for (int f = 0; f < frames; f++) {
            const float* reference = native.data() + (static_cast<size_t>(style) * frames + f) * 2;
            worst = std::max({worst, std::abs(curves.f0[f] - reference[0]), std::abs(curves.residual[f] - reference[1])});
        }
    }
    std::printf("pitch: %d styles differ by at most %.2g cents\n", pitch.styles(), worst);
    CHECK(worst < 5e-3f);
}

std::vector<Note> read_notes(const std::string& name) {
    auto raw = read_file(dir + name);
    std::vector<Note> notes;
    for (size_t o = 0; o + 0x88 <= raw.size(); o += 0x88) {
        const uint8_t* row = raw.data() + o;
        Note note;
        float pitch;
        int count;
        std::memcpy(&note.start, row, 8);
        std::memcpy(&note.end, row + 8, 8);
        std::memcpy(&pitch, row + 0x10, 4);
        std::memcpy(&note.position, row + 0x14, 4);
        std::memcpy(&note.meter, row + 0x18, 4);
        std::memcpy(&count, row + 0x24, 4);
        std::memcpy(&note.language, row + 0x68, 4);
        if (!row[0x20]) note.pitch = pitch;
        note.flag = row[0x21];
        for (int k = 0; k < count; k++) note.phonemes.emplace_back(reinterpret_cast<const char*>(row + 0x28 + 8 * k));
        notes.push_back(std::move(note));
    }
    return notes;
}

void test_timing(const VtmgModel& model, const char* language, timing::Take take) {
    auto notes = read_notes(std::string("rows_") + language + ".bin");
    auto timed = timing::run(model, notes, take);
    std::string name = std::string("timing_") + language + "_" + std::to_string(take.condition) + "_" + std::to_string(static_cast<int>(take.snap)) + ".tsv";
    std::istringstream lines(read_text(dir + name));
    size_t index = 0, rows = 0;
    double start, end, worst = 0;
    std::string phoneme;
    float pitch;
    int note_start, nucleus, cls;
    while (lines >> start >> end >> phoneme >> pitch >> note_start >> nucleus >> cls) {
        if (++rows > timed.size()) continue;
        const auto& p = timed[index++];
        worst = std::max({worst, std::abs(p.start - start), std::abs(p.end - end)});
        CHECK_MSG(p.name == phoneme && p.note_start == (note_start != 0) && p.nucleus == (nucleus != 0) && p.cls == cls, name + " phoneme " + std::to_string(index));
    }
    std::printf("%s: %zu phonemes within %.2g s\n", name.c_str(), index, worst);
    CHECK(rows == timed.size() && rows > 0);
    CHECK(worst < 2e-6);
}

}

int main() {
    const char* root = std::getenv("OPENV7_REFERENCE");
    if (!root) {
        std::puts("OPENV7_REFERENCE unset; skipping");
        return 77;
    }
    dir = std::string(root) + "/";
    auto timbre = ModelFile::load(dir + "voice.vtb2");
    auto native = native_rows();
    int speaker = std::stoi(read_text(dir + "speaker.txt"));
    test_frontend(timbre, native);
    FrameSynth synth(timbre.root());
    test_synthesis(synth, native, speaker, "cents.f32", "native.f32", 0.f, 0.f, 0.f);
    test_synthesis(synth, native, speaker, "cents_low.f32", "native_low.f32", 0.5f, 0.f, 0.f);
    test_synthesis(synth, native, speaker, "cents.f32", "native_shaped.f32", -0.4f, 0.2f, 0.5f);
    test_pitch();
    auto timing_model = VtmgModel::load(dir + "timing.vtmg");
    for (const char* language : {"ja", "zh"}) {
        test_timing(timing_model, language, {10, 0.f});
        test_timing(timing_model, language, {17, 1.f});
    }
    if (g_failures) {
        std::fprintf(stderr, "%d check(s) failed\n", g_failures);
        return 1;
    }
    return 0;
}
