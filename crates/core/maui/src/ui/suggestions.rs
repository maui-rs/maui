//! Shared, immutable option data. A query never needs to construct a row.
use crate::{AppContext, Context, ScrollStrategy, SharedString, Task, UniformListScrollHandle};
use std::sync::{Arc, OnceLock};

struct Entry {
    label: SharedString,
    folded: OnceLock<SharedString>,
}
impl Entry {
    fn key(&self) -> &str {
        self.folded.get_or_init(|| {
            if self.label.chars().any(char::is_uppercase) {
                self.label.to_lowercase().into()
            } else {
                self.label.clone()
            }
        })
    }
}

/// Keep this in the application model for large collections. Cloning is O(1).
/// A case-insensitive search computes each visited label's lowercase form once.
#[derive(Clone)]
pub struct Suggestions(Arc<[Entry]>);

impl Suggestions {
    /// Build a shared source from labels in display order.
    pub fn new(labels: impl IntoIterator<Item = impl Into<SharedString>>) -> Self {
        Self(
            labels
                .into_iter()
                .map(|s| Entry {
                    label: s.into(),
                    folded: OnceLock::new(),
                })
                .collect(),
        )
    }

    /// A complete or filtered view on the data. Empty queries share the source
    /// directly. Non-empty queries retain only the indices up to the limit.
    pub fn matching(&self, query: &str, limit: usize) -> SuggestionMatches {
        let indices = (!query.is_empty()).then(|| {
            let key = query.to_lowercase();
            self.0
                .iter()
                .enumerate()
                .filter_map(|(i, item)| item.key().contains(&key).then_some(i))
                .take(limit)
                .collect::<Arc<[usize]>>()
        });
        SuggestionMatches {
            source: self.clone(),
            query: query.to_owned().into(),
            limit,
            indices,
        }
    }

