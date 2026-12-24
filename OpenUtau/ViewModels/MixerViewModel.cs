using System.Collections.Generic;
using System.Collections.ObjectModel;
using System.Linq;
using OpenUtau.Core;
using ReactiveUI;

namespace OpenUtau.App.ViewModels {
    /// <summary>One track's channel strip. Wraps the track header's view model, so both always show the same state.</summary>
    public class MixerStripViewModel : ViewModelBase {
        public TrackHeaderViewModel Header { get; }

        private double meterLeft;
        private double meterRight;
        /// <summary>Recent left peak as a linear amplitude, updated about 30 times a second while playing.</summary>
        public double MeterLeft { get => meterLeft; private set => this.RaiseAndSetIfChanged(ref meterLeft, value); }
        public double MeterRight { get => meterRight; private set => this.RaiseAndSetIfChanged(ref meterRight, value); }

        public MixerStripViewModel(TrackHeaderViewModel header) {
            Header = header;
        }

        public void ToggleMute() => Header.ToggleMute();
        public void ToggleSolo() => Header.ToggleSolo();
        public void OpenFx() => Header.OpenMixFxDialog();

        public void UpdateMeters() {
            PlaybackManager.Inst.TryGetTrackPeak(Header.TrackNo - 1, out float left, out float right);
            MeterLeft = left;
            MeterRight = right;
        }
    }

    /// <summary>The master strip: output volume and level. The volume is kept for the session, not saved in the project.</summary>
    public class MasterStripViewModel : ViewModelBase {
        private double meterLeft;
        private double meterRight;
        public double MeterLeft { get => meterLeft; private set => this.RaiseAndSetIfChanged(ref meterLeft, value); }
        public double MeterRight { get => meterRight; private set => this.RaiseAndSetIfChanged(ref meterRight, value); }

        public double Volume {
            get => PlaybackManager.Inst.MasterVolumeDb;
            set {
                if (value != PlaybackManager.Inst.MasterVolumeDb) {
                    PlaybackManager.Inst.MasterVolumeDb = value;
                    this.RaisePropertyChanged();
                }
            }
        }

        public void UpdateMeters() {
            var peak = PlaybackManager.Inst.MasterPeak;
            MeterLeft = peak.Left;
            MeterRight = peak.Right;
        }
    }

    /// <summary>
    /// Channel strips of the mixer window. Strips wrap the same view models the track headers use, so volume,
    /// pan, mute and solo stay in sync between the track list and the mixer.
    /// </summary>
    public class MixerViewModel : ViewModelBase {
        public ObservableCollection<MixerStripViewModel> Strips { get; } = new ObservableCollection<MixerStripViewModel>();
        public MasterStripViewModel Master { get; } = new MasterStripViewModel();

        private bool hasStrips;
        public bool HasStrips {
            get => hasStrips;
            private set => this.RaiseAndSetIfChanged(ref hasStrips, value);
        }

        public void SetStrips(IEnumerable<TrackHeaderViewModel> headers) {
            var existing = Strips.ToDictionary(s => s.Header);
            Strips.Clear();
            foreach (var header in headers) {
                Strips.Add(existing.TryGetValue(header, out var strip) ? strip : new MixerStripViewModel(header));
            }
            HasStrips = Strips.Count > 0;
        }

        public void UpdateMeters() {
            Master.UpdateMeters();
            foreach (var strip in Strips) {
                strip.UpdateMeters();
            }
        }
    }
}
