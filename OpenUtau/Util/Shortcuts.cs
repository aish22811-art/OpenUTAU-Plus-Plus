using System.Linq;
using Avalonia.Input;
using OpenUtau.Core.Util;

namespace OpenUtau.App {
    public class ShortcutAction {
        public string Id { get; }
        public string LabelKey { get; }
        public KeyGesture Default { get; }

        public ShortcutAction(string id, string labelKey, Key key, KeyModifiers modifiers = KeyModifiers.None) {
            Id = id;
            LabelKey = labelKey;
            Default = new KeyGesture(key, modifiers);
        }
    }

    /// <summary>Main window keyboard shortcuts and the user's changes to them.</summary>
    public static class Shortcuts {
        private static readonly KeyModifiers Cmd = OS.IsMacOS() ? KeyModifiers.Meta : KeyModifiers.Control;

        public static readonly ShortcutAction[] Actions = {
            new("file.new", "menu.file.new", Key.N, Cmd),
            new("file.open", "menu.file.open", Key.O, Cmd),
            new("file.save", "menu.file.save", Key.S, Cmd),
            new("file.saveas", "menu.file.saveas", Key.S, Cmd | KeyModifiers.Shift),
            new("edit.undo", "shortcut.undo", Key.Z, Cmd),
            new("edit.redo", "shortcut.redo", Key.Y, Cmd),
            new("edit.selectall", "shortcut.selectall", Key.A, Cmd),
            new("edit.copy", "shortcut.copy", Key.C, Cmd),
            new("edit.cut", "shortcut.cut", Key.X, Cmd),
            new("edit.paste", "shortcut.paste", Key.V, Cmd),
            new("edit.delete", "shortcut.delete", Key.Delete),
            new("part.split", "shortcut.split", Key.E, Cmd),
            new("part.rename", "context.part.rename", Key.F2),
            new("tool.select", "tool.select", Key.V),
            new("tool.pencil", "tool.pencil", Key.P),
            new("tool.scissors", "tool.scissors", Key.C),
            new("tool.eraser", "tool.eraser", Key.E),
            new("play.toggle", "shortcut.play", Key.Space),
            new("play.start", "shortcut.start", Key.Home),
            new("play.end", "shortcut.end", Key.End),
            new("track.solo", "shortcut.solo", Key.S, KeyModifiers.Shift),
            new("track.mute", "shortcut.mute", Key.M, KeyModifiers.Shift),
            new("view.mixer", "menu.tools.mixer", Key.M, Cmd),
            new("view.fullscreen", "menu.tools.fullscreen", Key.F11),
            new("view.preferences", "menu.tools.prefs", Key.OemComma, Cmd),
        };

        /// <returns>The shortcut in use, or null if the action has none.</returns>
        public static KeyGesture? Get(string id) {
            if (Preferences.Default.Shortcuts.TryGetValue(id, out var saved)) {
                if (string.IsNullOrEmpty(saved)) {
                    return null;
                }
                var values = saved.Split('|');
                if (values.Length == 2 && int.TryParse(values[0], out int modifiers)
                    && System.Enum.TryParse(values[1], out Key key)) {
                    return new KeyGesture(key, (KeyModifiers)modifiers);
                }
            }
            return Actions.First(action => action.Id == id).Default;
        }

        public static string? Find(KeyEventArgs args) => Actions.FirstOrDefault(action => {
            var gesture = Get(action.Id);
            return gesture != null && gesture.Key == args.Key && gesture.KeyModifiers == args.KeyModifiers;
        })?.Id;

        /// <returns>Label of the action that lost this key combination, if any.</returns>
        public static string? Set(string id, KeyGesture? gesture) {
            string? displaced = null;
            if (gesture != null) {
                foreach (var other in Actions.Where(action => action.Id != id)) {
                    var current = Get(other.Id);
                    if (current != null && current.Key == gesture.Key && current.KeyModifiers == gesture.KeyModifiers) {
                        Preferences.Default.Shortcuts[other.Id] = string.Empty;
                        displaced = other.LabelKey;
                    }
                }
            }
            Preferences.Default.Shortcuts[id] = gesture == null
                ? string.Empty
                : $"{(int)gesture.KeyModifiers}|{gesture.Key}";
            Preferences.Save();
            return displaced;
        }

        public static string? Reset(string id) {
            var displaced = Set(id, Actions.First(action => action.Id == id).Default);
            Preferences.Default.Shortcuts.Remove(id);
            Preferences.Save();
            return displaced;
        }

        public static void ResetAll() {
            Preferences.Default.Shortcuts.Clear();
            Preferences.Save();
        }
    }
}
