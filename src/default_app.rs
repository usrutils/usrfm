// SPDX-FileCopyrightText: 2026 Arne K.
// SPDX-License-Identifier: EUPL-1.2

//! Makes usrfm the program that opens folders for the other programs of a Linux desktop.
//!
//! The files are described in the MIME Applications specification of freedesktop.org. usrfm
//! writes them itself, because `xdg-mime` needs tools on KDE that are often not in the PATH.

use std::path::{Path, PathBuf};
use std::{env, fs, io};

const ID: &str = "org.usrutils.usrfm.desktop";
const FOLDER: &str = "inode/directory";
const SECTION: &str = "[Default Applications]";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DefaultApp {
    Usrfm,
    /// The name of another program, if there is one.
    Other(Option<String>),
    /// usrfm has no entry in the app menu, so the desktop cannot start it.
    NotInstalled,
}

/// Where the desktop looks, the most important first.
struct Places {
    config: PathBuf,
    /// Settings of the system, and then the `applications` folders.
    system: Vec<PathBuf>,
    apps: Vec<PathBuf>,
    /// Names of the files. Each desktop can have one of its own.
    files: Vec<String>,
}

impl Places {
    fn of_user() -> Option<Self> {
        let list = |name, or: &str| -> Vec<PathBuf> {
            let value = env::var_os(name).filter(|value| !value.is_empty());
            env::split_paths(&value.unwrap_or_else(|| or.into())).collect()
        };
        let mut apps = vec![dirs::data_dir()?];
        apps.extend(list("XDG_DATA_DIRS", "/usr/local/share:/usr/share"));
        let apps: Vec<_> = apps.iter().map(|dir| dir.join("applications")).collect();
        let mut system = list("XDG_CONFIG_DIRS", "/etc/xdg");
        system.extend(apps.iter().cloned());
        let desktops = env::var("XDG_CURRENT_DESKTOP").unwrap_or_default();
        let desktops = desktops.split(':').filter(|name| !name.is_empty());
        let mut files: Vec<_> = desktops
            .map(|name| format!("{}-mimeapps.list", name.to_lowercase()))
            .collect();
        files.push("mimeapps.list".into());
        Some(Self {
            config: dirs::config_dir()?,
            system,
            apps,
            files,
        })
    }

    /// The text of an entry in the app menu.
    fn entry(&self, id: &str) -> Option<String> {
        let mut found = self.apps.iter().map(|dir| dir.join(id));
        found.find_map(|file| fs::read_to_string(file).ok())
    }

    fn current(&self) -> DefaultApp {
        if self.entry(ID).is_none() {
            return DefaultApp::NotInstalled;
        }
        for dir in std::iter::once(&self.config).chain(&self.system) {
            for file in &self.files {
                let text = fs::read_to_string(dir.join(file)).unwrap_or_default();
                for id in defaults(&text) {
                    // A program that was removed can still be in the list.
                    match self.entry(id) {
                        Some(_) if id == ID => return DefaultApp::Usrfm,
                        Some(entry) => return DefaultApp::Other(name(&entry)),
                        None => {}
                    }
                }
            }
        }
        DefaultApp::Other(None)
    }

    fn choose_usrfm(&self) -> io::Result<()> {
        if self.entry(ID).is_none() {
            return Err(io::Error::other("usrfm is not in the app menu"));
        }
        fs::create_dir_all(&self.config)?;
        for file in &self.files {
            let path = self.config.join(file);
            let old = match fs::read_to_string(&path) {
                Ok(text) => text,
                Err(error) if error.kind() == io::ErrorKind::NotFound => String::new(),
                Err(error) => return Err(error),
            };
            // The file of a desktop only matters if it says something about folders.
            if file == "mimeapps.list" || defaults(&old).next().is_some() {
                write(&path, &with_usrfm(&old))?;
            }
        }
        Ok(())
    }
}

pub fn current() -> DefaultApp {
    Places::of_user().map_or(DefaultApp::NotInstalled, |places| places.current())
}

pub fn choose_usrfm() -> io::Result<()> {
    let places = Places::of_user();
    let places = places.ok_or_else(|| io::Error::other("there is no folder for settings"))?;
    places.choose_usrfm()?;
    // KDE keeps a copy of all this. Other desktops do not have the program.
    crate::launch::spawn("kbuildsycoca6", [] as [&str; 0], Path::new("/")).ok();
    Ok(())
}

/// Lines below `[Default Applications]`, with whether they are about folders.
fn lines(text: &str) -> impl Iterator<Item = (&str, bool)> {
    let mut inside = false;
    text.lines().map(move |line| {
        if line.trim_start().starts_with('[') {
            inside = line.trim() == SECTION;
        }
        let key = line.split_once('=').map(|(key, _)| key.trim());
        (line, inside && key == Some(FOLDER))
    })
}

/// The programs for folders, the first that exists counts.
fn defaults(text: &str) -> impl Iterator<Item = &str> {
    let values = lines(text).filter(|(_, is_folder)| *is_folder);
    let values = values.filter_map(|(line, _)| line.split_once('='));
    values
        .flat_map(|(_, value)| value.split(';'))
        .map(str::trim)
        .filter(|id| !id.is_empty())
}

