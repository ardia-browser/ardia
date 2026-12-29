float3 glowSRGB(float3 lab) {
    float3 roots = lab.x + lab.y * float3(0.39633778f, -0.10556135f, -0.08948418f)
                          + lab.z * float3(0.21580376f, -0.06385417f, -1.29148555f);
    float3 lms = roots * roots * roots;
    float3 rgb = saturate(float3(
        dot(lms, float3(4.07674166f, -3.30771159f, 0.23096993f)),
        dot(lms, float3(-1.26843800f, 2.60975740f, -0.34131940f)),
        dot(lms, float3(-0.00419609f, -0.70341861f, 1.70761470f))));
    float3 encoded = 1.055f * pow(rgb, float3(1.0f / 2.4f)) - 0.055f;
    return saturate(select(encoded, rgb * 12.92f, rgb <= 0.0031308f));
}

fragment float4 powerUpFragment(
    GlowVertex in [[stage_in]],
    constant int &direction [[buffer(0)]],
    constant int &colorCount [[buffer(1)]],
    constant float4 *colors [[buffer(2)]],
    constant float &time [[buffer(3)]],
    constant float &speed [[buffer(4)]],
    constant float &delay [[buffer(5)]],
    constant float &fadeStart [[buffer(6)]],
    constant float &fadeDuration [[buffer(7)]],
    constant float &origin [[buffer(8)]]) {
    float t = (time - delay) * speed;
    float envelope = glowEnvelope(t, 0.35f, fadeStart, fadeDuration);
    if (envelope <= 0.0f) return 0.0f;

    float x = in.uv.x - saturate(origin);
    float y = direction == 0 ? in.uv.y : 1.0f - in.uv.y;
    float drift = sin(1.35f * t + 3.2f * y);
    float fan = (x - 0.043f * y * drift) / (0.21f + 0.33f * y);
    float core = exp(-1.7f * fan * fan - 2.8f * y * y);
    float wing = abs(fan) - 0.82f;
    float wings = exp(-4.7f * wing * wing - 5.1f * y * y);
    float folds = cos(9.0f * fan + drift) * cos(4.0f * fan - 1.1f * t);
    float light = (0.135f * core + 0.054f * wings) * (0.91f + 0.09f * folds);
    light *= 1.0f - smoothstep(0.64f, 1.0f, y);

    int last = clamp(colorCount, 1, 8) - 1;
    float stop = saturate(0.5f + 0.44f * fan + 0.085f * drift) * float(last);
    int left = int(stop);
    float4 lab = mix(colors[left], colors[min(left + 1, last)], smoothstep(0.0f, 1.0f, fract(stop)));
    float alpha = saturate(envelope * light * lab.a);
    return float4(glowSRGB(lab.xyz) * alpha, alpha);
}
