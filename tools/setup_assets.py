import json
import os
from pathlib import Path
from PIL import Image, ImageDraw, ImageFilter

ROOT = Path(r"F:\Antigravity\EdgeShelf")
ASSETS = ROOT / "assets"
ASSETS.mkdir(parents=True, exist_ok=True)


def make_icon_image(size=1024):
    img = Image.new("RGBA", (size, size), (0, 0, 0, 0))
    pad = int(size * 0.06)
    rect = (pad, pad, size - pad, size - pad)
    r = int(size * 0.22)

    # Background vertical gradient inside squircle mask
    bg = Image.new("RGBA", (size, size), (0, 0, 0, 0))
    bg_draw = ImageDraw.Draw(bg)
    for y in range(pad, size - pad):
        t = (y - pad) / max(1, (size - 2 * pad))
        red = int(18 + 16 * t)
        green = int(24 + 22 * t)
        blue = int(42 + 44 * t)
        bg_draw.line([(pad, y), (size - pad, y)], fill=(red, green, blue, 255))

    mask = Image.new("L", (size, size), 0)
    ImageDraw.Draw(mask).rounded_rectangle(rect, radius=r, fill=255)
    img.paste(bg, (0, 0), mask)

    # Soft blurred cyan-blue radial glow inside squircle
    glow = Image.new("RGBA", (size, size), (0, 0, 0, 0))
    gd = ImageDraw.Draw(glow)
    gd.ellipse(
        (-int(size * 0.12), -int(size * 0.08), int(size * 0.72), int(size * 0.78)),
        fill=(64, 158, 255, 88),
    )
    glow = glow.filter(ImageFilter.GaussianBlur(radius=int(size * 0.11)))
    glow_masked = Image.new("RGBA", (size, size), (0, 0, 0, 0))
    glow_masked.paste(glow, (0, 0), mask)
    img = Image.alpha_composite(img, glow_masked)

    # Subtle bottom-right indigo glow
    glow2 = Image.new("RGBA", (size, size), (0, 0, 0, 0))
    ImageDraw.Draw(glow2).ellipse(
        (int(size * 0.35), int(size * 0.42), int(size * 1.08), int(size * 1.08)),
        fill=(128, 98, 255, 62),
    )
    glow2 = glow2.filter(ImageFilter.GaussianBlur(radius=int(size * 0.12)))
    glow2_masked = Image.new("RGBA", (size, size), (0, 0, 0, 0))
    glow2_masked.paste(glow2, (0, 0), mask)
    img = Image.alpha_composite(img, glow2_masked)

    def composite_shape(fn):
        layer = Image.new("RGBA", (size, size), (0, 0, 0, 0))
        fn(ImageDraw.Draw(layer))
        return Image.alpha_composite(img, layer)

    # Outer subtle specular border
    img = composite_shape(
        lambda d: d.rounded_rectangle(rect, radius=r, outline=(190, 224, 255, 76), width=max(2, int(size * 0.012)))
    )

    # Left slim trigger pill (glow + crisp core)
    hx0, hx1 = int(size * 0.135), int(size * 0.188)
    hy0, hy1 = int(size * 0.29), int(size * 0.71)
    h_glow = Image.new("RGBA", (size, size), (0, 0, 0, 0))
    ImageDraw.Draw(h_glow).rounded_rectangle(
        (hx0, hy0, hx1, hy1), radius=int((hx1 - hx0) * 0.5), fill=(96, 196, 255, 160)
    )
    img = Image.alpha_composite(img, h_glow.filter(ImageFilter.GaussianBlur(radius=int(size * 0.025))))
    img = composite_shape(
        lambda d: d.rounded_rectangle(
            (hx0, hy0, hx1, hy1), radius=int((hx1 - hx0) * 0.5), fill=(152, 222, 255, 255)
        )
    )

    # Sliding translucent glass shelf card
    sx0, sx1 = int(size * 0.245), int(size * 0.845)
    sy0, sy1 = int(size * 0.185), int(size * 0.815)
    sr = int(size * 0.095)
    img = composite_shape(
        lambda d: d.rounded_rectangle((sx0, sy0, sx1, sy1), radius=sr, fill=(255, 255, 255, 28))
    )
    img = composite_shape(
        lambda d: d.rounded_rectangle(
            (sx0, sy0, sx1, sy1), radius=sr, outline=(215, 236, 255, 92), width=max(2, int(size * 0.01))
        )
    )

    # Top category pills inside shelf
    pill_y0, pill_y1 = int(size * 0.258), int(size * 0.314)
    pr = int((pill_y1 - pill_y0) * 0.5)
    img = composite_shape(
        lambda d: d.rounded_rectangle((int(size * 0.31), pill_y0, int(size * 0.48), pill_y1), radius=pr, fill=(104, 188, 255, 240))
    )
    img = composite_shape(
        lambda d: d.rounded_rectangle((int(size * 0.51), pill_y0, int(size * 0.64), pill_y1), radius=pr, fill=(255, 255, 255, 68))
    )
    img = composite_shape(
        lambda d: d.rounded_rectangle((int(size * 0.67), pill_y0, int(size * 0.78), pill_y1), radius=pr, fill=(255, 255, 255, 48))
    )

    # 2x2 rounded glossy app tiles
    tile_colors = [
        (78, 192, 255, 245),   # Cyan-Blue
        (146, 130, 255, 245),  # Soft Indigo
        (82, 218, 174, 242),   # Mint
        (255, 178, 92, 242),   # Warm Amber
    ]
    tx = [int(size * 0.31), int(size * 0.565)]
    ty = [int(size * 0.385), int(size * 0.595)]
    ts = int(size * 0.165)
    tr = int(size * 0.044)
    idx = 0
    for row in range(2):
        for col in range(2):
            x0, y0 = tx[col], ty[row]
            c = tile_colors[idx]
            img = composite_shape(
                lambda d, x0=x0, y0=y0, c=c: d.rounded_rectangle((x0, y0, x0 + ts, y0 + ts), radius=tr, fill=c)
            )
            img = composite_shape(
                lambda d, x0=x0, y0=y0: d.rounded_rectangle(
                    (x0 + int(ts * 0.14), y0 + int(ts * 0.11), x0 + int(ts * 0.86), y0 + int(ts * 0.34)),
                    radius=int(tr * 0.45),
                    fill=(255, 255, 255, 58),
                )
            )
            idx += 1

    return img


