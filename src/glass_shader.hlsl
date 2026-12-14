cbuffer GlassParams : register(b0) {
    float2 uResolution;
    float2 uMouse;
    float uCornerRadius;
    float uRefraction;
    float uAberration;
    float uBlurPx;
    float uSlideOffsetPx;
    float uIsDark;
    float uDpiScale;
    float uShadowMargin;
};

cbuffer BlurParams : register(b1) {
    float2 uTexelSize;
    float2 uBlurDir;
    float uBlurScale;
    float3 _padBlur;
};

Texture2D uBackdropRaw : register(t0);
Texture2D uBackdropBlur : register(t1);
SamplerState uSampler : register(s0);

struct VSOut {
    float4 pos : SV_Position;
    float2 uv  : TEXCOORD0;
};

VSOut VSMain(uint vid : SV_VertexID) {
    VSOut o;
    float2 uv = float2((vid << 1) & 2, vid & 2);
    o.uv = uv;
    o.pos = float4(uv * float2(2.0, -2.0) + float2(-1.0, 1.0), 0.0, 1.0);
    return o;
}

float4 PSBlur(VSOut input) : SV_Target {
    if (uBlurScale <= 0.01) {
        return float4(uBackdropRaw.SampleLevel(uSampler, input.uv, 0).rgb, 1.0);
    }

    // 9-tap separable Gaussian weights
    static const float weights[5] = { 0.227027, 0.1945946, 0.1216216, 0.054054, 0.016216 };
    float2 stepUv = uBlurDir * uTexelSize * uBlurScale;

    float3 sum = uBackdropRaw.SampleLevel(uSampler, input.uv, 0).rgb * weights[0];
    [unroll]
    for (int i = 1; i < 5; ++i) {
        float2 off = stepUv * (float)i;
        sum += uBackdropRaw.SampleLevel(uSampler, clamp(input.uv + off, 0.001, 0.999), 0).rgb * weights[i];
        sum += uBackdropRaw.SampleLevel(uSampler, clamp(input.uv - off, 0.001, 0.999), 0).rgb * weights[i];
    }
    return float4(sum, 1.0);
}

float sdRoundedBox(float2 p, float2 b, float r) {
    float2 q = abs(p) - b + r;
    return length(max(q, 0.0)) + min(max(q.x, q.y), 0.0) - r;
}

float2 sdRoundedBoxNormal(float2 p, float2 b, float r) {
    float e = 1.0;
    float dx = sdRoundedBox(p + float2(e, 0.0), b, r) - sdRoundedBox(p - float2(e, 0.0), b, r);
    float dy = sdRoundedBox(p + float2(0.0, e), b, r) - sdRoundedBox(p - float2(0.0, e), b, r);
    float2 g = float2(dx, dy);
    float len = length(g);
    return (len > 1e-5) ? (g / len) : float2(0.0, 0.0);
}

float3 boostSaturation(float3 c, float sat) {
    float luma = dot(c, float3(0.2126, 0.7152, 0.0722));
    return lerp(float3(luma, luma, luma), c, sat);
}

