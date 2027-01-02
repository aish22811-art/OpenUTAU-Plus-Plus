using System;
using System.Collections.Generic;
using System.Collections.ObjectModel;
using System.Linq;
using System.Reactive.Linq;
using Avalonia.Media;
using OpenUtau.App.Controls;
using OpenUtau.Core;
using OpenUtau.Core.Ustx;
using ReactiveUI;
using ReactiveUI.Primitives;
using ReactiveUI.SourceGenerators;

namespace OpenUtau.App.ViewModels {
    public partial class ExpSelectorViewModel : ViewModelBase, ICmdSubscriber {
        [Reactive] public partial int Index { get; set; }
        [Reactive] public partial int SelectedIndex { get; set; }
        [Reactive] public partial ExpDisMode DisplayMode { get; set; }
        [Reactive] public partial UExpressionDescriptor? Descriptor { get; set; }
        public string Abbr {
            get {
                if (Descriptor == null) {
                    return "";
                }
                return Descriptor.abbr;
            }
        }
        public ObservableCollection<UExpressionDescriptor> Descriptors => descriptors;
        public string Header => header.Value;
        [Reactive] public partial IBrush TagBrush { get; set; }
        [Reactive] public partial IBrush Background { get; set; }

        readonly ObservableCollection<UExpressionDescriptor> descriptors = new ObservableCollection<UExpressionDescriptor>();
        readonly ObservableAsPropertyHelper<string> header;
        UVoicePart? activePart;
        bool refreshing;

        public ExpSelectorViewModel() {
            DocManager.Inst.AddSubscriber(this);
            this.WhenAnyValue(x => x.DisplayMode)
                .Subscribe(_ => RefreshBrushes());
            this.WhenAnyValue(x => x.Descriptor)
                .Select(descriptor => descriptor == null ? string.Empty : descriptor.abbr.ToUpperInvariant())
                .ToProperty(this, x => x.Header, out header);
            this.WhenAnyValue(x => x.Descriptor)
                .OfType<UExpressionDescriptor>()
                .Subscribe(SelectionChanged);
            this.WhenAnyValue(x => x.Index)
                .Subscribe(idx => {
                    var selectors = DocManager.Inst.Project.expSelectors;
                    if (idx >= 0 && idx < selectors.Length) {
                        SetExp(selectors[idx]);
                    }
                });
            MessageBus.Current.Listen<ThemeChangedEvent>()
                .Subscribe(_ => RefreshBrushes());
            TagBrush = ThemeManager.ExpNameBrush;
            Background = ThemeManager.ExpBrush;
            OnListChange();
        }

        public bool SetExp(string abbr) {
            if (Descriptors.Count == 0) {
                Descriptor = null;
                SelectedIndex = -1;
                return false;
            }
            var match = Descriptors.FirstOrDefault(d => d.abbr == abbr);
            if (match != null) {
                Descriptor = match;
                SelectedIndex = Descriptors.IndexOf(match);
                return true;
            }
            int fallback = Math.Clamp(Index % Descriptors.Count, 0, Descriptors.Count - 1);
            Descriptor = Descriptors[fallback];
            SelectedIndex = fallback;
            return false;
        }

        public void OnSelected(bool store) {
            if (DisplayMode != ExpDisMode.Visible && Descriptor != null) {
                DocManager.Inst.ExecuteCmd(new SelectExpressionNotification(Descriptor.abbr, Index, true));
            }
            if (store) {
                var project = DocManager.Inst.Project;
                project.expSecondary = project.expPrimary;
                project.expPrimary = Index;
            }
        }

        void SelectionChanged(UExpressionDescriptor? descriptor) {
            if (refreshing || descriptor == null) {
                return;
            }
            var project = DocManager.Inst.Project;
            if (!project.expressions.ContainsKey(descriptor.abbr)) {
                project.RegisterExpression(descriptor);
            }
            if (Index >= 0 && Index < project.expSelectors.Length) {
                project.expSelectors[Index] = descriptor.abbr;
            }
            DocManager.Inst.ExecuteCmd(new SelectExpressionNotification(descriptor.abbr, Index, DisplayMode != ExpDisMode.Visible));
        }

