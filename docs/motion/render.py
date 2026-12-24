"""Uso: render.py <tui|mcp> [--stills t1,t2,...]. Gera docs/<nome>.gif ou quadros avulsos."""

import asyncio
import shutil
import subprocess
import sys
from pathlib import Path

from playwright.async_api import async_playwright

HERE = Path(__file__).parent
FPS, WORKERS = 20, 4


async def main(name: str, stills: list[float]):
    frames = HERE / "build" / name
    shutil.rmtree(frames, ignore_errors=True)
    frames.mkdir(parents=True)
    async with async_playwright() as p:
        browser = await p.chromium.launch(channel="chrome")

        async def open_page():
            page = await browser.new_page(viewport={"width": 1080, "height": 675})
            page.on("pageerror", lambda e: print("ERRO", e))
            await page.goto((HERE / f"{name}.html").as_uri())
            await page.evaluate(
                "async () => { for (const f of ['400 20px \"Fira Code\"','500 20px \"Fira Code\"','600 20px \"Fira Code\"',"
                "'500 20px Onest','700 20px Onest','800 20px Onest']) if (!(await document.fonts.load(f)).length) throw f;"
                " await document.fonts.ready }"
            )
            return page

        first = await open_page()
        total = round(await first.evaluate("DURATION") * FPS)
        times = stills or [i / FPS for i in range(total)]

        async def work(k: int):
            page = await open_page()
            for i in range(k, len(times), WORKERS):
                await page.evaluate("t => seek(t)", times[i])
                await page.screenshot(path=frames / f"{i:04}.png")

        print("altura da tela:", await first.evaluate("HEIGHT()"))
        await asyncio.gather(*(work(k) for k in range(WORKERS)))
        await browser.close()
    if not stills:
        gif = HERE.parent / f"{name}.gif"
        subprocess.run(
            ["ffmpeg", "-v", "error", "-y", "-framerate", str(FPS), "-i", str(frames / "%04d.png"), "-vf",
             "split[a][b];[a]palettegen=max_colors=128:stats_mode=full[p];[b][p]paletteuse=dither=none:diff_mode=rectangle",
             "-loop", "0", str(gif)], check=True,
        )  # fmt: skip
        print(gif.name, total, "quadros", round(gif.stat().st_size / 1e6, 2), "MB")


args = sys.argv[1:]
asyncio.run(main(args[0], [float(x) for x in args[2].split(",")] if "--stills" in args else []))
