// SPDX-FileCopyrightText: 2026 Arne K.
// SPDX-License-Identifier: EUPL-1.2

//! What differs in single folders, in `overrides.db` next to the settings.

use std::path::Path;
use std::time::Duration;

use rusqlite::{Connection, OptionalExtension, params};

use crate::settings::View;

const VIEWS: [(View, &str); 4] = [
    (View::Details, "details"),
    (View::List, "list"),
    (View::Grid, "grid"),
    (View::Gallery, "gallery"),
];

pub struct Overrides(Connection);

impl Overrides {
    pub fn open(path: &Path) -> Result<Self, String> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(|error| error.to_string())?;
        }
        let open = || -> rusqlite::Result<Self> {
            let db = Connection::open(path)?;
            // Several windows can write at the same time.
            db.busy_timeout(Duration::from_millis(500))?;
            db.execute_batch(
                "CREATE TABLE IF NOT EXISTS folders (
                    path TEXT PRIMARY KEY,
                    view TEXT NOT NULL
                ) STRICT;",
            )?;
            Ok(Self(db))
        };
        open().map_err(|error| error.to_string())
    }

    /// None: the folder looks like the settings say.
    pub fn view(&self, dir: &Path) -> Option<View> {
        let sql = "SELECT view FROM folders WHERE path = ?1";
        let name: Option<String> = self
            .0
            .query_row(sql, params![dir.to_str()?], |row| row.get(0))
            .optional()
            .ok()?;
        let name = name?;
        VIEWS
            .into_iter()
            .find(|(_, id)| *id == name)
            .map(|(view, _)| view)
    }

    /// Paths that are not valid Unicode are skipped.
    pub fn set_view(&self, dir: &Path, view: Option<View>) -> rusqlite::Result<()> {
        let Some(path) = dir.to_str() else {
            return Ok(());
        };
        let name = VIEWS.into_iter().find(|(known, _)| Some(*known) == view);
        match name {
            Some((_, name)) => self.0.execute(
                "INSERT INTO folders (path, view) VALUES (?1, ?2)
                 ON CONFLICT (path) DO UPDATE SET view = excluded.view",
                params![path, name],
            ),
            None => self
                .0
                .execute("DELETE FROM folders WHERE path = ?1", params![path]),
        }?;
        Ok(())
    }

    pub fn clear(&self) -> rusqlite::Result<()> {
        self.0.execute("DELETE FROM folders", []).map(|_| ())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn remembers_views() {
        let dir = std::env::temp_dir().join(format!("usrfm-overrides-{}", std::process::id()));
        let file = dir.join("config/overrides.db");
        let db = Overrides::open(&file).unwrap();
        let folder = Path::new("/a");
        assert_eq!(db.view(folder), None);
        db.set_view(folder, Some(View::Grid)).unwrap();
        db.set_view(folder, Some(View::Gallery)).unwrap();
        db.set_view(Path::new("/b"), Some(View::List)).unwrap();
        drop(db);
        let db = Overrides::open(&file).unwrap();
        assert_eq!(db.view(folder), Some(View::Gallery));
        db.set_view(folder, None).unwrap();
        assert_eq!(db.view(folder), None);
        db.clear().unwrap();
        assert_eq!(db.view(Path::new("/b")), None);
        drop(db);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
