# SPDX-License-Identifier: MIT OR Apache-2.0
"""Regression coverage for the release qualification checker's run requirements."""
import importlib.util
import json
import sys
from pathlib import Path

import pytest

REGISTRY_DIR = Path(__file__).resolve().parents[2] / "scripts" / "registry"
TAG = "umf-v9.9.9"
RUN_ID = "42"
ROOT = f"repos/DocumentDrivenDX/umf/actions/runs/{RUN_ID}"
PLATFORMS = ("linux-x86_64", "linux-aarch64", "macos-arm64")
ARTIFACT_RESPONSE = {"artifacts": [{"name": name, "expired": False}
                                   for name in ("dist-pure", *(f"dist-{p}" for p in PLATFORMS))]}


def _load_qualified_release():
    if "publish_01011" not in sys.modules:
        spec = importlib.util.spec_from_file_location("publish_01011", REGISTRY_DIR / "publish_01011.py")
        module = importlib.util.module_from_spec(spec)
        sys.modules["publish_01011"] = module
        spec.loader.exec_module(module)
    spec = importlib.util.spec_from_file_location("qualified_release", REGISTRY_DIR / "qualified-release.py")
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def _run(**overrides):
    run = {"path": ".github/workflows/release.yml", "status": "completed", "conclusion": "success",
           "event": "push", "head_branch": TAG, "head_sha": "a" * 40,
           "head_repository": {"full_name": "DocumentDrivenDX/umf"}}
    run.update(overrides)
    return run


def _jobs(test_conclusion=None):
    jobs = [{"name": "verify", "conclusion": "success"}]
    jobs += [{"name": f"{kind} ({platform})", "conclusion": "success"}
             for kind in ("build", "smoke") for platform in PLATFORMS]
    if test_conclusion is not None:
        jobs.append({"name": "test / rust (1)", "conclusion": test_conclusion})
    return jobs


def test_verify_run_requires_a_successful_tag_push(monkeypatch):
    module = _load_qualified_release()
    monkeypatch.setattr(module, "verify_release_tag", lambda version, source: None)

    def install(run, jobs):
        responses = {ROOT: run, ROOT + "/jobs?per_page=100": {"jobs": jobs}, ROOT + "/artifacts": ARTIFACT_RESPONSE}
        monkeypatch.setattr(module, "gh_api", lambda resource: json.dumps(responses[resource]).encode())

    # A tag-push run that concluded successfully with its tests passing qualifies.
    install(_run(), _jobs("success"))
    module.verify_run(RUN_ID, TAG)

    # A run whose test job failed does not qualify, even when the artifacts exist.
    install(_run(conclusion="failure"), _jobs("failure"))
    with pytest.raises(ValueError):
        module.verify_run(RUN_ID, TAG)

    # A dispatched run that skipped testing does not qualify.
    install(_run(event="workflow_dispatch", head_branch="main"), _jobs("skipped"))
    with pytest.raises(ValueError):
        module.verify_run(RUN_ID, TAG)