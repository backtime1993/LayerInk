"""Turn measured part paths into a new, editable LayerInk project and preview."""
import argparse
import json
import math
from pathlib import Path
import re
import subprocess
import tempfile


def require(ok, message):
    if not ok:
        raise ValueError(message)


def helper_path(arg):
    if arg:
        path = Path(arg).resolve(strict=True)
        require(path.is_file(), "Expected a LayerInk helper executable")
        return path
    root = Path(__file__).resolve().parents[3]
    for candidate in (root / "层绘助手.exe", root / "target/release/agent.exe"):
        if candidate.is_file():
            return candidate
    raise ValueError("Pass --helper with the path to the trusted LayerInk helper")


def run(helper, *args):
    result = subprocess.run([str(helper), *map(str, args)], capture_output=True,
                            encoding="utf-8", timeout=120, check=False)
    if result.returncode:
        raise ValueError(result.stderr.strip() or "LayerInk helper failed")
    return json.loads(result.stdout)


def validate(plan, original):
    require(isinstance(plan, dict) and plan.get("size") == original["size"],
            "Plan size must match the original image in pixels")
    parts = plan.get("parts")
    require(isinstance(parts, list) and 1 <= len(parts) <= 2000, "Expected 1–2000 parts")
    names, seen, previous = set(), set(), None
    for index, part in enumerate(parts, start=1):
        label = f"Part {index}"
        require(isinstance(part, dict) and set(part) == {"group", "name", "color", "width", "d"},
                label + " needs exactly group/name/color/width/d")
        for field in ("group", "name", "d", "color"):
            require(isinstance(part[field], str) and part[field].strip(), label + " invalid " + field)
        group, name = part["group"], part["name"]
        require((group, name) not in names, label + " has a duplicate group and name")
        names.add((group, name))
        require(group == previous or group not in seen, "Keep each group contiguous")
        seen.add(group)
        previous = group
        require(re.fullmatch(r"#[a-fA-F0-9]{6}", part["color"]), label + " requires #RRGGBB")
        width = part["width"]
        require(type(width) in (int, float) and math.isfinite(width) and 0.1 <= width <= 400,
                label + " invalid pixel width")
        require(part["d"].lstrip().startswith(("M", "m")), label + " must start with moveto")
    return parts


def create(helper, src, plan_path, svg, preview):
    require(src.suffix.lower() in {".png", ".jpg", ".jpeg", ".webp"}, "Input must be a raster image")
    require(svg.suffix.lower() == ".svg" and not svg.exists(), "Choose a new SVG path")
    if preview:
        require(preview.suffix.lower() == ".png" and not preview.exists(), "Choose a new PNG path")
    original = run(helper, "inspect", src)
    require(all(layer["lines"] == 0 for layer in original["layers"]), "Expected empty template")
    parts = validate(json.loads(plan_path.read_text(encoding="utf-8-sig")), original)
    # Only the just-created in-memory template is cleared. Never edit a source project.
    ops = [dict(op="delete", id=layer["id"]) for layer in original["layers"]]
    ops.extend(dict(op="add", **p) for p in reversed(parts))
    with tempfile.TemporaryDirectory(prefix="layerink-plan-") as work:
        req = Path(work) / "ops.json"
        req.write_text(json.dumps({"ops": ops}, ensure_ascii=False), encoding="utf-8")
        run(helper, "apply", src, svg, req)
    check = run(helper, "inspect", svg)
    layers = check["layers"]
    require(check["size"] == original["size"] and len(layers) == len(parts),
            "Output dimensions or layer count changed")
    require(len({l["id"] for l in layers}) == len(parts), "Duplicate layer ID")
    warnings = []
    w, h = original["size"]
    for l, p in zip(layers, parts):
        require((l["group"], l["name"], l["color"].lower()) ==
                (p["group"], p["name"], p["color"].lower()) and l["visible"] and l["lines"] > 0
                and math.isclose(l["width"], p["width"], rel_tol=1e-5), "Layer readback mismatch")
        x, y, right, bottom = l["box"]
        if x < 0 or y < 0 or right > w or bottom > h:
            warnings.append({"id": l["id"], "issue": "outside canvas"})
        if not p["d"].rstrip().endswith(("Z", "z")):
            warnings.append({"id": l["id"], "issue": "check intentional open stroke"})
    if preview:
        run(helper, "render", svg, preview)
    return {"size": original["size"], "layers": len(layers), "review": warnings}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("image", type=Path)
    parser.add_argument("plan", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("--preview", type=Path)
    parser.add_argument("--helper", help="Path to the LayerInk helper from a trusted release")
    args = parser.parse_args()
    try:
        report = create(helper_path(args.helper), args.image, args.plan, args.output, args.preview)
    except (ValueError, OSError, subprocess.SubprocessError) as error:
        parser.error(str(error))
    print(json.dumps(report))


if __name__ == "__main__":
    main()
