#!/usr/bin/env python3
"""facet-shader — Zero-bloat Godot 4 (.gdshader), Unity (HLSL/ShaderLab), and WebGPU (WGSL) Shader Generator."""
import argparse
import json
from pathlib import Path

SHADERS = {
    "charging_glow_ring": {
        "desc": "Animated circular progress / battery charging ring with soft glow",
        "godot": """shader_type canvas_item;
uniform float progress : hint_range(0.0, 1.0) = 0.82;
uniform vec4 ring_color : source_color = vec4(0.18, 0.84, 0.45, 1.0);
uniform vec4 track_color : source_color = vec4(0.10, 0.14, 0.20, 1.0);
uniform float thickness : hint_range(0.01, 0.2) = 0.06;
void fragment() {
    vec2 p = UV - 0.5;
    float d = length(p);
    float mask = smoothstep(thickness * 0.55, thickness * 0.35, abs(d - 0.42));
    float ang = (d > 1e-4) ? fract(atan(p.x, -p.y) / 6.2831853 + 1.0) : 0.0;
    float filled = step(ang, progress);
    float pulse = 0.85 + 0.15 * sin(TIME * 3.0);
    vec4 col = mix(track_color, ring_color * pulse, filled);
    float glow = exp(-abs(d - 0.42) * 32.0) * filled * 0.45;
    COLOR = vec4(col.rgb + ring_color.rgb * glow, max(mask, glow * 0.8));
}
""",
        "unity": """Shader "facetpp/ChargingGlowRing" {
    Properties {
        _Progress ("Progress", Range(0,1)) = 0.82
        _RingColor ("Ring Color", Color) = (0.18,0.84,0.45,1)
        _TrackColor ("Track Color", Color) = (0.10,0.14,0.20,1)
        _Thickness ("Thickness", Range(0.01,0.2)) = 0.06
    }
    SubShader {
        Tags { "Queue"="Transparent" "RenderType"="Transparent" }
        Blend SrcAlpha OneMinusSrcAlpha
        ZWrite Off
        Pass {
            CGPROGRAM
            #pragma vertex vert
            #pragma fragment frag
            #include "UnityCG.cginc"
            struct v2f { float4 pos : SV_POSITION; float2 uv : TEXCOORD0; };
            float _Progress, _Thickness;
            fixed4 _RingColor, _TrackColor;
            v2f vert(appdata_base v) { v2f o; o.pos = UnityObjectToClipPos(v.vertex); o.uv = v.texcoord; return o; }
            fixed4 frag(v2f i) : SV_Target {
                float2 p = i.uv - 0.5;
                float d = length(p);
                float mask = smoothstep(_Thickness*0.55, _Thickness*0.35, abs(d - 0.42));
                float ang = (d > 1e-4) ? frac(atan2(p.x, -p.y) / 6.2831853 + 1.0) : 0.0;
                float filled = step(ang, _Progress);
                float pulse = 0.85 + 0.15 * sin(_Time.y * 3.0);
                fixed3 rgb = lerp(_TrackColor.rgb, _RingColor.rgb * pulse, filled);
                float glow = exp(-abs(d - 0.42) * 32.0) * filled * 0.45;
                return fixed4(rgb + _RingColor.rgb * glow, max(mask, glow * 0.8));
            }
            ENDCG
        }
    }
}
""",
        "wgsl": """struct Params { progress: f32, time: f32, thickness: f32, _pad: f32 };
@group(0) @binding(0) var<uniform> p: Params;
@fragment fn fs_main(@location(0) uv: vec2<f32>) -> @location(0) vec4<f32> {
    let q = uv - vec2<f32>(0.5, 0.5);
    let d = length(q);
    let mask = smoothstep(p.thickness * 0.55, p.thickness * 0.35, abs(d - 0.42));
    let ang = select(0.0, fract(atan2(q.x, -q.y) / 6.2831853 + 1.0), d > 1e-4);
    let filled = select(0.0, 1.0, ang <= p.progress);
    let ring = vec3<f32>(0.18, 0.84, 0.45) * (0.85 + 0.15 * sin(p.time * 3.0));
    let rgb = mix(vec3<f32>(0.10, 0.14, 0.20), ring, filled);
    let glow = exp(-abs(d - 0.42) * 32.0) * filled * 0.45;
    return vec4<f32>(rgb + ring * glow, max(mask, glow * 0.8));
}
""",
    },
    "hologram": {
        "desc": "Cheap scanline Fresnel hologram (no expensive blur/refraction)",
        "godot": """shader_type spatial;
render_mode unshaded, blend_add, depth_draw_never, cull_back;
uniform vec4 holo_color : source_color = vec4(0.22, 0.74, 0.98, 1.0);
uniform float scan_speed = 4.0;
void fragment() {
    float fres = pow(max(1e-4, 1.0 - clamp(abs(dot(NORMAL, VIEW)), 0.0, 1.0)), 2.5);
    float scan = 0.6 + 0.4 * sin(FRAGCOORD.y * 0.35 - TIME * scan_speed * 6.0);
    ALBEDO = holo_color.rgb * (0.4 + 1.6 * fres) * scan;
    ALPHA = clamp(0.18 + 0.78 * fres, 0.0, 1.0) * scan;
}
""",
        "unity": """Shader "facetpp/Hologram" {
    Properties { _Color ("Color", Color) = (0.22,0.74,0.98,1) _Speed ("Scan Speed", Float) = 4.0 }
    SubShader {
        Tags { "Queue"="Transparent" "RenderType"="Transparent" }
        Blend SrcAlpha One ZWrite Off
        Pass {
            CGPROGRAM
            #pragma vertex vert
            #pragma fragment frag
            #include "UnityCG.cginc"
            struct v2f { float4 pos : SV_POSITION; float3 n : TEXCOORD0; float3 v : TEXCOORD1; };
            fixed4 _Color; float _Speed;
            v2f vert(appdata_base v) {
                v2f o; o.pos = UnityObjectToClipPos(v.vertex);
                o.n = UnityObjectToWorldNormal(v.normal);
                o.v = normalize(WorldSpaceViewDir(v.vertex));
                return o;
            }
            fixed4 frag(v2f i) : SV_Target {
                float fres = pow(max(1e-4, 1.0 - saturate(abs(dot(normalize(i.n), i.v)))), 2.5);
                float scan = 0.6 + 0.4 * sin(i.pos.y * 0.35 - _Time.y * _Speed * 6.0);
                return fixed4(_Color.rgb * (0.4 + 1.6 * fres) * scan, saturate(0.18 + 0.78 * fres) * scan);
            }
            ENDCG
        }
    }
}
""",
        "wgsl": """struct Params { time: f32, speed: f32, _p0: f32, _p1: f32 };
@group(0) @binding(0) var<uniform> u: Params;
@fragment fn fs_main(@location(0) n: vec3<f32>, @location(1) v: vec3<f32>, @builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    let fres = pow(max(1e-4, 1.0 - clamp(abs(dot(normalize(n), normalize(v))), 0.0, 1.0)), 2.5);
    let scan = 0.6 + 0.4 * sin(pos.y * 0.35 - u.time * u.speed * 6.0);
    let col = vec3<f32>(0.22, 0.74, 0.98) * (0.4 + 1.6 * fres) * scan;
    return vec4<f32>(col, clamp(0.18 + 0.78 * fres, 0.0, 1.0) * scan);
}
""",
    },
    "dissolve_burn": {
        "desc": "Glowing ember dissolve for breakable props, deaths & teleports",
        "godot": """shader_type spatial;
uniform vec4 base_color : source_color = vec4(0.35, 0.36, 0.38, 1.0);
uniform vec4 edge_color : source_color = vec4(1.0, 0.42, 0.08, 1.0);
uniform float amount : hint_range(0.0, 1.0) = 0.35;
float hash21(vec2 p) { return fract(sin(dot(p, vec2(127.1, 311.7))) * 43758.5453); }
void fragment() {
    float n = hash21(floor(UV * 64.0));
    if (n < amount) { discard; }
    float rim = smoothstep(amount + 0.08, amount, n);
    ALBEDO = base_color.rgb;
    EMISSION = edge_color.rgb * rim * 3.5;
    ROUGHNESS = 0.72;
}
""",
        "unity": """Shader "facetpp/DissolveBurn" {
    Properties { _Color ("Base", Color) = (0.35,0.36,0.38,1) _Edge ("Ember", Color) = (1,0.42,0.08,1) _Amount ("Amount", Range(0,1)) = 0.35 }
    SubShader {
        Tags { "RenderType"="Opaque" }
        CGPROGRAM
        #pragma surface surf Standard
        struct Input { float2 uv_MainTex; };
        fixed4 _Color, _Edge; float _Amount;
        float hash21(float2 p) { return frac(sin(dot(p, float2(127.1, 311.7))) * 43758.5453); }
        void surf(Input IN, inout SurfaceOutputStandard o) {
            float n = hash21(floor(IN.uv_MainTex * 64.0));
            clip(n - _Amount);
            float rim = smoothstep(_Amount + 0.08, _Amount, n);
            o.Albedo = _Color.rgb;
            o.Emission = _Edge.rgb * rim * 3.5;
            o.Smoothness = 0.28;
        }
        ENDCG
    }
}
""",
        "wgsl": """struct Params { amount: f32, _a: f32, _b: f32, _c: f32 };
@group(0) @binding(0) var<uniform> p: Params;
fn hash21(q: vec2<f32>) -> f32 { return fract(sin(dot(q, vec2<f32>(127.1, 311.7))) * 43758.5453); }
@fragment fn fs_main(@location(0) uv: vec2<f32>) -> @location(0) vec4<f32> {
    let n = hash21(floor(uv * 64.0));
    if (n < p.amount) { discard; }
    let rim = smoothstep(p.amount + 0.08, p.amount, n);
    let rgb = vec3<f32>(0.35, 0.36, 0.38) + vec3<f32>(1.0, 0.42, 0.08) * rim * 3.5;
    return vec4<f32>(rgb, 1.0);
}
""",
    },
    "water_ripples": {
        "desc": "iGPU-friendly scrolling dual-wave stylized water surface",
        "godot": """shader_type spatial;
uniform vec4 shallow : source_color = vec4(0.08, 0.45, 0.56, 0.85);
uniform vec4 deep : source_color = vec4(0.03, 0.14, 0.24, 0.96);
void vertex() {
    VERTEX.y += sin(VERTEX.x * 1.4 + TIME * 2.0) * 0.08 + cos(VERTEX.z * 1.7 + TIME * 1.6) * 0.06;
}
void fragment() {
    float w = 0.5 + 0.5 * sin(UV.x * 24.0 + TIME * 2.0) * cos(UV.y * 20.0 - TIME * 1.7);
    ALBEDO = mix(deep.rgb, shallow.rgb, w);
    ROUGHNESS = 0.14;
    METALLIC = 0.08;
    ALPHA = mix(deep.a, shallow.a, w);
}
""",
        "unity": """Shader "facetpp/WaterRipples" {
    Properties { _Shallow ("Shallow", Color) = (0.08,0.45,0.56,0.85) _Deep ("Deep", Color) = (0.03,0.14,0.24,0.96) }
    SubShader {
        Tags { "Queue"="Transparent" "RenderType"="Transparent" }
        CGPROGRAM
        #pragma surface surf Standard alpha vertex:vert
        struct Input { float2 uv_MainTex; };
        fixed4 _Shallow, _Deep;
        void vert(inout appdata_full v) {
            v.vertex.y += sin(v.vertex.x * 1.4 + _Time.y * 2.0) * 0.08 + cos(v.vertex.z * 1.7 + _Time.y * 1.6) * 0.06;
        }
        void surf(Input IN, inout SurfaceOutputStandard o) {
            float w = 0.5 + 0.5 * sin(IN.uv_MainTex.x * 24.0 + _Time.y * 2.0) * cos(IN.uv_MainTex.y * 20.0 - _Time.y * 1.7);
            o.Albedo = lerp(_Deep.rgb, _Shallow.rgb, w);
            o.Smoothness = 0.86;
            o.Alpha = lerp(_Deep.a, _Shallow.a, w);
        }
        ENDCG
    }
}
""",
        "wgsl": """struct Params { time: f32, _a: f32, _b: f32, _c: f32 };
@group(0) @binding(0) var<uniform> p: Params;
@fragment fn fs_main(@location(0) uv: vec2<f32>) -> @location(0) vec4<f32> {
    let w = 0.5 + 0.5 * sin(uv.x * 24.0 + p.time * 2.0) * cos(uv.y * 20.0 - p.time * 1.7);
    let col = mix(vec3<f32>(0.03, 0.14, 0.24), vec3<f32>(0.08, 0.45, 0.56), w);
    return vec4<f32>(col, mix(0.96, 0.85, w));
}
""",
    },
    "crt_scanline": {
        "desc": "Retro arcade CRT scanlines + soft vignette (single-pass canvas)",
        "godot": """shader_type canvas_item;
uniform sampler2D screen_tex : hint_screen_texture, filter_linear;
uniform float scan_strength : hint_range(0.0, 0.5) = 0.18;
void fragment() {
    vec2 uv = SCREEN_UV;
    vec3 col = texture(screen_tex, uv).rgb;
    float scan = 1.0 - scan_strength * (0.5 + 0.5 * sin(uv.y * 900.0));
    float vig = 1.0 - smoothstep(0.45, 0.92, length(uv - 0.5) * 1.45);
    COLOR = vec4(col * scan * (0.65 + 0.35 * vig), 1.0);
}
""",
        "unity": """Shader "facetpp/CRTScanline" {
    Properties { _MainTex ("Tex", 2D) = "white" {} _Scan ("Strength", Range(0,0.5)) = 0.18 }
    SubShader {
        Pass {
            CGPROGRAM
            #pragma vertex vert_img
            #pragma fragment frag
            #include "UnityCG.cginc"
            sampler2D _MainTex; float _Scan;
            fixed4 frag(v2f_img i) : SV_Target {
                fixed3 col = tex2D(_MainTex, i.uv).rgb;
                float scan = 1.0 - _Scan * (0.5 + 0.5 * sin(i.uv.y * 900.0));
                float vig = 1.0 - smoothstep(0.45, 0.92, length(i.uv - 0.5) * 1.45);
                return fixed4(col * scan * (0.65 + 0.35 * vig), 1.0);
            }
            ENDCG
        }
    }
}
""",
        "wgsl": """@fragment fn fs_main(@location(0) uv: vec2<f32>) -> @location(0) vec4<f32> {
    let scan = 1.0 - 0.18 * (0.5 + 0.5 * sin(uv.y * 900.0));
    let vig = 1.0 - smoothstep(0.45, 0.92, length(uv - vec2<f32>(0.5, 0.5)) * 1.45);
    return vec4<f32>(vec3<f32>(scan * (0.65 + 0.35 * vig)), 1.0);
}
""",
    },
    "outline_toon": {
        "desc": "Crisp quantized cel/toon shading (anime, indie, mascots)",
        "godot": """shader_type spatial;
uniform vec4 albedo_color : source_color = vec4(0.95, 0.85, 0.72, 1.0);
uniform int bands = 3;
void light() {
    float ndl = max(dot(NORMAL, LIGHT), 0.0) * ATTENUATION;
    float q = floor(ndl * float(bands) + 0.35) / float(bands);
    DIFFUSE_LIGHT += ALBEDO * LIGHT_COLOR * q;
}
void fragment() { ALBEDO = albedo_color.rgb; ROUGHNESS = 0.85; }
""",
        "unity": """Shader "facetpp/ToonBands" {
    Properties { _Color ("Color", Color) = (0.95,0.85,0.72,1) _Bands ("Bands", Range(2,6)) = 3 }
    SubShader {
        CGPROGRAM
        #pragma surface surf Toon
        struct Input { float2 uv_MainTex; };
        fixed4 _Color; float _Bands;
        half4 LightingToon(SurfaceOutput s, half3 lightDir, half atten) {
            float ndl = max(dot(s.Normal, lightDir), 0.0) * atten;
            float q = floor(ndl * _Bands + 0.35) / _Bands;
            return half4(s.Albedo * _LightColor0.rgb * q, s.Alpha);
        }
        void surf(Input IN, inout SurfaceOutput o) { o.Albedo = _Color.rgb; }
        ENDCG
    }
}
""",
        "wgsl": """@fragment fn fs_main(@location(0) n: vec3<f32>) -> @location(0) vec4<f32> {
    let ndl = max(dot(normalize(n), normalize(vec3<f32>(0.5, 0.8, 0.4))), 0.0);
    let q = floor(ndl * 3.0 + 0.35) / 3.0;
    return vec4<f32>(vec3<f32>(0.95, 0.85, 0.72) * (0.2 + 0.8 * q), 1.0);
}
""",
    },
}

