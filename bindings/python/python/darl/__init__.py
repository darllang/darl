"""Load configurations written in Darl, JSON, TOML, YAML, or KDL.

Each configuration is checked against a Darl schema and returned as a
``dict`` with defaults filled in::

    import darl

    config = darl.load("app.toml", schema="app.schema.darl")
    config["port"]  # 8080

A configuration that breaks its schema raises :class:`DarlError`, whose
``diagnostics`` point at the lines at fault. Warnings are issued as
:class:`DarlWarning` through the :mod:`warnings` module.
"""

from __future__ import annotations

import json
import warnings
from os import PathLike
from typing import Any

from darl import _native

__all__ = ["DarlError", "DarlWarning", "load", "loads", "__version__"]

__version__: str = _native.version()

Bindings = dict[str, "str | int | float | bool | None"]


class DarlError(Exception):
    """A configuration Darl refused, or a request it could not carry out.

    The message is the diagnostics as text, as the ``darl`` command prints
    them. Each diagnostic is a ``dict`` with ``"code"``, ``"message"``, and
    ``"labels"``, each label holding a ``"file"``, ``"line"``, and
    ``"column"`` counted from 1.
    """

    def __init__(self, message: str, diagnostics: list[dict[str, Any]]) -> None:
        super().__init__(message)
        self.diagnostics = diagnostics


class DarlWarning(UserWarning):
    """A problem Darl reports without refusing the configuration."""


def load(
    path: str | PathLike[str],
    *,
    schema: str | PathLike[str] | None = None,
    schema_text: str | None = None,
    schema_name: str | None = None,
    bindings: Bindings | None = None,
    env: bool = False,
    template: bool = False,
) -> dict[str, Any]:
    """Load the configuration file at ``path``, in the format its extension names.

    Without ``schema`` (a path) or ``schema_text``, the file's ``#:schema``
    line or its own types are the schema. ``bindings`` fill ``${NAME}``
    holes; ``env`` reads the environment variables the schema claims;
    ``template`` reads ``${...}`` in JSON, TOML, YAML, and KDL strings as
    holes.
    """
    config = {"path": str(path)}
    return _request(config, schema, schema_text, schema_name, bindings, env, template)


def loads(
    text: str,
    *,
    format: str | None = None,
    name: str | None = None,
    schema: str | PathLike[str] | None = None,
    schema_text: str | None = None,
    schema_name: str | None = None,
    bindings: Bindings | None = None,
    env: bool = False,
    template: bool = False,
) -> dict[str, Any]:
    """Load a configuration held as text.

    ``format`` is ``"darl"``, ``"json"``, ``"toml"``, ``"yaml"``, or
    ``"kdl"``; by default, the one ``name``'s extension names, else Darl.
    ``name`` is what diagnostics show for the text. The other arguments are
    as for :func:`load`.
    """
    config = {"text": text, "format": format, "name": name}
    return _request(config, schema, schema_text, schema_name, bindings, env, template)


def _request(
    config: dict[str, str | None],
    schema: str | PathLike[str] | None,
    schema_text: str | None,
    schema_name: str | None,
    bindings: Bindings | None,
    env: bool,
    template: bool,
) -> dict[str, Any]:
    """Send one request to the native module and decode its result."""
    request: dict[str, Any] = {
        "config": {key: value for key, value in config.items() if value is not None},
        "env": env,
        "template": template,
    }
    if schema is not None:
        request["schema"] = {"path": str(schema)}
    elif schema_text is not None:
        source = {"text": schema_text, "name": schema_name}
        request["schema"] = {key: value for key, value in source.items() if value is not None}
    if bindings:
        request["bindings"] = bindings
    result = json.loads(_native.load(json.dumps(request)))
    if not result["ok"]:
        raise DarlError(result["error"], result["diagnostics"])
    for warning in result["warnings"]:
        warnings.warn(warning["message"], DarlWarning, stacklevel=3)
    return result["value"]
