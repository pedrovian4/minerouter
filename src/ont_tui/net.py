import asyncio
import re
from pathlib import Path


def default_gateway() -> str:
    try:
        for line in Path("/proc/net/route").read_text().splitlines()[1:]:
            fields = line.split()
            if fields[1] == "00000000":
                raw = bytes.fromhex(fields[2])
                return ".".join(str(b) for b in reversed(raw))
    except (OSError, ValueError, IndexError):
        pass
    return "192.168.18.1"


async def ping(ip: str, count: int = 5) -> str:
    """Mede perda e latência deste computador até o aparelho."""
    try:
        proc = await asyncio.create_subprocess_exec(
            "ping", "-n", "-c", str(count), "-i", "0.3", "-W", "1", ip,
            stdout=asyncio.subprocess.PIPE,
            stderr=asyncio.subprocess.DEVNULL,
            env={"LC_ALL": "C", "PATH": "/usr/bin:/bin:/usr/sbin:/sbin"},
        )  # fmt: skip
    except FileNotFoundError:
        return "comando ping não encontrado"
    return summarize_ping((await proc.communicate())[0].decode())


def summarize_ping(output: str) -> str:
    loss = re.search(r"([\d.]+)% packet loss", output)
    rtt = re.search(r"= [\d.]+/([\d.]+)/([\d.]+)", output)
    if not loss:
        return "ping falhou"
    if not rtt:
        return "sem resposta (pode estar desligado ou ignorar ping)"
    return f"perda {loss[1]}%, média {float(rtt[1]):.0f} ms, pico {float(rtt[2]):.0f} ms"
