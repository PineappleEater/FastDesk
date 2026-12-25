package com.fastdesk.mobile

import android.content.SharedPreferences
import android.graphics.RuntimeShader
import android.os.Build
import androidx.annotation.RequiresApi
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.RenderEffect
import androidx.compose.ui.graphics.asComposeRenderEffect
import androidx.compose.ui.graphics.graphicsLayer

internal enum class PictureLook(private val zh: String, private val en: String) {
    ORIGINAL("原画", "Original"), SHARPEN("锐化", "Sharpen"), WARM("暖色", "Warm"),
    DARK("深色", "Dark"), VIVID("鲜艳", "Vivid"), MONO("单色", "Mono");

    val title: String get() = words(zh, en)
}

/**
 * The looks of the computer app, made on this device. The computer's own picture stays as it is.
 * The system draws them while it puts the window together, from Android 13.
 */
internal object PictureFilter {
    private const val LOOK = "remote.filter"
    private const val STRENGTH = "remote.filterStrength"
    private const val STANDARD = 0.65f
    val available: Boolean get() = Build.VERSION.SDK_INT >= 33

    var look by mutableStateOf(PictureLook.ORIGINAL)
        private set
    var strength by mutableFloatStateOf(STANDARD)
        private set
    private var made: Triple<PictureLook, Float, RenderEffect>? = null

    fun load(prefs: SharedPreferences) {
        look = PictureLook.entries.getOrElse(prefs.getInt(LOOK, 0)) { PictureLook.ORIGINAL }
        strength = prefs.getFloat(STRENGTH, STANDARD).coerceIn(0.25f, 1f)
    }

    fun choose(prefs: SharedPreferences, look: PictureLook = this.look, strength: Float = this.strength) {
        this.look = look
        this.strength = strength
        prefs.edit().putInt(LOOK, look.ordinal).putFloat(STRENGTH, strength).apply()
    }

    fun effect(): RenderEffect? {
        val (look, strength) = look to strength
        if (Build.VERSION.SDK_INT < 33 || look == PictureLook.ORIGINAL) return null
        made?.let { if (it.first == look && it.second == strength) return it.third }
        return build(look, strength).also { made = Triple(look, strength, it) }
    }

    @RequiresApi(33)
    private fun build(look: PictureLook, strength: Float): RenderEffect {
        val shader = RuntimeShader(SOURCE)
        shader.setIntUniform("look", look.ordinal)
        shader.setFloatUniform("s", strength)
        return android.graphics.RenderEffect.createRuntimeShaderEffect(shader, "content").asComposeRenderEffect()
    }

    /** The numbers are those of `crates/render-mac/objc/metal_window.m`. */
    private const val SOURCE = """
        uniform shader content;
        uniform int look;
        uniform float s;
        const float3 kLuma = float3(0.2126, 0.7152, 0.0722);

        float3 toHsl(float3 c) {
            float mx = max(c.r, max(c.g, c.b));
            float mn = min(c.r, min(c.g, c.b));
            float l = (mx + mn) * 0.5;
            float d = mx - mn;
            if (d < 1e-5) return float3(0.0, 0.0, l);
            float sat = l > 0.5 ? d / max(1e-5, 2.0 - mx - mn) : d / max(1e-5, mx + mn);
            float h;
            if (mx == c.r) h = (c.g - c.b) / d + (c.g < c.b ? 6.0 : 0.0);
            else if (mx == c.g) h = (c.b - c.r) / d + 2.0;
            else h = (c.r - c.g) / d + 4.0;
            return float3(h / 6.0, sat, l);
        }

        float hue(float p, float q, float t) {
            if (t < 0.0) t += 1.0;
            if (t > 1.0) t -= 1.0;
            if (t < 1.0 / 6.0) return p + (q - p) * 6.0 * t;
            if (t < 0.5) return q;
            if (t < 2.0 / 3.0) return p + (q - p) * (2.0 / 3.0 - t) * 6.0;
            return p;
        }

        float3 toRgb(float3 c) {
            if (c.y < 1e-5) return float3(c.z);
            float q = c.z < 0.5 ? c.z * (1.0 + c.y) : c.z + c.y - c.z * c.y;
            float p = 2.0 * c.z - q;
            return float3(hue(p, q, c.x + 1.0 / 3.0), hue(p, q, c.x), hue(p, q, c.x - 1.0 / 3.0));
        }

        // The brightness next to a pixel, or its own beyond the edge of the picture.
        float beside(float2 at, float own) {
            float4 c = float4(content.eval(at));
            return c.a < 0.99 ? own : dot(c.rgb, kLuma);
        }

        half4 main(float2 at) {
            float4 c = float4(content.eval(at));
            if (c.a < 0.01) return half4(0.0);
            float3 rgb = c.rgb / c.a;
            if (look == 1) {
                // Only the brightness, so that small letters get no colored fringes.
                float y = dot(rgb, kLuma);
                float t = beside(at + float2(0.0, -1.0), y);
                float b = beside(at + float2(0.0, 1.0), y);
                float l = beside(at + float2(-1.0, 0.0), y);
                float r = beside(at + float2(1.0, 0.0), y);
                float mn = min(min(min(t, b), min(l, r)), y);
                float mx = max(max(max(t, b), max(l, r)), y);
                float w = sqrt(clamp(min(mn, 1.0 - mx) / max(mx, 1e-4), 0.0, 1.0)) * mix(-0.11, -0.20, s);
                rgb += saturate((y + (t + b + l + r) * w) / (1.0 + 4.0 * w)) - y;
            } else if (look == 2) {
                rgb *= mix(float3(1.0), float3(1.0, 0.895, 0.72), s);
                float glare = mix(1.0, 0.87, s);
                rgb = rgb * glare / (1.0 - (1.0 - glare) * 0.25 * (1.0 - rgb));
            } else if (look == 3) {
                float3 hsl = toHsl(rgb);
                float l = mix(mix(0.145, 0.065, s), mix(0.86, 0.94, s), pow(clamp(1.0 - hsl.z, 0.0, 1.0), mix(1.06, 0.94, s)));
                rgb = toRgb(float3(hsl.x, hsl.y * mix(0.96, 0.88, s), l));
            } else if (look == 4) {
                float inv = 1.0 - dot(rgb, kLuma);
                rgb = saturate(rgb + inv * inv * (0.28 * s) * (0.35 + 0.65 * rgb));
                float mx = max(rgb.r, max(rgb.g, rgb.b));
                float mn = min(rgb.r, min(rgb.g, rgb.b));
                float sat = mx > 1e-4 ? (mx - mn) / mx : 0.0;
                rgb = mix(float3(dot(rgb, kLuma)), rgb, 1.0 + (1.0 - sat) * (0.42 * s));
            } else if (look == 5) {
                float luma = dot(rgb, kLuma);
                float l = mix(luma, smoothstep(0.03, 0.97, luma), 0.35 * s);
                rgb = mix(rgb, float3(l), clamp(0.45 + 0.55 * s, 0.0, 1.0)) * mix(float3(1.0), float3(0.96, 0.935, 0.885), s);
            }
            return half4(half3(saturate(rgb) * c.a), half(c.a));
        }
    """
}

/** Goes around the video before anything enlarges it, so that an enlarged picture stays sharp. */
internal fun Modifier.pictureFilter(): Modifier = graphicsLayer {
    renderEffect = PictureFilter.effect()
    clip = true
}
