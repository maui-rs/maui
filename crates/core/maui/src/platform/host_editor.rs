//! Text snapshots for hosts that expose a native editor rather than
//! individual IME operations. All offsets are in UTF-16 code units.
use super::PlatformInputHandler;
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Clone, PartialEq, Eq)]
#[doc(hidden)]
pub struct HostEdit {
    pub text: String,
    pub start: usize,
    pub end: usize,
    #[serde(default)]
    pub mark: Option<[usize; 2]>,
}

fn boundary(text: &str, units: usize) -> Option<usize> {
    let mut i = 0;
    for (byte, ch) in text.char_indices() {
        if i == units {
            return Some(byte);
        }
        i += ch.len_utf16();
        if i > units {
            return None;
        }
    }
    (units == i).then_some(text.len())
}

fn change<'a>(old: &str, new: &'a str) -> (std::ops::Range<usize>, &'a str) {
    let prefix = old
        .chars()
        .zip(new.chars())
        .take_while(|(a, b)| a == b)
        .map(|(c, _)| c.len_utf8())
        .sum::<usize>();
    let suffix = old[prefix..]
        .chars()
        .rev()
        .zip(new[prefix..].chars().rev())
        .take_while(|(a, b)| a == b)
        .map(|(c, _)| c.len_utf8())
        .sum::<usize>();
    (
        old[..prefix].encode_utf16().count()..old[..old.len() - suffix].encode_utf16().count(),
        &new[prefix..new.len() - suffix],
    )
}

impl HostEdit {
    pub fn read(handler: &mut PlatformInputHandler) -> Option<Self> {
        let range = handler.selected_text_range(false)?.range;
        let len = handler.text_length_utf16().unwrap_or(u32::MAX as usize);
        let text = handler.text_for_range(0..len, &mut None)?;
        let mark = handler.marked_text_range().map(|r| [r.start, r.end]);
        Some(Self {
            text,
            start: range.start,
            end: range.end,
            mark,
        })
    }

    pub fn apply(&self, handler: &mut PlatformInputHandler) -> bool {
        // A host can deliver the last snapshot before the next frame has
        // installed the new field. The generation alone cannot detect that gap.
        if handler.focus_id().is_some() && !handler.query_accepts_focused_text_input() {
            return false;
        }
        let Some(old) = Self::read(handler) else {
            return false;
        };
        if self.start > self.end
            || boundary(&self.text, self.start).is_none()
            || boundary(&self.text, self.end).is_none()
        {
            return false;
        }
        if self == &old {
            return true;
        }
        if let Some([from, to]) = self.mark {
            let (Some(a), Some(b)) = (boundary(&self.text, from), boundary(&self.text, to)) else {
                return false;
            };
            if a > b {
                return false;
            }
            let suffix = self.text.len() - b;
            let end = if old.text.len() >= a + suffix
                && old.text.starts_with(&self.text[..a])
                && old.text.ends_with(&self.text[b..])
            {
                old.text[..old.text.len() - suffix].encode_utf16().count()
            } else {
                // A keyboard may commit a prefix and start the next preedit
                // in one snapshot. Apply the complete delta before marking
                // the new range, preserving the committed prefix and suffix.
                let (range, replacement) = change(&old.text, &self.text);
                handler.replace_text_in_range(Some(range), replacement);
                to
            };
            let select = self.start.clamp(from, to) - from..self.end.clamp(from, to) - from;
            handler.replace_and_mark_text_in_range(Some(from..end), &self.text[a..b], Some(select));
            if self.start < from || self.end > to {
                handler.set_selected_text_range(self.start..self.end);
            }
        } else {
            if old.text != self.text {
                // Keep the composition alive through its commit. Undo should restore
                // the original selection, never an intermediate IME candidate.
                let (range, replacement) = change(&old.text, &self.text);
                handler.replace_text_in_range(Some(range), replacement);
            } else if old.mark.is_some() {
                handler.unmark_text();
            }
            handler.set_selected_text_range(self.start..self.end);
        }
        true
    }
}

#[test]
fn host_edits_preserve_surrogate_pairs_and_unchanged_suffixes() {
    assert_eq!(boundary("a🦀b", 2), None);
    assert_eq!(boundary("a🦀b", 3), Some(5));
    assert_eq!(change("a🦀b", "a你好b"), (1..3, "你好"));
    assert_eq!(change("🦀abc", "🦀abxc"), (4..4, "x"));
}
