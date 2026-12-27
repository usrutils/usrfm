// SPDX-FileCopyrightText: 2026 Arne K.
// SPDX-License-Identifier: EUPL-1.2

//! Which keys run which command. Keys are written like `ctrl-shift-c`, and the keys of a
//! sequence are separated by spaces, like `g g`.

use std::collections::BTreeMap;
use std::rc::Rc;

use gpui::{
    App, KeyBinding, KeyBindingContextPredicate, KeybindingKeystroke, Keystroke, OperatingSystem,
};

use crate::actions::{COMMANDS, Command};
use crate::settings::{Keymap, Preset};

const MAC: bool = cfg!(target_os = "macos");

const OS: OperatingSystem = if MAC {
    OperatingSystem::Mac
} else if cfg!(windows) {
    OperatingSystem::Windows
} else {
    OperatingSystem::Linux
};

type Table = &'static [(&'static str, &'static [&'static str])];

/// Has every command. The other presets say only where they differ.
const USRFM: Table = &[
    ("back", &["alt-left"]),
    ("forward", &["alt-right"]),
    ("up", &["alt-up", "backspace"]),
    ("my-pc", &["alt-home"]),
    ("address", &["ctrl-l", "f6"]),
    ("search", &["ctrl-f", "f3"]),
    ("refresh", &["f5", "ctrl-r"]),
    ("open", &["enter"]),
    ("terminal", &["ctrl-alt-t"]),
    ("new-window", &["ctrl-n"]),
    ("new-tab", &["ctrl-t"]),
    ("close-tab", &["ctrl-w"]),
    ("reopen-tab", &["ctrl-shift-t"]),
    ("next-tab", &["ctrl-tab"]),
    ("previous-tab", &["ctrl-shift-tab"]),
    ("preview", &["space"]),
    ("menu", &["menu", "shift-f10"]),
    ("copy-path", &["ctrl-shift-c"]),
    ("copy-relative-path", &["ctrl-alt-c"]),
    ("properties", &["alt-enter"]),
    ("wormhole-send", &["ctrl-shift-s"]),
    ("wormhole-receive", &["ctrl-shift-r"]),
    ("copy", &["ctrl-c"]),
    ("cut", &["ctrl-x"]),
    ("paste", &["ctrl-v"]),
    ("rename", &["f2"]),
    ("trash", &["delete"]),
    ("new-folder", &["ctrl-shift-n"]),
    ("undo", &["ctrl-z"]),
    ("select-up", &["up"]),
    ("select-down", &["down"]),
    ("select-left", &["left"]),
    ("select-right", &["right"]),
    ("select-first", &["home"]),
    ("select-last", &["end"]),
    ("extend-up", &["shift-up"]),
    ("extend-down", &["shift-down"]),
    ("extend-left", &["shift-left"]),
    ("extend-right", &["shift-right"]),
    ("extend-first", &["shift-home"]),
    ("extend-last", &["shift-end"]),
    ("select-all", &["ctrl-a"]),
    ("select-none", &["escape"]),
    ("view-details", &["ctrl-1"]),
    ("view-list", &["ctrl-2"]),
    ("view-grid", &["ctrl-3"]),
    ("view-gallery", &["ctrl-4"]),
    ("preview-pane", &["ctrl-shift-p"]),
    ("hidden", &["ctrl-h"]),
    ("settings", &["ctrl-,"]),
    ("save-settings", &["ctrl-s"]),
];

/// `ctrl-shift-6` is another key on some keyboard layouts, so the views keep a second one.
const WINDOWS: Table = &[
    ("back", &["alt-left", "backspace"]),
    ("up", &["alt-up"]),
    ("address", &["alt-d", "ctrl-l", "f4"]),
    ("view-details", &["ctrl-shift-6", "ctrl-1"]),
    ("view-list", &["ctrl-shift-5", "ctrl-2"]),
    ("view-grid", &["ctrl-shift-2", "ctrl-3"]),
    ("view-gallery", &["ctrl-shift-1", "ctrl-4"]),
];

