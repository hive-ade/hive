#!/usr/bin/env python3
"""Section 1, the diagnosis.

  python3 gen_diag.py                  writes parts/10-diagnosis.html (run it from this folder)
  python3 gen_diag.py redraw <folder>  writes zed-redraw-dark.html and zed-redraw-light.html there: the
                                       redraw of Zed's window that section 1.1 shows beside Hive. Render each
                                       with tools/shot.mjs at 1440x900, scale 1, into identity/img/diag/.

Both read tools/zedmatch.json (made by tools/zedmatch.py from Zed's own theme file, which is not kept here).
The redraw needs the app's fonts at render time only: HIVE_WT is the repository checkout that has them.
"""
import html as H
import json
import math
import os
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
WT = Path(os.environ.get("HIVE_WT", "@WT@"))
ZED = json.loads((HERE / "tools" / "zedmatch.json").read_text())

# ── the redraw of Zed's window: every colour is a value of Zed's public theme file (ZED[mode]["paint"]);
#    the heights and the arrangement are read off Zed's own screenshots and documentation; the icons are
#    plain strokes of ours, not Zed's set; the project and the code are invented to match Hive's scene ──
def _ico(d, extra=""):
    return f'<svg viewBox="0 0 16 16" width="14" height="14" fill="none" stroke="currentColor" stroke-width="1.2" stroke-linecap="round" stroke-linejoin="round">{extra}<path d="{d}"/></svg>'
