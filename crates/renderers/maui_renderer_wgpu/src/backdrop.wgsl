// Displacement and blur over the scene as it was before this batch.
// Coefficients are uploaded as raw BGRA bytes in an RGBA texture.
struct Filter {
    bounds: vec4<f32>,
    clip: vec4<f32>,
    params: vec4<f32>,
    flags: vec4<f32>,
}
@group(0) @binding(0) var source: texture_2d<f32>;
@group(0) @binding(1) var field: texture_2d<f32>;
@group(0) @binding(2) var linear_sampler: sampler;
@group(0) @binding(3) var<uniform> filter_data: Filter;

@vertex
fn vs_main(@builtin(vertex_index) i:u32) -> @builtin(position) vec4<f32> {
    let viewport=filter_data.flags.yz;
    let t=vec2<f32>(f32(i & 1u),f32(i >> 1u));
    let clip=filter_data.clip;
    let rect=select(clip,vec4<f32>(0.,0.,viewport),filter_data.flags.x>0.);
    let p=(rect.xy+t*rect.zw)/viewport;
    return vec4<f32>(p*vec2<f32>(2.,-2.)+vec2<f32>(-1.,1.),0.,1.);
}

@fragment
fn fs_main(@builtin(position) p:vec4<f32>) -> @location(0) vec4<f32> {
    let pixel=1./filter_data.flags.yz;
    let uv=p.xy*pixel;
    let base=textureSampleLevel(source,linear_sampler,uv,0.);
    let clip=filter_data.clip;
    if (any(p.xy<clip.xy) || any(p.xy>=clip.xy+clip.zw)) {return base;}
    let rect=filter_data.bounds;
    let m=textureSampleLevel(field,linear_sampler,(p.xy-rect.xy)/rect.zw,0.).bgra;
    if (m.a<=0.) {return base;}
    let props=filter_data.params;
    let displacement=(m.rg*255.-128.)*(props.x/127.)*pixel;
    let center=uv+displacement;
    var c=textureSampleLevel(source,linear_sampler,center,0.);
    let blur=m.b*props.y;
    if (blur>0.75) {
        // Golden-angle disk with a soft falloff. An explicit mip level works in divergent branches.
        var direction=vec2<f32>(1.,0.);
        var weights=1.;
        for (var i=1; i<=32; i++) {
            let f=f32(i)/33.;
            let w=1.-0.8*f;
            direction=vec2<f32>(-0.7373689*direction.x-0.6754903*direction.y,
                0.6754903*direction.x-0.7373689*direction.y);
            c+=w*textureSampleLevel(source,linear_sampler,center+direction*sqrt(f)*blur*pixel,0.);
            weights+=w;
        }
        c/=weights;
    }
    if (props.z>0. && dot(displacement,displacement)>0.) {
        let shift=displacement*props.z;
        let k=1./(1.+blur);
        c.r=mix(c.r,textureSampleLevel(source,linear_sampler,center+shift,0.).r,k);
        c.b=mix(c.b,textureSampleLevel(source,linear_sampler,center-shift,0.).b,k);
    }
    return mix(base,c,m.a*props.w);
}
