"""Take the binary out of a wheel built by maturin, as NAME-TARGET.tar.gz.

Usage: python binary-from-wheel.py DIST_DIR NAME TARGET
"""

import glob
import os
import sys
import tarfile
import zipfile

dist, name, target = sys.argv[1:4]
wheel = glob.glob(os.path.join(dist, "*.whl"))[0]
with zipfile.ZipFile(wheel) as z:
    member = next(m for m in z.namelist() if f"/scripts/{name}" in m)
    exe = os.path.basename(member)
    with open(exe, "wb") as f:
        f.write(z.read(member))
os.chmod(exe, 0o755)
out = os.path.join(dist, f"{name}-{target}.tar.gz")
with tarfile.open(out, "w:gz") as t:
    t.add(exe, arcname=exe)
    for doc in ("LICENSE", "README.md"):
        t.add(doc, arcname=doc)
os.remove(exe)
print(out)