float4 PSLiquidGlass(VSOut input) : SV_Target {
    float2 px = input.uv * uResolution;
    float2 center = uResolution * 0.5;
    float2 halfSize = max(center - uShadowMargin, float2(32.0, 32.0));
    float radius = min(uCornerRadius, min(halfSize.x, halfSize.y) - 1.0);

    float2 p = px - center;
    float d = sdRoundedBox(p, halfSize, radius);

    // Soft outer ambient shadow + subtle edge definition hairline outside the glass card
    if (d > 0.5) {
        float shadowDist = d;
        float shadowAlpha = exp(-shadowDist / (9.0 * uDpiScale)) * (uIsDark > 0.5 ? 0.42 : 0.24);
        float hairline = (1.0 - smoothstep(0.5, 2.2 * uDpiScale, d)) * (uIsDark > 0.5 ? 0.08 : 0.14);
        return float4(0.0, 0.0, 0.0, max(shadowAlpha, hairline));
    }

    // Smooth anti-aliased boundary mask (1 inside, 0 outside)
    float aa = saturate(0.5 - d);

    // Physical Liquid Glass bevel profile: flat interior, curved refractive bezel near edges
    float2 n = sdRoundedBoxNormal(p, halfSize, radius);
    float bevelWidth = clamp(radius * 1.55, 22.0 * uDpiScale, 46.0 * uDpiScale);
    float edgeT = saturate(1.0 + d / bevelWidth);
    float lensSlope = pow(edgeT, 2.35);

    // World-locked backdrop UV (accounts for horizontal slide-in offset)
    float2 baseUv = float2(
        (px.x + uSlideOffsetPx) / max(uResolution.x, 1.0),
        px.y / max(uResolution.y, 1.0)
    );

    float refractPx = lensSlope * uRefraction * 44.0 * uDpiScale;
    float2 refractUv = -n * (refractPx / max(uResolution, float2(1.0, 1.0)));

    // Chromatic aberration (RGB dispersion strongest along the beveled glass edge)
    float dispScale = uAberration * 0.55 * lensSlope;
    float2 uvR = clamp(baseUv + refractUv * (1.0 + dispScale), 0.002, 0.998);
    float2 uvG = clamp(baseUv + refractUv, 0.002, 0.998);
    float2 uvB = clamp(baseUv + refractUv * (1.0 - dispScale * 1.15), 0.002, 0.998);

    // Crisp optical clarity near the beveled rim, frosted blur in the body
    float sharpMix = smoothstep(0.55, 0.98, edgeT) * 0.68;

    float3 blurRGB;
    blurRGB.r = uBackdropBlur.SampleLevel(uSampler, uvR, 0).r;
    blurRGB.g = uBackdropBlur.SampleLevel(uSampler, uvG, 0).g;
    blurRGB.b = uBackdropBlur.SampleLevel(uSampler, uvB, 0).b;

    float3 rawRGB;
    rawRGB.r = uBackdropRaw.SampleLevel(uSampler, uvR, 0).r;
    rawRGB.g = uBackdropRaw.SampleLevel(uSampler, uvG, 0).g;
    rawRGB.b = uBackdropRaw.SampleLevel(uSampler, uvB, 0).b;

    float3 refracted = lerp(blurRGB, rawRGB, sharpMix);
    refracted = boostSaturation(refracted, uIsDark > 0.5 ? 1.15 : 1.24);

    // Theme tint (Crystal Ice vs Obsidian Glass)
    float3 tintColor = (uIsDark > 0.5)
        ? float3(0.08, 0.10, 0.14)
        : float3(0.95, 0.97, 1.00);
    float tintStrength = (uIsDark > 0.5)
        ? lerp(0.52, 0.30, edgeT)
        : lerp(0.28, 0.10, edgeT);
    float3 glassCol = lerp(refracted, tintColor, tintStrength);

    // Directional Fresnel specular highlight along top-left & bottom-right glass bevel
    float2 lightDir = normalize(float2(-0.62, -0.78));
    float dirLight = saturate(dot(n, lightDir));
    float rimMask = smoothstep(-3.0 * uDpiScale, 0.0, d);
    float bevelGlow = pow(edgeT, 3.5) * (0.20 + 0.55 * dirLight);
    float backBounce = pow(edgeT, 4.0) * saturate(dot(n, -lightDir)) * 0.25;

    float3 specColor = (uIsDark > 0.5)
        ? float3(0.82, 0.90, 1.00)
        : float3(1.00, 1.00, 1.00);
    glassCol += specColor * (bevelGlow * (uIsDark > 0.5 ? 0.36 : 0.55) + backBounce * 0.35);

    // Top-down soft glass surface sheen + mouse-following subtle specular sheen
    float topSheen = pow(saturate(1.0 - input.uv.y), 2.2) * (uIsDark > 0.5 ? 0.05 : 0.08);
    float mouseDist = length(px - uMouse);
    float mouseSheen = exp(-mouseDist / (190.0 * uDpiScale)) * (uIsDark > 0.5 ? 0.08 : 0.11);
    glassCol += float3(0.92, 0.96, 1.0) * (topSheen + mouseSheen);

    // Crisp 1.2px inner glass rim stroke
    float stroke = smoothstep(-2.0 * uDpiScale, -0.4 * uDpiScale, d) * (1.0 - smoothstep(-0.4 * uDpiScale, 0.4 * uDpiScale, d));
    float strokeStrength = lerp(0.32, 0.78, dirLight) * (uIsDark > 0.5 ? 0.62 : 0.85);
    glassCol = lerp(glassCol, specColor, stroke * strokeStrength);

    // Subtle micro-grain dithering to prevent 8-bit gradient banding
    float grain = frac(sin(dot(px, float2(12.9898, 78.233))) * 43758.5453) - 0.5;
    glassCol = saturate(glassCol + grain / 255.0);

    // Soft shadow blend right on the AA edge
    float shadowEdge = exp(-max(d, 0.0) / (9.0 * uDpiScale)) * (uIsDark > 0.5 ? 0.42 : 0.24);
    float outAlpha = max(aa, shadowEdge);
    float3 premul = glassCol * aa;
    return float4(premul, outAlpha);
}
