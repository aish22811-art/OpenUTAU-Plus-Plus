using System;
using NAudio.Wave;
using NAudio.Wave.SampleProviders;

namespace OpenUtau.Core.Format {
    public enum AudioBitDepth { Int16, Int24, Int32, Float32 }

    public class AudioExportOptions {
        public bool Mp3;
        public int Channels = 2;
        public int SampleRate = 44100;
        public AudioBitDepth BitDepth = AudioBitDepth.Int16;
        /// <summary>MP3 only, in kbps.</summary>
        public int Mp3Bitrate = 192;
        public bool BypassGainAndPan;
        public bool BypassEffects;
        public string Extension => Mp3 ? ".mp3" : ".wav";
    }

    /// <summary>Writes a stereo float source as WAV or MP3.</summary>
    public static class AudioExport {
        public static void Write(string path, ISampleProvider source, AudioExportOptions options) {
            if (options.Channels == 1) {
                source = new MonoMix(source);
            }
            if (options.SampleRate != source.WaveFormat.SampleRate) {
                source = new WdlResamplingSampleProvider(source, options.SampleRate);
            }
            if (options.Mp3) {
                WriteMp3(path, source, options.Mp3Bitrate);
            } else {
                WriteWav(path, source, options.BitDepth);
            }
        }

        static void WriteMp3(string path, ISampleProvider source, int kbps) {
#if WINDOWS
            // Windows has its own MP3 encoder, so no extra library is needed.
            NAudio.MediaFoundation.MediaFoundationApi.Startup();
            MediaFoundationEncoder.EncodeToMp3(new SampleToWaveProvider16(source), path, kbps * 1000);
#else
            throw new PlatformNotSupportedException("MP3 export is only available on Windows.");
#endif
        }

        static void WriteWav(string path, ISampleProvider source, AudioBitDepth depth) {
            int rate = source.WaveFormat.SampleRate;
            int channels = source.WaveFormat.Channels;
            int bytes = depth == AudioBitDepth.Int16 ? 2 : depth == AudioBitDepth.Int24 ? 3 : 4;
            var format = depth == AudioBitDepth.Float32
                ? WaveFormat.CreateIeeeFloatWaveFormat(rate, channels)
                : new WaveFormat(rate, bytes * 8, channels);
            using var writer = new WaveFileWriter(path, format);
            var samples = new float[rate * channels / 10];
            var data = new byte[samples.Length * bytes];
            int read;
            while ((read = source.Read(samples, 0, samples.Length)) > 0) {
                for (int i = 0; i < read; ++i) {
                    if (depth == AudioBitDepth.Float32) {
                        BitConverter.TryWriteBytes(data.AsSpan(i * 4), samples[i]);
                        continue;
                    }
                    double full = (1L << (bytes * 8 - 1)) - 1;
                    long value = (long)Math.Round(Math.Clamp((double)samples[i], -1.0, 1.0) * full);
                    for (int b = 0; b < bytes; ++b) {
                        data[i * bytes + b] = (byte)(value >> (8 * b));
                    }
                }
                writer.Write(data, 0, read * bytes);
            }
        }

        class MonoMix : ISampleProvider {
            readonly ISampleProvider source;
            float[] stereo = Array.Empty<float>();
            public WaveFormat WaveFormat { get; }

            public MonoMix(ISampleProvider source) {
                this.source = source;
                WaveFormat = WaveFormat.CreateIeeeFloatWaveFormat(source.WaveFormat.SampleRate, 1);
            }

            public int Read(float[] buffer, int offset, int count) {
                if (stereo.Length < count * 2) {
                    stereo = new float[count * 2];
                }
                int read = source.Read(stereo, 0, count * 2) / 2;
                for (int i = 0; i < read; ++i) {
                    buffer[offset + i] = (stereo[i * 2] + stereo[i * 2 + 1]) * 0.5f;
                }
                return read;
            }
        }
    }
}