/// Finder renames with Enter, so it does not open here either.
const MACOS: Table = &[
    ("back", &["cmd-["]),
    ("forward", &["cmd-]"]),
    ("up", &["cmd-up"]),
    ("my-pc", &["cmd-shift-c"]),
    ("address", &["cmd-shift-g"]),
    ("search", &["cmd-f"]),
    ("refresh", &["cmd-r"]),
    ("open", &["cmd-down", "cmd-o"]),
    ("new-window", &["cmd-n"]),
    ("new-tab", &["cmd-t"]),
    ("close-tab", &["cmd-w"]),
    ("reopen-tab", &["cmd-shift-t"]),
    ("preview", &["space", "cmd-y"]),
    ("menu", &["ctrl-enter"]),
    ("copy-path", &["cmd-alt-c"]),
    ("copy-relative-path", &["cmd-alt-shift-c"]),
    ("properties", &["cmd-i"]),
    ("wormhole-send", &["cmd-shift-s"]),
    ("wormhole-receive", &["cmd-shift-r"]),
    ("copy", &["cmd-c"]),
    ("cut", &["cmd-x"]),
    ("paste", &["cmd-v"]),
    ("rename", &["enter", "f2"]),
    ("trash", &["cmd-backspace", "delete"]),
    ("new-folder", &["cmd-shift-n"]),
    ("undo", &["cmd-z"]),
    ("select-first", &["alt-up", "home"]),
    ("select-last", &["alt-down", "end"]),
    ("extend-first", &["alt-shift-up", "shift-home"]),
    ("extend-last", &["alt-shift-down", "shift-end"]),
    ("select-all", &["cmd-a"]),
    ("select-none", &["cmd-alt-a", "escape"]),
    ("view-grid", &["cmd-1"]),
    ("view-details", &["cmd-2"]),
    ("view-list", &["cmd-3"]),
    ("view-gallery", &["cmd-4"]),
    ("preview-pane", &["cmd-shift-p"]),
    ("hidden", &["cmd-shift-."]),
    ("settings", &["cmd-,"]),
    ("save-settings", &["cmd-s"]),
];

const VIM: Table = &[
    ("back", &["ctrl-o", "alt-left"]),
    ("forward", &["ctrl-i", "alt-right"]),
    ("up", &["-", "alt-up", "backspace"]),
    ("address", &[":", "ctrl-l", "f6"]),
    ("search", &["/", "ctrl-f"]),
    ("open", &["enter", "o"]),
    ("copy", &["y y", "ctrl-c"]),
    ("cut", &["x", "ctrl-x"]),
    ("paste", &["p", "ctrl-v"]),
    ("rename", &["r", "f2"]),
    ("trash", &["d d", "delete"]),
    ("undo", &["u", "ctrl-z"]),
    ("copy-path", &["y p", "ctrl-shift-c"]),
    ("copy-relative-path", &["y r", "ctrl-alt-c"]),
    ("select-up", &["k", "up"]),
    ("select-down", &["j", "down"]),
    ("select-left", &["h", "left"]),
    ("select-right", &["l", "right"]),
    ("select-first", &["g g", "home"]),
    ("select-last", &["shift-g", "end"]),
    ("extend-up", &["shift-k", "shift-up"]),
    ("extend-down", &["shift-j", "shift-down"]),
    ("extend-left", &["shift-h", "shift-left"]),
    ("extend-right", &["shift-l", "shift-right"]),
    ("hidden", &["z h", "ctrl-h"]),
    ("next-tab", &["g t", "ctrl-tab"]),
    ("previous-tab", &["g shift-t", "ctrl-shift-tab"]),
];

fn find(table: Table, id: &str) -> Option<&'static [&'static str]> {
    table.iter().find(|(own, _)| *own == id).map(|(_, k)| *k)
}

fn preset_keys(preset: Preset, id: &str, mac: bool) -> Vec<String> {
    let base = find(USRFM, id).unwrap_or_default();
    let own = match preset {
        Preset::Usrfm => None,
        Preset::Windows => find(WINDOWS, id),
        Preset::Macos => find(MACOS, id),
        Preset::Vim => find(VIM, id),
    };
    let keys = own.unwrap_or(base).iter();
    match (preset, mac) {
        // The system hides the app with cmd-h.
        (Preset::Usrfm, true) if id == "hidden" => vec!["cmd-shift-.".into()],
        // The system switches between apps with cmd-tab.
        (Preset::Usrfm, true) if id.ends_with("-tab") && base[0].ends_with("-tab") => {
            keys.map(|key| key.to_string()).collect()
        }
        (Preset::Usrfm, true) => keys.map(|key| key.replace("ctrl-", "cmd-")).collect(),
        (Preset::Macos, false) => keys.map(|key| without_cmd(key)).collect(),
        _ => keys.map(|key| key.to_string()).collect(),
    }
}

