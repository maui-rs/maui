//! Apply a frame to a new or reused UIKit accessibility element.
use maui::SemanticNode;
use objc2_core_foundation::{CGPoint, CGRect, CGSize};
use objc2_foundation::NSString;
use objc2_ui_kit::*;

pub(super) fn update_element(el: &UIAccessibilityElement, node: &SemanticNode) {
    el.setAccessibilityLabel(Some(&NSString::from_str(&node.label)));
    el.setAccessibilityValue(Some(&NSString::from_str(&node.value)));
    // Peers survive tree updates. Clear the hint when validation succeeds.
    let hint = (!node.description.is_empty()).then(|| NSString::from_str(&node.description));
    el.setAccessibilityHint(hint.as_deref());
    el.setAccessibilityFrameInContainerSpace(CGRect::new(
        CGPoint::new(node.x, node.y),
        CGSize::new(node.width, node.height),
    ));
    // SAFETY: these trait constants are immutable and available since iOS 3.
    unsafe {
        let role = match node.role {
            "button" => UIAccessibilityTraitButton,
            "link" => UIAccessibilityTraitLink,
            "img" => UIAccessibilityTraitImage,
            "heading" => UIAccessibilityTraitHeader,
            _ if node.actions.contains(&"increment") || node.actions.contains(&"decrement") => {
                UIAccessibilityTraitAdjustable
            }
            _ if node.click || node.focus => UIAccessibilityTraitButton,
            _ => UIAccessibilityTraitStaticText,
        };
        el.setAccessibilityTraits(
            role | if node.selected == Some(true) || node.checked == Some(true) {
                UIAccessibilityTraitSelected
            } else {
                0
            } | if node.disabled {
                UIAccessibilityTraitNotEnabled
            } else {
                0
            },
        );
    }
}
