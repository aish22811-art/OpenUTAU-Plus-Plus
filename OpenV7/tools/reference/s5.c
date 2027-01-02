// Drives the editor's S5API.dll directly, for reference data. Build with mingw, run under Wine beside S5API.dll.
//   s5 features <vtb2> <phonemes.tsv> <out.f32>
//       phonemes.tsv: start end name class (seconds; class -1 on the outer rests, else the language index)
//       out.f32: int32 frames, int32 stride, then frames * stride floats
//   s5 synth <vtb2> <features.f32> <cents.f32> <out.f32> <speaker> <control> [warp] [breath]
//       out.f32: int32 samples per frame, int32 latency, int32 frames, then per frame both channels and a zero block
#include <windows.h>
#include <math.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static HMODULE lib;

static void* read_file(const char* path, int* size) {
    FILE* f = fopen(path, "rb");
    if (!f) { printf("cannot open %s\n", path); exit(2); }
    fseek(f, 0, SEEK_END); *size = ftell(f); fseek(f, 0, SEEK_SET);
    void* data = malloc(*size); fread(data, 1, *size, f); fclose(f);
    return data;
}

static char* load_timbre(const char* path) {
    int size; void* data = read_file(path, &size);
    char* model = ((void* (*)(void*, int))GetProcAddress(lib, "Func_47a12a73"))(data, size);
    if (!model) { printf("S5API rejected %s\n", path); exit(3); }
    return model;
}

static int features(char** a) {
    char* model = load_timbre(a[0]);
    FILE* f = fopen(a[1], "r"); char line[256]; int count = 0;
    char* rows = calloc(4096, 0x28);
    while (fgets(line, sizeof line, f)) {
        double start, end; char name[32]; int cls;
        if (sscanf(line, "%lf %lf %31s %d", &start, &end, name, &cls) != 4) continue;
        char* r = rows + count++ * 0x28;
        *(double*)r = start; *(double*)(r + 8) = end; strncpy(r + 0x16, name, 9); *(int*)(r + 0x20) = cls;
    }
    fclose(f);
    char list[16] = {0}; *(void**)list = rows; *(int*)(list + 8) = count;
    int capacity = 1 << 16, stride = 128;
    float* data = calloc((size_t)capacity * stride, 4);
    char out[16] = {0}; *(void**)out = data; *(int*)(out + 8) = capacity; *(int*)(out + 12) = stride;
    ((long long (*)(void*, void*, void*))GetProcAddress(lib, "Func_133d38ab"))(model, list, out);
    int frames = *(int*)(out + 8);
    FILE* o = fopen(a[2], "wb"); fwrite(&frames, 4, 1, o); fwrite(&stride, 4, 1, o); fwrite(data, 4, (size_t)frames * stride, o); fclose(o);
    printf("frames %d\n", frames);
    return 0;
}

static int synth(char** a, int argc) {
    char* model = load_timbre(a[0]);
    int spf = *(int*)(model + 0x58), size;
    int* header = read_file(a[1], &size); int frames = header[0], stride = header[1]; float* rows = (float*)(header + 2);
    float* cents = read_file(a[2], &size); int cents_count = size / 4;
    int speaker = atoi(a[4]); float control = atof(a[5]), warp = argc > 6 ? atof(a[6]) : 0, breath = argc > 7 ? atof(a[7]) : 0;
    char* in = calloc(1, 0x80);
#define FILL(f) do { int c = (f) < frames ? (f) : frames - 1; *(float**)in = rows + (size_t)c * stride; \
        *(float*)(in + 8) = cents[c < cents_count ? c : cents_count - 1]; *(float*)(in + 0xc) = control; *(int*)(in + 0x10) = speaker; \
        *(int*)(in + 0x14) = -1; *(float*)(in + 0x1c) = warp; *(float*)(in + 0x20) = breath; } while (0)
    FILL(0);
    void** unused_vocoder = calloc(8, 8); void** context = calloc(1, 8); *context = unused_vocoder;
    char* state = ((void* (*)(void*, void*, void*))GetProcAddress(lib, "Func_6b47c126"))(model, context, in);
    if (!state) { printf("no synthesis state\n"); return 4; }
    int latency = ((int (*)(void*))GetProcAddress(lib, "Func_a5e8ddbb"))(state), total = frames + latency / spf + 2;
    float* out = calloc(0x2000, 4);
    long long (*frame)(void*, void*, void*) = (void*)GetProcAddress(lib, "Func_92864e29");
    FILE* o = fopen(a[3], "wb"); fwrite(&spf, 4, 1, o); fwrite(&latency, 4, 1, o); fwrite(&total, 4, 1, o);
    for (int f = 0; f < total; f++) {
        FILL(f);
        frame(state, in, out);
        fwrite(out, 4, spf, o); fwrite(out + 0x100, 4, spf, o); fwrite(out + 0x201, 4, spf, o);
    }
    fclose(o);
    printf("latency %d samples, %d frames\n", latency, frames);
    return 0;
}

