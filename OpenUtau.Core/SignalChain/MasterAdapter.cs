using System;
using NAudio.Wave;

namespace OpenUtau.Core.SignalChain {
    class MasterAdapter : ISampleProvider {
        private const int SampleRate = 44100;
        private const int Channels = 2;
        // Short edge fades prevent clicks without mixing audio past the playback end.
        private const int FadeMilliseconds = 3;
        private const int FadeFrames = SampleRate * FadeMilliseconds / 1000;

        private readonly WaveFormat waveFormat;
        private readonly ISignalSource source;
        private readonly int endPosition;
        private int position;
        private int startPosition;

        public WaveFormat WaveFormat => waveFormat;
        public int Waited { get; private set; }
        public bool IsWaiting { get; private set; }

        /// <summary>Linear master gain applied to the final mix (1 = unity).</summary>
        public float VolumeScale { get; set; } = 1f;
        private float peakLeft;
        private float peakRight;
        /// <summary>Recent master output peaks (0..1+), for level meters.</summary>
        public float PeakLeft => peakLeft;
        public float PeakRight => peakRight;

        /// <summary>
        /// Hold mode (default): while the source is not ready the
        /// adapter returns silence and accumulates <see cref="Waited"/> so the playhead
        /// stays put until the streaming render catches up.
        /// Passthrough mode (loop playback): missing audio is simply silence and the
        /// position advances, so the loop keeps its tempo and late audio pops in on the
        /// next pass.
        /// </summary>
        public bool HoldWhenUnready { get; set; } = true;
        public MasterAdapter(ISignalSource source, double endMs = double.PositiveInfinity) {
            waveFormat = WaveFormat.CreateIeeeFloatWaveFormat(SampleRate, Channels);
            this.source = source;
            endPosition = double.IsPositiveInfinity(endMs)
                ? -1
                : (int)(endMs * SampleRate / 1000) * Channels;
        }

        public int Read(float[] buffer, int offset, int count) {
            if (endPosition >= 0) {
                count = Math.Min(count, endPosition - position);
                if (count <= 0) {
                    return 0;
                }
            }
            for (int i = offset; i < offset + count; ++i) {
                buffer[i] = 0;
            }
            if (HoldWhenUnready && !source.IsReady(position, count)) {
                Waited += count;
                IsWaiting = true;
                return count;
            } else {
                int readPosition = position;
                int pos = source.Mix(position, buffer, offset, count);
                int n = Math.Max(0, pos - position);
                position = pos;
                int startFrame = startPosition / Channels;
                int endFrame = endPosition / Channels;
                for (int i = 0; i < n; ++i) {
                    int frame = (readPosition + i) / Channels;
                    int elapsedFrames = frame - startFrame;
                    float gain = Math.Clamp(
                        elapsedFrames / (FadeFrames - 1f),
                        0,
                        1);
                    if (endPosition >= 0) {
                        int remainingFrames = endFrame - (readPosition + i) / Channels;
                        if (remainingFrames <= FadeFrames) {
                            gain = Math.Min(
                                gain,
                                Math.Clamp(
                                    (remainingFrames - 1f) / (FadeFrames - 1),
                                    0,
                                    1));
                        }
                    }
                    if (gain < 1) {
                        buffer[offset + i] *= gain;
                    }
                }
                float volume = VolumeScale;
                float blockLeft = 0;
                float blockRight = 0;
                for (int i = 0; i < n; ++i) {
                    float sample = buffer[offset + i] * volume;
                    buffer[offset + i] = sample;
                    float magnitude = Math.Abs(sample);
                    if (i % 2 == 0) {
                        if (magnitude > blockLeft) blockLeft = magnitude;
                    } else if (magnitude > blockRight) {
                        blockRight = magnitude;
                    }
                }
                float release = MathF.Exp(-(n / 2f) / (0.3f * SampleRate));
                peakLeft = Math.Max(blockLeft, peakLeft * release);
                peakRight = Math.Max(blockRight, peakRight * release);
                IsWaiting = false;
                return n;
            }
        }

        public void SetPosition(int position) {
            this.position = position;
            startPosition = position;
            Waited = 0;
        }
    }
}