/// Other keyboards have ctrl where a Mac has cmd, unless Finder uses that ctrl key as well.
fn without_cmd(key: &str) -> String {
    let ctrl = key.replace("cmd-", "ctrl-");
    let taken = MACOS
        .iter()
        .any(|(_, keys)| keys.iter().any(|other| *other != key && *other == ctrl));
    if taken { key.into() } else { ctrl }
}

/// The keys the preset has for a command.
pub fn default_keys(preset: Preset, id: &str) -> Vec<String> {
    preset_keys(preset, id, MAC)
}

/// The keys of one command, with the changes of the user.
pub fn keys_of(keymap: &Keymap, id: &str) -> Vec<String> {
    match keymap.keys.get(id) {
        Some(keys) => keys.clone(),
        None => default_keys(keymap.preset, id),
    }
}

/// The commands of the parts that are on.
pub fn commands() -> impl Iterator<Item = &'static Command> {
    COMMANDS
        .iter()
        .filter(|command| crate::parts::has_command(command.id))
}

/// The keys of every command. No keys: the command has no shortcut.
pub fn effective(keymap: &Keymap) -> BTreeMap<&'static str, Vec<String>> {
    commands()
        .map(|command| (command.id, keys_of(keymap, command.id)))
        .collect()
}

/// Stores new keys for a command, or nothing when they are the ones of the preset.
pub fn set_keys(keymap: &mut Keymap, id: &str, keys: Vec<String>) {
    if keys == default_keys(keymap.preset, id) {
        keymap.keys.remove(id);
    } else {
        keymap.keys.insert(id.into(), keys);
    }
}

/// Names of keys that are more than one character.
const NAMED: [&str; 29] = [
    "back",
    "backspace",
    "copy",
    "cut",
    "delete",
    "down",
    "end",
    "enter",
    "escape",
    "find",
    "forward",
    "help",
    "home",
    "insert",
    "left",
    "menu",
    "new",
    "open",
    "pagedown",
    "pageup",
    "paste",
    "pause",
    "print",
    "right",
    "save",
    "space",
    "tab",
    "undo",
    "up",
];

fn is_key(key: &str) -> bool {
    let function_key = || {
        key.strip_prefix('f')
            .and_then(|number| number.parse::<u8>().ok())
            .is_some_and(|number| (1..=35).contains(&number))
    };
    key.chars().count() == 1 || NAMED.contains(&key) || function_key() || key.starts_with("xf86")
}

/// None when the text is not a valid shortcut.
fn parse(keys: &str) -> Option<Vec<Keystroke>> {
    let strokes = keys
        .split_whitespace()
        .map(|stroke| {
            let stroke = Keystroke::parse_with_os(stroke, OS).ok()?;
            // `a->x` sets the typed character, which only tests need.
            (stroke.key_char.is_none() && is_key(&stroke.key)).then_some(stroke)
        })
        .collect::<Option<Vec<_>>>()?;
    (!strokes.is_empty()).then_some(strokes)
}

pub fn is_valid(keys: &str) -> bool {
    parse(keys).is_some()
}

/// The text for keys that were pressed. None when they cannot be a shortcut.
pub fn write(strokes: &[Keystroke]) -> Option<String> {
    let text: Vec<_> = strokes.iter().map(|stroke| stroke.unparse(OS)).collect();
    let text = text.join(" ");
    // One dead key has no name, which would silently drop out of a sequence.
    parse(&text)
        .is_some_and(|parsed| parsed.len() == strokes.len())
        .then_some(text)
}

/// With shift, the system reports `>` instead of `shift-.`, here for the US layout.
fn shifted(key: &str) -> Option<&'static str> {
    const PLAIN: &str = "`1234567890-=[]\\;',./";
    const SHIFTED: &str = "~!@#$%^&*()_+{}|:\"<>?";
    let mut chars = key.chars();
    let (key, None) = (chars.next()?, chars.next()) else {
        return None;
    };
    let ix = PLAIN.find(key)?;
    SHIFTED.get(ix..=ix)
}

/// Two shortcuts are the same when this is the same.
fn same_form(keys: &str) -> Option<Vec<Keystroke>> {
    let mut strokes = parse(keys)?;
    for stroke in &mut strokes {
        if stroke.modifiers.shift
            && let Some(key) = shifted(&stroke.key)
        {
            stroke.modifiers.shift = false;
            stroke.key = key.into();
        }
    }
    Some(strokes)
}

