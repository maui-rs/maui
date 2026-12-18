//! Applications can derive nested refinements using the public MAUI path.

#[derive(Clone, Default, PartialEq, maui::Refineable)]
#[refineable(PartialEq)]
struct Text {
    size: u32,
    weight: u32,
}

#[derive(Clone, Default, PartialEq, maui::Refineable)]
#[refineable(PartialEq)]
struct Label {
    #[refineable]
    text: Text,
    title: maui::SharedString,
}

#[test]
fn nested_refinement_uses_public_paths() {
    let label = Label {
        text: Text {
            size: 14,
            weight: 400,
        },
        title: "MAUI".into(),
    };
    let mut changes = LabelRefinement::default();
    assert!(maui::IsEmpty::is_empty(&changes));
    changes.text.size = Some(18);
    assert!(!maui::IsEmpty::is_empty(&changes));
    let result = maui::Refineable::refined(label, changes);
    assert_eq!(result.text.size, 18);
    assert_eq!(result.text.weight, 400);
    assert_eq!(result.title.as_str(), "MAUI");
}
