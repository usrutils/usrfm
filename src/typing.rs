// SPDX-FileCopyrightText: 2026 Arne K.
// SPDX-License-Identifier: EUPL-1.2

//! Jumping to a name by typing its first letters.

use std::time::{Duration, Instant};

/// A longer break starts a new word.
pub const BREAK: Duration = Duration::from_millis(1200);

#[derive(Default)]
pub struct Typing {
    text: String,
    last: Option<Instant>,
}

impl Typing {
    /// Whether the next letter belongs to the word.
    pub fn is_going_on(&self, now: Instant) -> bool {
        self.last.is_some_and(|last| now - last < BREAK)
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn stop(&mut self) {
        *self = Self::default();
    }

    /// Adds typed text and finds the name it means. `current` is the selected name.
    pub fn add<'a>(
        &mut self,
        typed: &str,
        now: Instant,
        current: Option<usize>,
        names: impl Iterator<Item = &'a str>,
    ) -> Option<usize> {
        if !self.is_going_on(now) {
            self.text.clear();
        }
        self.last = Some(now);
        self.text += &typed.to_lowercase();
        let names: Vec<String> = names.map(str::to_lowercase).collect();
        let current = current.unwrap_or(names.len());
        let starting = |text: &str, from: usize| {
            let after = (from..names.len()).chain(0..from.min(names.len()));
            after.into_iter().find(|&ix| names[ix].starts_with(text))
        };
        // A longer word may still fit the selected name, a new one looks behind it.
        let is_first = self.text.chars().count() == 1;
        let from = current + usize::from(is_first && current < names.len());
        starting(&self.text, from)
            .or_else(|| {
                // The same letter again and again goes through all its names.
                let letter = self.text.chars().next()?;
                let is_same = self.text.chars().all(|c| c == letter);
                is_same
                    .then(|| starting(&letter.to_string(), current + 1))
                    .flatten()
            })
            .or_else(|| names.iter().position(|name| name.contains(&self.text)))
    }
}

/// The text of a key press, unless it is a shortcut.
pub fn typed(keystroke: &gpui::Keystroke) -> Option<&str> {
    let held = &keystroke.modifiers;
    if held.control || held.alt || held.platform || held.function {
        return None;
    }
    let text = keystroke.key_char.as_deref()?;
    (!text.is_empty() && !text.chars().any(char::is_control)).then_some(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    const NAMES: [&str; 6] = ["Documents", "nano", "nemo", "nemo-2", "notes.txt", "x nemo"];

    fn word(typing: &mut Typing, text: &str, mut current: Option<usize>, now: Instant) -> usize {
        for letter in text.chars() {
            let found = typing.add(&letter.to_string(), now, current, NAMES.into_iter());
            current = found.or(current);
        }
        current.unwrap()
    }

    #[test]
    fn finds_names_while_typing() {
        let now = Instant::now();
        let mut typing = Typing::default();
        assert_eq!(word(&mut typing, "nem", None, now), 2);
        // Goes on with the same word.
        assert_eq!(word(&mut typing, "o-", Some(2), now), 3);
        // After a break a new word starts.
        let later = now + BREAK * 2;
        assert_eq!(word(&mut typing, "D", Some(3), later), 0);
    }

    #[test]
    fn same_letter_goes_through_its_names() {
        let mut typing = Typing::default();
        let now = Instant::now();
        assert_eq!(word(&mut typing, "n", Some(1), now), 2);
        assert_eq!(word(&mut typing, "n", Some(2), now), 3);
        assert_eq!(word(&mut typing, "nn", Some(3), now), 1);
    }

    #[test]
    fn falls_back_to_the_middle_of_a_name() {
        let mut typing = Typing::default();
        assert_eq!(word(&mut typing, "txt", None, Instant::now()), 4);
        let now = Instant::now() + BREAK * 2;
        assert_eq!(typing.add("q", now, None, NAMES.into_iter()), None);
    }
}