/// Everything else in the file stays as it is.
fn with_usrfm(text: &str) -> String {
    let own = format!("{FOLDER}={ID}");
    let mut new: Vec<&str> = lines(text)
        .filter(|(_, is_folder)| !is_folder)
        .map(|(line, _)| line)
        .collect();
    match new.iter().position(|line| line.trim() == SECTION) {
        Some(at) => new.insert(at + 1, &own),
        None => {
            if new.last().is_some_and(|line| !line.trim().is_empty()) {
                new.push("");
            }
            new.extend([SECTION, &own]);
        }
    }
    new.join("\n") + "\n"
}

/// Never leaves half a file, and writes through a link to dotfiles.
fn write(path: &Path, text: &str) -> io::Result<()> {
    let target = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let new = target.with_extension("list.usrfm-new");
    fs::write(&new, text)?;
    if let Ok(old) = fs::metadata(&target) {
        fs::set_permissions(&new, old.permissions()).ok();
    }
    fs::rename(&new, &target)
}

fn name(entry: &str) -> Option<String> {
    let name = entry.lines().find_map(|line| line.strip_prefix("Name="))?;
    Some(name.trim().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Dir(PathBuf);

    impl Dir {
        fn new() -> Self {
            Self(env::temp_dir().join(format!("usrfm-default-{}", uuid::Uuid::now_v7())))
        }

        fn write(&self, name: &str, text: &str) {
            let file = self.0.join(name);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(file, text).unwrap();
        }

        fn read(&self, name: &str) -> String {
            fs::read_to_string(self.0.join(name)).unwrap()
        }

        fn places(&self) -> Places {
            Places {
                config: self.0.join("config"),
                system: vec![self.0.join("etc"), self.0.join("apps")],
                apps: vec![self.0.join("own-apps"), self.0.join("apps")],
                files: vec!["kde-mimeapps.list".into(), "mimeapps.list".into()],
            }
        }
    }

    impl Drop for Dir {
        fn drop(&mut self) {
            fs::remove_dir_all(&self.0).ok();
        }
    }

    #[test]
    fn takes_over_from_the_desktop() {
        let dir = Dir::new();
        let places = dir.places();
        assert_eq!(places.current(), DefaultApp::NotInstalled);
        assert!(places.choose_usrfm().is_err());
        assert!(!dir.0.exists());

        dir.write(&format!("own-apps/{ID}"), "[Desktop Entry]\nName=usrfm\n");
        assert_eq!(places.current(), DefaultApp::Other(None));
        dir.write(
            "apps/kde-mimeapps.list",
            "[Default Applications]\ninode/directory=gone.desktop;dolphin.desktop;\n",
        );
        dir.write("apps/dolphin.desktop", "[Desktop Entry]\nName=Dolphin\n");
        let dolphin = DefaultApp::Other(Some("Dolphin".into()));
        assert_eq!(places.current(), dolphin);

        places.choose_usrfm().unwrap();
        assert_eq!(places.current(), DefaultApp::Usrfm);
        assert_eq!(
            dir.read("config/mimeapps.list"),
            format!("[Default Applications]\ninode/directory={ID}\n")
        );
        assert!(!dir.0.join("config/kde-mimeapps.list").exists());

        // The own file of the desktop wins over the general one.
        let own = "[Default Applications]\ninode/directory=dolphin.desktop\n";
        dir.write("config/kde-mimeapps.list", own);
        assert_eq!(places.current(), dolphin);
        places.choose_usrfm().unwrap();
        assert_eq!(places.current(), DefaultApp::Usrfm);
    }

    #[test]
    fn keeps_the_rest_of_the_file() {
        let old = "# mine\n[Added Associations]\ninode/directory=a.desktop;\n\n\
                   [Default Applications]\ntext/plain=b.desktop\ninode/directory=c.desktop\n\
                   inode/directory = d.desktop\n\n[Removed Associations]\nx/y=e.desktop\n";
        let new = format!(
            "# mine\n[Added Associations]\ninode/directory=a.desktop;\n\n\
             [Default Applications]\ninode/directory={ID}\ntext/plain=b.desktop\n\n\
             [Removed Associations]\nx/y=e.desktop\n"
        );
        assert_eq!(with_usrfm(old), new);
        assert_eq!(with_usrfm(&new), new);
        assert_eq!(
            defaults(old).collect::<Vec<_>>(),
            ["c.desktop", "d.desktop"]
        );
    }

    #[test]
    fn writes_through_links() {
        let dir = Dir::new();
        dir.write(&format!("apps/{ID}"), "Name=usrfm\n");
        dir.write("dotfiles/mimeapps.list", "");
        fs::create_dir_all(dir.0.join("config")).unwrap();
        let link = dir.0.join("config/mimeapps.list");
        std::os::unix::fs::symlink("../dotfiles/mimeapps.list", &link).unwrap();
        dir.places().choose_usrfm().unwrap();
        assert!(link.is_symlink());
        assert!(dir.read("dotfiles/mimeapps.list").contains(ID));
    }
}
