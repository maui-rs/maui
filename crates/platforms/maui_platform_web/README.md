# maui_platform_web

The web backend runs MAUI views in a browser canvas using WebAssembly. It
translates browser events into MAUI input and renders with WebGPU when
available, falling back to WebGL 2. Shared-memory builds run background
work in Web Workers and can fall back to cooperative execution.

[Explore the MAUI project](https://github.com/maui-rs/maui): Multi-platform App UI for Rust
