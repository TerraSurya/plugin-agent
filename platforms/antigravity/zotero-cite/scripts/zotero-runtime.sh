# Sourced by both launchers after resolving PLUGIN_ROOT and PLUGIN_DATA.
ZOTERO_PYTHON="$PLUGIN_DATA/zotero-runtime/bin/python"
if [ ! -x "$ZOTERO_PYTHON" ]; then
  printf 'Install the pinned Zotero Cite runtime in %s. See the plugin README.\n' \
    "$PLUGIN_DATA/zotero-runtime" >&2
  exit 1
fi

# Check distribution metadata before Python processes .pth files or imports the server.
"$ZOTERO_PYTHON" -I -S - "$PLUGIN_ROOT/requirements-runtime.txt" <<'PY'
from importlib.metadata import distributions
from pathlib import Path
from site import getsitepackages
import sys

name, expected = Path(sys.argv[1]).read_text(encoding="utf-8").strip().split("==")
runtime = Path(sys.executable).parent.parent
installed = [dist.version for dist in distributions(path=getsitepackages([str(runtime)]))
             if (dist.metadata.get("Name") or "").lower().replace("_", "-") == name]
if installed != [expected]:
    actual = ", ".join(installed) or "missing package"
    sys.exit(f"Install the pinned Zotero Cite runtime: expected {name}=={expected}, found {actual}. See the plugin README.")
PY
