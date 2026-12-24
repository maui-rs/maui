use super::*;
use crate::{Entity, WeakEntity};
use std::{borrow::Cow, cell::RefCell, rc::Rc};

/// Count user-perceived characters, including combined emoji.
pub fn character_count(value: &str) -> usize {
    value.graphemes(true).count()
}

#[derive(Default)]
pub(super) struct InputRules {
    limit: Option<usize>,
    formatter: Option<Box<dyn Fn(&str) -> String>>,
}

impl InputRules {
    pub(super) fn apply<'a>(
        &self,
        original: &str,
        range: Range<usize>,
        text: &'a str,
        multiline: bool,
    ) -> Cow<'a, str> {
        let mut input = normalize(text, multiline);
        if let Some(format) = &self.formatter {
            input = Cow::Owned(normalize(&format(&input), multiline).into_owned());
        }
        if let Some(limit) = self.limit {
            // Preserve the text outside the replaced range. Count the joined text
            // so a combining mark or a ZWJ sequence can complete the last character.
            let mut candidate = original.to_owned();
            candidate.replace_range(range.clone(), &input);
            if character_count(&candidate) > limit {
                let remaining = limit.saturating_sub(
                    character_count(&original[..range.start])
                        + character_count(&original[range.end..]),
                );
                input = Cow::Owned(input.graphemes(true).take(remaining).collect());
            }
        }
        input
    }
}

impl Field {
    pub(super) fn commit_mark(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(range) = self.marked.clone() {
            if self.rules.limit.is_some() || self.rules.formatter.is_some() {
                let text = self.text[range.clone()].to_owned();
                self.replace_text_in_range(Some(self.units(range)), &text, window, cx);
            }
            self.marked = None;
        }
    }
}

/// A handle to the mounted editor. It never extends the lifetime of the field.
#[derive(Clone, Default)]
pub struct TextController(Rc<RefCell<Option<WeakEntity<Field>>>>);
impl TextController {
    pub(super) fn bind(&self, field: &Entity<Field>) {
        *self.0.borrow_mut() = Some(field.downgrade());
    }
    fn current(&self) -> Option<Entity<Field>> {
        self.0.borrow().as_ref()?.upgrade()
    }
    /// Selected range in UTF-16 units, matching the platform input API.
    pub fn selection(&self, cx: &App) -> Option<Range<usize>> {
        let f = self.current()?;
        let field = f.read(cx);
        Some(field.units(field.selection()))
    }
    /// Move the caret or select a range, clamping to valid text boundaries.
    pub fn select(&self, range: Range<usize>, w: &mut Window, cx: &mut App) {
        if let Some(f) = self.current() {
            f.update(cx, |s, cx| {
                s.commit_mark(w, cx);
                let r = s.bytes(range);
                s.anchor = r.start;
                s.cursor = r.end;
                s.selection_changed(w, cx);
            });
        }
    }
    /// Replace the value through the normal input, undo and validation path.
    pub fn set_text(&self, text: &str, w: &mut Window, cx: &mut App) {
        if let Some(f) = self.current() {
            f.update(cx, |s, cx| {
                s.replace_text_in_range(Some(s.units(0..s.text.len())), text, w, cx)
            });
        }
    }
    /// Clear the field.
    pub fn clear(&self, w: &mut Window, cx: &mut App) {
        self.set_text("", w, cx);
    }
}

impl TextField {
    /// Attach an editing handle to this field.
    pub fn controller(mut self, controller: &TextController) -> Self {
        self.controller = Some(controller.clone());
        self
    }
    /// Format inserted text on commit, including paste and IME input.
    pub fn formatter(mut self, format: impl Fn(&str) -> String + 'static) -> Self {
        self.rules.formatter = Some(Box::new(format));
        self
    }
    /// Limit committed text by extended grapheme clusters.
    pub fn max_length(mut self, limit: usize) -> Self {
        self.rules.limit = Some(limit);
        self
    }
    /// Suggest a semantic autofill purpose to supporting platform editors.
    pub fn autofill(mut self, hint: &'static str) -> Self {
        self.configuration.autofill = Some(hint);
        self
    }
    /// Count the current user-perceived characters.
    pub fn character_count(&self) -> usize {
        character_count(&self.value)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn input_limits_preserve_suffix_and_grapheme_clusters() {
        let r = InputRules {
            limit: Some(3),
            formatter: None,
        };
        assert_eq!(r.apply("A!Z", 1..2, "👨‍👦多", false), "👨‍👦");
        assert_eq!(r.apply("abc", 3..3, "\u{301}", false), "\u{301}");
        let r = InputRules {
            limit: Some(2),
            formatter: Some(Box::new(|v| {
                v.chars().filter(char::is_ascii_digit).collect()
            })),
        };
        assert_eq!(r.apply("", 0..0, "a1b23", false), "12");
    }
}
