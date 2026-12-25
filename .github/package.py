"""Check the native release binary and bundle it with the user documentation."""

import os
from pathlib import Path
import subprocess
import tarfile
import tomllib
import zipfile


package = tomllib.loads(Path("Cargo.toml").read_text(encoding="utf-8"))["package"]
name, version = package["name"], package["version"]
if os.getenv("GITHUB_REF_TYPE") == "tag" and os.environ["GITHUB_REF_NAME"] != f"v{version}":
    raise SystemExit(f"Expected tag v{version} to match Cargo.toml")

host = next(
    line.removeprefix("host: ")
    for line in subprocess.check_output(["rustc", "-vV"], text=True).splitlines()
    if line.startswith("host: ")
)
binary = Path("target/release") / (name + (".exe" if os.name == "nt" else ""))
payload = bytes(range(256)) * 257
result = subprocess.run(
    [binary, "pipe", "--total", str(len(payload))],
    input=payload, capture_output=True, timeout=15, check=True,
)
if result.stdout != payload:
    raise SystemExit("pipe changed the input bytes")

base = f"{name}-{version}-{host}"
files = [binary, Path("LICENSE"), Path("README.md"), Path("config.example.toml")]
Path("dist").mkdir(exist_ok=True)
if os.name == "nt":
    with zipfile.ZipFile(f"dist/{base}.zip", "w", zipfile.ZIP_DEFLATED) as archive:
        for file in files:
            archive.write(file, f"{base}/{file.name}")
else:
    with tarfile.open(f"dist/{base}.tar.gz", "w:gz") as archive:
        for file in files:
            archive.add(file, f"{base}/{file.name}")
