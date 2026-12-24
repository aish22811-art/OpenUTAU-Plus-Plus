using System;

namespace OpenUtau.Core.SignalChain {
    public class Fader : ISignalSource {
        private readonly ISignalSource source;
        private float pan = 0;
        private float scale = 1;
        private float scaleTarget = 1;
        private float[] scaleBuffer;
        private float peakLeft;
        private float peakRight;

        /// <summary>Recent output peak of the left channel (0..1+), for level meters. Falls off over about 300 ms.</summary>
        public float PeakLeft => peakLeft;
        /// <summary>Recent output peak of the right channel (0..1+), for level meters.</summary>
        public float PeakRight => peakRight;

        public Fader(ISignalSource source) {
            this.source = source;
        }

        public float Scale {
            get => scaleTarget;
            set => scaleTarget = value;
        }

        public float Pan {
            get => pan;
            set => pan = value;
        }

        public void SetScaleToTarget() {
            scale = scaleTarget;
        }

        public bool IsReady(int position, int count) {
            return source.IsReady(position, count);
        }

        public int Mix(int position, float[] buffer, int index, int count) {
            if (scaleBuffer == null || scaleBuffer.Length < count) {
                scaleBuffer = new float[count];
            }
            for (int i = 0; i < count; ++i) {
                scaleBuffer[i] = 0;
            }
            (float volumeLeft, float volumeRight) = MusicMath.PanToChannelVolumes(pan);
            int ret = source.Mix(position, scaleBuffer, 0, count);
            float blockLeft = 0;
            float blockRight = 0;
            for (int i = 0; i < count; ++i) {
                if (scaleTarget > scale) {
                    scale = Math.Min(scaleTarget, scale + 0.0005f);
                } else if (scaleTarget < scale) {
                    scale = Math.Max(scaleTarget, scale - 0.0005f);
                }
                float sample = scaleBuffer[i] * scale * (i % 2 == 0 ? volumeLeft : volumeRight);
                buffer[index + i] += sample;
                float magnitude = Math.Abs(sample);
                if (i % 2 == 0) {
                    if (magnitude > blockLeft) blockLeft = magnitude;
                } else if (magnitude > blockRight) {
                    blockRight = magnitude;
                }
            }
            // Meter ballistics: instant attack, release over roughly 300 ms.
            float release = MathF.Exp(-(count / 2f) / (0.3f * 44100f));
            peakLeft = Math.Max(blockLeft, peakLeft * release);
            peakRight = Math.Max(blockRight, peakRight * release);
            return ret;
        }
    }
}
