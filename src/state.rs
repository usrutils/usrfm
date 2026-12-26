// SPDX-FileCopyrightText: 2026 Arne K.
// SPDX-License-Identifier: EUPL-1.2

//! What usrfm remembers by itself, in a SQLite database.

use std::path::{Path, PathBuf};
use std::time::Duration;
use std::{fs, io};

use rusqlite::{Connection, params};

/// Older ones are forgotten.
const KEEP: usize = 50;

pub struct State(Connection);

impl State {
    pub fn open(path: &Path) -> Result<Self, String> {
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir).map_err(|error: io::Error| error.to_string())?;
        }
        let open = || -> rusqlite::Result<Self> {
            let db = Connection::open(path)?;
            // Several windows can write at the same time.
            db.busy_timeout(Duration::from_millis(500))?;
            db.execute_batch(
                "CREATE TABLE IF NOT EXISTS recent (
                    path TEXT PRIMARY KEY,
                    opened INTEGER NOT NULL
                ) STRICT;
                CREATE TABLE IF NOT EXISTS recent_files (
                    path TEXT PRIMARY KEY,
                    opened INTEGER NOT NULL
                ) STRICT;",
            )?;
            Ok(Self(db))
        };
        open().map_err(|error| error.to_string())
    }

    pub fn add_recent(&self, dir: &Path) -> rusqlite::Result<()> {
        self.add("recent", dir)
    }

    /// Folders, newest first.
    pub fn recent(&self, limit: usize) -> rusqlite::Result<Vec<PathBuf>> {
        self.newest("recent", limit)
    }

    pub fn add_recent_file(&self, file: &Path) -> rusqlite::Result<()> {
        self.add("recent_files", file)
    }

    /// Newest first.
    pub fn recent_files(&self, limit: usize) -> rusqlite::Result<Vec<PathBuf>> {
        self.newest("recent_files", limit)
    }

    /// Paths that are not valid Unicode are skipped.
    fn add(&self, table: &'static str, path: &Path) -> rusqlite::Result<()> {
        let Some(path) = path.to_str() else {
            return Ok(());
        };
        // A counter keeps the order right even when the clock changes.
        self.0.execute(
            &format!(
                "INSERT INTO {table} (path, opened)
                 VALUES (?1, (SELECT coalesce(max(opened), 0) + 1 FROM {table}))
                 ON CONFLICT (path) DO UPDATE SET opened = excluded.opened"
            ),
            params![path],
        )?;
        self.0.execute(
            &format!(
                "DELETE FROM {table} WHERE path NOT IN
                 (SELECT path FROM {table} ORDER BY opened DESC LIMIT ?1)"
            ),
            params![KEEP as i64],
        )?;
        Ok(())
    }

    fn newest(&self, table: &'static str, limit: usize) -> rusqlite::Result<Vec<PathBuf>> {
        self.0
            .prepare(&format!(
                "SELECT path FROM {table} ORDER BY opened DESC LIMIT ?1"
            ))?
            .query_map(params![limit as i64], |row| row.get::<_, String>(0))?
            .map(|path| path.map(PathBuf::from))
            .collect()
    }

    pub fn clear_recent(&self) -> rusqlite::Result<()> {
        self.0
            .execute_batch("DELETE FROM recent; DELETE FROM recent_files;")?;
        // Deleted rows can stay readable in the file until it is rewritten.
        self.0.execute_batch("VACUUM")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn remembers_the_newest_folders_once() {
        let state = State::open(Path::new(":memory:")).unwrap();
        for path in ["/a", "/b", "/a"] {
            state.add_recent(Path::new(path)).unwrap();
        }
        assert_eq!(state.recent(9).unwrap(), [PathBuf::from("/a"), "/b".into()]);
        for i in 0..KEEP + 5 {
            state.add_recent(Path::new(&format!("/{i}"))).unwrap();
        }
        assert_eq!(state.recent(1000).unwrap().len(), KEEP);
        state.add_recent_file(Path::new("/f.txt")).unwrap();
        assert_eq!(state.recent_files(9).unwrap(), [PathBuf::from("/f.txt")]);
        state.clear_recent().unwrap();
        assert!(state.recent_files(9).unwrap().is_empty());
        assert!(state.recent(9).unwrap().is_empty());
    }
}
