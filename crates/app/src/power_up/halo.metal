float perimeterPhase(float2 axis, int edge) {
    float2 local = (edge & 1) ? axis.yx : axis;
    if (edge & 2) local.y = -local.y;
    return atan2(abs(local.x), local.y) / M_PI_F;
}

float ripple(float2 p, float seconds) {
    float2 waves = float2(dot(p, float2(3.1f, 2.4f)), dot(p, float2(-4.2f, 5.3f)));
    waves += seconds * float2(5.6f, -3.8f);
    return saturate(0.5f + 0.29f * sin(waves.x) + 0.18f * cos(waves.y + sin(waves.x)));
}

fragment float4 haloFragment(
    LightPoint point [[stage_in]],
    constant float2 &size [[buffer(0)]],
    constant int &edge [[buffer(1)]],
    constant float4 *inks [[buffer(2)]],
    constant uchar &night [[buffer(3)]],
    constant float &seconds [[buffer(4)]],
    constant float &rate [[buffer(5)]],
    constant float &delay [[buffer(6)]],
    constant float &release [[buffer(7)]],
    constant float &decay [[buffer(8)]],
    constant float &padding [[buffer(9)]],
    constant float &rounding [[buffer(10)]]) {
    float clock = 0.8f * rate * seconds - delay;
    float sweep = 1.25f * (1.0f - exp2(-10.0f * clock));
    float2 halfBar = 0.5f * size - padding;
    if (sweep <= -0.22f || sweep >= 1.22f || any(halfBar <= 0.0f)) return 0.0f;

    float2 offset = (point.uv - 0.5f) * size;
    float unit = size.y * 0.5f;
    float radius = min(rounding * unit / (2.0f * min(halfBar.x, halfBar.y)), min(halfBar.x, halfBar.y));
    float2 corner = abs(offset) - halfBar + radius;
    float distance = abs(length(max(corner, 0.0f)) - radius);
    if (distance >= padding || all(offset == 0.0f)) return 0.0f;

    float arc = feather(abs(perimeterPhase(offset / halfBar, edge) - sweep), 0.22f);
    float shimmer = ripple(offset / unit, seconds);
    float4 tint = mix(inks[0], inks[1], shimmer);
    float rim = arc * feather(distance, unit * 0.025f) * (night ? 0.4f : 1.0f);
    float aura = feather(distance, unit * (0.1f + 0.1f * shimmer))
               * feather(distance, unit * 0.95f * (1.0f - clock));
    float opacity = rim + (night ? 0.1f : 0.12f) * arc * aura;
    float life = saturate((release + decay - clock) / max(decay, 1e-6f));
    return lightPixel(tint.rgb + rim, tint.a * life * saturate(opacity) * feather(distance - 0.9f * padding, 0.1f * padding));
}
