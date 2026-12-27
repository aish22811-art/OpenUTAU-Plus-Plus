// C interface used by OpenUtau. A voice is a folder of models, laid out like a VOCALOID7 bank.
#include <algorithm>
#include <cstdlib>
#include <cstring>
#include <filesystem>
#include <map>
#include <memory>
#include <mutex>

#include "openv6/local_voice.hpp"
#include "openv6/model_file.hpp"
#include "openv6/phonemizer.hpp"

#ifdef _WIN32
#define OV6_API extern "C" __declspec(dllexport)
#else
#define OV6_API extern "C"
#endif

using namespace openv6;

namespace {

// Without a manifest the trained speaker is not recorded anywhere, so guess the row whose
// embedding sits furthest from the others.
int distinct_row(const std::string& timbre_path) {
    ModelFile model = ModelFile::load(timbre_path);
    json::Value synthesis = model.root().get_property("6b46ed7b862f0e89a13164f3f8658380");
    int rows = synthesis.get_property("3c77d931295c40d4d75d971398fee8a1").get_property("b6cb2eef989a98b86bc28bcbaf1cc4d1").get_int32();
    std::vector<float> emb = ModelFile::floats(synthesis.get_property("084246b66df966440092e15db1a64d20"));
    int width = static_cast<int>(emb.size()) / rows, best = 0;
    std::vector<float> median(width), column(rows);
    for (int c = 0; c < width; c++) {
        for (int r = 0; r < rows; r++) column[r] = emb[r * width + c];
        std::sort(column.begin(), column.end());
        median[c] = (column[(rows - 1) / 2] + column[rows / 2]) * 0.5f;
    }
    double far = -1;
    for (int r = 0; r < rows; r++) {
        double sum = 0;
        for (int c = 0; c < width; c++) sum += (emb[r * width + c] - median[c]) * (emb[r * width + c] - median[c]);
        if (sum > far) far = sum, best = r;
    }
    return best;
}

}

// All strings are UTF-8. row < 0 guesses; pitch_row is the pitch model's speaker. Output is
// mono 44.1 kHz and starts 0.5 s before score tick 0. Returns 0, or 1 with a message in error.
OV6_API int ov6_render(const char* voice_dir, const char* timbre_model, const char* pitch_model, int row, int pitch_row,
                       int param_exp, const char* shared_timing, const char* shared_pitch, const char* native_dir,
                       const char* score_json, float** samples, int* count, char* error, int error_size) {
    static std::mutex lock;
    static std::map<std::string, std::unique_ptr<V6LocalVoice>> voices;
    try {
        std::lock_guard guard(lock);
        *samples = nullptr;
        *count = 0;
        std::string key = std::string(voice_dir) + "|" + timbre_model + "|" + pitch_model + "|" + std::to_string(row) + "|" +
                          std::to_string(pitch_row) + "|" + std::to_string(param_exp);
        auto& voice = voices[key];
        if (!voice) {
            V6Registration registration;
            registration.timbre_model = timbre_model;
            registration.pitch_model = pitch_model;
            if (row < 0) row = distinct_row((std::filesystem::path(voice_dir) / (registration.timbre_model + ".vtb2")).string());
            registration.np_idx = row | pitch_row << 8;
            registration.param_exp = param_exp;
            voice = std::make_unique<V6LocalVoice>(voice_dir, registration, 0, std::nullopt, shared_timing, shared_pitch);
        }
        V6Score score = parse_score(std::string_view(score_json));
        std::ranges::stable_sort(score.notes, {}, &V6ScoreNote::startTick);
        validate_score(score, false);
        phonemizer::phonemize_score(score, native_dir);
        auto result = voice->render(score).samples;
        *samples = static_cast<float*>(std::malloc(result.size() * sizeof(float)));
        if (!*samples) throw std::bad_alloc();
        std::copy(result.begin(), result.end(), *samples);
        *count = static_cast<int>(result.size());
        return 0;
    } catch (const std::exception& e) {
        if (error && error_size > 0) {
            std::strncpy(error, e.what(), error_size - 1);
            error[error_size - 1] = '\0';
        }
        return 1;
    }
}

OV6_API void ov6_free(float* samples) { std::free(samples); }
