// SPDX-FileCopyrightText: 2026 Arne K.
// SPDX-License-Identifier: EUPL-1.2

use super::*;

/// A home folder, removed at the end.
struct Home(PathBuf);

impl Home {
    fn new() -> Self {
        let root = std::env::temp_dir().join(format!("usrfm-clouds-{}", uuid::Uuid::now_v7()));
        fs::create_dir_all(&root).unwrap();
        Self(crate::paths::real(&root).unwrap())
    }

    fn dir(&self, name: &str) -> PathBuf {
        let path = self.0.join(name);
        fs::create_dir_all(&path).unwrap();
        path
    }

    fn write(&self, name: &str, text: &str) {
        let path = self.0.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    fn roots(&self) -> Roots {
        Roots {
            home: self.0.clone(),
            settings: self.0.join(".config"),
            local: self.0.join(".local/share"),
            ..Default::default()
        }
    }

    fn found(&self) -> Vec<(String, Icon, PathBuf)> {
        let found = find(&self.roots()).into_iter();
        found
            .map(|p| (p.name.to_string(), p.icon, p.path))
            .collect()
    }
}

impl Drop for Home {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// As Qt writes a path. Windows has `/` in there too.
fn written(path: &Path) -> String {
    crate::testing::slashes(path)
}

#[test]
fn finds_nextcloud_by_its_settings() {
    let home = Home::new();
    assert!(home.found().is_empty());
    // A folder that only has the name is not enough.
    home.dir("Nextcloud");
    assert!(home.found().is_empty());
    let one = home.dir("my cloud");
    let config = format!(
        "[Accounts]\n0\\Folders\\1\\localPath={}/\n0\\Folders\\1\\targetPath=/\n0\\url=https://a.org\n",
        written(&one)
    );
    home.write(".config/Nextcloud/nextcloud.cfg", &config);
    assert_eq!(
        home.found(),
        [("Nextcloud".into(), Icon::Nextcloud, one.clone())]
    );

    // With two of them, the folders say which is which. One that is gone is left out.
    let two = home.dir("Größe");
    let config = format!(
        "{config}0\\FoldersWithPlaceholders\\2\\localPath=\"{}\"\n0\\Folders\\3\\localPath=/gone/x\n",
        written(&two).replace("öße", "\\xf6\\xdf\\x65")
    );
    home.write(".config/Nextcloud/nextcloud.cfg", &config);
    // The same folder in another program does not come twice.
    home.write(".config/ownCloud/owncloud.cfg", &config);
    assert_eq!(
        home.found(),
        [
            ("my cloud".into(), Icon::Nextcloud, one),
            ("Größe".into(), Icon::Nextcloud, two)
        ]
    );
}

#[test]
fn reads_text_as_qt_writes_it() {
    for (text, plain) in [
        ("/home/me/a b/", "/home/me/a b/"),
        ("\"C:\\\\a, b\"", "C:\\a, b"),
        ("/\\xe4\\x62/\\xd83e\\xdd80", "/äb/🦀"),
        ("end\\", "end"),
    ] {
        assert_eq!(qt_text(text), plain);
    }
}

#[test]
fn finds_the_other_programs() {
    let home = Home::new();
    let dropbox = home.dir("Dropbox (Me)");
    let path = serde_json::Value::from(dropbox.to_str().unwrap());
    let info = format!("{{\"personal\": {{\"path\": {path}, \"host\": 1}}}}");
    home.write(".dropbox/info.json", &info);
    home.write(
        ".config/onedrive/config",
        "# x\nsync_dir = \"~/One Drive\"\n",
    );
    let one = home.dir("One Drive");
    home.dir(".local/share/data/Mega Limited");
    let mega = home.dir("MEGA");
    let libraries = home.dir("Seafile");
    let data = libraries.join(".seafile-data").display().to_string();
    home.write(".ccnet/seafile.ini", &data);
    let google = home.dir("Library/CloudStorage/GoogleDrive-me@example.org");
    let other = home.dir("Library/CloudStorage/Other-me");
    let expected = [
        ("Dropbox", Icon::Dropbox, dropbox),
        ("OneDrive", Icon::OneDrive, one),
        ("MEGA", Icon::Mega, mega),
        ("Seafile", Icon::Seafile, libraries),
        ("Google Drive", Icon::GoogleDrive, google),
        ("Other", Icon::Cloud, other),
    ];
    let expected = expected.map(|(name, icon, path)| (name.to_string(), icon, path));
    assert_eq!(home.found(), expected);
}

#[test]
fn broken_files_are_ignored() {
    let home = Home::new();
    home.write(".dropbox/info.json", "[1, {\"path\"");
    home.write(
        ".config/Nextcloud/nextcloud.cfg",
        "0\\localPath\n=\n\\localPath=",
    );
    home.write(".ccnet/seafile.ini", "");
    home.dir(".config/onedrive/config");
    assert!(home.found().is_empty());
}

#[cfg(unix)]
#[test]
fn finds_what_linux_mounts() {
    let home = Home::new();
    let photos = home.dir("my photos");
    let mut roots = home.roots();
    let dir = photos.display().to_string().replace(' ', "\\040");
    roots.mounts = format!("/dev/sda1 / ext4 rw 0 0\nGDrive:sub {dir} fuse.rclone rw 0 0\n");
    let gvfs = home.dir("gvfs");
    let dav = home.dir("gvfs/dav:host=cloud.a.org,ssl=true,prefix=%2Fremote.php%2Fwebdav");
    home.dir("gvfs/dav:host=other.org,prefix=%2Ffiles");
    home.dir("gvfs/sftp:host=b.org");
    roots.gvfs = Some(gvfs);
    let found: Vec<_> = find(&roots)
        .into_iter()
        .map(|p| (p.name.to_string(), p.icon, p.path))
        .collect();
    assert_eq!(
        found,
        [
            ("cloud.a.org".into(), Icon::Nextcloud, dav),
            ("GDrive".into(), Icon::GoogleDrive, photos)
        ]
    );
}
