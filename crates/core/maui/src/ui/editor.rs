use super::*;
use crate::{Entity, WeakEntity};
use std::{borrow::Cow, cell::RefCell, rc::Rc};

/// Count user-perceived characters, including combined emoji.
pub fn character_count(value: &str) -> usize {
    value.graphemes(true).count()
}

/// A committed value with a UTF-16 selection, suitable for masks and input filters.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TextEditingValue {
    /// Full editor contents.
    pub text: String,
    /// Selection offsets in UTF-16 code units.
    pub selection: Range<usize>,
}
type Magnifier = Box<dyn Fn(&str, &str) -> crate::AnyElement>;
type EditFilter = Box<dyn Fn(&TextEditingValue, TextEditingValue) -> TextEditingValue>;
type Observer<T> = Rc<dyn Fn(T, &mut App)>;
#[derive(Default)]
pub(super) struct InputRules {
    pub(super) magnifier: Option<Magnifier>,
    pub(super) filter: Option<EditFilter>,
    pub(super) rows: Option<Observer<usize>>,
    pub(super) selection: Option<Observer<Range<usize>>>,
    pub(super) limit: Option<usize>,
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
                // A prefix can join the preceding grapheme. Segment the actual
                // prefix instead of treating an inserted combining mark as a new one.
                let suffix = &original[range.end..];
                let prefix_end = range.start + input.len();
                let prefix = &candidate[..prefix_end];
                let capacity = limit.saturating_sub(character_count(suffix));
                let mut end = prefix
                    .grapheme_indices(true)
                    .nth(capacity)
                    .map_or(prefix.len(), |(i, _)| i)
                    .max(range.start);
                // The last retained cluster may also join the untouched suffix.
                if let Some(next) = prefix[end..].graphemes(true).next() {
                    let extended = end + next.len();
                    let mut joined = prefix[..extended].to_owned();
                    joined.push_str(suffix);
                    if character_count(&joined) <= limit {
                        end = extended;
                    }
                }
                input = Cow::Owned(prefix[range.start..end].to_owned());
            }
        }
        input
    }
}

impl Field {
    pub(super) fn commit_mark(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(range) = self.marked.clone() {
            if self.rules.limit.is_some()
                || self.rules.formatter.is_some()
                || self.rules.filter.is_some()
            {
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
    /// Inspect both the current value and selection in one read.
    pub fn value(&self, cx: &App) -> Option<TextEditingValue> {
        let field = self.current()?;
        let f = field.read(cx);
        Some(TextEditingValue {
            text: f.text.clone(),
            selection: f.units(f.selection()),
        })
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
    /// Build a magnifier around the moving selection handle. The arguments
    /// contain at most four graphemes on either side. Passwords are excluded.
    pub fn magnifier<E: IntoElement>(mut self, build: impl Fn(&str, &str) -> E + 'static) -> Self {
        self.rules.magnifier = Some(Box::new(move |left, right| {
            build(left, right).into_any_element()
        }));
        self
    }
    /// Transform the whole committed value. IME preedit is never filtered.
    pub fn edit_filter(
        mut self,
        filter: impl Fn(&TextEditingValue, TextEditingValue) -> TextEditingValue + 'static,
    ) -> Self {
        self.rules.filter = Some(Box::new(filter));
        self
    }
    /// Report changes in the number of visually wrapped lines, including line breaks.
    pub fn on_line_count(mut self, f: impl Fn(usize, &mut App) + 'static) -> Self {
        self.rules.rows = Some(Rc::new(f));
        self
    }
    /// Observe the displayed selection for pointer, keyboard and IME edits.
    pub fn on_selection_change(mut self, f: impl Fn(Range<usize>, &mut App) + 'static) -> Self {
        self.rules.selection = Some(Rc::new(f));
        self
    }
    /// Allow the host input method to offer suggestions and spellcheck.
    pub fn suggestions(mut self, enabled: bool) -> Self {
        self.configuration.suggestions = enabled;
        self
    }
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

/// Font scaling policy for design systems. The adaptive policy tapers the
/// additional scale continuously above body text, preserving heading hierarchy.
#[derive(Default, Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextScaling {
    /// Follow the supplied system scale exactly.
    #[default]
    Linear,
    /// Protect large headings from growing as quickly as body text.
    Adaptive,
}
impl TextScaling {
    /// Scale a logical font size.
    pub fn scale(self, size: f32, factor: f32) -> f32 {
        if self == Self::Linear || factor <= 1. || size <= 16. {
            size * factor
        } else {
            size + (factor - 1.) * (16. + (size - 16.) * 0.5)
        }
    }
    /// Recover the original size before applying another scope.
    pub fn unscale(self, size: f32, factor: f32) -> f32 {
        if self == Self::Linear || factor <= 1. || size <= 16. * factor {
            size / factor
        } else {
            (size - 8. * (factor - 1.)) / (1. + (factor - 1.) * 0.5)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn input_limits_preserve_suffix_and_grapheme_clusters() {
        let r = InputRules {
            limit: Some(3),
            ..Default::default()
        };
        assert_eq!(r.apply("A!Z", 1..2, "👨‍👦多", false), "👨‍👦");
        assert_eq!(r.apply("abc", 3..3, "\u{301}", false), "\u{301}");
        assert_eq!(r.apply("abc", 3..3, "\u{301}X", false), "\u{301}");
        let r = InputRules {
            limit: Some(2),
            formatter: Some(Box::new(|v| {
                v.chars().filter(char::is_ascii_digit).collect()
            })),
            ..Default::default()
        };
        assert_eq!(r.apply("", 0..0, "a1b23", false), "12");
    }
}