pub fn same(a: &str, b: &str) -> bool {
    a == b || same_form(a).is_some_and(|a| Some(a) == same_form(b))
}

/// Whether the pressed keys run `keys`, or are the start of it.
pub fn starts_with(keys: &str, pressed: &[Keystroke]) -> bool {
    [parse(keys), same_form(keys)]
        .into_iter()
        .flatten()
        .any(|strokes| {
            pressed.len() <= strokes.len()
                && pressed.iter().zip(strokes).all(|(pressed, stroke)| {
                    pressed.should_match(&KeybindingKeystroke::from_keystroke(stroke))
                })
        })
}

const NO_INPUT: &str = "!Input";

/// The key would write something in a text field.
fn types_text(stroke: &Keystroke) -> bool {
    let modifiers = &stroke.modifiers;
    let is_plain = !modifiers.control && !modifiers.alt && !modifiers.platform;
    is_plain && (stroke.key.chars().count() == 1 || stroke.key == "space")
}

/// The bindings, and what is wrong with the keymap in words for people.
pub fn bindings(keymap: &Keymap, cx: &App) -> (Vec<KeyBinding>, Vec<String>) {
    let mut bindings = Vec::new();
    let mut problems = Vec::new();
    for id in keymap.keys.keys() {
        // An action of a plugin, which can be missing.
        if id.contains('/') {
            continue;
        }
        if !COMMANDS.iter().any(|command| command.id == id) {
            problems.push(format!("The keymap has an unknown command: {id}"));
        }
    }
    // The last binding wins, so keys of the user win over keys of the preset.
    let (own, preset): (Vec<_>, Vec<_>) =
        commands().partition(|command| keymap.keys.contains_key(command.id));
    for command in preset.into_iter().chain(own) {
        for keys in keys_of(keymap, command.id) {
            let Some(strokes) = same_form(&keys) else {
                problems.push(format!("{} has an invalid key: {keys}", command.name));
                continue;
            };
            let mut forms = vec![keys];
            forms.extend(write(&strokes).filter(|form| *form != forms[0]));
            // In a text field, letters are text.
            let place = strokes.first().is_some_and(types_text).then_some(NO_INPUT);
            for form in forms {
                let place = place.and_then(|place| KeyBindingContextPredicate::parse(place).ok());
                let place = place.map(Rc::new);
                match KeyBinding::load(&form, (command.action)(), place, false, None, cx) {
                    Ok(binding) => bindings.push(binding),
                    Err(error) => problems.push(format!("{}: {error}", command.name)),
                }
            }
        }
    }
    (bindings, problems)
}

/// Whether no command has these keys, or the start of them.
pub fn is_free(keymap: &Keymap, keys: &str) -> bool {
    let Some(form) = same_form(keys) else {
        return false;
    };
    let mut taken = commands().flat_map(|command| keys_of(keymap, command.id));
    !taken.any(|other| {
        same_form(&other).is_some_and(|other| other.starts_with(&form) || form.starts_with(&other))
    })
}

