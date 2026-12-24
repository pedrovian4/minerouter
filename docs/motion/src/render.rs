//! Grava as animações HTML quadro a quadro no Chrome e monta o GIF com o ffmpeg.

use std::path::Path;
use std::process::Command;
use std::time::Duration;

use anyhow::{Context, ensure};
use headless_chrome::protocol::cdp::{Emulation, Page};
use headless_chrome::{Browser, LaunchOptions, Tab};

const FPS: f64 = 20.0;
const WORKERS: usize = 6;
const LOAD_FONTS: &str = r#"(async () => {
  // O Google Fonts divide cada fonte por faixa de caracteres; sem o texto, faltariam pedaços.
  const text = document.body.textContent;
  for (const f of ['400 20px "Fira Code"','500 20px "Fira Code"','600 20px "Fira Code"','500 20px Onest','700 20px Onest','800 20px Onest'])
    if (!(await document.fonts.load(f, text)).length) return f;
  await document.fonts.ready;
  return "";
})()"#;

fn eval(tab: &Tab, script: &str) -> anyhow::Result<serde_json::Value> {
    let result = tab.evaluate(script, true).with_context(|| format!("no script {script}"))?;
    Ok(result.value.unwrap_or_default())
}

pub fn run(here: &Path, name: &str, stills: &[f64]) -> anyhow::Result<()> {
    let frames = here.join("build").join(name);
    if frames.exists() {
        std::fs::remove_dir_all(&frames)?;
    }
    std::fs::create_dir_all(&frames)?;
    // Um navegador por gravador: o Chrome segura as capturas de abas em segundo plano.
    let open = || -> anyhow::Result<_> {
        let browser = Browser::new(LaunchOptions {
            idle_browser_timeout: Duration::from_secs(300),
            window_size: Some((1080, 675)),
            ..LaunchOptions::default()
        })?;
        let tab = browser.new_tab()?;
        tab.call_method(Emulation::SetDeviceMetricsOverride {
            width: 1080,
            height: 675,
            device_scale_factor: 1.0,
            mobile: false,
            scale: None,
            screen_width: None,
            screen_height: None,
            position_x: None,
            position_y: None,
            dont_set_visible_size: None,
            screen_orientation: None,
            viewport: None,
            display_feature: None,
            device_posture: None,
        })?;
        tab.navigate_to(&format!("file://{}", here.join(format!("{name}.html")).display()))?.wait_until_navigated()?;
        let missing = eval(&tab, LOAD_FONTS)?;
        ensure!(missing == "", "fonte não carregou: {missing}");
        Ok((browser, tab))
    };

    let (_browser, first) = open()?;
    let duration = eval(&first, "DURATION")?.as_f64().context("a página não define DURATION")?;
    let total = (duration * FPS).round() as usize;
    let times: Vec<f64> =
        if stills.is_empty() { (0..total).map(|i| i as f64 / FPS).collect() } else { stills.to_vec() };
    println!("altura da tela: {}", eval(&first, "HEIGHT()")?);

    let work = |worker: usize| -> anyhow::Result<()> {
        let (_browser, tab) = open()?;
        for (i, t) in times.iter().enumerate().skip(worker).step_by(WORKERS) {
            eval(&tab, &format!("seek({t})"))?;
            let png = tab.capture_screenshot(Page::CaptureScreenshotFormatOption::Png, None, None, true)?;
            std::fs::write(frames.join(format!("{i:04}.png")), png)?;
        }
        Ok(())
    };
    std::thread::scope(|scope| {
        let workers: Vec<_> = (0..WORKERS)
            .map(|k| {
                scope.spawn({
                    let work = &work;
                    move || work(k)
                })
            })
            .collect();
        workers.into_iter().try_for_each(|w| w.join().expect("o gravador entrou em pânico"))
    })?;

    if stills.is_empty() {
        let gif = here.join("..").join(format!("{name}.gif"));
        let filter = "split[a][b];[a]palettegen=max_colors=128:stats_mode=full[p];\
                      [b][p]paletteuse=dither=none:diff_mode=rectangle";
        let status = Command::new("ffmpeg")
            .args(["-v", "error", "-y", "-framerate", &FPS.to_string(), "-i"])
            .arg(frames.join("%04d.png"))
            .args(["-vf", filter, "-loop", "0"])
            .arg(&gif)
            .status()
            .context("ffmpeg não encontrado")?;
        ensure!(status.success(), "ffmpeg falhou: {status}");
        println!("{name}.gif: {total} quadros, {:.2} MB", std::fs::metadata(&gif)?.len() as f64 / 1e6);
    }
    Ok(())
}
