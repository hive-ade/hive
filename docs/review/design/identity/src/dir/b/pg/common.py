"""Shared helpers of direction B's page generator."""
import json, sys
from pathlib import Path
D = Path(__file__).resolve().parent.parent
ROOT = D.parent.parent
sys.path.insert(0, str(D)); sys.path.insert(0, str(ROOT / "tools"))
import lamps as LM
from ok import cr
T = json.loads((D / "theme.json").read_text())
DV, LV = T["dark"]["vars"], T["light"]["vars"]
DT, LT = T["dark"]["terminal"], T["light"]["terminal"]
STATES = [
 ("waiting_permission", "permission", "Pede permissão", "waiting for permission", "losango com fechadura", "Parado até você liberar uma ferramenta."),
 ("waiting_plan", "permission", "Pede aprovação do plano", "waiting for plan approval", "losango com linhas", "Parado até você aprovar o plano."),
 ("waiting_answer", "permission", "Fez uma pergunta", "waiting for your answer", "losango com “?”", "Parado até você responder."),
 ("error", "error", "Erro", "error", "quadrado com ×", "Parou por um erro; precisa de você."),
 ("waiting_you", "you", "É a sua vez", "waiting for you", "disco cheio", "Terminou o turno; a próxima jogada é sua."),
 ("working", "working", "Trabalhando", "working", "anel com um arco que gira", "Segue sozinho. É o único ícone que se move."),
 ("with_subagents", "subagents", "Com subagentes", "running subagents", "anel com três pontos", "Delegou partes do trabalho."),
 ("idle", "idle", "Ocioso", "idle", "círculo pequeno e vazado", "Aberto, sem nada a fazer."),
 ("ended", "ended", "Encerrado", "ended", "um traço", "A sessão acabou."),
]
def lamp(state, size=14, mini=False, cls="lamp", extra=""):
    src = LM.MINI if mini else LM.LAMPS
    return f'<svg class="{cls}" data-state="{state}" viewBox="0 0 16 16" width="{size}" height="{size}" aria-hidden="true"{extra}>{src[state]}</svg>'
PH = json.loads((D / "phosphor.json").read_text())
def ph(name, size=14):
    """A Phosphor icon, regular weight (MIT): the icons the app keeps."""
    return f'<svg class="ph" viewBox="0 0 256 256" width="{size}" height="{size}" fill="currentColor" aria-hidden="true">' + "".join(f'<path d="{d}"/>' for d in PH[name]) + '</svg>'
def icon(name, size=16, cls="bi"):
    return f'<svg class="{cls}" viewBox="0 0 16 16" width="{size}" height="{size}" aria-hidden="true">{LM.ICONS[name]}</svg>'
def mark(size=16, centre="", cls="bmark", small=None):
    """The Anel (logo option A): the sheet's drawing from 32 px up, the small cut below (or when asked)."""
    if small is None: small = size < 32 or bool(centre)
    inner = LM.anel_small(centre) if small else LM.anel(centre)
    return f'<svg class="{cls}" viewBox="0 0 16 16" width="{size}" height="{size}" fill="none" aria-hidden="true">{inner}</svg>'
def mini_centre(state, colour=None):
    style = f' style="color:{colour}"' if colour else ""
    return f'<g transform="translate(8 8) scale(.42) translate(-8 -8)" data-state="{state}" class="lampc"{style}>{LM.MINI[state]}</g>'
def seg(target, dark=True):
    return f'<div class="seg" data-target="{target}" data-attr="mode"><button data-value="dark" aria-pressed="{"true" if dark else "false"}">Escuro</button><button data-value="light" aria-pressed="{"false" if dark else "true"}">Claro</button></div>'
def ba(scene, cap, alt, pos=50):
    return f'''<div><div class="ba" style="--p:{pos}%"><img src="img/b/{scene}-dark.webp" data-src-dark="img/b/{scene}-dark.webp" data-src-light="img/b/{scene}-light.webp" alt="{alt}" loading="lazy">
<div class="ba-top"><img src="img/today/{scene}-dark.webp" data-src-dark="img/today/{scene}-dark.webp" data-src-light="img/today/{scene}-light.webp" alt="" loading="lazy"></div>
<div class="ba-line"></div><div class="ba-knob">⇆</div><span class="ba-tag l">hoje</span><span class="ba-tag r">Direção B</span>
<input type="range" min="0" max="100" value="{pos}" aria-label="Compare hoje e a Direção B: {alt}"></div>
<p class="ba-cap"><span>{cap}</span><a href="img/b/{scene}-dark.webp" data-zoom-href="img/b/{scene}-dark.webp" data-cap="{alt} (Direção B, escuro)">ampliar</a></p></div>'''
def sw(name, hexv, on=None, note=""):
    c = f" · {cr(hexv[:7], on):.1f}:1" if on else ""
    return f'<div class="sw"><i style="background:{hexv}"></i><b>{name}</b><span>{hexv}{c}{note}</span></div>'