ICO = {
 "right": _ico("M6 4l4 4-4 4"), "down": _ico("M4 6l4 4 4-4"),
 "folder": _ico("M2 4.5h4l1.5 1.5H14v6.5H2z"), "open": _ico("M2 4.5h4l1.5 1.5H14v6.5H2z M2 8h12"),
 "file": _ico("M4 2h5l3 3v9H4z M9 2v3h3"),
 "branch": _ico("M5 5v6 M11 6.5c0 3-6 1.5-6 4.5", '<circle cx="5" cy="3.5" r="1.5"/><circle cx="5" cy="12.5" r="1.5"/><circle cx="11" cy="5" r="1.5"/>'),
 "back": _ico("M13 8H3 M7 4L3 8l4 4"), "fwd": _ico("M3 8h10 M9 4l4 4-4 4"),
 "plus": _ico("M8 3v10 M3 8h10"), "split": _ico("M2 3h12v10H2z M8 3v10"),
 "search": _ico("M10 10l3.5 3.5", '<circle cx="7" cy="7" r="4"/>'),
 "term": _ico("M2 3h12v10H2z M4.5 6.5l2 1.5-2 1.5 M8.5 10h3"),
 "panel": _ico("M2 3h12v10H2z M6 3v10"), "check": _ico("M3 8.5l3 3 7-7"), "bolt": _ico("M9 2L4 9h4l-1 5 5-7H8z"),
 "list": _ico("M3 4h10 M3 8h10 M3 12h6"),
}
TREE = [  # depth, icon, name, class
 (0, "open", "shop", ""), (1, "folder", "config", ""), (1, "folder", "data", ""), (1, "folder", "docs", ""),
 (1, "folder", "node_modules", "ign"), (1, "open", "src", "mod"), (2, "open", "auth", "mod"),
 (3, "file", "oauth.ts", ""), (3, "file", "session.ts", "mod sel"), (3, "file", "session.test.ts", ""),
 (2, "file", "index.ts", "hov"), (1, "folder", "tests", ""), (1, "file", ".env", "ign"),
 (1, "file", ".gitignore", ""), (1, "file", "README.md", ""), (1, "file", "package.json", ""), (1, "file", "tsconfig.json", ""),
]
CODE = [  # line number, [(syntax key, text)]
 (38, [("keyword", "export function "), ("function", "setSession"), ("punctuation", "("), ("variable", "res"), ("punctuation", ": "), ("type", "Response"), ("punctuation", ", "), ("variable", "token"), ("punctuation", ": "), ("type", "string"), ("punctuation", ", "), ("variable", "opts"), ("punctuation", ": "), ("type", "Options"), ("punctuation", ") {")]),
 (39, [("comment", "  // Safari drops a Strict cookie on the cross-site redirect.")]),
 (40, [("keyword", "  const "), ("variable", "cookie "), ("operator", "= "), ("function", "serialize"), ("punctuation", "("), ("variable", "token"), ("punctuation", ", {")]),
 (41, [("property", "    sameSite"), ("punctuation", ": "), ("string", '"lax"'), ("punctuation", ",")]),
 (42, [("property", "    secure"), ("punctuation", ": "), ("variable", "opts"), ("punctuation", "."), ("property", "secure "), ("operator", "?? "), ("constant", "true"), ("punctuation", ",")]),
 (43, [("property", "    path"), ("punctuation", ": "), ("string", '"/"'), ("punctuation", ",")]),
 (44, [("punctuation", "  });")]),
 (45, [("variable", "  res"), ("punctuation", "."), ("property", "headers"), ("punctuation", "."), ("function", "append"), ("punctuation", "("), ("string", '"Set-Cookie"'), ("punctuation", ", "), ("variable", "cookie"), ("punctuation", ");")]),
 (46, [("punctuation", "}")]),
]
def zed_window(mode):
    P = ZED[mode]["paint"]
    plex = WT / "node_modules" / "@fontsource" / "ibm-plex-sans" / "files"
    mono = WT / "src" / "assets" / "fonts" / "HiveMono-Regular.woff2"
    faces = "".join(f'@font-face{{font-family:"IBM Plex Sans";font-weight:{w};src:url("file://{plex}/ibm-plex-sans-latin-{w}-normal.woff2")}}' for w in (400, 500, 600))
    faces += f'@font-face{{font-family:"Plex Mono Lig";src:url("file://{mono}")}}'
    rows = "".join(
        f'<div class="row {cls}" style="padding-left:{8 + 16*d}px">'
        f'{(ICO["down"] if ic == "open" else ICO["right"]) if ic != "file" else "<svg width=14 height=14></svg>"}{ICO[ic]}<span>{H.escape(n)}</span></div>'
        for d, ic, n, cls in TREE)
    code = "".join(
        f'<div class="ln{" cur" if n == 42 else ""}"><i>{n}</i><code>' + "".join(f'<span style="color:{P["syntax." + k]}">{H.escape(s)}</span>' for k, s in parts) + "</code></div>"
        for n, parts in CODE)
    g, r, b, m = P["terminal.ansi.green"], P["terminal.ansi.red"], P["terminal.ansi.blue"], P["terminal.ansi.magenta"]
    term = (f'<span style="color:{b}">~/projects/shop</span> <span style="color:{m}">fix-login</span> ❯ bun test src/auth\n'
            f'<span style="color:{g}">✓ 12 pass</span>   <span style="color:{r}">✗ 1 fail</span>   session.test.ts:88\n'
            f'<span style="color:{b}">~/projects/shop</span> <span style="color:{m}">fix-login</span> ❯ <span class="cur"></span>')
    lights = "#5d6370" if mode == "dark" else "#c4c4c6"   # an inactive window's buttons: the system's, not the theme's
    return f"""<!DOCTYPE html><html><head><meta charset="utf-8"><style>{faces}
*{{box-sizing:border-box;margin:0;padding:0}}
body{{width:1440px;height:900px;overflow:hidden;background:{P["background"]};color:{P["text"]};font:14px/18px "IBM Plex Sans",sans-serif;-webkit-font-smoothing:antialiased}}
svg{{flex:none}} .sp{{flex:1}}
.tb{{height:34px;display:flex;align-items:center;gap:8px;padding:0 10px 0 13px;background:{P["title_bar.background"]};border-bottom:1px solid {P["border"]}}}
.tl{{display:flex;gap:8px;margin-right:10px}} .tl i{{width:12px;height:12px;border-radius:50%;background:{lights}}}
.tb b{{font-weight:500}} .tb .br{{display:flex;align-items:center;gap:4px;color:{P["text.muted"]}}}
.tb .av{{width:20px;height:20px;border-radius:50%;background:{P["element.selected"]}}}
.body{{display:flex;height:838px}}
.pp{{width:240px;background:{P["panel.background"]};border-right:1px solid {P["border"]};padding-top:2px}}
.row{{height:26px;display:flex;align-items:center;gap:5px;padding-right:8px;color:{P["text"]};white-space:nowrap}}
.row svg{{color:{P["icon.muted"]}}} .row.mod span{{color:{P["modified"]}}} .row.ign span{{color:{P["text.disabled"]}}}
.row.sel{{background:{P["element.selected"]}}} .row.hov{{background:{P["element.hover"]}}}
.ct{{flex:1;display:flex;flex-direction:column;min-width:0;background:{P["editor.background"]}}}
.tabs{{height:32px;display:flex;align-items:stretch;background:{P["tab_bar.background"]};border-bottom:1px solid {P["border"]};color:{P["text.muted"]}}}
.tabs .nav,.tabs .act{{display:flex;align-items:center;gap:12px;padding:0 10px}} .tabs .nav{{border-right:1px solid {P["border"]}}} .tabs .act{{border-left:1px solid {P["border"]}}}
.tab{{display:flex;align-items:center;gap:6px;padding:0 14px;border-right:1px solid {P["border"]};background:{P["tab.inactive_background"]};color:{P["text.muted"]}}}
.tab.on{{background:{P["tab.active_background"]};color:{P["text"]};height:32px;margin-bottom:-1px}}
.crumb{{height:32px;display:flex;align-items:center;gap:12px;padding:0 12px;background:{P["toolbar.background"]};color:{P["text.muted"]};font:13.5px/18px "Plex Mono Lig",monospace}}
.ed{{flex:1;padding-top:6px;font:15px/24px "Plex Mono Lig",monospace;color:{P["editor.foreground"]}}}
.ln{{display:flex;height:24px;white-space:pre}} .ln i{{width:58px;padding-right:20px;text-align:right;font-style:normal;color:{P["editor.line_number"]}}}
.ln.cur{{background:{P["editor.active_line.background"]}}} .ln.cur i{{color:{P["editor.active_line_number"]}}}
.term{{height:236px;border-top:1px solid {P["border"]};background:{P["terminal.background"]};display:flex;flex-direction:column}}
.term pre{{padding:8px 12px;font:15px/22px "Plex Mono Lig",monospace;color:{P["terminal.foreground"]}}}
.term .cur{{display:inline-block;width:9px;height:18px;vertical-align:-3px;border:1px solid {P["text.accent"]}}}
.sb{{height:28px;display:flex;align-items:center;gap:14px;padding:0 10px;background:{P["status_bar.background"]};border-top:1px solid {P["border"]};color:{P["icon.muted"]};font-size:13px}}
.sb .on{{color:{P["icon.accent"]}}} .sb span{{color:{P["text.muted"]}}}
</style></head><body>
<div class="tb"><span class="tl"><i></i><i></i><i></i></span><b>shop</b><span class="br">{ICO["branch"]}fix-login</span><span class="sp"></span><span class="av"></span></div>
<div class="body">
 <div class="pp">{rows}</div>
 <div class="ct">
  <div class="tabs"><span class="nav">{ICO["back"]}{ICO["fwd"]}</span><span class="tab on">{ICO["file"]}session.ts</span><span class="tab">{ICO["file"]}README.md</span><span class="sp"></span><span class="act">{ICO["plus"]}{ICO["split"]}</span></div>
  <div class="crumb"><span>src/auth/session.ts</span><span class="sp"></span>{ICO["search"]}{ICO["list"]}</div>
  <div class="ed">{code}</div>
  <div class="term"><div class="tabs"><span class="tab on">{ICO["term"]}shop — zsh</span><span class="sp"></span><span class="act">{ICO["plus"]}{ICO["split"]}</span></div><pre>{term}</pre></div>
 </div>
</div>
<div class="sb"><span class="on" style="display:flex;color:{P["icon.accent"]}">{ICO["panel"]}</span>{ICO["branch"]}{ICO["list"]}{ICO["search"]}{ICO["bolt"]}{ICO["check"]}<span class="sp"></span><span>42:7</span><span>TypeScript</span>{ICO["term"]}{ICO["bolt"]}</div>
</body></html>"""

