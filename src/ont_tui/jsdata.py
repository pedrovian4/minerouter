"""O firmware não tem API JSON: os dados vêm como `new Ctor("a","b")` dentro de
JavaScript. Aqui os argumentos são casados com os nomes da assinatura do construtor.
"""

import re

_ARG = re.compile(
    r"""\s*(?:"((?:[^"\\]|\\.)*)"|'((?:[^'\\]|\\.)*)'|([\w.-]+))\s*([,)])"""
)
_ESCAPE = re.compile(r"\\(?:x([0-9a-fA-F]{2})|u([0-9a-fA-F]{4})|(.))", re.S)
_CONTROL = {"n": "\n", "r": "\r", "t": "\t"}


def unescape(text: str) -> str:
    # \xNN são bytes UTF-8, então "ã" chega como \xc3\xa3.
    def sub(m: re.Match) -> str:
        if m[1]:
            return chr(int(m[1], 16))
        if m[2]:
            return chr(int(m[2], 16))
        return _CONTROL.get(m[3], m[3])

    out = _ESCAPE.sub(sub, text)
    try:
        return out.encode("latin-1").decode("utf-8")
    except UnicodeError:
        return out


def signature(source: str, ctor: str) -> list[str]:
    m = re.search(rf"function\s+{re.escape(ctor)}\s*\(([^)]*)\)", source)
    return [p.strip() for p in m[1].split(",")] if m else []


def records(source: str, ctor: str, fields: list[str] | None = None) -> list[dict[str, str]]:
    names = fields or signature(source, ctor)
    result = []
    for m in re.finditer(rf"\bnew\s+{re.escape(ctor)}\(", source):
        pos, values = m.end(), []
        while arg := _ARG.match(source, pos):
            values.append(unescape(arg[1] or arg[2] or arg[3] or ""))
            pos = arg.end()
            if arg[4] == ")":
                result.append(dict(zip(names, values)))
                break
    return result


def variable(source: str, name: str) -> str | None:
    """Última atribuição literal não vazia de `var name = '...'`."""
    found = re.findall(rf"""\bvar\s+{re.escape(name)}\s*=\s*['"]([^'"]+)['"]""", source)
    return unescape(found[-1]) if found else None
