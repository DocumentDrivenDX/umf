# SPDX-License-Identifier: MIT OR Apache-2.0
"""A registry that lists a version before it serves the archive is not visible yet."""
import hashlib
import importlib.util
import io
import json
import sys
from pathlib import Path

import pytest

REGISTRY_DIR = Path(__file__).resolve().parents[2] / "scripts" / "registry"
ARCHIVE = b"fabricated archive bytes"
RECORD = {"name": "@example/package", "version": "9.9.9", "file": "package-9.9.9.tgz",
          "sha256": hashlib.sha256(ARCHIVE).hexdigest()}
TARBALL = "https://registry.npmjs.org/@example/package/-/package-9.9.9.tgz"


def _publisher():
    if "publish_01011" not in sys.modules:
        spec = importlib.util.spec_from_file_location("publish_01011", REGISTRY_DIR / "publish_01011.py")
        module = importlib.util.module_from_spec(spec)
        sys.modules["publish_01011"] = module
        spec.loader.exec_module(module)
    return sys.modules["publish_01011"]


class _Response(io.BytesIO):
    def __init__(self, body, url):
        super().__init__(body)
        self._url = url

    def geturl(self):
        return self._url


def _registry(tarball):
    def request(url, *, missing_ok=False):
        if url.endswith("/9.9.9"):
            metadata = {"name": RECORD["name"], "version": RECORD["version"], "dist": {"tarball": TARBALL}}
            return _Response(json.dumps(metadata).encode(), url)
        assert url == TARBALL and missing_ok
        return None if tarball is None else _Response(tarball, url)
    return request


def test_listed_metadata_without_the_archive_is_not_visible_yet(monkeypatch):
    publisher = _publisher()
    monkeypatch.setattr(publisher, "public_request", _registry(None))
    assert publisher.npm_visible(RECORD) is False


def test_the_served_archive_is_visible_and_other_bytes_refuse(monkeypatch):
    publisher = _publisher()
    monkeypatch.setattr(publisher, "public_request", _registry(ARCHIVE))
    assert publisher.npm_visible(RECORD) is True
    monkeypatch.setattr(publisher, "public_request", _registry(b"other bytes"))
    with pytest.raises(ValueError, match="Registry bytes differ"):
        publisher.npm_visible(RECORD)