if len(sys.argv) > 2 and sys.argv[1] == "redraw":
    out = Path(sys.argv[2]); out.mkdir(parents=True, exist_ok=True)
    for mode in ("dark", "light"):
        (out / f"zed-redraw-{mode}.html").write_text(zed_window(mode))
        print("wrote", out / f"zed-redraw-{mode}.html")
    sys.exit(0)

ROWS = [("--bg", "#282c33", "editor · toolbar.background", "fundo do terminal e do editor"),
 ("--panel", "#2f343e", "panel.background · surface.background", "barra lateral e painéis"),
 ("--bar", "#3b414d", "title_bar.background · status_bar.background", "barra de título e de status"),
 ("--border", "#464b57", "border", "todas as bordas"),
 ("--hover", "#363c46", "element.hover · border.variant", "linha sob o ponteiro"),
 ("--selected", "#454a56", "element.selected", "linha selecionada"),
 ("--focus", "#47679e", "border.focused", "anel de foco"),
 ("--accent", "#74ade8", "text.accent", "ação principal, links"),
 ("--text", "#dce0e5", "text", "texto"),
 ("--text-2", "#a9afbc", "text.muted", "texto secundário"),
 ("--text-3", "#878a98", "text.placeholder", "metadados"),
 ("--state-working", "#74ade8", "text.accent (info)", "agente trabalhando"),
 ("--state-permission", "#dec184", "warning · conflict", "agente pedindo permissão"),
 ("--state-error", "#d07277", "error · deleted", "agente com erro"),
 ("--state-idle", "#a1c181", "success · created", "agente ocioso"),
 ("--state-subagents", "#b477cf", "players[3] · syntax keyword", "agente com subagentes"),
 ("--state-ended", "#878a98", "text.placeholder", "agente encerrado")]
tok = "".join(f'<tr><td><span class="tok"><i style="background:{v}"></i>{k}</span></td><td class="n">{v}</td><td><code>{z}</code></td><td>{u}</td></tr>' for k, v, z, u in ROWS)

def hexagon(size, color, sw=2.0):
    c = size/2; R = size/2 - 1.2; pts = " ".join(f"{c + R*math.cos(math.radians(-90+60*i)):.2f},{c + R*math.sin(math.radians(-90+60*i)):.2f}" for i in range(6))
    return f'<svg width="{size}" height="{size}" viewBox="0 0 {size} {size}"><polygon points="{pts}" fill="none" stroke="{color}" stroke-width="{sw}" stroke-linejoin="miter"/></svg>'
def menubar(mode):
    ink = "#1b1b1f" if mode == "light" else "#f2f1f6"
    items = [("calmo (ocioso, encerrado)", ink), ("trabalhando", "#5c78e2"), ("com subagentes", "#a449ab"), ("permissão / plano / pergunta", "#a48819"), ("aguardando você", "#ad6e25"), ("erro", "#d36151")]
    xs = "".join(f'<span class="mb-x" title="{n}">{hexagon(18, col)}</span>' for n, col in items)
    return f'<div class="menubar {mode}"><span class="mb-left"><span>Hive</span><span>File</span><span>Edit</span><span>View</span></span>{xs}<span class="mb-clock">Dom 20 dez  19:42</span></div>'