EXT_MAP = {"godot": ".gdshader", "unity": ".shader", "wgsl": ".wgsl", "unreal": ".usf"}


def _unreal_hlsl(preset: str) -> str:
    snippets = {
        "charging_glow_ring": """// Unreal Engine 4/5 Custom Material Node (HLSL) — Animated Progress/Charging Ring
// Inputs: UV (float2), Progress (float), Time (float), Thickness (float), RingColor (float3), TrackColor (float3)
float2 p = UV - 0.5;
float d = length(p);
float mask = smoothstep(Thickness * 0.55, Thickness * 0.35, abs(d - 0.42));
float ang = (d > 1e-4) ? frac(atan2(p.x, -p.y) / 6.2831853 + 1.0) : 0.0;
float filled = step(ang, Progress);
float pulse = 0.85 + 0.15 * sin(Time * 3.0);
float3 col = lerp(TrackColor, RingColor * pulse, filled);
float glow = exp(-abs(d - 0.42) * 32.0) * filled * 0.45;
return col * mask + RingColor * glow;
""",
        "hologram": """// Unreal Engine 4/5 Custom Material Node (HLSL) — Cheap Scanline Fresnel Hologram
// Inputs: NormalWS (float3), CameraVectorWS (float3), ScreenPosY (float), Time (float), ScanSpeed (float), HoloColor (float3)
float fres = pow(max(1e-4, 1.0 - saturate(abs(dot(normalize(NormalWS), normalize(CameraVectorWS))))), 2.5);
float scan = 0.6 + 0.4 * sin(ScreenPosY * 0.35 - Time * ScanSpeed * 6.0);
return HoloColor * (0.4 + 1.6 * fres) * scan;
""",
        "outline_toon": """// Unreal Engine 4/5 Custom Material Node (HLSL) — Quantized Toon Shading
// Inputs: BaseColor (float3), NormalWS (float3), LightDirWS (float3), Bands (float)
float ndl = saturate(dot(normalize(NormalWS), normalize(LightDirWS)));
float b = max(2.0, Bands);
float q = floor(ndl * b + 0.35) / b;
return BaseColor * (0.20 + 0.80 * q);
""",
        "dissolve_burn": """// Unreal Engine 4/5 Custom Material Node (HLSL) — Ember Dissolve
// Wire Mask output to OpacityMask (Masked blend mode) and Emission to EmissiveColor.
// Inputs: UV (float2), Amount (float), BaseColor (float3), EdgeColor (float3)
float2 cell = floor(UV * 64.0);
float n = frac(sin(dot(cell, float2(127.1, 311.7))) * 43758.5453);
clip(n - Amount);
float rim = smoothstep(Amount + 0.08, Amount, n);
return BaseColor + EdgeColor * rim * 3.5;
""",
        "water_ripples": """// Unreal Engine 4/5 Custom Material Node (HLSL) — Dual-Wave Stylized Water
// Inputs: UV (float2), Time (float), ShallowColor (float3), DeepColor (float3)
float w = 0.5 + 0.5 * sin(UV.x * 24.0 + Time * 2.0) * cos(UV.y * 20.0 - Time * 1.7);
return lerp(DeepColor, ShallowColor, w);
""",
        "crt_scanline": """// Unreal Engine 4/5 Post-Process Custom Node (HLSL) — Lightweight Scanlines + Vignette
// Inputs: SceneColor (float3), UV (float2)
float scan = 1.0 - 0.18 * (0.5 + 0.5 * sin(UV.y * 900.0));
float vig = 1.0 - smoothstep(0.45, 0.92, length(UV - 0.5) * 1.45);
return SceneColor * scan * (0.65 + 0.35 * vig);
""",
    }
    return snippets.get(
        preset,
        f"""// Unreal Engine 4/5 Material Custom Node / USF Snippet — {preset}
// Wire outputs into EmissiveColor / BaseColor / Roughness in the Material Graph.
// Inputs: UV (float2), Time (float), Tint (float3)
float pulse = 0.75 + 0.25 * sin(Time * 3.0 + UV.x * 6.28318);
float edge = smoothstep(0.40, 0.50, length(UV - 0.5));
return Tint * pulse * (1.0 - edge * 0.5);
""",
    )