def build_icons():
    big = make_icon_image(1024)
    png_512 = big.resize((512, 512), Image.Resampling.LANCZOS)
    png_512.save(ASSETS / "edgeshelf.png", format="PNG")

    sizes = [16, 24, 32, 48, 64, 128, 256]
    big.save(ASSETS / "edgeshelf.ico", format="ICO", sizes=[(s, s) for s in sizes])
    print("Generated icons:", ASSETS / "edgeshelf.ico", ASSETS / "edgeshelf.png")


def clean_display_name(filename: str) -> str:
    stem = Path(filename).stem
    for suffix in (" - 快捷方式", " - 简体中文 (Simplified Chinese)"):
        if stem.endswith(suffix):
            stem = stem[: -len(suffix)]
    if stem == "Wallpaper Engine：壁纸引擎":
        return "Wallpaper Engine"
    if stem == "Plain Craft Launcher 2":
        return "PCL2"
    if stem == "Adobe Premiere Pro":
        return "Premiere Pro"
    if stem == "AutoCAD 2021":
        return "AutoCAD"
    if stem == "Live2D Cubism Editor 5.3":
        return "Live2D Editor"
    if stem == "Live2D Cubism Viewer 5.3":
        return "Live2D Viewer"
    if stem == "Visual Studio Code":
        return "VS Code"
    if stem == "Microsoft Edge":
        return "Edge"
    if stem == "Epic Games Launcher":
        return "Epic Games"
    if stem == "HarmonyOS DualMode 后台启动":
        return "HarmonyOS 双模"
    if stem == "Codex Context Monitor":
        return "Codex 监控"
    if stem == "Codex App Manager":
        return "Codex 管理"
    if stem == "DeepSeek Harness":
        return "DeepSeek"
    if stem == "AstrBot 管理面板":
        return "AstrBot 面板"
    if stem == "嘉立创EDA(专业版)":
        return "嘉立创 EDA"
    if stem == "应声面试 (Nailit)":
        return "应声面试"
    if stem == "aiapp-isp-v6.94P":
        return "STC-ISP"
    if stem == "Odin3 v3.13.1":
        return "Odin3"
    if stem == "toolknit-desktop":
        return "ToolKnit"
    return stem.strip()


