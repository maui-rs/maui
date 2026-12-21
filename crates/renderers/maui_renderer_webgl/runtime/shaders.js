// Material tags and three extra vec4s follow scene.rs. Eight attributes
// including the unit corner fit WebGL 1's minimum vertex attribute count.
const vertex = `
precision highp float;
attribute vec2 corner;
attribute vec4 rect, color, material, clip, extra0, extra1, extra2;
uniform vec2 viewport;
varying vec4 local, tint, region, first, second, third, mask;
void main() {
  vec2 p = rect.zw * corner;
  vec2 position = rect.xy + p;
  if (material.x == -6.) {
    position = rect.xy + mat2(extra2.xy, extra2.zw) * p;
  } else {
    position = clamp(position, clip.xy, clip.xy + clip.zw);
    p = position - rect.xy;
  }
  gl_Position = vec4(position / viewport * vec2(2., -2.) + vec2(-1., 1.), 0., 1.);
  local = vec4(p, rect.zw);
  tint = color;
  region = material;
  first = extra0;
  second = extra1;
  third = extra2;
  mask = clip;
}`

const fragment = `
precision highp float;
uniform sampler2D atlas;
uniform vec2 viewport;
varying vec4 local, tint, region, first, second, third, mask;

float sat(float t) {return clamp(t,0.,1.);}
float distanceToRect(vec2 p, vec2 size, vec4 radii) {
  vec2 center = p - size*.5;
  float r = center.y < 0. ? (center.x < 0. ? radii.x : radii.y)
                           : (center.x < 0. ? radii.w : radii.z);
  vec2 q = abs(center) - size*.5 + min(r,min(size.x,size.y)*.5);
  return length(max(q,0.)) + min(max(q.x,q.y),0.) - min(r,min(size.x,size.y)*.5);
}
vec3 srgb(vec3 lab) {
  vec3 v = mat3(1.,1.,1., .39633778,-.10556135,-.08948418, .21580376,-.06385417,-1.29148555)*lab;
  vec3 c = max(mat3(4.07674166,-1.268438,.00419609, -3.30771159,2.6097574,-.70341861, .23096993,-.3413194,1.7076147)*(v*v*v),vec3(0.));
  return mix(12.92*c,1.055*pow(c,vec3(1./2.4))-.055,step(vec3(.0031308),c));
}
vec4 paint(vec2 p) {
  vec4 c=tint;
  if(region.z==1. || region.z==2.) {
    float t=dot(third.xy,p)+third.z;
    c=mix(c,second,third.w==1. ? step(0.,t) : sat(t));
    if(region.z==2.) c.rgb=srgb(c.rgb);
  } else if(region.z==3.) {
    float phase=mod(p.x+p.y,third.y);
    c.a*=sat(.5-(min(phase,third.y-phase)-third.x*.5)*.70710678);
  } else if(region.z==4.) {
    vec2 cell=floor(p/third.x);
    c.a*=mod(cell.x+cell.y,2.);
  }
  return c;
}
float border(vec2 p,vec2 size) {
  vec2 offset=second.wx;
  vec2 innerSize=size-offset-second.yz;
  float d=distanceToRect(p,size,first);
  vec4 inner=max(vec4(0.),first-max(second.wxyz,second));
  float alpha=sat(.5-d);
  if(min(innerSize.x,innerSize.y)>0.)
    alpha*=sat(.5+distanceToRect(p-offset,innerSize,inner));
  if(region.z==1.) {
    vec2 dist=min(p,size-p);
    vec2 width=vec2(p.x<size.x*.5?second.w:second.y,p.y<size.y*.5?second.x:second.z);
    bool horizontal=dist.x*width.y>=dist.y*width.x;
    float w=horizontal?width.y:width.x;
    float len=horizontal?size.x:size.y;
    float along=horizontal?p.x:p.y;
    if(w>0. && len>3.*w){
      float period=(len-2.*w)/max(1.,floor((len-2.*w)/(3.*w)));
      float phase=mod(along-w+period*.5,period)-period*.5;
      alpha*=sat(.5+w-abs(phase));
    }
  }
  return alpha;
}
void main() {
  vec2 p=local.xy, size=local.zw;
  vec4 c=tint;
  float tag=region.x;
  if(tag>=0.) {
    c=texture2D(atlas,(region.xy+p/size*region.zw)/1024.);
    c.a*=tint.a;
  } else if(tag==-1.) {
    c.a*=sat(.5-distanceToRect(p,size,vec4(region.y)));
  } else if(tag==-2.) {
    c=paint(p);
    c.a*=sat(.5-distanceToRect(p,size,first));
  } else if(tag==-3.) {
    c.a*=border(p,size);
  } else if(tag==-4.) {
    float d=distanceToRect(p-second.xy,second.zw,first);
    float coverage=region.z<=0.?sat(.5-d):1.-smoothstep(-region.z,region.z,d);
    if(region.w>0.) coverage=(1.-coverage)*sat(.5-distanceToRect(p,size,third));
    c.a*=coverage;
  } else if(tag==-5.) {
    float k=6.2831853*region.z/(size.y*size.y);
    float wave=.8*region.z;
    float slope=cos(p.x*k)*wave*k;
    float dist=abs(p.y-size.y*.5-sin(p.x*k)*wave)/sqrt(1.+slope*slope);
    c.a*=sat(.5+.5*region.y-dist);
  } else if(tag==-6.) {
    vec2 screen=vec2(gl_FragCoord.x,viewport.y-gl_FragCoord.y);
    if(any(lessThan(screen,mask.xy)) || any(greaterThanEqual(screen,mask.xy+mask.zw))) discard;
    vec4 texel=texture2D(atlas,second.xy+p/size*second.zw);
    if(region.z==2.) c.a*=texel.a;
    else {
      c*=texel;
      if(region.z==1.) c.rgb=vec3(dot(c.rgb,vec3(.2126,.7152,.0722)));
    }
    c.a*=sat(.5-distanceToRect(p,size,first));
  } else if(tag==-7.) {
    c=paint(p+first.xy);
    c.a*=texture2D(atlas,p/size).a;
  }
  gl_FragColor=vec4(c.rgb*c.a,c.a);
}`
