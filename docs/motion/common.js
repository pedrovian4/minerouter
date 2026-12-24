// Tudo é função do tempo: seek(t) desenha qualquer quadro sem depender do anterior.
const clamp = (v, a = 0, b = 1) => Math.min(b, Math.max(a, v));
const prog = (t, start, dur) => clamp((t - start) / dur);
const out = p => 1 - Math.pow(1 - p, 4);
const inOut = p => p < .5 ? 4 * p * p * p : 1 - Math.pow(-2 * p + 2, 3) / 2;
const back = p => p === 0 ? 0 : 1 + 2.2 * Math.pow(p - 1, 3) + 1.2 * Math.pow(p - 1, 2);
const mix = (a, b, p) => a + (b - a) * p;
const $ = s => document.querySelector(s);