/// The bindings for a key of a plugin. Text fields and menus keep theirs.
pub fn plugin_bindings(keys: &str, action: &dyn gpui::Action, cx: &App) -> Vec<KeyBinding> {
    let place = format!("{NO_INPUT} && !Menu");
    let place = KeyBindingContextPredicate::parse(&place).ok().map(Rc::new);
    let mut forms = vec![keys.to_string()];
    let other = same_form(keys).and_then(|strokes| write(&strokes));
    forms.extend(other.filter(|form| form != keys));
    let bind = |form: String| {
        let action = action.boxed_clone();
        KeyBinding::load(&form, action, place.clone(), false, None, cx).ok()
    };
    forms.into_iter().filter_map(bind).collect()
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Conflict {
    pub keys: String,
    /// Ids of the commands, at least two.
    pub commands: Vec<&'static str>,
}

/// Keys that more than one command has.
pub fn conflicts(keymap: &Keymap) -> Vec<Conflict> {
    let mut found: Vec<Conflict> = Vec::new();
    for command in commands() {
        for keys in keys_of(keymap, command.id) {
            match found.iter_mut().find(|other| same(&other.keys, &keys)) {
                Some(other) if other.commands.contains(&command.id) => {}
                Some(other) => other.commands.push(command.id),
                None => found.push(Conflict {
                    keys,
                    commands: vec![command.id],
                }),
            }
        }
    }
    found.retain(|conflict| conflict.commands.len() > 1);
    found
}

/// Replaces all bindings of the app. `extra` are the ones of other modules, like text fields;
/// they come last and so win in their own context. Returns the problems of the keymap.
pub fn apply(keymap: &Keymap, extra: Vec<KeyBinding>, cx: &mut App) -> Vec<String> {
    let (bindings, problems) = bindings(keymap, cx);
    cx.clear_key_bindings();
    cx.bind_keys(bindings);
    cx.bind_keys(extra);
    problems
}

/// The first shortcut of a command, as people read it.
pub fn first_key(keymap: &Keymap, id: &str) -> Option<String> {
    let keys = keys_of(keymap, id)
        .into_iter()
        .find(|keys| is_valid(keys))?;
    Some(display(&keys))
}

/// `Ctrl+Shift+C`, on macOS `⌘⇧C`. Invalid keys are shown as they are.
pub fn display(keys: &str) -> String {
    display_for(keys, OS)
}

/// Whether a search finds these keys. Nobody can type the symbols of a Mac, so words count too.
pub fn is_found(keys: &str, query: &str) -> bool {
    is_found_for(keys, query, OS)
}

fn is_found_for(keys: &str, query: &str, os: OperatingSystem) -> bool {
    let words = || display_for(keys, OperatingSystem::Linux).replace("Super", "Cmd");
    display_for(keys, os).to_lowercase().contains(query)
        || os == OperatingSystem::Mac && words().to_lowercase().contains(query)
}

fn display_for(keys: &str, os: OperatingSystem) -> String {
    let Some(strokes) = parse(keys) else {
        return keys.into();
    };
    let mac = os == OperatingSystem::Mac;
    let platform = match os {
        OperatingSystem::Mac => "⌘",
        OperatingSystem::Windows => "Win",
        _ => "Super",
    };
    let strokes: Vec<String> = strokes
        .iter()
        .map(|stroke| {
            let held = &stroke.modifiers;
            let mut parts: Vec<String> = [
                (held.function, "Fn"),
                (held.control, if mac { "⌃" } else { "Ctrl" }),
                (held.alt, if mac { "⌥" } else { "Alt" }),
                (held.platform, platform),
                (held.shift, if mac { "⇧" } else { "Shift" }),
            ]
            .into_iter()
            .filter(|(held, _)| *held)
            .map(|(_, name)| name.to_string())
            .collect();
            parts.push(key_name(&stroke.key));
            parts.join(if mac { "" } else { "+" })
        })
        .collect();
    strokes.join(" ")
}

fn key_name(key: &str) -> String {
    match key {
        "up" => "↑".into(),
        "down" => "↓".into(),
        "left" => "←".into(),
        "right" => "→".into(),
        "escape" => "Esc".into(),
        "pageup" => "Page up".into(),
        "pagedown" => "Page down".into(),
        key if key.chars().count() == 1 => key.to_uppercase(),
        key => {
            let (first, rest) = key.split_at(1);
            first.to_uppercase() + rest
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::TestAppContext;

    const PRESETS: [Preset; 4] = [Preset::Usrfm, Preset::Windows, Preset::Macos, Preset::Vim];

    fn keymap(preset: Preset, keys: &[(&str, &[&str])]) -> Keymap {
        let keys = keys
            .iter()
            .map(|(id, keys)| (id.to_string(), keys.iter().map(|k| k.to_string()).collect()))
            .collect();
        Keymap { preset, keys }
    }

    #[test]
    fn presets_are_complete_and_have_no_conflicts() {
        for table in [USRFM, WINDOWS, MACOS, VIM] {
            for (id, _) in table {
                assert!(COMMANDS.iter().any(|command| command.id == *id), "{id}");
            }
        }
        for preset in PRESETS {
            for mac in [false, true] {
                let mut seen = Vec::new();
                for command in COMMANDS {
                    let keys = preset_keys(preset, command.id, mac);
                    assert!(!keys.is_empty(), "{preset:?} has no key for {}", command.id);
                    for key in keys {
                        let form = same_form(&key).unwrap_or_else(|| panic!("invalid: {key}"));
                        assert!(mac || !key.contains("cmd"), "{preset:?} {key}");
                        // A key that starts a sequence would only work after a pause.
                        let clash = seen.iter().find(|(other, _): &&(Vec<_>, _)| {
                            other.starts_with(&form) || form.starts_with(other)
                        });
                        assert!(clash.is_none(), "{preset:?} {key}: {clash:?}");
                        seen.push((form, command.id));
                    }
                }
            }
            assert!(conflicts(&keymap(preset, &[])).is_empty());
        }
    }

    #[test]
    fn own_keys_replace_the_preset() {
        let keymap = keymap(Preset::Vim, &[("refresh", &["r"]), ("open", &[])]);
        let keys = effective(&keymap);
        assert_eq!(keys.len(), COMMANDS.len());
        assert_eq!(keys["refresh"], ["r"]);
        assert!(keys["open"].is_empty() && first_key(&keymap, "open").is_none());
        assert_eq!(keys["select-first"], ["g g", "home"]);
    }

    #[test]
    fn stores_only_what_differs() {
        let mut keymap = Keymap::default();
        set_keys(&mut keymap, "open", vec![]);
        assert!(keymap.keys["open"].is_empty());
        set_keys(&mut keymap, "open", vec!["enter".into()]);
        assert_eq!(keymap, Keymap::default());
    }

    #[gpui::test]
    fn bad_input_is_reported(cx: &mut TestAppContext) {
        let keymap = keymap(
            Preset::Usrfm,
            &[
                ("fly", &["f1"]),
                (
                    "open",
                    &["ctrl-", "", "entr", "a-b", "a->x", "shift", "ctrl-o"],
                ),
            ],
        );
        cx.update(|cx| {
            let (_, problems) = bindings(&keymap, cx);
            assert_eq!(problems.len(), 7, "{problems:#?}");
            assert_eq!(problems[0], "The keymap has an unknown command: fly");
            assert_eq!(problems[3], "Open has an invalid key: entr");
            let problems = apply(&keymap, vec![], cx);
            assert_eq!(problems.len(), 7);
            let count = cx.key_bindings().borrow().bindings().len();
            // Applying again replaces.
            apply(&keymap, vec![], cx);
            assert_eq!(cx.key_bindings().borrow().bindings().len(), count);
        });
    }

    #[test]
    fn finds_conflicts() {
        let keymap = keymap(
            Preset::Usrfm,
            &[
                ("open", &["enter", "ctrl->"]),
                ("hidden", &["ctrl-shift-."]),
            ],
        );
        assert_eq!(
            conflicts(&keymap),
            [Conflict {
                keys: "ctrl->".into(),
                commands: vec!["open", "hidden"]
            }]
        );
    }

    #[test]
    fn shows_keys_for_people() {
        let linux = |keys| display_for(keys, OperatingSystem::Linux);
        let mac = |keys| display_for(keys, OperatingSystem::Mac);
        assert_eq!(linux("shift-ctrl-c"), "Ctrl+Shift+C");
        assert_eq!(linux("g g"), "G G");
        assert_eq!(linux("alt-left"), "Alt+←");
        assert_eq!(linux("ctrl--"), "Ctrl+-");
        assert_eq!(linux("super-pageup"), "Super+Page up");
        assert_eq!(linux("not a-key"), "not a-key");
        assert_eq!(mac("cmd-shift-c"), "⌘⇧C");
        assert_eq!(mac("ctrl-alt-up"), "⌃⌥↑");
        let found = |query| is_found_for("cmd-alt-c", query, OperatingSystem::Mac);
        assert!(found("⌥") && found("alt+c") && found("alt+cmd") && !found("ctrl"));
        assert!(!is_found_for("ctrl-r", "⌃", OperatingSystem::Linux));
    }

    #[test]
    fn matches_what_was_pressed() {
        let press = |keys: &str| {
            keys.split(' ')
                .map(|key| Keystroke::parse_with_os(key, OS).unwrap())
                .collect::<Vec<_>>()
        };
        assert!(starts_with("g g", &press("g")) && starts_with("g g", &press("g g")));
        assert!(!starts_with("g", &press("g g")) && !starts_with("shift-g", &press("g")));
        // What Linux reports for shift and the period key on a US keyboard.
        assert!(starts_with("ctrl-shift-.", &press("ctrl->")));
        assert_eq!(write(&press("ctrl-shift-a -")).unwrap(), "ctrl-shift-a -");
        assert_eq!(write(&press("ctrl")), None);
    }
}
