#include <metal_stdlib>
using namespace metal;

struct GlowVertex {
    float4 position [[position]];
    float2 uv;
};

vertex GlowVertex fullscreenVertex(uint index [[vertex_id]]) {
    float2 uv = float2(index & 1u, index >> 1u);
    return {float4(uv * float2(2, -2) + float2(-1, 1), 0, 1), uv};
}

float glowEnvelope(float t, float rise, float fadeStart, float duration) {
    if (t <= 0.0f || t >= fadeStart + duration) return 0.0f;
    float progress = saturate((t - fadeStart) / max(duration, 1e-6f));
    float remaining = 0.5f + 0.5f * cos(M_PI_F * progress);
    return smoothstep(0.0f, rise, t) * remaining;
}
