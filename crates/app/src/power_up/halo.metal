fragment float4 haloFragment(
    GlowVertex in [[stage_in]],
    constant float2 &resolution [[buffer(0)]],
    constant int &direction [[buffer(1)]],
    constant float4 *colors [[buffer(2)]],
    constant uchar &dark [[buffer(3)]],
    constant float &time [[buffer(4)]],
    constant float &speed [[buffer(5)]],
    constant float &delay [[buffer(6)]],
    constant float &fadeStart [[buffer(7)]],
    constant float &fadeDuration [[buffer(8)]],
    constant float &inset [[buffer(9)]],
    constant float &cornerRadius [[buffer(10)]]) {
    float t = (time - delay) * speed;
    float envelope = glowEnvelope(t, 0.29f, fadeStart - delay * speed, fadeDuration);
    if (envelope <= 0.0f || inset <= 0.0f) return 0.0f;

    float2 p = (in.uv - 0.5f) * resolution;
    float2 extent = resolution * 0.5f - inset;
    if (min(extent.x, extent.y) <= 0.0f) return 0.0f;
    float radius = clamp(cornerRadius, 0.0f, min(extent.x, extent.y));
    float2 q = abs(p) - extent + radius;
    float sd = length(max(q, 0.0f)) + min(max(q.x, q.y), 0.0f) - radius;
    if (sd <= -2.0f || sd >= inset * 0.94f) return 0.0f;

    float d = max(sd, 0.0f) / inset;
    float bloom = 0.43f * exp(-12.0f * d) + 0.57f * exp(-5.8f * d * d);
    bloom *= smoothstep(-2.0f, 0.0f, sd) * (1.0f - smoothstep(0.65f, 0.94f, d));

    float2 axis = p / extent;
    float2 unit = axis * rsqrt(max(dot(axis, axis), 1e-6f));
    float phase = (direction == 0 ? 2.6f : -2.6f) * t;
    float wave = dot(unit, float2(cos(phase), sin(phase)));
    float4 tint = mix(colors[0], colors[1], saturate(0.5f + 0.5f * wave));
    float shimmer = 0.79f + 0.21f * wave * wave;
    float alpha = saturate(tint.a * envelope * bloom * shimmer * (dark ? 0.48f : 0.32f));
    return float4(saturate(tint.rgb) * alpha, alpha);
}