// s5 timing <vtmg> <rows.bin (0x88 bytes per note)> <condition> <snap> <out.tsv>
static int timing(char** a) {
    int size; void* data = read_file(a[0], &size);
    void* model = ((void* (*)(void*, int))GetProcAddress(lib, "Func_4cd84bb7"))(data, size - 128);
    if (!model) { printf("S5API rejected %s\n", a[0]); return 3; }
    char* rows = read_file(a[1], &size); int count = size / 0x88;
    char header[0x40] = {0};
    *(void**)header = rows; *(int*)(header + 8) = count; *(int*)(header + 0xc) = atoi(a[2]); header[0x10] = 1; *(float*)(header + 0x14) = atof(a[3]);
    unsigned total = ((unsigned (*)(void*, void*))GetProcAddress(lib, "Func_9cbce37f"))(model, header);
    char* out = calloc(total + 16, 0x28); char list[16] = {0}; *(void**)list = out; *(int*)(list + 8) = total + 16;
    ((long long (*)(void*, void*, void*))GetProcAddress(lib, "Func_cfc85a30"))(model, header, list);
    FILE* f = fopen(a[4], "w");
    for (int i = 0; i < *(int*)(list + 8); i++) {
        char* r = out + i * 0x28;
        fprintf(f, "%.6f\t%.6f\t%s\t%g\t%d\t%d\t%d\n", *(double*)r, *(double*)(r + 8), r + 0x16, *(float*)(r + 0x10), r[0x14], r[0x15], *(int*)(r + 0x20));
    }
    fclose(f);
    return 0;
}

// s5 pitch <vpit> <phonemes.txt> <out.f32>
//     phonemes.txt: start end cents noteStart nucleus name class; out.f32: per style, per frame, f0 and residual
static int pitch(char** a) {
    int size; void* data = read_file(a[0], &size);
    void* model = ((void* (*)(void*, int))GetProcAddress(lib, "Func_5fd62874"))(data, size);
    if (!model) { printf("S5API rejected %s\n", a[0]); return 3; }
    int info[6]; ((void (*)(void*, int*))GetProcAddress(lib, "Func_95d13855"))(model, info);
    int stride = info[2], styles = info[3], count = 0;
    FILE* f = fopen(a[1], "r"); char line[256]; char* recs = calloc(4096, 0x28);
    while (fgets(line, sizeof line, f)) {
        double start, end; float cents; int note_start, nucleus, cls; char name[32];
        if (sscanf(line, "%lf %lf %f %d %d %31s %d", &start, &end, &cents, &note_start, &nucleus, name, &cls) != 7) continue;
        char* r = recs + count++ * 0x28;
        *(double*)r = start; *(double*)(r + 8) = end; *(float*)(r + 0x10) = cents; r[0x14] = note_start; r[0x15] = nucleus;
        strncpy(r + 0x16, name, 9); *(int*)(r + 0x20) = cls;
    }
    fclose(f);
    char list[16] = {0}; *(void**)list = recs; *(int*)(list + 8) = count;
    int frames = ((int (*)(void*, void*))GetProcAddress(lib, "Func_efe389ac"))(model, list);
    float* rows = calloc((size_t)frames * stride, 4);
    char matrix[16] = {0}; *(void**)matrix = rows; *(int*)(matrix + 8) = frames; *(int*)(matrix + 12) = stride;
    ((void (*)(void*, void*, void*))GetProcAddress(lib, "Func_417eec3e"))(model, list, matrix);
    FILE* o = fopen(a[2], "wb");
    for (int style = 0; style < styles; style++) {
        void* state = ((void* (*)(void*, void*))GetProcAddress(lib, "Func_236a1ecf"))(model, NULL);
        for (int i = 0; i < frames; i++) {
            char in[0x18] = {0}; float out[8] = {0};
            *(float**)in = rows + (size_t)i * stride; *(float*)(in + 0xc) = 0.1f; *(int*)(in + 0x10) = style;
            ((void (*)(void*, void*, float*))GetProcAddress(lib, "Func_2db29822"))(state, in, out);
            fwrite(out, 4, 2, o);
        }
        ((void (*)(void*))GetProcAddress(lib, "Func_95031259"))(state);
    }
    fclose(o);
    printf("%d styles, %d frames\n", styles, frames);
    return 0;
}

int main(int argc, char** argv) {
    lib = LoadLibraryA("S5API.dll");
    if (!lib) { printf("S5API.dll not found\n"); return 1; }
    if (argc > 4 && !strcmp(argv[1], "features")) return features(argv + 2);
    if (argc > 7 && !strcmp(argv[1], "synth")) return synth(argv + 2, argc - 2);
    if (argc > 6 && !strcmp(argv[1], "timing")) return timing(argv + 2);
    if (argc > 4 && !strcmp(argv[1], "pitch")) return pitch(argv + 2);
    printf("usage: s5 features|synth|timing|pitch ... (see the source)\n");
    return 2;
}