        public void OnNext(UCommand cmd, bool isUndo) {
            if (cmd is LoadProjectNotification) {
                activePart = null;
                OnListChange();
            } else if (cmd is LoadPartNotification loadPart) {
                activePart = loadPart.part as UVoicePart;
                OnListChange();
            } else if (cmd is ConfigureExpressionsCommand ||
                       cmd is ValidateProjectNotification ||
                       cmd is TrackChangeSingerCommand ||
                       cmd is TrackChangeRenderSettingCommand ||
                       cmd is TrackChangePhonemizerCommand ||
                       cmd is RemoveTrackCommand) {
                OnListChange();
            } else if (cmd is SelectExpressionNotification selectExp) {
                OnSelectExp(selectExp);
            }
        }

        List<UExpressionDescriptor> GetSupportedDescriptors() {
            var project = DocManager.Inst.Project;
            UTrack? track = null;
            if (activePart != null && activePart.trackNo >= 0 && activePart.trackNo < project.tracks.Count) {
                track = project.tracks[activePart.trackNo];
            } else if (project.tracks.Count > 0) {
                track = project.tracks[0];
            }
            var renderer = track?.RendererSettings.Renderer;
            if (renderer == null) {
                return project.expressions.Values.ToList();
            }

            var result = new List<UExpressionDescriptor>();
            var seen = new HashSet<string>(StringComparer.OrdinalIgnoreCase);

            foreach (var d in project.expressions.Values) {
                if (renderer.SupportsExpression(d) && seen.Add(d.abbr)) {
                    result.Add(d);
                }
            }
            if (track?.Singer != null) {
                try {
                    foreach (var d in renderer.GetSuggestedExpressions(track.Singer, track.RendererSettings)) {
                        if (d != null && renderer.SupportsExpression(d) && seen.Add(d.abbr)) {
                            result.Add(d);
                        }
                    }
                } catch {
                    // Ignore faulty plugin expression lists.
                }
            }
            return result;
        }

        private void OnListChange() {
            if (refreshing) {
                return;
            }
            refreshing = true;
            try {
                var project = DocManager.Inst.Project;
                string preferred = (Index >= 0 && Index < project.expSelectors.Length)
                    ? project.expSelectors[Index]
                    : Abbr;
                var supported = GetSupportedDescriptors();
                Descriptors.Clear();
                foreach (var d in supported) {
                    Descriptors.Add(d);
                }
                if (Descriptors.Count == 0) {
                    Descriptor = null;
                    SelectedIndex = -1;
                    return;
                }
                var match = Descriptors.FirstOrDefault(d => d.abbr == preferred);
                if (match == null) {
                    match = Descriptors[Math.Clamp(Index % Descriptors.Count, 0, Descriptors.Count - 1)];
                }
                Descriptor = match;
                SelectedIndex = Descriptors.IndexOf(match);
                if (Index >= 0 && Index < project.expSelectors.Length && project.expSelectors[Index] != match.abbr) {
                    project.expSelectors[Index] = match.abbr;
                }
            } finally {
                refreshing = false;
            }
        }

        private void OnSelectExp(SelectExpressionNotification cmd) {
            if (Descriptors.Count == 0) {
                return;
            }
            if (cmd.SelectorIndex == Index) {
                int target = -1;
                for (int i = 0; i < Descriptors.Count; i++) {
                    if (Descriptors[i].abbr == cmd.ExpKey) {
                        target = i;
                        break;
                    }
                }
                if (target >= 0 && target != SelectedIndex) {
                    refreshing = true;
                    try {
                        SelectedIndex = target;
                        Descriptor = Descriptors[target];
                    } finally {
                        refreshing = false;
                    }
                }
                DisplayMode = ExpDisMode.Visible;
            } else if (cmd.UpdateShadow) {
                DisplayMode = DisplayMode == ExpDisMode.Visible ? ExpDisMode.Shadow : ExpDisMode.Hidden;
            }
        }

        private void RefreshBrushes() {
            TagBrush = DisplayMode == ExpDisMode.Visible
                    ? ThemeManager.ExpActiveNameBrush
                    : DisplayMode == ExpDisMode.Shadow
                    ? ThemeManager.ExpShadowNameBrush
                    : ThemeManager.ExpNameBrush;
            Background = DisplayMode == ExpDisMode.Visible
                    ? ThemeManager.ExpActiveBrush
                    : DisplayMode == ExpDisMode.Shadow
                    ? ThemeManager.ExpShadowBrush
                    : ThemeManager.ExpBrush;
        }
    }
}
