# Propose a MAUI feature

English · [简体中文](zh/feature-process.md)

For a new API or a change across multiple packages, discuss the scope with maintainers before implementation.

## Describe the use case

Show the application code that is awkward or impossible today. Include a reproducible case, the desired result and why the change belongs in MAUI. Compare alternatives and show how existing applications would migrate.

## Trace the implementation

Identify the core, platform, renderer and host responsibilities. Describe behavior on each affected target, including both X11 and Wayland on Linux. For mobile and external UI work, check the [platform guides](src/SUMMARY.md#platform-support) against the [current implementation](src/extensions.md).

Check event order, focus, keyboard and touch input, accessibility, ownership at native boundaries and late callbacks after a view or window closes. Report allocation, layout and frame time costs when performance matters.

## Verify and document

List shared tests and target-specific checks, unsupported cases and untested devices. Provide a runnable example, both guide chapters and migration steps for applications.