GEN = [("tabbar-active-inactive", "Barra de abas", "Retângulos planos separados por linhas de 1 px. A aba ativa só muda de fundo."),
 ("menu-worktree-linked", "Menus", "Lista arredondada de ícone + texto + tecla, com fios entre grupos. Igual em todo app."),
 ("add-project-initial", "Diálogos", "Título, ×, fio, corpo, fio, botões à direita. O mesmo molde para mais de doze perguntas."),
 ("select-open-grouped", "Selects e campos", "Caixa com seta e lista flutuante com um ✓. Caixa de seleção e slider são os do navegador."),
 ("toast-stack", "Avisos (toasts)", "Cartão com uma faixa colorida à esquerda e um ×."),
 ("empty-no-terminal", "Telas vazias", "Um ícone de contorno, uma frase cinza e um botão azul no meio do nada."),
 ("palette-empty", "Paleta de comandos", "Campo, lista, teclas à direita, rodapé de dicas: a paleta de todo editor."),
 ("tree-states", "Árvore e estados", "Árvore de explorador de arquivos; os estados dos agentes são ícones de prateleira tingidos.")]
thumbs = "".join(f'<figure><div class="im"><img src="img/generic/{f}.webp" alt="{t} hoje" data-zoom loading="lazy"></div><figcaption><b>{t}</b>{d}</figcaption></figure>' for f, t, d in GEN)

# ── section 1.1's own pieces ──
CD, CL = ZED["dark"]["counts"], ZED["light"]["counts"]
GNAME = {"colors": "interface", "states": "estados dos agentes", "git": "git", "diff": "diff", "colorblind": "diff para daltônicos",
         "syntax": "código (sintaxe)", "presence": "presença", "terminal": "terminal"}
def side(mode, name):
    return f"""<div class="pair">
  <figure class="shot"><img src="img/diag/zed-redraw-{mode}.png" alt="Redesenho da janela do Zed no tema {name}" loading="lazy"><figcaption><b>Zed</b> · {name} · <b>redesenho a partir do tema público do Zed, não captura</b></figcaption></figure>
  <figure class="shot"><img src="img/today/main-{mode}.webp" alt="Hive hoje, tema {name}" loading="lazy"><figcaption><b>Hive hoje</b> · {name} · captura do app no transporte de teste</figcaption></figure>
</div>"""
def crop(src, x, y, w, h, alt):
    d, l = src.format(mode="dark"), src.format(mode="light")
    return f'<div class="dz-crop" style="width:{w}px;height:{h}px"><img src="{d}" data-src-dark="{d}" data-src-light="{l}" alt="{alt}" loading="lazy" style="object-position:-{x}px -{y}px;width:{w}px;height:{h}px"></div>'
ZR, HT = "img/diag/zed-redraw-{mode}.png", "img/today/main-{mode}.webp"
STRIPS = [  # name, what to look at, Zed crop, Hive crop (x, y, w, h), each at 1:1
 ("Barra de título", "A mesma altura de 34 px. No tema escuro, exatamente a mesma cor (<code>#3b414d</code>); no claro, uma vizinha.", (0, 0, 420, 35), (0, 0, 420, 35)),
 ("Abas", "Retângulos planos numa barra; a ativa toma o fundo da área de trabalho; fios de 1 px entre elas.", (240, 34, 420, 34), (264, 34, 420, 35)),
 ("Linhas da árvore", "Seta, ícone de traço fino, texto; a selecionada é um preenchimento plano cinza.", (0, 167, 240, 156), (0, 76, 264, 156)),
 ("Barra de status", "Uma faixa fina no rodapé, da cor da barra de título, com ícones pequenos.", (0, 871, 420, 29), (0, 875, 420, 25)),
]
strips = "".join(
    f'<div class="dz-row"><div class="dz-what"><b>{n}</b><span>{d}</span></div>'
    f'<figure>{crop(ZR, *z, "Zed: " + n.lower())}<figcaption>Zed (redesenho)</figcaption></figure>'
    f'<figure>{crop(HT, *h, "Hive hoje: " + n.lower())}<figcaption>Hive hoje (captura)</figcaption></figure></div>'
    for n, d, z, h in STRIPS)
def fulltable(mode):
    rows = ""
    for r in ZED[mode]["rows"]:
        z = r["zed"]; keys = ", ".join(f"<code>{k}</code>" for k in z[:3]) + (f" e mais {len(z) - 3}" if len(z) > 3 else "")
        rows += (f'<tr{"" if z else " class=dz-no"}><td>{GNAME[r["group"]]}</td><td><code>{r["key"]}</code></td>'
                 f'<td><span class="tok"><i style="background:{r["value"]}"></i>{r["value"]}</span></td><td>{keys or "não está no tema do Zed"}</td></tr>')
    return f'<div class="tablewrap"><table><tr><th>Grupo</th><th>Cor do Hive</th><th>Valor</th><th>Chaves do tema do Zed com o mesmo valor</th></tr>{rows}</table></div>'
def bygroup(c):
    return "".join(f'<tr><td>{GNAME[g]}</td><td class="n">{c["groups"][g][1]} de {c["groups"][g][0]}</td></tr>' for g in c["groups"])
groups = (f'<div class="dz-two"><div class="tablewrap"><table><tr><th>One Dark, por grupo</th><th class="n">Iguais ao Zed</th></tr>{bygroup(CD)}'
          f'<tr><td><b>Total do arquivo</b></td><td class="n"><b>{CD["file"][1]} de {CD["file"][0]}</b></td></tr></table></div>'
          f'<div class="tablewrap"><table><tr><th>One Light, por grupo</th><th class="n">Iguais ao Zed</th></tr>{bygroup(CL)}'
          f'<tr><td><b>Total do arquivo</b></td><td class="n"><b>{CL["file"][1]} de {CL["file"][0]}</b></td></tr></table></div></div>')

