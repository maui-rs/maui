// GLES devices with fewer than eleven inter-stage variables. Keep all colors
// and dimensions at full precision and keep blur preparation in the vertex stage.
struct CompactQuadVarying {
    @builtin(position) position: vec4<f32>,
    @location(0) @interpolate(flat) border_color: vec4<f32>,
    @location(1) @interpolate(flat) background_color0: vec4<f32>,
    @location(2) @interpolate(flat) background_color1: vec4<f32>,
    @location(3) @interpolate(flat) bounds: vec4<f32>,
    @location(4) @interpolate(flat) corner_radii: vec4<f32>,
    @location(5) @interpolate(flat) border_widths: vec4<f32>,
    @location(6) @interpolate(flat) params_and_flags: vec4<u32>,
}

@vertex
fn vs_compact_quad(@builtin(vertex_index) vertex_id: u32, @builtin(instance_index) instance_id: u32) -> CompactQuadVarying {
    let v = quad_vertex(vertex_id, instance_id);
    // One byte each for the background tag, color space and border style.
    // The fragment shader uses only the simple-primitive bit of the quad ID.
    let flags = v.background_tag | (v.styles.x << 8u) | (v.styles.y << 16u)
        | (v.quad_id & SIMPLE_PRIMITIVE_FLAG);
    return CompactQuadVarying(v.position, v.border_color, v.background_color0, v.background_color1,
        v.bounds, v.corner_radii, v.border_widths, vec4<u32>(bitcast<vec3<u32>>(v.background_params), flags));
}

@fragment
fn fs_compact_quad(input: CompactQuadVarying) -> @location(0) vec4<f32> {
    let flags = input.params_and_flags.w;
    let styles = vec2<u32>((flags >> 8u) & 255u, (flags >> 16u) & 255u);
    return quad_fragment(QuadVarying(input.position, input.border_color, flags & SIMPLE_PRIMITIVE_FLAG,
        input.background_color0, input.background_color1, flags & 255u, input.bounds,
        input.corner_radii, input.border_widths, bitcast<vec3<f32>>(input.params_and_flags.xyz), styles));
}

struct CompactShadowVarying {
    @builtin(position) position: vec4<f32>,
    @location(0) @interpolate(flat) color: vec4<f32>,
    @location(1) @interpolate(flat) id_radius_inset: vec3<u32>,
    @location(2) @interpolate(flat) blur_shape: vec4<f32>,
    @location(3) @interpolate(flat) blur_r1: vec4<f32>,
    @location(4) @interpolate(flat) blur_exponent: vec4<f32>,
    @location(5) @interpolate(flat) blur_scale: vec4<f32>,
    @location(6) @interpolate(flat) shape_bounds: vec4<f32>,
}

@vertex
fn vs_compact_shadow(@builtin(vertex_index) vertex_id: u32, @builtin(instance_index) instance_id: u32) -> CompactShadowVarying {
    let v = shadow_vertex(vertex_id, instance_id);
    return CompactShadowVarying(v.position, v.color, vec3<u32>(instance_id, bitcast<vec2<u32>>(v.blur_radius_and_inset)),
        v.blur_shape, v.blur_r1, v.blur_exponent, v.blur_scale, v.shape_bounds);
}

@fragment
fn fs_compact_shadow(input: CompactShadowVarying) -> @location(0) vec4<f32> {
    var v = ShadowVarying();
    v.position = input.position;
    v.color = input.color;
    v.blur_shape = input.blur_shape;
    v.blur_r1 = input.blur_r1;
    v.blur_exponent = input.blur_exponent;
    v.blur_scale = input.blur_scale;
    v.shape_bounds = input.shape_bounds;
    v.blur_radius_and_inset = bitcast<vec2<f32>>(input.id_radius_inset.yz);
    // Only hard edges need the shape radii, and only inset shadows need
    // the element bounds. Blurred outer shadows require no instance reads.
    if (v.blur_radius_and_inset.x == 0.0 || v.blur_radius_and_inset.y != 0.0) {
        let shadow = load_shadow(input.id_radius_inset.x);
        v.bounds = vec4<f32>(shadow.bounds.origin, shadow.bounds.size);
        v.corner_radii = corners_to_vec4(shadow.corner_radii);
        v.shape_corner_radii = corners_to_vec4(shadow.shape_corner_radii);
    }
    return shadow_fragment(v);
}
