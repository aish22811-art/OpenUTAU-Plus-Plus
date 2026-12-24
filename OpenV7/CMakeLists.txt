cmake_minimum_required(VERSION 3.20)
project(OpenV7 LANGUAGES CXX)

set(CMAKE_CXX_STANDARD 20)
set(CMAKE_CXX_STANDARD_REQUIRED ON)
set(CMAKE_CXX_EXTENSIONS OFF)
if(NOT CMAKE_BUILD_TYPE)
    set(CMAKE_BUILD_TYPE Release)
endif()
set(CMAKE_CXX_FLAGS_RELEASE "-O3")

option(OPENV7_NATIVE "Build with -march=native (not portable)" OFF)

find_package(Threads REQUIRED)
if(WIN32)
    add_compile_definitions(_USE_MATH_DEFINES)
endif()

set(OPENV7_SOURCES
    src/acoustic_model.cpp
    src/base64.cpp
    src/fft.cpp
    src/frame_driver.cpp
    src/frame_synth.cpp
    src/g2p.cpp
    src/harmonic_split.cpp
    src/json.cpp
    src/manifest.cpp
    src/md5.cpp
    src/model_file.cpp
    src/networks.cpp
    src/parallel.cpp
    src/phoneme_conversion.cpp
    src/phonemizer.cpp
    src/score.cpp
    src/score_features.cpp
    src/speex_resampler.cpp
    src/style_pitch.cpp
    src/timing.cpp
    src/vocoder.cpp
    src/voice.cpp
    src/vsm_pitch.cpp
    src/vtmg_model.cpp
)

add_library(openv7 STATIC ${OPENV7_SOURCES})
target_include_directories(openv7 PUBLIC include)
target_link_libraries(openv7 PUBLIC Threads::Threads)
target_compile_options(openv7 PUBLIC -Wall -Wextra -ffp-contract=off)
if(OPENV7_NATIVE)
    target_compile_options(openv7 PUBLIC -march=native)
endif()

add_executable(openv7_render tools/openv7_render.cpp)
target_link_libraries(openv7_render PRIVATE openv7)

add_executable(openv7_timing_rows tools/reference/timing_rows.cpp)
target_link_libraries(openv7_timing_rows PRIVATE openv7)

enable_testing()
add_subdirectory(tests)

# Shared library for OpenUTAU++.
set_target_properties(openv7 PROPERTIES POSITION_INDEPENDENT_CODE ON)
add_library(openv7_native SHARED src/capi.cpp)
target_link_libraries(openv7_native PRIVATE openv7)
set_target_properties(openv7_native PROPERTIES PREFIX "")
if(MINGW)
    target_link_options(openv7_native PRIVATE -static)
endif()
