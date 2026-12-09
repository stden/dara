"""Module execution shim (`python -m dara_ssot`)."""

from .cli import main

if __name__ == "__main__":
    raise SystemExit(main())
