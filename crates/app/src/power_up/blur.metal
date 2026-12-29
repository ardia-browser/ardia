float4 gaussian(texture2d<float> source, float2 uv, float2 stride, float sigma) {
    constexpr sampler pixels(coord::normalized, address::clamp_to_edge, filter::nearest);
    float4 sum = source.sample(pixels, uv);
    if (sigma <= 0.0f || all(stride == 0.0f)) return sum;

    float total = 1.0f;
    int radius = int(ceil(3.0f * sigma));
    for (int i = 1; i <= radius; ++i) {
        float distance = float(i) / sigma;
        float weight = exp(-0.5f * distance * distance);
        float2 offset = float(i) * stride;
        sum += weight * (source.sample(pixels, uv - offset) + source.sample(pixels, uv + offset));
        total += 2.0f * weight;
    }
    return sum / total;
}

fragment float4 blurFragment(GlowVertex in [[stage_in]],
                             texture2d<float> source [[texture(0)]],
                             constant float2 &step [[buffer(0)]],
                             constant float &sigma [[buffer(1)]]) {
    return gaussian(source, in.uv, step, sigma);
}

fragment float4 straightFragment(GlowVertex in [[stage_in]],
                                 texture2d<float> source [[texture(0)]],
                                 constant float2 &step [[buffer(0)]],
                                 constant float &sigma [[buffer(1)]]) {
    float4 sample = gaussian(source, in.uv, step, sigma);
    float3 rgb = sample.a > 1e-5f ? saturate(sample.rgb / sample.a) : float3(0.0f);
    return float4(rgb, saturate(sample.a));
}