def classify(name: str) -> str:
    n = name.lower()
    if any(k in n for k in [
        "antigravity", "gemini", "copilot", "豆包", "workbuddy", "upm",
        "deepseek", "codex", "astrbot", "cc switch", "ima", "coopanion", "nailit", "应声面试"
    ]):
        return "AI"
    if any(k in n for k in [
        "visual studio code", "git bash", "gitlab", "harmonyos", "lightc",
        "matlab", "jmp", "嘉立创", "aiapp-isp", "odin3", "toolknit"
    ]):
        return "开发"
    if any(k in n for k in [
        "blender", "premiere", "剪映", "autocad", "nx 12", "live2d",
        "vtube studio", "autodesk"
    ]):
        return "创作"
    if any(k in n for k in [
        "wps", "obsidian", "zotero", "noteexpress", "福昕", "mupdf"
    ]):
        return "办公"
    if any(k in n for k in [
        "steam", "epic", "ea.lnk", "暴雪", "apex", "kerbal", "simpleplanes",
        "stardew", "turing complete", "深海迷航", "和平精英", "plain craft",
        "古怪加速器", "迅游加速器", "oopz", "虚拟桌宠", "mate engine", "wallpaper engine"
    ]) or n == "ea":
        return "游戏"
    if any(k in n for k in [
        "edge", "chromium", "微信", "qq", "哔哩哔哩", "网易云", "抖音",
        "腾讯会议", "clash", "夸克网盘", "迅雷", "有道翻译"
    ]):
        return "常用"
    return "工具"


def build_config():
    order = ["常用", "AI", "开发", "创作", "办公", "游戏", "工具"]
    buckets = {k: [] for k in order}
    seen_paths = set()

    desktops = [
        Path(os.path.expandvars(r"%USERPROFILE%\Desktop")),
        Path(r"C:\Users\Public\Desktop"),
    ]
    for desk in desktops:
        if not desk.exists():
            continue
        for f in sorted(desk.iterdir(), key=lambda p: p.name.lower()):
            if not f.is_file():
                continue
            if f.suffix.lower() not in (".lnk", ".url", ".exe"):
                continue
            # Skip EdgeShelf itself if a shortcut already exists
            if "edgeshelf" in f.stem.lower():
                continue
            full = str(f)
            if full.lower() in seen_paths:
                continue
            seen_paths.add(full.lower())
            cat = classify(f.name)
            buckets[cat].append({
                "name": clean_display_name(f.name),
                "path": full,
            })

    cfg = {
        "side": "left",
        "pinned": False,
        "panel_width": 300,
        "panel_height_ratio": 0.78,
        "edge_strip_width": 6,
        "hover_open_delay_ms": 70,
        "leave_close_delay_ms": 200,
        "active_category": 0,
        "spring": {
            "stiffness": 390.0,
            "damping": 33.0,
            "mass": 1.0,
        },
        "categories": [{"name": k, "items": buckets[k]} for k in order],
    }

    cfg_path = ROOT / "config.json"
    cfg_path.write_text(json.dumps(cfg, ensure_ascii=False, indent=2), encoding="utf-8")
    for k in order:
        print(f"  {k}: {len(buckets[k])} items")
    print("Wrote config:", cfg_path)


if __name__ == "__main__":
    build_icons()
    build_config()