    /// Number of rows before filtering.
    pub fn len(&self) -> usize {
        self.0.len()
    }
    /// Whether there are no rows.
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

impl<I: IntoIterator> From<I> for Suggestions
where
    I::Item: Into<SharedString>,
{
    fn from(labels: I) -> Self {
        Self::new(labels)
    }
}

/// A cheap snapshot suited to a virtualized popup or list.
#[derive(Clone)]
pub struct SuggestionMatches {
    source: Suggestions,
    query: SharedString,
    limit: usize,
    indices: Option<Arc<[usize]>>,
}
impl SuggestionMatches {
    /// Check for a cache hit without comparing the full collection.
    pub fn is_current(&self, source: &Suggestions, query: &str, limit: usize) -> bool {
        self.limit == limit
            && self.query.as_ref() == query
            && Arc::ptr_eq(&source.0, &self.source.0)
    }
    // Avoid an endless notify/rescan loop when a caller recreates an identical
    // collection in render. Retained sources take the constant-time path.
    fn reusable(&self, source: &Suggestions, query: &str, limit: usize) -> bool {
        self.is_current(source, query, limit)
            || (source.len() > SEARCH_CHUNK
                && self.limit == limit
                && self.query.as_ref() == query
                && !query.is_empty()
                && self.source.len() == source.len()
                && self
                    .source
                    .0
                    .iter()
                    .zip(source.0.iter())
                    .all(|(a, b)| a.label == b.label))
    }
    /// Size of the result, respecting the limit.
    pub fn len(&self) -> usize {
        self.indices
            .as_ref()
            .map_or(self.source.len().min(self.limit), |items| items.len())
    }
    /// Whether there are no matching labels.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
    /// The original index, including when two entries have the same label.
    pub fn source_index(&self, index: usize) -> Option<usize> {
        if index >= self.len() {
            return None;
        }
        Some(self.indices.as_ref().map_or(index, |items| items[index]))
    }
    /// A matching label in display order.
    pub fn get(&self, index: usize) -> Option<&SharedString> {
        Some(&self.source.0[self.source_index(index)?].label)
    }
}

const SEARCH_CHUNK: usize = 1024;

struct Pending {
    key: SuggestionMatches,
    _task: Task<()>,
}

/// Interaction state for a virtualized listbox. Highlighting an option does
/// not commit it. The application owns the selection, including cancellation.
#[derive(Default)]
pub struct ListBoxState {
    highlighted: Option<usize>,
    matches: Option<SuggestionMatches>,
    pending: Option<Pending>,
    scroll: UniformListScrollHandle,
}
impl ListBoxState {
    /// Open or move the highlight and scroll only as far as necessary.
    pub fn show(&mut self, index: usize) {
        self.highlighted = Some(index);
        self.scroll.scroll_to_item(index, ScrollStrategy::Nearest);
    }
    /// Hide the popup without changing the committed value.
    pub fn close(&mut self) {
        self.highlighted = None;
        self.matches = None;
        self.pending = None;
    }
    /// The proposed index, or None if the popup is closed.
    pub fn highlighted(&self) -> Option<usize> {
        self.highlighted
    }
    /// Attach to the virtualized rows of the popup.
    pub fn scroll(&self) -> &UniformListScrollHandle {
        &self.scroll
    }
    /// Reuse the current result across cursor blinks, animation and navigation.
    /// No row is matched while the popup is closed.
    /// Large nonempty queries run on the background executor. While waiting,
    /// no old selection is exposed. Keep the source in the view model.
    pub fn options(
        &mut self,
        source: &Suggestions,
        query: &str,
        limit: usize,
        cx: &mut Context<Self>,
    ) -> Option<SuggestionMatches> {
        let index = self.highlighted?;
        if let Some(cached) = &self.matches
            && cached.reusable(source, query, limit)
        {
            return Some(cached.clone());
        }
        if self
            .pending
            .as_ref()
            .is_some_and(|p| p.key.reusable(source, query, limit))
        {
            return None;
        }
        // Dropping the task cancels the previous scan, including its foreground continuation.
        self.pending = None;
        self.matches = None;
        if source.len() > SEARCH_CHUNK && !query.is_empty() && limit > 0 {
            let key = SuggestionMatches {
                source: source.clone(),
                query: query.to_owned().into(),
                limit,
                indices: None,
            };
            let mut result = key.clone();
            #[cfg(target_family = "wasm")]
            let executor = cx.background_executor().clone();
            let scan = cx.background_spawn(async move {
                #[cfg(target_family = "wasm")]
                let mut slice_start = executor.now();
                let needle = result.query.to_lowercase();
                let mut found = Vec::new();
                for (i, item) in result.source.0.iter().enumerate() {
                    if item.key().contains(&needle) {
                        found.push(i);
                        if found.len() == limit {
                            break;
                        }
                    }
                    if (i + 1).is_multiple_of(SEARCH_CHUNK) {
                        // Give single-thread hosts an event-loop turn and native workers
                        // a cancellation point even for a query with no matches.
                        #[cfg(target_family = "wasm")]
                        if executor.now().saturating_duration_since(slice_start)
                            >= std::time::Duration::from_millis(2)
                        {
                            executor.timer(std::time::Duration::from_millis(1)).await;
                            slice_start = executor.now();
                        }
                        #[cfg(not(target_family = "wasm"))]
                        {
                            let mut yielded = false;
                            futures::future::poll_fn(|cx| {
                                if std::mem::replace(&mut yielded, true) {
                                    std::task::Poll::Ready(())
                                } else {
                                    cx.waker().wake_by_ref();
                                    std::task::Poll::Pending
                                }
                            })
                            .await;
                        }
                    }
                }
                result.indices = Some(found.into());
                result
            });
            let task = cx.spawn(async move |this, cx| {
                let result = scan.await;
                let _ = this.update(cx, move |s, cx| {
                    if s.pending.as_ref().is_some_and(|p| {
                        p.key
                            .is_current(&result.source, &result.query, result.limit)
                    }) {
                        s.pending = None;
                        if s.highlighted.is_some_and(|i| i >= result.len()) {
                            s.show(0);
                        }
                        s.matches = Some(result);
                        cx.notify();
                    }
                });
            });
            self.pending = Some(Pending { key, _task: task });
            return None;
        }
        let result = source.matching(query, limit);
        if index >= result.len() && index != 0 {
            self.show(0);
        }
        self.matches = Some(result.clone());
        Some(result)
    }
    /// Whether a background query is in flight.
    pub fn is_searching(&self) -> bool {
        self.pending.is_some()
    }
    /// Handle an unmodified navigation key. Editable inputs keep Home and End
    /// for the caret. Returns true when the event was handled.
    pub fn navigate(&mut self, key: &str, count: usize, page: usize, editable: bool) -> bool {
        let Some(index) = self.highlighted else {
            return false;
        };
        if key == "escape" {
            self.close();
            return true;
        }
        if count == 0 {
            return false;
        }
        let i = index.min(count - 1);
        let next = match key {
            "up" if i == 0 => count - 1,
            "up" => i - 1,
            "down" => (i + 1) % count,
            "pageup" => i.saturating_sub(page),
            "pagedown" => i.saturating_add(page).min(count - 1),
            "home" if !editable => 0,
            "end" if !editable => count - 1,
            _ => return false,
        };
        self.show(next);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[crate::test]
    fn changing_or_closing_a_large_query_cancels_the_old_result(cx: &mut crate::TestAppContext) {
        let data = Suggestions::new((0..100_000).map(|i| format!("Row {i}")));
        let state = cx.new(|_| ListBoxState::default());
        state.update(cx, |s, cx| {
            s.show(0);
            assert!(s.options(&data, "missing", 5, cx).is_none());
            assert!(s.options(&data, "row 99999", 5, cx).is_none());
            assert!(s.is_searching());
            assert!(data.0[0].folded.get().is_none());
        });
        cx.run_until_parked();
        state.update(cx, |s, cx| {
            assert!(!s.is_searching());
            assert_eq!(
                s.options(&data, "row 99999", 5, cx)
                    .unwrap()
                    .source_index(0),
                Some(99999)
            );
            assert!(s.options(&data, "row 99999", 2, cx).is_none());
            s.close();
        });
        cx.run_until_parked();
        state.update(cx, |s, cx| {
            assert!(s.matches.is_none() && !s.is_searching());
            assert!(s.options(&data, "", 3, cx).is_none());
        });
    }
    #[crate::test]
    fn rebuilding_labels_neither_loops_nor_reuses_changed_values(cx: &mut crate::TestAppContext) {
        let labels =
            |last: &'static str| Suggestions::new(std::iter::repeat_n("A", 2048).chain([last]));
        let state = cx.new(|_| ListBoxState::default());
        state.update(cx, |s, cx| {
            s.show(0);
            assert!(s.options(&labels("Z"), "Z", 1, cx).is_none());
        });
        cx.run_until_parked();
        state.update(cx, |s, cx| {
            assert_eq!(
                s.options(&labels("Z"), "Z", 1, cx).unwrap().source_index(0),
                Some(2048)
            );
            assert!(s.options(&labels("X"), "Z", 1, cx).is_none());
        });
        cx.run_until_parked();
        state.update(cx, |s, cx| {
            assert!(s.options(&labels("X"), "Z", 1, cx).unwrap().is_empty())
        });
    }

    #[test]
    fn lazy_matches_share_data_and_stop_at_the_limit() {
        let data = Suggestions::new(["Äpfel", "上海", "CAFÉ", "Äpfel"]);
        let unfiltered = data.matching("", usize::MAX);
        assert!(unfiltered.indices.is_none());
        assert!(data.0.iter().all(|e| e.folded.get().is_none()));
        let page = data.matching("ä", 1);
        assert_eq!(page.get(0).unwrap().as_ref(), "Äpfel");
        assert!(page.get(1).is_none());
        assert!(data.0[1].folded.get().is_none());
        assert!(page.is_current(&data, "ä", 1));
        assert!(!page.is_current(&Suggestions::new(["Äpfel"]), "ä", 1));
        assert_eq!(data.matching("Ä", 2).source_index(1), Some(3));
        assert_eq!(data.matching("海", 3).source_index(0), Some(1));
        assert_eq!(data.matching("café", 3).source_index(0), Some(2));
    }
}
