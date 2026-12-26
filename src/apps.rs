// SPDX-FileCopyrightText: 2026 Arne K.
// SPDX-License-Identifier: EUPL-1.2

//! Programs that are installed, so nobody has to know their commands.

use std::path::PathBuf;

/// Stands for the opened file. Without it the file is the last argument.
pub const FILE: &str = "{path}";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct App {
    pub name: String,
    pub command: Vec<String>,
}

/// Programs that can open files, by name. Empty on systems without such a list.
pub fn installed() -> Vec<App> {
    let mut apps = list();
    apps.sort_by_key(|app| app.name.to_lowercase());
    apps.dedup();
    apps
}

#[cfg(target_os = "macos")]
fn list() -> Vec<App> {
    let home = dirs::home_dir().map(|home| home.join("Applications"));
    let folders = [
        Some(PathBuf::from("/Applications")),
        Some(PathBuf::from("/System/Applications")),
        home,
    ];
    let items = folders
        .into_iter()
        .flatten()
        .filter_map(|folder| std::fs::read_dir(folder).ok())
        .flatten()
        .flatten();
    items
        .filter_map(|item| {
            let path = item.path();
            let name = path.file_stem()?.to_string_lossy().into_owned();
            let is_app = path.extension().is_some_and(|extension| extension == "app");
            is_app.then(|| App {
                command: vec!["open".into(), "-a".into(), path.to_string_lossy().into()],
                name,
            })
        })
        .collect()
}

#[cfg(windows)]
fn list() -> Vec<App> {
    Vec::new()
}

#[cfg(all(unix, not(target_os = "macos")))]
fn list() -> Vec<App> {
    let system = std::env::var_os("XDG_DATA_DIRS").filter(|dirs| !dirs.is_empty());
    let system = system.unwrap_or_else(|| "/usr/local/share:/usr/share".into());
    let folders: Vec<PathBuf> = dirs::data_dir()
        .into_iter()
        .chain(std::env::split_paths(&system))
        .map(|folder| folder.join("applications"))
        .collect();
    // The first file with a name counts, so users can replace the entries of the system.
    let mut seen = std::collections::HashSet::new();
    let mut apps = Vec::new();
    for folder in folders {
        let Ok(items) = std::fs::read_dir(folder) else {
            continue;
        };
        for item in items.flatten() {
            let is_entry = item.path().extension().is_some_and(|e| e == "desktop");
            if is_entry
                && seen.insert(item.file_name())
                && let Ok(text) = std::fs::read_to_string(item.path())
            {
                apps.extend(desktop_entry(&text));
            }
        }
    }
    apps
}

/// Reads a `.desktop` file. None for hidden programs and those that cannot open files.
#[cfg(any(test, all(unix, not(target_os = "macos"))))]
fn desktop_entry(text: &str) -> Option<App> {
    let lines = text.lines().map(str::trim);
    let section = lines
        .skip_while(|line| *line != "[Desktop Entry]")
        .skip(1)
        .take_while(|line| !line.starts_with('['));
    let values: std::collections::HashMap<&str, &str> = section
        .filter_map(|line| line.split_once('='))
        .map(|(key, value)| (key.trim_end(), value.trim_start()))
        .collect();
    let is = |key: &str| values.get(key) == Some(&"true");
    if values.get("Type") != Some(&"Application")
        || is("NoDisplay")
        || is("Hidden")
        || is("Terminal")
    {
        return None;
    }
    Some(App {
        name: (*values.get("Name")?).to_string(),
        command: exec(values.get("Exec")?)?,
    })
}

/// The command of a desktop entry, with `{path}` for the file unless it comes last.
#[cfg(any(test, all(unix, not(target_os = "macos"))))]
fn exec(text: &str) -> Option<Vec<String>> {
    // Strings escape backslashes once more than the quoting of the command does.
    let text = text.replace(r"\\", r"\");
    let mut args = Vec::new();
    let mut arg: Option<String> = None;
    let mut quoted = false;
    let mut chars = text.chars();
    while let Some(char) = chars.next() {
        match char {
            '"' => {
                quoted = !quoted;
                arg.get_or_insert_default();
            }
            '\\' if quoted => arg.get_or_insert_default().extend(chars.next()),
            ' ' if !quoted => args.extend(arg.take()),
            char => arg.get_or_insert_default().push(char),
        }
    }
    args.extend(arg);

    let mut command = Vec::new();
    let mut takes_files = false;
    for arg in args {
        match arg.as_str() {
            "%f" | "%F" | "%u" | "%U" => {
                takes_files = true;
                command.push(FILE.to_string());
            }
            // Flatpak: what follows is a web address. usrfm hands over a path.
            "@@u" => command.push("@@".into()),
            _ if arg.len() == 2 && arg.starts_with('%') && arg != "%%" => {}
            _ => command.push(arg.replace("%%", "%")),
        }
    }
    if command.last().is_some_and(|last| last == FILE) {
        command.pop();
    }
    (takes_files && !command.is_empty()).then_some(command)
}

/// Puts the file into a command.
pub fn with_file(args: &[String], file: &std::path::Path) -> Vec<std::ffi::OsString> {
    let mut full: Vec<std::ffi::OsString> = args
        .iter()
        .map(|arg| if arg == FILE { file.into() } else { arg.into() })
        .collect();
    if !args.iter().any(|arg| arg == FILE) {
        full.push(file.into());
    }
    full
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_desktop_entries() {
        let entry = |exec: &str| {
            let text =
                format!("[Desktop Entry]\nType=Application\nName=X\nExec={exec}\n[Other]\nName=Y");
            desktop_entry(&text).map(|app| app.command.join("|"))
        };
        assert_eq!(entry("gimp-3.0 %U").unwrap(), "gimp-3.0");
        assert_eq!(
            entry(r#""/opt/My App/run" --new %F"#).unwrap(),
            "/opt/My App/run|--new"
        );
        assert_eq!(
            entry("viewer %f --wait -i %i 5%%").unwrap(),
            "viewer|{path}|--wait|-i|5%"
        );
        assert_eq!(
            entry("/usr/bin/flatpak run --file-forwarding org.x.Y @@u %U @@").unwrap(),
            "/usr/bin/flatpak|run|--file-forwarding|org.x.Y|@@|{path}|@@"
        );
        // Takes no files.
        assert_eq!(entry("settings"), None);
        assert_eq!(
            desktop_entry("[Desktop Entry]\nType=Link\nName=a\nExec=a %f"),
            None
        );
        assert_eq!(
            desktop_entry("[Desktop Entry]\nType=Application\nNoDisplay=true\nName=a\nExec=a %f"),
            None
        );
    }

    #[test]
    fn puts_the_file_in_its_place() {
        let args = |list: &[&str]| list.iter().map(ToString::to_string).collect::<Vec<_>>();
        let file = std::path::Path::new("/a b.png");
        assert_eq!(with_file(&args(&["-n"]), file), ["-n", "/a b.png"]);
        assert_eq!(
            with_file(&args(&["@@", FILE, "@@"]), file),
            ["@@", "/a b.png", "@@"]
        );
    }
}