def main() -> int:
    ap = argparse.ArgumentParser(prog="facet-shader", description="Zero-bloat Shader Generator (Godot 4, Unity, UE4/UE5, WGSL)")
    sp = ap.add_subparsers(dest="cmd", required=True)
    sp.add_parser("list")
    pg = sp.add_parser("gen")
    pg.add_argument("preset", choices=sorted(SHADERS))
    pg.add_argument("--engine", choices=["godot", "unity", "unreal", "wgsl", "all"], default="all")
    pg.add_argument("-o", "--out-dir", required=True)
    a = ap.parse_args()
    if a.cmd == "list":
        print(json.dumps({k: v["desc"] for k, v in SHADERS.items()}, indent=2))
        return 0
    out = Path(a.out_dir)
    try:
        out.mkdir(parents=True, exist_ok=True)
        engines = ["godot", "unity", "unreal", "wgsl"] if a.engine == "all" else [a.engine]
        written = {}
        for eng in engines:
            p = out / f"{a.preset}{EXT_MAP[eng]}"
            code = _unreal_hlsl(a.preset) if eng == "unreal" else SHADERS[a.preset][eng]
            p.write_text(code, encoding="utf-8")
            written[eng] = str(p)
    except OSError as e:
        print(json.dumps({"ok": False, "err": str(e)}, indent=2))
        return 1
    print(json.dumps({"ok": True, "preset": a.preset, "files": written}, indent=2))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
