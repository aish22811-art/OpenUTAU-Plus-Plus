// Renders through the command line with a real voicebank, given by OPENV7_VOICE.
#include <cmath>
#include <cstring>
#include <filesystem>
#include <fstream>
#include <string>
#include <vector>

#include "check.hpp"
#include "openv7/model_file.hpp"

namespace fs = std::filesystem;

namespace {

fs::path scratch;

int run(const std::string& arguments, std::string& output) {
    fs::path log = scratch / "log.txt";
    int raw = std::system((std::string(OPENV7_RENDER_CLI) + " " + arguments + " > " + log.string() + " 2>&1").c_str());
    output = openv7::read_text(log);
    return WEXITSTATUS(raw);
}

std::vector<float> samples(const fs::path& wav) {
    auto raw = openv7::read_file(wav.string());
    std::vector<float> values((raw.size() - 44) / 4);
    std::memcpy(values.data(), raw.data() + 44, values.size() * 4);
    return values;
}

double rms(const std::vector<float>& x, size_t from, size_t to) {
    double sum = 0;
    for (size_t i = from; i < to && i < x.size(); i++) sum += static_cast<double>(x[i]) * x[i];
    return std::sqrt(sum / (to - from));
}

}

int main() {
    const char* voice = std::getenv("OPENV7_VOICE");
    if (!voice) {
        std::puts("OPENV7_VOICE unset; skipping");
        return 77;
    }
    scratch = fs::temp_directory_path() / "openv7_test_cli";
    fs::create_directories(scratch);
    std::string quoted = "'" + std::string(voice) + "'";
    fs::path score = scratch / "score.json", wav = scratch / "out.wav", loud = scratch / "loud.wav", f0 = scratch / "f0.json";
    std::ofstream(score) << R"({"tempoBpm": 120, "languageId": 0, "notes": [
        {"startTick": 0, "durationTick": 480, "pitch": 64, "lyric": "ら"},
        {"startTick": 480, "durationTick": 960, "pitch": 67, "lyric": "ら"},
        {"startTick": 2880, "durationTick": 480, "pitch": 62, "phonemes": "m a"}]})";

    std::string output;
    CHECK(run(quoted + " --list", output) == 0);
    CHECK(output.find("voice types:") != std::string::npos);

    CHECK_MSG(run(quoted + " " + score.string() + " " + wav.string() + " --f0 " + f0.string(), output) == 0, output);
    auto audio = samples(wav);
    bool finite = true;
    for (float v : audio) finite = finite && std::isfinite(v);
    CHECK(finite);
    // 0.5 s of preroll, notes until 2.0 s, a rest, the last note from 3.5 s.
    CHECK(rms(audio, 44100 * 0.7, 44100 * 1.8) > 0.005);
    CHECK(rms(audio, 44100 * 2.4, 44100 * 3.2) < 0.002);
    CHECK(rms(audio, 44100 * 3.6, 44100 * 3.9) > 0.005);
    CHECK(openv7::read_text(f0).starts_with("{\"frameMs\":5,\"pitches\":["));

    std::ofstream(score) << R"({"tempoBpm": 120, "languageId": 0, "notes": [
        {"startTick": 0, "durationTick": 480, "pitch": 64, "lyric": "ら"},
        {"startTick": 480, "durationTick": 960, "pitch": 67, "lyric": "ら"},
        {"startTick": 2880, "durationTick": 480, "pitch": 62, "phonemes": "m a"}],
        "controllers": [{"name": "Dynamics", "events": [{"tick": 0, "value": 127}]}]})";
    CHECK(run(quoted + " " + score.string() + " " + loud.string(), output) == 0);
    double ratio = rms(samples(loud), 44100 * 0.7, 44100 * 1.8) / rms(audio, 44100 * 0.7, 44100 * 1.8);
    CHECK_MSG(std::abs(20 * std::log10(ratio) - 7.6542) < 0.05, std::to_string(ratio));

    CHECK(run(quoted + " " + score.string() + " " + wav.string() + " --voice-type Nonexistent", output) == 1);
    CHECK(run(quoted, output) == 2);
    fs::remove_all(scratch);
    if (g_failures) {
        std::fprintf(stderr, "%d check(s) failed\n", g_failures);
        return 1;
    }
    return 0;
}
