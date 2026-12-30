"""Create the GitHub source archive without README files or local runtimes."""
from hashlib import sha256
from pathlib import Path
from zipfile import ZIP_DEFLATED, ZipFile
import re

root = Path(__file__).resolve().parents[1]
manifest = (root / "Cargo.toml").read_text(encoding="utf-8")
version = re.search(r'(?m)^version\s*=\s*"([^"]+)"', manifest)[1]
archive = root / "dist" / f"GlassPlayer-{version}-GitHub-Source.zip"
archive.parent.mkdir(exist_ok=True)
names = set("""
.gitignore Cargo.toml Cargo.lock build.rs THIRD-PARTY.md
thumb/Cargo.toml thumb/Cargo.lock thumb/src/lib.rs
native/convert.cu native/convert.ptx native/vfg.cpp native/VSScript4.h native/VapourSynth4.h
assets/app.ico assets/app.png assets/GlassPlayer.jpg assets/player.svg assets/sprites.z assets/icons.json
installer/ChineseSimplified.isl installer/GlassPlayer.iss
licenses/mpv-Copyright.txt licenses/mpv-GPL.txt licenses/NVIDIA-VFG.txt
licenses/rf-glass-MIT.txt licenses/rf-gpui-Apache.txt licenses/VapourSynth-LGPL.txt
tools/build.ps1 tools/pack.py tools/ptx.py tools/icon.py tools/sprites.py
tools/source.py tools/thumb_test.py tools/shell_test.py
docs/images/playback.webp docs/images/info.webp docs/images/appearance.webp docs/images/playlist.webp
""".split())
names.update("src/" + f.name for f in (root / "src").glob("*.rs") if f.name != "overlays.rs")
with ZipFile(archive, "w", ZIP_DEFLATED, compresslevel=9) as z:
    for name in sorted(names):
        z.write(root / name, name)
with ZipFile(archive) as z:
    assert z.testzip() is None
    assert set(z.namelist()) == names
    assert all(not Path(n).name.casefold().startswith("readme") for n in names)
    assert all(z.read(n) == (root / n).read_bytes() for n in names)
line = sha256(archive.read_bytes()).hexdigest() + "  " + archive.name
archive.with_suffix(".sha256").write_text(line + "\n", encoding="ascii")
print(f"{len(names)} files, {archive.stat().st_size} bytes")
print(line)
