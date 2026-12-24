"""Host e usuário ficam em arquivo; a senha, só no chaveiro do sistema."""

import json
import os
from pathlib import Path

import keyring
from keyring.errors import KeyringError

SERVICE = "ont-tui"


def _path() -> Path:
    root = os.environ.get("XDG_CONFIG_HOME") or Path.home() / ".config"
    return Path(root) / "ont-tui" / "config.json"


def _key(host: str, user: str) -> str:
    return f"{user}@{host}"


def load() -> tuple[str, str, str]:
    try:
        data = json.loads(_path().read_text())
        host, user = str(data["host"]), str(data["user"])
    except (OSError, ValueError, KeyError, TypeError):
        return "", "", ""
    try:
        return host, user, keyring.get_password(SERVICE, _key(host, user)) or ""
    except KeyringError:
        return host, user, ""


def save(host: str, user: str, password: str) -> bool:
    """Devolve False se não houver chaveiro disponível para a senha."""
    path = _path()
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(json.dumps({"host": host, "user": user}))
    try:
        keyring.set_password(SERVICE, _key(host, user), password)
        return True
    except KeyringError:
        return False


def forget(host: str, user: str) -> None:
    _path().unlink(missing_ok=True)
    try:
        keyring.delete_password(SERVICE, _key(host, user))
    except KeyringError:
        pass
