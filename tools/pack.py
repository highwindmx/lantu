from pathlib import Path
import hashlib
dist = Path(__file__).resolve().parent.parent / "dist"
setup = dist / "GlassPlayer-1.0.0-Setup-x64.exe"
line = hashlib.sha256(setup.read_bytes()).hexdigest() + "  " + setup.name
(dist / "SHA256SUMS.txt").write_text(line + "\n", encoding="ascii")
print(line)
