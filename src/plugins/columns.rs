// SPDX-FileCopyrightText: 2026 Arne K.
// SPDX-License-Identifier: EUPL-1.2

//! Columns from plugins, and the values that are known.

use std::cmp::Ordering;
use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};
use std::time::SystemTime;

use gpui::SharedString;
use serde::Deserialize;

/// More are forgotten when a folder is closed.
const KEPT: usize = 50_000;
const MAX_TEXT: usize = 200;

/// The same text only once and for as long as usrfm runs, so columns can be copied like numbers.
/// There are only as many as in the settings and in the files of the plugins.
pub fn intern(text: &str) -> &'static str {
    static TEXTS: Mutex<BTreeSet<&'static str>> = Mutex::new(BTreeSet::new());
    let mut texts = TEXTS.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(known) = texts.get(text) {
        return known;
    }
    let new: &'static str = Box::leak(text.into());
    texts.insert(new);
    new
}

/// `name of the plugin's folder/id of the column`. The plugin may be missing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PluginColumn(&'static str);

impl PluginColumn {
    pub fn new(key: &str) -> Self {
        Self(intern(key))
    }

    pub const fn built_in(key: &'static str) -> Self {
        Self(key)
    }

    pub fn key(self) -> &'static str {
        self.0
    }

    pub fn plugin(self) -> &'static str {
        self.0.split_once('/').map_or(self.0, |(plugin, _)| plugin)
    }

    pub fn id(self) -> &'static str {
        self.0.split_once('/').map_or("", |(_, id)| id)
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ColumnInfo {
    pub column: PluginColumn,
    pub title: &'static str,
    pub width: f32,
    pub is_right: bool,
    /// Sorted by number instead of by text.
    pub by_number: bool,
    /// The value stays as long as the file does not change.
    pub cache: bool,
}

/// One value in an answer: a text, or a text with what it is sorted by.
#[derive(Debug, Deserialize)]
#[serde(untagged)]
pub enum Answer {
    Text(String),
    Number(serde_json::Number),
    Both {
        text: String,
        sort: serde_json::Value,
    },
}

#[derive(Debug, Clone, PartialEq, Default)]
enum Key {
    #[default]
    None,
    Number(f64),
    Text(String),
}

#[derive(Debug, Default)]
struct Value {
    text: SharedString,
    key: Key,
    modified: Option<SystemTime>,
    /// When it was asked. See `Values::round`.
    round: u64,
    /// There was no answer, so it is worth another try.
    failed: bool,
}

impl Value {
    fn new(answer: Option<Answer>, info: &ColumnInfo) -> Self {
        let (text, sort) = match answer {
            None => return Self::default(),
            Some(Answer::Text(text)) => (text, None),
            Some(Answer::Number(number)) => (number.to_string(), None),
            Some(Answer::Both { text, sort }) => (text, Some(sort)),
        };
        let clean = |c: char| if c.is_control() { ' ' } else { c };
        let text: String = text.chars().take(MAX_TEXT).map(clean).collect();
        let sort_text = match &sort {
            Some(serde_json::Value::String(sort)) => sort,
            _ => &text,
        };
        let key = if info.by_number {
            let number = sort.as_ref().and_then(serde_json::Value::as_f64);
            let number = number.or_else(|| sort_text.trim().parse().ok());
            number.map_or(Key::None, Key::Number)
        } else if sort_text.is_empty() {
            Key::None
        } else {
            Key::Text(sort_text.to_lowercase())
        };
        Self {
            text: text.into(),
            key,
            ..Self::default()
        }
    }
}

/// What the plugins said, for all windows.
#[derive(Default)]
pub struct Values {
    known: HashMap<PluginColumn, HashMap<PathBuf, Value>>,
    round: u64,
}

impl Values {
    /// Starts a new round. Values that are not kept are asked again in each one.
    pub fn next_round(&mut self) -> u64 {
        self.round += 1;
        self.round
    }

    pub fn text(&self, column: PluginColumn, path: &Path) -> SharedString {
        let value = self.known.get(&column).and_then(|known| known.get(path));
        value.map(|value| value.text.clone()).unwrap_or_default()
    }

    pub fn compare(&self, column: PluginColumn, a: &Path, b: &Path) -> Ordering {
        let known = self.known.get(&column);
        let key = |path| known.and_then(|known| known.get(path)).map(|v| &v.key);
        let (a, b) = (key(a).unwrap_or(&Key::None), key(b).unwrap_or(&Key::None));
        match (a, b) {
            (Key::Number(a), Key::Number(b)) => a.total_cmp(b),
            (Key::Text(a), Key::Text(b)) => a.cmp(b),
            (Key::None, Key::None) => Ordering::Equal,
            (Key::None, _) => Ordering::Less,
            (_, Key::None) => Ordering::Greater,
            // Left over from when the plugin sorted in another way.
            (Key::Number(_), Key::Text(_)) => Ordering::Less,
            (Key::Text(_), Key::Number(_)) => Ordering::Greater,
        }
    }

    /// Whether the plugin has to be asked.
    pub fn is_missing(
        &self,
        info: &ColumnInfo,
        path: &Path,
        modified: Option<SystemTime>,
        round: u64,
    ) -> bool {
        let known = self.known.get(&info.column);
        known.and_then(|known| known.get(path)).is_none_or(|value| {
            value.modified != modified || ((value.failed || !info.cache) && value.round < round)
        })
    }

    /// `answers` is None when the plugin failed. Then what is known stays.
    pub fn store(
        &mut self,
        info: &ColumnInfo,
        asked: Vec<(PathBuf, Option<SystemTime>)>,
        answers: Option<Vec<Option<Answer>>>,
        round: u64,
    ) {
        let known = self.known.entry(info.column).or_default();
        let failed = answers.is_none();
        let mut answers = answers.into_iter().flatten();
        for (path, modified) in asked {
            let value = known.entry(path).or_default();
            if !failed {
                *value = Value::new(answers.next().flatten(), info);
            }
            value.modified = modified;
            value.round = round;
            value.failed = failed;
        }
    }

    pub fn forget<'a>(&mut self, paths: impl Iterator<Item = &'a PathBuf>) {
        for path in paths {
            for known in self.known.values_mut() {
                known.remove(path);
            }
        }
    }

    pub fn forget_plugin(&mut self, id: &str) {
        self.known.retain(|column, _| column.plugin() != id);
    }

    pub fn tidy(&mut self) {
        if self.known.values().map(HashMap::len).sum::<usize>() > KEPT {
            self.known.clear();
        }
    }
}
