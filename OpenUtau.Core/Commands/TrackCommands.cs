using System;
using System.Collections.Generic;
using System.Linq;
using OpenUtau.Api;
using OpenUtau.Core.Ustx;

namespace OpenUtau.Core {
    public abstract class TrackCommand : UCommand {
        public UProject project;
        public UTrack track;
        public override ValidateOptions ValidateOptions => new ValidateOptions {
            SkipTiming = true,
        };
        public void UpdateTrackNo() {
            Dictionary<int, int> trackNoRemapTable = new Dictionary<int, int>();
            for (int i = 0; i < project.tracks.Count; i++) {
                if (project.tracks[i].TrackNo != i) {
                    trackNoRemapTable.Add(project.tracks[i].TrackNo, i);
                    project.tracks[i].TrackNo = i;
                }
            }

            foreach (var part in project.parts) {
                if (trackNoRemapTable.Keys.Contains(part.trackNo))
                    part.trackNo = trackNoRemapTable[part.trackNo];
            }
        }
    }

    public class AddTrackCommand : TrackCommand {
        public AddTrackCommand(UProject project, UTrack track) { this.project = project; this.track = track; }
        public override string ToString() { return "Add track"; }
        public override void Execute() {
            if (track.TrackNo < project.tracks.Count) project.tracks.Insert(track.TrackNo, track);
            else project.tracks.Add(track);
            UpdateTrackNo();
        }
        public override void Unexecute() { project.tracks.Remove(track); UpdateTrackNo(); }
    }

    public class RemoveTrackCommand : TrackCommand {
        public List<UPart> removedParts = new List<UPart>();
        public RemoveTrackCommand(UProject project, UTrack track) {
            this.project = project;
            this.track = track;
            foreach (var part in project.parts) {
                if (part.trackNo == track.TrackNo)
                    removedParts.Add(part);
            }
        }
        public override string ToString() { return "Remove track"; }
        public override void Execute() {
            project.tracks.Remove(track);
            foreach (var part in removedParts) {
                project.parts.Remove(part);
                part.trackNo = -1;
            }
            UpdateTrackNo();
        }
        public override void Unexecute() {
            if (track.TrackNo < project.tracks.Count)
                project.tracks.Insert(track.TrackNo, track);
            else
                project.tracks.Add(track);
            foreach (var part in removedParts)
                project.parts.Add(part);
            track.TrackNo = -1;
            UpdateTrackNo();
        }
    }

    public class MoveTrackCommand : TrackCommand {
        public readonly int index;
        public MoveTrackCommand(UProject project, UTrack track, bool up) {
            this.project = project;
            this.track = track;
            index = track.TrackNo + (up ? -1 : 0);
        }
        public override string ToString() => "Move track";
        public override void Execute() {
            project.tracks.Reverse(index, 2);
            UpdateTrackNo();
        }
        public override void Unexecute() {
            project.tracks.Reverse(index, 2);
            UpdateTrackNo();
        }
    }

    public class SetTrackNoCommand : TrackCommand {
        public readonly int oldIndex;
        public readonly int newIndex;
        public SetTrackNoCommand(UProject project, UTrack track, int idx) {
            this.project = project;
            this.track = track;
            newIndex = idx;
            oldIndex = track.TrackNo;
        }
        public override string ToString() => "Set track number";
        public override void Execute() {
            UTrack item = project.tracks[oldIndex];
            project.tracks.RemoveAt(oldIndex);
            project.tracks.Insert(newIndex, item);
            UpdateTrackNo();
        }
        public override void Unexecute() {
            UTrack item = project.tracks[newIndex];
            project.tracks.RemoveAt(newIndex);
            project.tracks.Insert(oldIndex, item);
            UpdateTrackNo();
        }
    }

    public class RenameTrackCommand : TrackCommand {
        readonly string newName, oldName;
        public RenameTrackCommand(UProject project, UTrack track, string name) {
            this.project = project;
            this.track = track;
            newName = name;
            oldName = track.TrackName;
        }
        public override string ToString() => "Rename track";
        public override void Execute() => track.TrackName = newName;
        public override void Unexecute() => track.TrackName = oldName;
    }

    public class ChangeTrackUnisonCommand : TrackCommand {
        readonly int newCount, oldCount;
        readonly double newSpacing, oldSpacing;
        public ChangeTrackUnisonCommand(UProject project, UTrack track, int count, double spacing) {
            this.project = project;
            this.track = track;
            newCount = count;
            newSpacing = spacing;
            oldCount = track.UnisonCount;
            oldSpacing = track.UnisonSpacing;
        }
        public override string ToString() => "Change unison";
        public override void Execute() { track.UnisonCount = newCount; track.UnisonSpacing = newSpacing; }
        public override void Unexecute() { track.UnisonCount = oldCount; track.UnisonSpacing = oldSpacing; }
    }

