// Separable frost filter and matte rounded panels. No optical displacement.
precision highp float;
uniform vec2 size;   // pixels of the window
uniform float dpr;   // pixels in a point
uniform int pane_count;
uniform vec4 pane_at[64];
uniform vec3 pane_look[64];
uniform vec3 pane_tint[64];
uniform sampler2D sharp;
uniform sampler2D blurred;

uniform vec2 blur_step;  // between taps, in this picture's uv
out vec4 color_out;

void main() {
#ifdef HALVE
    vec2 uv = gl_FragCoord.xy / floor(size * 0.5), t = 1.0 / size;
    color_out = (texture(sharp, uv + t * vec2(-0.5, -0.5)) + texture(sharp, uv + t * vec2(0.5, -0.5))
               + texture(sharp, uv + t * vec2(-0.5, 0.5)) + texture(sharp, uv + t * vec2(0.5, 0.5))) * 0.25;
#endif
#ifdef BLUR
    vec2 uv = gl_FragCoord.xy / vec2(textureSize(sharp, 0));
    vec3 off = vec3(1.4584295, 3.4039848, 5.3518057), weight = vec3(0.23933733, 0.1394403, 0.052710965);
    vec4 c = texture(sharp, uv) * 0.13702282;
    for (int n = 0; n < 3; n++) c += (texture(sharp, uv + blur_step * off[n]) + texture(sharp, uv - blur_step * off[n])) * weight[n];
    color_out = c;
#endif

#ifdef GLASS
    vec2 uv = gl_FragCoord.xy / size;
    vec2 at = vec2(gl_FragCoord.x, size.y - gl_FragCoord.y);
    vec3 scene = texture(sharp, uv).rgb;
    vec3 frost = texture(blurred, uv).rgb;
    float best = 1e6;
    int id = -1;
    for (int n=0; n<pane_count; ++n) {
        vec4 rect = pane_at[n];
        vec2 h = rect.zw * .5;
        vec2 delta = abs(at - rect.xy - h) - h;
        if (max(delta.x,delta.y) > 1.25) continue;
        float r = min(pane_look[n].x, min(h.x,h.y));
        vec2 q = delta + r;
        float dist = length(max(q,vec2(0.))) + min(max(q.x,q.y),0.) - r;
        if (dist < best) { best = dist; id = n; }
    }
    if (id < 0) { color_out=vec4(scene,1.); return; }
    vec3 tint = pane_tint[id];
    float a = pane_look[id].y;
    float y = clamp((at.y-pane_at[id].y)/pane_at[id].w,0.,1.);
    bool neutral = min(tint.r,min(tint.g,tint.b)) > .85;
    // A light veil over the underlying colours, including the centre.
    vec3 base = mix(frost, tint, neutral ? a*.58 : min(.89, a));
    base += (1.-y)*vec3(.018,.027,.038);
    float border = 1.-smoothstep(.15, max(dpr,1.)+.35, abs(best));
    base = mix(base,vec3(.83,.91,1.), border*.13);
    color_out = vec4(mix(scene,base,1.-smoothstep(-.8,.8,best)),1.);
#endif
}
