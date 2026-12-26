// Harbor's glass. Each panel is a rounded slab: light bends at its rim, colours split a little, and the rim catches light.
struct Panel { float4 rect, tint; float radius, bend, blur, edge; float2 light; float glow, shadow; float4 accent, accent2; float alpha, lens, live, grain; };
cbuffer C : register(b0) { float2 size, origin, screen; float count, time; Panel p[24]; };
Texture2D wall : register(t0); SamplerState smp : register(s0);

// Distance to the rim of a rounded box; negative inside. Corners ease in like a pebble instead of starting abruptly.
float slab(float2 q, float2 b, float r) { float2 d = abs(q) - b + r; float2 m = max(d, 0); float n = pow(pow(m.x, 2.4) + pow(m.y, 2.4), 1 / 2.4); return n + min(max(d.x, d.y), 0) - r; }
float hash(float2 q) { float3 v = frac(float3(q.xyx) * .1031); v += dot(v, v.yzx + 33.33); return frac((v.x + v.y) * v.z); }

static float2 base = 0;      // which screen a panel is on, so each one bends its own wallpaper
float3 look(float2 px, float lod) {
    float2 uv = (px + origin) / screen - base, t = exp2(lod) / screen * .9;
    float3 c = wall.SampleLevel(smp, uv, lod).rgb * .28;
    if (lod < .6) return wall.SampleLevel(smp, uv, lod).rgb;
    [unroll] for (int i = 0; i < 8; i++) { float s, k; sincos(i * .785398 + .3, s, k); c += wall.SampleLevel(smp, uv + float2(k, s) * t * (i % 2 ? 1.5 : .8), lod).rgb * .09; }
    return c;
}

float4 main(float4 pos : SV_Position) : SV_Target {
    float4 o = 0;
    [loop] for (int i = 0; i < (int)count; i++) {
        Panel a = p[i]; float2 b = (a.rect.zw - a.rect.xy) * .5, mid = a.rect.xy + b, q = pos.xy - mid; if (b.x < 1 || b.y < 1) continue;
        float r = min(a.radius, min(b.x, b.y)), d = slab(q, b, r);
        // soft shadow, only outside the slab
        if (a.shadow > 0) { float sd = slab(q - float2(0, a.shadow * .32), b, r); float s = exp(-max(sd, 0) / (a.shadow * .42)) * smoothstep(a.shadow * 1.9, 0, sd) * .34 * a.alpha * smoothstep(-1, 1, d); float3 tube = lerp(a.accent.rgb, a.accent2.rgb, smoothstep(-.8, .8, q.x / b.x * .6 + q.y / b.y * .5)) * a.accent.a; o = float4(tube * s * 1.5, s) + o * (1 - s); }
        float cover = saturate(.5 - d); if (cover <= 0) continue;
        float2 e = float2(1, 0), n = float2(slab(q + e.xy, b, r) - slab(q - e.xy, b, r), slab(q + e.yx, b, r) - slab(q - e.yx, b, r)); n = n / max(length(n), 1e-4);
        float depth = -d, rim = max(a.lens, 1), k = saturate(1 - depth / rim);             // 1 at the rim, 0 in the flat middle
        float curve = 1 - sqrt(saturate(1 - k * k)), away = curve * a.bend;                // the rim is a quarter circle in section, so it bends hardest at the very edge
        float3 c; float al; base = floor((mid + origin) / screen + .05);
        if (a.live > .5) {
            float2 at = pos.xy - n * away - q * a.bend * .0006; float lod = a.blur * (1 - .55 * curve), split = away * lerp(.07, .13, saturate(a.bend / 60 - 1));
            c = split < .4 ? look(at, lod) : float3(look(at + n * split, lod).r, look(at, lod).g, look(at - n * split, lod).b);
            float lum = dot(c, float3(.299, .587, .114)); c = max(lum + (c - lum) * 1.28, 0);                 // livelier colour through the glass
            c = lerp(c, a.tint.rgb, a.tint.a); al = 1;
        } else { c = a.tint.rgb; al = a.tint.a; }
        // light: a fixed sun up and to the left, its bounce opposite, and the pointer
        float2 sun = normalize(float2(-.55, -.83)); float face = dot(n, sun), line_ = exp(-pow(max(depth - .7, 0) / 1.15, 2)), wide = exp(-depth / (rim * .30));
        float spec = (pow(saturate(face), 3) * .95 + pow(saturate(-face), 5) * .55 + .16) * line_ + pow(saturate(face), 2) * wide * .13;
        float2 v = pos.xy - a.light; float near = exp(-dot(v, v) / (2 * 95 * 95)) * a.glow;
        float3 add = spec * a.edge + near * (line_ * 1.1 + .085) * lerp(1, a.accent.rgb, .55) * a.edge;
        add += lerp(a.accent.rgb, a.accent2.rgb, smoothstep(-.8, .8, q.x / b.x * .6 + q.y / b.y * .5)) * a.accent.a * (line_ * .8 + wide * .22);
        if (a.bend > 60) { float ring = exp(-pow((depth - rim * .16) / 1.6, 2)); add += (.5 + .5 * cos(6.283 * (float3(0, .33, .67) + dot(n, float2(.6, .25)) + depth * .03))) * ring * .13; }   // the faint rainbow inside thick glass
        float ad = saturate(max(add.r, max(add.g, add.b)));
        c = c * al * (1 - ad * .55) + add; al = saturate(al + ad * (1 - al));
        c += (hash(pos.xy) - .5) * a.grain * al; c += (hash(pos.xy + 9.1) - .5) / 255;
        float m = cover * a.alpha; o = float4(saturate(c), al) * m + o * (1 - al * m);
    }
    return float4(min(o.rgb, o.a), o.a);
}