html = f'''<!-- status: ok -->
<header><span class="num">1 · Diagnóstico</span><h2>Hoje o Hive é o Zed com outro conteúdo</h2>
<p class="sub">Você disse que se baseou no Zed. Fui medir quanto. A resposta: quase tudo o que se vê — as cores, a letra, as barras, as abas, os menus — vem do Zed, valor por valor. E o que não vem do Zed vem da prateleira: componentes que qualquer app tem. O que é só do Hive, os estados dos agentes, está desenhado com ícones genéricos.</p></header>

<h3>1.1 Lado a lado com o Zed</h3>
<p>À esquerda, a janela do Zed <b>redesenhada</b> com as cores do arquivo de tema público dele e a letra IBM Plex. À direita, o Hive de hoje, capturado na cena que uso em todas as comparações desta página: dois agentes trabalhando no <code>shop</code> e um esperando você. Pus no redesenho o mesmo projeto, para a comparação ser justa.</p>
{side("dark", "One Dark")}
{side("light", "One Light")}
<p class="small"><b>O que é o redesenho.</b> Não é uma captura do Zed. Todas as cores vêm do arquivo de tema dele (<a href="https://github.com/zed-industries/zed/blob/main/assets/themes/one/one.json">one.json</a>). As alturas e a arrumação das barras, das abas e da árvore foram lidas das imagens oficiais do Zed: a do <a href="https://github.com/zed-industries/zed/blob/main/assets/readme/screenshot.png">repositório</a> e a da <a href="https://images.zed.dev/docs/project-panel/panel.png">documentação</a>. Os ícones são traços simples meus, não os do Zed. O projeto, o código e o texto do terminal são inventados. A letra do código é a Hive Mono, que tem a mesma base (IBM Plex Mono) da letra de código do Zed.</p>

<h4>Peça por peça, no tamanho real</h4>
<p>Os mesmos quatro pedaços das duas janelas, recortados sem ampliar. <span class="seg" data-target="#dz-strips" data-attr="mode"><button type="button" data-value="dark" aria-pressed="true">Escuro</button><button type="button" data-value="light" aria-pressed="false">Claro</button></span></p>
<div class="dz-strips" id="dz-strips" data-mode="dark">{strips}</div>

<h4>Elemento por elemento</h4>
<div class="tablewrap"><table>
<tr><th>Elemento</th><th>No Zed</th><th>No Hive hoje</th><th>Parentesco</th></tr>
<tr><td><b>Cores do tema escuro</b></td><td>One Dark: editor <code>#282c33</code>, painel <code>#2f343e</code>, barras <code>#3b414d</code>, borda <code>#464b57</code>, destaque <code>#74ade8</code></td><td>Os mesmos valores. <b>{CD["file"][1]} das {CD["file"][0]} cores</b> do arquivo do tema escuro do Hive são idênticas a uma cor do One Dark do Zed. Só nas cores que pintam a interface, <b>{CD["ui"][1]} de {CD["ui"][0]}</b> (contagem abaixo)</td><td><span class="verdict same">cópia</span></td></tr>
<tr><td><b>Cores do tema claro</b></td><td>One Light</td><td>One Light com as cores escurecidas para dar contraste: {CL["file"][1]} de {CL["file"][0]} idênticas, quase todas no terminal ({CL["groups"]["terminal"][1]}); na interface, {CL["ui"][1]} de {CL["ui"][0]}. As outras são vizinhas (erro <code>#d36050</code> contra <code>#d36151</code> do Zed)</td><td><span class="verdict near">derivado</span></td></tr>
<tr><td><b>Letra da interface</b></td><td>IBM Plex Sans (o Zed a chamava de “Zed Plex Sans” até 2025)</td><td>IBM Plex Sans</td><td><span class="verdict same">igual</span></td></tr>
<tr><td><b>Letra do código</b></td><td>Lilex, que é a IBM Plex Mono estendida com ligaduras (até agosto de 2025 era a própria “Zed Plex Mono”)</td><td>Hive Mono, que é a IBM Plex Mono com ligaduras</td><td><span class="verdict same">mesma receita</span></td></tr>
<tr><td><b>Ícones</b></td><td>Conjunto próprio derivado do Lucide: traço fino de 1,2 px, 16 e 14 px, uma cor só</td><td>Phosphor “regular” de 14 px: traço fino, uma cor só. Inclusive nos estados dos agentes</td><td><span class="verdict near">mesma família</span></td></tr>
<tr><td><b>Barra de título</b></td><td>34 px de altura, cor <code>#3b414d</code></td><td>34 px (<code>--bar-h</code>), cor <code>#3b414d</code>, com um logo pequeno e “Hive” numa barra vazia</td><td><span class="verdict same">igual</span></td></tr>
<tr><td><b>Abas</b></td><td>Retângulos planos numa barra de 32 px, divididos por linhas de 1 px; a ativa toma o fundo do editor</td><td>A mesma construção, numa barra de 34 px</td><td><span class="verdict same">igual</span></td></tr>
<tr><td><b>Árvore lateral</b></td><td>Setas, ícone de pasta, linha selecionada com preenchimento plano cinza</td><td>O mesmo desenho, para projetos, worktrees e agentes</td><td><span class="verdict same">igual na forma</span></td></tr>
<tr><td><b>Seleção e ponteiro</b></td><td>Preenchimentos planos <code>#454a56</code> e <code>#363c46</code></td><td>Os mesmos dois valores</td><td><span class="verdict same">cópia</span></td></tr>
<tr><td><b>Barra de status</b></td><td>Faixa fina no rodapé com ícones pequenos</td><td>Faixa de 24 px com o ponto da conexão e a versão</td><td><span class="verdict same">igual</span></td></tr>
<tr><td><b>Paleta de comandos</b></td><td>Modal centrado: campo em cima, lista, teclas à direita, rodapé</td><td>Igual</td><td><span class="verdict same">igual</span></td></tr>
<tr><td><b>Menus e balões</b></td><td>Superfície elevada, canto de 8 px, borda de 1 px, sombra suave</td><td>Igual (<code>--radius-lg</code> 8 px, a mesma sombra)</td><td><span class="verdict same">igual</span></td></tr>
<tr><td><b>Densidade</b></td><td>Texto de 14 px, linhas compactas, tudo colado por fios de 1 px</td><td>Texto de 13 px, linhas de 22 a 26 px, fios de 1 px</td><td><span class="verdict near">mesma escola</span></td></tr>
<tr><td><b>Faixa de ícones à direita</b></td><td>Não tem: os botões dos painéis ficam na barra de status</td><td>Uma faixa vertical de ícones, com um traço azul no selecionado: a “activity bar” do VS Code</td><td><span class="verdict near">de outro editor</span></td></tr>
<tr><td><b>Árvore de agentes com estados</b></td><td>Não existe desta forma</td><td>Projetos → worktrees → agentes, cada agente com seu estado, tempo e atividade</td><td><span class="verdict own">do Hive</span></td></tr>
</table></div>

<h4>A paleta, cor por cor</h4>
<p><b>O que foi contado.</b> O arquivo do tema escuro do Hive (<code>crates/hive/themes/one-dark.json</code>) tem {CD["file"][0]} cores. <b>{CD["file"][1]} delas têm exatamente o valor de uma cor do One Dark do Zed.</b> No tema claro são {CL["file"][1]} de {CL["file"][0]}. Essa conta inclui as cores do terminal e as translúcidas. Olhando só as cores opacas que pintam a interface (sem o terminal e sem o diff para daltônicos), são {CD["ui"][1]} de {CD["ui"][0]} no escuro e {CL["ui"][1]} de {CL["ui"][0]} no claro: era este o número da primeira versão desta página.</p>
{groups}
<p>“Igual” quer dizer: o mesmo valor aparece em algum lugar do tema do Zed. Na maioria das vezes é também o mesmo papel (fundo, barra, borda, texto), como mostram as 17 cores mais visíveis:</p>
<div class="tablewrap"><table><tr><th>Variável do Hive</th><th class="n">Valor</th><th>Chave no tema do Zed com o mesmo valor</th><th>Onde aparece no Hive</th></tr>{tok}</table></div>
<details class="dz-all"><summary>A lista inteira do tema escuro: as {CD["file"][0]} cores, uma por linha</summary>{fulltable("dark")}</details>
<details class="dz-all"><summary>A lista inteira do tema claro: as {CL["file"][0]} cores</summary>{fulltable("light")}</details>
<p class="small">Conferido por programa (<code>tools/zedmatch.py</code>, nas fontes desta página) contra o arquivo <a href="https://github.com/zed-industries/zed/blob/main/assets/themes/one/one.json">assets/themes/one/one.json</a> do Zed. Das cores de estado, só o laranja de “aguardando você” (<code>#e08a5a</code>) não está lá. Os cinzas da janela são os da variante do Zed, não os de outro One Dark: o fundo é <code>#282c33</code> nos dois.</p>

<div class="note"><p><b>O que isso quer dizer.</b> O Hive não “lembra” o Zed: ele usa o tema do Zed, a letra do Zed e a construção de barras, abas e menus do Zed. Trocar só as cores não resolve, porque a forma continua sendo a dele. E pintar por cima não cria identidade: identidade vem do que só o Hive tem.</p></div>

<h3>1.2 O que é de prateleira</h3>
<p>A tarefa 33.1 listou <b>91 pontos</b> que parecem componente pronto, área por área (barra lateral 14, abas e terminais 10, editor e diff 12, painel 18, diálogos 11, Configurações 12, fluxos 14). Agrupados, são quinze tipos de peça. Os oito que mais pesam:</p>
<div class="thumbs">{thumbs}</div>
<p>Os outros sete: botões (três aparências para tudo, sem ordem de importância), selos e pílulas (três formatos para o mesmo tipo de marca), balões de dica (os do navegador), barra de busca, conteúdo renderizado (o Markdown é a folha de estilo do GitHub), a tela de “sem conexão” (um cartão sem nada do Hive, justo na hora em que nada funciona) e as Configurações (uma coluna de rótulo, controle e texto cinza).</p>
<p><b>O padrão por trás:</b> nenhum componente foi desenhado a partir do que o Hive é. Todos respondem “como um editor faz isso?”. Nenhum responde “como um app que observa agentes faz isso?”.</p>

<h3>1.3 Como os outros construíram uma cara</h3>
<p>Olhei treze ferramentas: as melhores do gênero e as outras de agentes. O que torna cada uma reconhecível <em>numa olhada</em>:</p>
<div class="tablewrap"><table>
<tr><th>Ferramenta</th><th>Reconhecível por</th><th>Cor e letra</th><th>Ideia de tela que é dela</th></tr>
<tr><td><b>Linear</b></td><td>Quase preto, pouco contraste de cor, listas densas e calmas. O visual mais copiado</td><td>Fundo <code>#08090a</code>, Inter</td><td>Lista, quadro e linha do tempo com o mínimo de moldura</td></tr>
<tr><td><b>Raycast</b></td><td>Vermelho-coral brilhando sobre preto, numa janela flutuante</td><td><code>#FF6363</code> sobre <code>#151515</code>, Inter</td><td>A barra de comandos é o app inteiro</td></tr>
<tr><td><b>Warp</b></td><td>Blocos; na marca de 2026, títulos em letra semi-mono e cantos retos</td><td>Azeret SemiMono, azul <code>#2a1eff</code></td><td>Cada comando e sua saída viram um bloco</td></tr>
<tr><td><b>Ghostty</b></td><td>O fantasma dentro do terminal (só o ícone); o app é nativo e sem marca</td><td>Azul <code>#3551f3</code>, JetBrains Mono</td><td>Nenhuma: a identidade é o ícone e a velocidade</td></tr>
<tr><td><b>Arc</b></td><td>A barra lateral tingida pela cor de cada Espaço</td><td>Cor escolhida pelo usuário</td><td>Espaços com tema próprio</td></tr>
<tr><td><b>Nova</b></td><td>Espiral colorida no ícone, ícones coloridos na barra lateral</td><td>Roxo e rosa; controles nativos do Mac</td><td>Barra lateral com docas empilhadas</td></tr>
<tr><td><b>Things</b></td><td>Papel branco, caixa de seleção azul, o botão + mágico</td><td>Letra do sistema, azul <code>#2576eb</code></td><td>Arrastar o + para onde a tarefa deve nascer</td></tr>
<tr><td><b>Tower</b></td><td>A torre de controle com a faixa xadrez (ícone)</td><td>Amarelo <code>#ffc600</code> e azul-marinho, Inter</td><td>Desfazer qualquer coisa com ⌘Z</td></tr>
<tr><td><b>GitButler</b></td><td>Verde-água e as “raias”: cada branch uma coluna</td><td>Turquesa, Inter + letra de título própria</td><td>Arrastar mudanças entre raias</td></tr>
<tr><td><b>Conductor</b></td><td>Um “C” feito de blocos brancos sobre preto; janela de três colunas</td><td>Escuros quentes <code>#2c2826</code>, Geist</td><td>Uma área de trabalho por tarefa; indicadores de estado em “matriz”</td></tr>
<tr><td><b>Cursor</b> (agentes)</td><td>O cubo (silhueta de hexágono); neutros de papel quente</td><td>Laranja <code>#f54e00</code>, letra própria + serifa</td><td>Agentes agrupados; seção “precisa de atenção”</td></tr>
<tr><td><b>Claude</b> (desktop)</td><td>Estrela cor de barro sobre papel quente, voz com serifa</td><td>Barro <code>#d97757</code>, papel <code>#faf9f5</code></td><td>Painéis de conversa, diff e terminal arrumáveis</td></tr>
<tr><td><b>Codex</b> (app)</td><td>Preto e branco puro</td><td>Sem cor, letra própria</td><td>Sino com conversas “rodando” e “esperando você”</td></tr>
</table></div>

<div class="terr">
  <div class="card flat"><h4>Território ocupado</h4><ul>
    <li><b>Quase preto + índigo + Inter + fios finos:</b> Linear e todos os que o imitam.</li>
    <li><b>Neutros quentes + laranja ou barro:</b> Claude, Cursor, Conductor. É o canto mais cheio da categoria do Hive.</li>
    <li><b>Preto e branco com conversa no centro:</b> Codex, Conductor, o cubo do Cursor.</li>
    <li><b>Azul elétrico:</b> Warp, Ghostty, Arc, Things, Tower. E o azul-acinzentado do Zed.</li>
    <li><b>Títulos em letra mono e cantos retos:</b> a marca nova do Warp.</li>
    <li><b>Tudo o que tem forma de abelha:</b> hexágono, colmeia de barras empilhadas, abelha, amarelo-mel sobre preto (item 1.4).</li>
  </ul></div>
  <div class="card flat"><h4>Território livre</h4><ul>
    <li><b>A cor reservada ao estado do agente</b>, com a moldura sem cor de marca. Em todos os outros, o estado é um pontinho acessório.</li>
    <li><b>Os estados separados por forma, não só por cor.</b> Todos os concorrentes juntam estados: no app do Claude Code, segundo relatos de usuários no repositório dele, “pedindo permissão” e “terminou, esperando você” aparecem como o mesmo ponto amarelo.</li>
    <li><b>“Quem precisa de mim agora?” como a tela principal.</b> Hoje é sempre uma vista secundária: um filtro, um sino, um atalho.</li>
    <li><b>Um instrumento, não uma conversa.</b> O rosto de todos é uma caixa de mensagem. O Hive só observa: o rosto dele pode ser o terminal e o quadro de estados.</li>
    <li><b>Verde e magenta</b> como cor de marca. E o âmbar, se for assumido de propósito: em quase todos ele já quer dizer “precisa de você”.</li>
  </ul></div>
</div>
<h4>Como os outros mostram o estado de um agente</h4>
<p>O padrão do mercado: girando = trabalhando, âmbar = precisa de você, azul = não lido, vermelho = erro, cinza = parado. <b>Nenhum</b> separa os estados que o Hive já separa (trabalhando, com subagentes, pedindo permissão, pedindo aprovação de plano, perguntando, aguardando você, erro, ocioso, encerrado). O Zed usa um triângulo amarelo, um X vermelho, um ponto azul e um giro; o Warp, quadrado amarelo, triângulo vermelho e ✓ verde; o Conductor está indo na mesma direção com indicadores animados. <b>É aqui que o Hive já está na frente, e é aqui que ele pode ser reconhecido.</b></p>

<h3>1.4 O logo de hoje</h3>
<div class="fin">
  <div>
    <p><b>O que é:</b> um favo de sete células cinza com uma célula cor de mel acesa, sobre um quadrado arredondado cinza-azulado (a cor do One Dark). A ideia é boa e é a do produto: vários agentes, um chamando.</p>
    <p><b>O que lembra:</b> o favo de hexágonos é o desenho mais comum do mundo para qualquer coisa chamada “hive”. O Honeycomb.io é um punhado de hexágonos coloridos; Hive.com, Hive Home, beehiiv e Bumble usam a colmeia de barras; HiveMQ e Apache Hive, a abelha amarela e preta. Entre os ícones de um Dock, o nosso não tem silhueta própria.</p>
    <p><b>Como se comporta pequeno:</b> a 32 px as sete células ainda se leem. A 16 px viram uma mancha, e a célula acesa, a ideia do ícone, some.</p>
    <p><b>Na barra de menus</b> o Hive desenha outra coisa: um hexágono vazado, que só muda de <em>cor</em> conforme o estado mais urgente. É o único lugar do app em que o estado depende só da cor, e é o lugar em que você olha de relance.</p>
  </div>
  <div>
    <div class="stage dk"><div class="sizes" style="margin:0">
      <figure><img src="img/logo/today-256.png" width="128" height="128" alt="Ícone atual"><span>128</span></figure>
      <figure><img src="img/logo/today-64.png" width="64" height="64" alt=""><span>64</span></figure>
      <figure><img src="img/logo/today-64.png" width="32" height="32" alt=""><span>32</span></figure>
      <figure><img src="img/logo/today-32.png" width="16" height="16" alt=""><span>16</span></figure>
    </div></div>
    <div class="mbrow">{menubar("light")}{menubar("dark")}</div>
    <p class="small">Barra de menus de hoje, da esquerda para a direita: calmo, trabalhando, com subagentes, permissão, aguardando você, erro. A forma é sempre a mesma.</p>
  </div>
</div>

<h3>O que já é do Hive e vale manter</h3>
<ul>
  <li><b>Os estados dos agentes</b> como conceito: um nome, uma cor e uma forma para cada um, iguais na árvore, nas abas e na caixa de entrada.</li>
  <li><b>A densidade:</b> oito agentes e cinco worktrees cabem numa tela sem rolar.</li>
  <li><b>O terminal como conteúdo:</b> nada compete com ele.</li>
  <li><b>A ideia do logo:</b> muitos, e um chamando.</li>
</ul>
<p class="small">Fontes do item 1.1: <a href="https://github.com/zed-industries/zed/blob/main/assets/settings/default.json">default.json</a>, <a href="https://github.com/zed-industries/zed/blob/main/assets/themes/one/one.json">one.json</a>, <a href="https://github.com/zed-industries/zed/pull/36084">PR #36084 (letras)</a>, <a href="https://github.com/mishamyrt/Lilex">Lilex</a>, <a href="https://github.com/zed-industries/zed/blob/main/crates/icons/README.md">ícones</a>, <a href="https://zed.dev/brand">zed.dev/brand</a>, <a href="https://zed.dev/docs/visual-customization">documentação</a>. Do item 1.3: as páginas de marca e de documentação de cada ferramenta (<a href="https://linear.app/brand">Linear</a>, <a href="https://www.raycast.com/press">Raycast</a>, <a href="https://www.warp.dev/brand/tokens">Warp</a>, <a href="https://ghostty.org/docs/about">Ghostty</a>, <a href="https://nova.app/">Nova</a>, <a href="https://culturedcode.com/things/">Things</a>, <a href="https://www.git-tower.com/mac">Tower</a>, <a href="https://blog.gitbutler.com/but-head-font">GitButler</a>, <a href="https://www.conductor.build/">Conductor</a>, <a href="https://cursor.com/brand">Cursor</a>, <a href="https://code.claude.com/docs/en/desktop">Claude</a>, <a href="https://openai.com/brand/">OpenAI</a>), lidas em 20/12/2026. As imagens do Zed são dele e ficam só nesta cópia de trabalho.</p>
'''
open("parts/10-diagnosis.html", "w").write(html)
print("ok")
