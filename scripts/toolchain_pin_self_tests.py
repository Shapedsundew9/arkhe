"""Self-tests for the compiler pin binding in retained-baseline provenance."""

from __future__ import annotations

import tempfile
from pathlib import Path
from typing import Any

from baseline_checks import ValidationError, _validate_provenance, pinned_rustc_channel

_PIN = "1.100.1"


def run_toolchain_pin_self_tests(expect_pass: Any, expect_reject: Any, prov: dict[str, Any]) -> None:
    def validate(version: str | None, pin: str | None = _PIN, require_clean: bool = False) -> None:
        live = {**prov, "rustc_pin": pin}
        report = {**prov, "rustc_version": version}
        del report["rustc_pin"]
        if pin is None:
            del live["rustc_pin"]
        if version is None:
            del report["rustc_version"]
        errors: list[str] = []
        _validate_provenance("m2a", report, require_clean, live, errors)
        if errors:
            raise ValidationError("; ".join(errors))

    def read_channel(channel: str) -> None:
        with tempfile.TemporaryDirectory() as td:
            (Path(td) / "rust-toolchain.toml").write_text(
                f'[toolchain]\nchannel = "{channel}"\n', encoding="utf-8"
            )
            assert pinned_rustc_channel(Path(td)) == channel

    matching = f"rustc {_PIN} (20ddd0171 2026-11-25)"
    for clean in (False, True):
        expect_pass(
            f"14a. matching compiler accepted (require_clean={clean})",
            lambda: validate(matching, require_clean=clean),
        )
        expect_reject(
            f"14b. rustc 1.101.0 rejected (require_clean={clean})",
            lambda: validate("rustc 1.101.0 (000000000 2027-01-07)", require_clean=clean),
        )
    expect_reject("14c. rustc 1.100.10 rejected", lambda: validate("rustc 1.100.10 (000000000 2026-12-01)"))
    expect_reject("14d. missing rustc_version rejected", lambda: validate(None))
    expect_reject("14e. missing rustc_pin rejected", lambda: validate(matching, pin=None))
    expect_pass("14f. exact X.Y.Z channel read", lambda: read_channel(_PIN))
    expect_reject("14g. channel stable refused", lambda: read_channel("stable"))
