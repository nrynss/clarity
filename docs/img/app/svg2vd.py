#!/usr/bin/env python3
"""Converts the app's SVG sources in this directory to Android VectorDrawables.

The sources use a small subset on purpose: <svg> with width, height (dp) and viewBox,
<g> with an optional id and transform="translate(x y) scale(s)", and <path> with d, fill,
stroke, stroke-width, stroke-linecap, stroke-linejoin, fill-rule, fill-opacity and
stroke-opacity (on the path or inherited from its groups). No CSS and no text, which a
VectorDrawable cannot hold. Colours that match the app's palette become @color references,
so a drawable follows res/values/verdict_colors.xml.

Run from the repository root:  python3 docs/img/app/svg2vd.py
It writes android/app/src/main/res/drawable/<name>.xml for every <name>.svg here, and
with --check it writes nothing and fails if a drawable differs from its source.
"""

import re
import sys
import xml.etree.ElementTree as ET
from pathlib import Path

HERE = Path(__file__).resolve().parent
OUT = HERE.parents[2] / "android/app/src/main/res/drawable"
SVG = "{http://www.w3.org/2000/svg}"

# The app's palette (res/values/verdict_colors.xml): hex -> colour resource.
PALETTE = {
    "#146C43": "@color/clarity_real",
    "#8F4E00": "@color/clarity_ask",
    "#B3261E": "@color/clarity_fake",
    "#37474F": "@color/clarity_pending",
    "#546E7A": "@color/clarity_problem",
    "#FFFFFF": "@color/clarity_on_tone",
    "#1B1C1F": "@color/clarity_ink",
    "#5A5F66": "@color/clarity_ink_soft",
    "#DADDE2": "@color/clarity_line",
    "#1F3A5F": "@color/clarity_brand",
}
INHERITED = ("fill", "stroke", "stroke-width", "stroke-linecap", "stroke-linejoin", "fill-rule", "fill-opacity", "stroke-opacity")
A = "android:"


def colour(value):
    value = value.strip().upper()
    if value in PALETTE:
        return PALETTE[value]
    if re.fullmatch(r"#[0-9A-F]{6}", value):
        return "#FF" + value[1:]
    raise SystemExit(f"unsupported colour {value!r}: add it to PALETTE or use #RRGGBB")


def transform(value):
    attrs = []
    for name, args in re.findall(r"(translate|scale)\(([^)]*)\)", value or ""):
        nums = [n for n in re.split(r"[ ,]+", args.strip()) if n]
        if name == "translate":
            attrs += [("translateX", nums[0]), ("translateY", nums[1] if len(nums) > 1 else "0")]
        else:
            attrs += [("scaleX", nums[0]), ("scaleY", nums[1] if len(nums) > 1 else nums[0])]
    return attrs


def path_xml(el, style, indent):
    attrs = [("pathData", el.get("d"))]
    fill = style.get("fill", "#000000")
    if fill != "none":
        attrs.append(("fillColor", colour(fill)))
        if "fill-opacity" in style:
            attrs.append(("fillAlpha", style["fill-opacity"]))
        if style.get("fill-rule") == "evenodd":
            attrs.append(("fillType", "evenOdd"))
    stroke = style.get("stroke", "none")
    if stroke != "none":
        attrs.append(("strokeColor", colour(stroke)))
        attrs.append(("strokeWidth", style.get("stroke-width", "1")))
        if "stroke-opacity" in style:
            attrs.append(("strokeAlpha", style["stroke-opacity"]))
        if style.get("stroke-linecap", "butt") != "butt":
            attrs.append(("strokeLineCap", style["stroke-linecap"]))
        if style.get("stroke-linejoin", "miter") != "miter":
            attrs.append(("strokeLineJoin", style["stroke-linejoin"]))
    pad = " " * (indent + 4)
    body = "\n".join(f'{pad}{A}{k}="{v}"' for k, v in attrs)
    return f"{' ' * indent}<path\n{body} />"


def children(el, style, indent):
    out = []
    for child in el:
        tag = child.tag.replace(SVG, "")
        own = dict(style)
        own.update({k: child.get(k) for k in INHERITED if child.get(k) is not None})
        if tag == "path":
            out.append(path_xml(child, own, indent))
        elif tag == "g":
            attrs = ([("name", child.get("id"))] if child.get("id") else []) + transform(child.get("transform"))
            head = "".join(f' {A}{k}="{v}"' for k, v in attrs)
            out.append(f"{' ' * indent}<group{head}>")
            out += children(child, own, indent + 4)
            out.append(f"{' ' * indent}</group>")
        elif tag in ("title", "desc"):
            continue
        else:
            raise SystemExit(f"unsupported element <{tag}>")
    return out


def convert(src):
    root = ET.parse(src).getroot()
    _, _, w, h = root.get("viewBox").split()
    title = root.find(SVG + "title")
    lines = [
        '<?xml version="1.0" encoding="utf-8"?>',
        f"<!-- Generated from docs/img/app/{src.name} by docs/img/app/svg2vd.py; edit the SVG, not this file."
        + (f" {title.text.strip()}." if title is not None and title.text else "")
        + " -->",
        '<vector xmlns:android="http://schemas.android.com/apk/res/android"',
        f'    android:width="{root.get("width")}dp"',
        f'    android:height="{root.get("height")}dp"',
        f'    android:viewportWidth="{w}"',
        f'    android:viewportHeight="{h}">',
    ]
    lines += children(root, {}, 4)
    lines.append("</vector>")
    return "\n".join(lines) + "\n"


def main():
    check = "--check" in sys.argv
    stale = []
    for src in sorted(HERE.glob("*.svg")):
        out = OUT / (src.stem + ".xml")
        text = convert(src)
        if check:
            if not out.exists() or out.read_text() != text:
                stale.append(out.name)
        else:
            out.parent.mkdir(parents=True, exist_ok=True)
            out.write_text(text)
            print(f"{src.name} -> {out.relative_to(HERE.parents[2])}")
    if stale:
        raise SystemExit("stale drawables: " + ", ".join(stale))


if __name__ == "__main__":
    main()
