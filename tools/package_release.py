"""Assemble the Windows portable release and standalone Skill from an allowlist."""
from pathlib import Path
from hashlib import sha256
from zipfile import ZipFile, ZIP_DEFLATED

ROOT = Path(__file__).resolve().parents[1]
OUT = ROOT / "dist"
SKILL = "skills/layerink-split"
SKILL_FILES = ("SKILL.md", "agents/openai.yaml", "scripts/annotate.py",
               "references/parts.md", "references/workflow.md")
PUBLIC_FILES = ("README.md", "LICENSE", "THIRD_PARTY_NOTICES.txt", "Agent使用说明.md",
                "agent_sdk.py", "examples/fox.png", "examples/fox.svg", "examples/parts.json",
                "docs/preview.png", "docs/transform.png", "docs/annotations.png", "docs/dialogs.png")


def release(name, folder, files):
    path = OUT / name
    with ZipFile(path, "w", compression=ZIP_DEFLATED, compresslevel=9) as bundle:
        for dest, source in sorted(files.items()):
            src = (ROOT / source).resolve(strict=True)
            if not src.is_relative_to(ROOT):
                raise ValueError(f"Unexpected path for {dest}")
            data = src.read_bytes()
            if dest.endswith(".exe"):
                for token in (str(ROOT), str(Path.home()), "/Users/", "\\Users\\", "/home/"):
                    for encoding in ("utf-8", "utf-16le"):
                        clean = data.lower().replace("/build/home/".encode(encoding), b"")
                        if token.lower().encode(encoding) in clean:
                            raise ValueError("Rebuild with remapped source paths before publishing")
            if dest == "README.md":
                data = data.replace(b"](assets/demo.svg)", b"](demo.svg)")
            bundle.writestr(folder + "/" + dest, data)
    with ZipFile(path) as bundle:
        if bundle.testzip() is not None:
            raise ValueError(f"Archive validation failed for {name}")
    return f"{sha256(path.read_bytes()).hexdigest()}  {name}"


def main():
    OUT.mkdir(exist_ok=True)
    skill = {name: f"{SKILL}/{name}" for name in SKILL_FILES}
    software = {name: name for name in PUBLIC_FILES}
    software.update({"层绘.exe": "target/release/layerink.exe",
                     "层绘助手.exe": "target/release/agent.exe", "demo.svg": "assets/demo.svg"})
    software.update({f"{SKILL}/{name}": src for name, src in skill.items()})
    results = [release("LayerInk-Windows-x64.zip", "LayerInk", software),
               release("layerink-split.zip", "layerink-split", {**skill, "LICENSE": "LICENSE"})]
    (OUT / "SHA256SUMS.txt").write_text("\n".join(results) + "\n", encoding="ascii", newline="\n")
    print(*results, sep="\n")


if __name__ == "__main__":
    main()
