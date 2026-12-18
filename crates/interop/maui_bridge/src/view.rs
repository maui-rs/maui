use maui::{Context, IntoElement, ParentElement, Render, SharedString, Window, div};
use maui_protocol::{Batch, DecodeError, NodeId, Operation, WindowId};

/// A mounted text node. The host supplies its confirmed revision and identity.
pub struct BridgeView {
    window: WindowId,
    node: NodeId,
    revision: u64,
    text: SharedString,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UpdateError {
    Decode(DecodeError),
    WrongTarget,
    RevisionConflict,
    UnsupportedOperation,
    EmptyBatch,
}

impl BridgeView {
    pub fn new(window: WindowId, node: NodeId, revision: u64, text: SharedString) -> Self {
        Self {
            window,
            node,
            revision,
            text,
        }
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// Validate every update before committing the last value and notifying the view once.
    pub fn apply(&mut self, batch: &Batch<'_>, cx: &mut Context<Self>) -> Result<u64, UpdateError> {
        if batch.window != self.window {
            return Err(UpdateError::WrongTarget);
        }
        if batch.base_revision != self.revision {
            return Err(UpdateError::RevisionConflict);
        }
        let next = self
            .revision
            .checked_add(1)
            .ok_or(UpdateError::RevisionConflict)?;
        let mut text = None;
        for command in batch.commands() {
            let command = command.map_err(UpdateError::Decode)?;
            if command.node != self.node {
                return Err(UpdateError::WrongTarget);
            }
            let Operation::SetText(value) = command.operation else {
                return Err(UpdateError::UnsupportedOperation);
            };
            text = Some(value);
        }
        self.text = text.ok_or(UpdateError::EmptyBatch)?.to_owned().into();
        self.revision = next;
        cx.notify();
        Ok(next)
    }
}

impl Render for BridgeView {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().child(self.text.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use maui::{AppContext, TestAppContext};

    #[maui::test]
    fn commits_only_a_complete_batch(cx: &mut TestAppContext) {
        let sample = include_bytes!("../../maui_protocol/tests/set_text.bin");
        let batch = Batch::parse(sample).unwrap();
        let view =
            cx.new(|_| BridgeView::new(batch.window, NodeId::new(2).unwrap(), 1, "old".into()));
        let mut invalid = sample.to_vec();
        invalid[32] = 2;
        invalid.splice(56..56, sample[40..56].iter().copied());
        invalid[60] = 3;
        let rejected = Batch::parse(&invalid).unwrap();
        view.update(cx, |view, cx| {
            assert_eq!(view.apply(&rejected, cx), Err(UpdateError::WrongTarget));
            assert_eq!(view.text(), "old");
            assert_eq!(view.revision(), 1);
            assert_eq!(view.apply(&batch, cx), Ok(2));
            assert_eq!(view.text(), "demo.png");
            assert_eq!(view.apply(&batch, cx), Err(UpdateError::RevisionConflict));
        });
    }
}
