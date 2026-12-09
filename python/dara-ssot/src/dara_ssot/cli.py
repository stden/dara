"""CLI entrypoint for emitting or validating (--check) SSOT artifacts and scanning prose."""

from __future__ import annotations

import argparse
import importlib.util
import sys
from pathlib import Path

from .charts import render_bar_chart_svg
from .emit import emit_json, emit_typst
from .lint import check_artifacts, scan_hardcoded_currency
from .registry import SsotRegistry


def load_registry_from_script(script_path: Path) -> SsotRegistry:
    """Import ``build_registry()`` from a Python module path."""
    spec = importlib.util.spec_from_file_location("ssot_user_registry", script_path)
    if spec is None or spec.loader is None:
        raise RuntimeError(f"cannot load registry module from {script_path}")
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    builder = getattr(module, "build_registry", None)
    if not callable(builder):
        raise RuntimeError(f"{script_path} must define a callable build_registry() -> SsotRegistry")
    reg = builder()
    if not isinstance(reg, SsotRegistry):
        raise TypeError("build_registry() must return an SsotRegistry instance")
    return reg


def build_artifact_map(registry: SsotRegistry, out_dir: Path) -> dict[Path, str]:
    artifacts: dict[Path, str] = {
        out_dir / "ssot.json": emit_json(registry),
        out_dir / "ssot.typ": emit_typst(registry),
    }
    for series_key, points in sorted(registry.series.items()):
        svg_name = f"{series_key.replace('_', '-')}.svg"
        title = series_key.replace("_", " ").title()
        artifacts[out_dir / svg_name] = render_bar_chart_svg(title, points)
    return artifacts


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(
        prog="dara-ssot", description="Decimal SSOT emitter and checker"
    )
    parser.add_argument(
        "--registry", type=Path, required=True, help="Python file with build_registry()"
    )
    parser.add_argument(
        "--out-dir", type=Path, required=True, help="Output directory for ssot.json/ssot.typ/SVG"
    )
    parser.add_argument(
        "--scan",
        type=Path,
        nargs="*",
        default=[],
        help="Optional .typ / .md paths to scan for hardcoded currency literals",
    )
    parser.add_argument(
        "--check", action="store_true", help="Verify invariants, drift, and currency leaks"
    )
    args = parser.parse_args(argv)

    registry = load_registry_from_script(args.registry)
    registry.verify_invariants()
    artifacts = build_artifact_map(registry, args.out_dir)

    failures: list[str] = []
    if args.check:
        failures.extend(check_artifacts(artifacts))
    else:
        args.out_dir.mkdir(parents=True, exist_ok=True)
        for path, content in artifacts.items():
            path.write_text(content, encoding="utf-8")

    if args.scan:
        for leak in scan_hardcoded_currency(list(args.scan)):
            failures.append(
                f"{leak.path}:{leak.line}: hardcoded currency '{leak.match}' in '{leak.snippet}'"
            )

    if failures:
        for msg in failures:
            print(f"ERROR: {msg}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