    public class ChangeTrackBreathCommand : TrackCommand {
        readonly (string voice, string frequency, int strength) newValue, oldValue;
        public ChangeTrackBreathCommand(UProject project, UTrack track, string voice, string frequency, int strength) {
            this.project = project;
            this.track = track;
            newValue = (voice, frequency, strength);
            oldValue = (track.BreathVoice, track.BreathFrequency, track.BreathStrength);
        }
        public override string ToString() => "Change breath";
        public override void Execute() => Set(newValue);
        public override void Unexecute() => Set(oldValue);
        void Set((string voice, string frequency, int strength) value) {
            (track.BreathVoice, track.BreathFrequency, track.BreathStrength) = value;
            Breaths.TrackBreaths.NotifyChanged();
        }
    }

    public class ChangeTrackColorCommand : TrackCommand {
        readonly string newName, oldName;
        public ChangeTrackColorCommand(UProject project, UTrack track, string colorName) {
            this.project = project;
            this.track = track;
            newName = colorName;
            oldName = track.TrackColor;
        }
        public override string ToString() => "Change track color";
        public override void Execute() => track.TrackColor = newName;
        public override void Unexecute() => track.TrackColor = oldName;
    }

    public class ChangeTrackLanguageCommand : TrackCommand {
        readonly string newLanguage, oldLanguage;
        public ChangeTrackLanguageCommand(UProject project, UTrack track, string language) {
            this.project = project;
            this.track = track;
            newLanguage = language ?? string.Empty;
            oldLanguage = track.Language ?? string.Empty;
        }
        public override string ToString() => "Change track language";
        public override void Execute() => track.Language = newLanguage;
        public override void Unexecute() => track.Language = oldLanguage;
    }

    public class ChangeTrackVoiceTypeCommand : TrackCommand {
        readonly string newVoiceType, oldVoiceType;
        public ChangeTrackVoiceTypeCommand(UProject project, UTrack track, string voiceType) {
            this.project = project;
            this.track = track;
            newVoiceType = voiceType ?? string.Empty;
            oldVoiceType = track.VoiceType ?? string.Empty;
        }
        public override string ToString() => "Change voice type";
        public override void Execute() => track.VoiceType = newVoiceType;
        public override void Unexecute() => track.VoiceType = oldVoiceType;
    }

    public class TrackChangeSingerCommand : TrackCommand {
        readonly USinger newSinger, oldSinger;
        public TrackChangeSingerCommand(UProject project, UTrack track, USinger newSinger) {
            this.project = project;
            this.track = track;
            this.newSinger = newSinger;
            this.oldSinger = track.Singer;
        }
        public override string ToString() { return "Change singer"; }
        public override void Execute() { track.Singer = newSinger; }
        public override void Unexecute() { track.Singer = oldSinger; }
    }

    public class TrackChangePhonemizerCommand : TrackCommand {
        readonly Phonemizer newPhonemizer, oldPhonemizer;
        public TrackChangePhonemizerCommand(UProject project, UTrack track, Phonemizer newPhonemizer) {
            this.project = project;
            this.track = track;
            this.newPhonemizer = newPhonemizer;
            this.oldPhonemizer = track.Phonemizer;
        }
        public override string ToString() { return "Change phonemizer"; }
        public override void Execute() {
            track.Phonemizer = newPhonemizer;
        }
        public override void Unexecute() {
            track.Phonemizer = oldPhonemizer;
        }
    }

    public class TrackChangeRenderSettingCommand : TrackCommand {
        readonly URenderSettings newSettings;
        readonly URenderSettings oldSettings;
        public TrackChangeRenderSettingCommand(UProject project, UTrack track, URenderSettings newSettings) {
            this.project = project;
            this.track = track;
            this.newSettings = newSettings.Clone();
            this.oldSettings = track.RendererSettings.Clone();
        }
        public override string ToString() { return "Change render setting"; }
        public override void Execute() {
            track.RendererSettings = newSettings.Clone();
            track.RendererSettings.Validate(track);
        }
        public override void Unexecute() {
            track.RendererSettings = oldSettings.Clone();
            track.RendererSettings.Validate(track);
        }
    }
}
