// C interface for hosts such as OpenUTAU++. All strings are UTF-8.
#include <algorithm>
#include <cstdlib>
#include <cstring>
#include <map>
#include <memory>
#include <mutex>
#include <string>

#include "openv7/phonemizer.hpp"
#include "openv7/voice.hpp"

#ifdef _WIN32
#define WIN32_LEAN_AND_MEAN
#define NOMINMAX
#include <windows.h>
#define OV7_API extern "C" __declspec(dllexport)
#else
#define OV7_API extern "C" __attribute__((visibility("default")))
#endif

using namespace openv7;

namespace {

// The library opens files through narrow paths, which Windows reads in the ANSI code page.
std::string native_path(const char* utf8) {
#ifdef _WIN32
    int n = MultiByteToWideChar(CP_UTF8, 0, utf8, -1, nullptr, 0);
    std::wstring wide(n, L'\0');
    MultiByteToWideChar(CP_UTF8, 0, utf8, -1, wide.data(), n);
    int m = WideCharToMultiByte(CP_ACP, 0, wide.c_str(), -1, nullptr, 0, nullptr, nullptr);
    std::string ansi(m, '\0');
    WideCharToMultiByte(CP_ACP, 0, wide.c_str(), -1, ansi.data(), m, nullptr, nullptr);
    ansi.resize(std::strlen(ansi.c_str()));
    return ansi;
#else
    return utf8;
#endif
}

std::mutex lock;
std::map<std::string, std::unique_ptr<Voice>> voices;

}

// Returns 0 on success; free *samples with ov7_free. Voices stay loaded between calls.
OV7_API int ov7_render(const char* voice_dir, const char* voice_type, int native_language, const char* english_dir,
                       const char* score_json, float** samples, int* count, char* error, int error_size) {
    try {
        std::lock_guard guard(lock);
        Score score = parse_score(std::string_view(score_json));
        std::ranges::stable_sort(score.notes, {}, &ScoreNote::startTick);
        validate_score(score, false);
        phonemizer::phonemize_score(score, native_path(english_dir));

        std::string key = std::string(voice_dir) + '\n' + voice_type + '\n' + std::to_string(native_language);
        auto& voice = voices[key];
        if (!voice) {
            VoiceOptions options;
            options.voice_type = voice_type;
            options.native_language = native_language;
            voice = std::make_unique<Voice>(native_path(voice_dir), options);
        }
        *count = 0;
        *samples = nullptr;
        if (score.notes.empty()) return 0;
        auto result = voice->render(score);
        *samples = static_cast<float*>(std::malloc(result.samples.size() * sizeof(float)));
        if (!*samples) throw std::bad_alloc();
        std::copy(result.samples.begin(), result.samples.end(), *samples);
        *count = static_cast<int>(result.samples.size());
        return 0;
    } catch (const std::exception& e) {
        if (error && error_size > 0) {
            std::strncpy(error, e.what(), error_size - 1);
            error[error_size - 1] = '\0';
        }
        return 1;
    }
}

OV7_API void ov7_free(float* samples) { std::free(samples); }
