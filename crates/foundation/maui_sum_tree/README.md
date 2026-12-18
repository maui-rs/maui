# maui_sum_tree

A persistent B-tree stores a summary for each subtree and shares unchanged
branches between snapshots. An editor can use these summaries to find a position
by line number or byte offset without scanning the entire document.

[Explore the MAUI project](https://github.com/rust-maui/maui): Multi-platform App UI for Rust
