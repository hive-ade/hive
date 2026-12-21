#!/usr/bin/env python3
"""Section 3 (logo): the sheet of sixteen concepts and the three finalists, fully developed."""
import sys, subprocess
from pathlib import Path
SRC = Path(__file__).resolve().parent
sys.path.insert(0, str(SRC / "logo"))
import marks as MK
import final as F

VERDICT = {
 "hoje": ("hoje", "no", "Vira mancha a 16 px e é mais um favo de hexágonos."),
 "trio": ("descartado", "no", "Aguenta o tamanho pequeno, mas três hexágonos é desenho de prateleira."),
 "habitada": ("descartado", "no", "Hexágono com um ponto dentro: já existe às dezenas."),
 "anel": ("escolha provisória", "", ""),
 "hsinal": ("alternativa", "alt", ""),
 "hcaixas": ("alternativa", "alt", ""),
 "hneg": ("descartado", "no", ""),
 "entrada": ("reserva", "no", "Boa ideia e boa silhueta. Fica de reserva: o “C” aberto lembra outras marcas de letra C."),
 "danca": ("descartado", "no", "A história é a melhor de todas, mas ninguém lê o desenho sem a legenda."),
 "enxame": ("descartado", "no", ""),
 "vigia": ("descartado", "no", "Pequeno, parece duas setas de interface."),
 "ramos": ("descartado", "no", ""),
 "caixa": ("descartado", "no", "Parece uma pilha de servidores, e colmeia de barras já é de Hive.com, Hive Home, beehiiv e Bumble."),
 "enchendo": ("descartado", "no", "Bonita como indicador de progresso; como marca, o nível do mel parece um sorriso."),
 "hmin": ("reserva", "no", "Fica como ideia para a palavra escrita: o pingo do “i” de hive como sinal."),
 "sete": ("descartado", "no", "Fica como ilustração para a tela de boas-vindas, não como marca."),
}
def sheet():
    out = []
    for k, (name, note, _svg) in MK.M.items():
        tag, cls, why = VERDICT[k]
        pick = " pick" if tag.startswith("escolha") else ""
        small = "".join(f'<span>{MK.svg(k, s, ink="#eceae4")}</span>' for s in (32, 16)) + "".join(f'<span class="l">{MK.svg(k, s, hl="#d98a00", ink="#19181a")}</span>' for s in (32, 16))
        out.append(f'<article class="{pick.strip()}"><span class="tag {cls}">{tag}</span><div class="big">{MK.svg(k, 112)}</div><div class="row">{small}</div><b>{name}</b><p>{note}{" <em>" + why + "</em>" if why else ""}</p></article>')
    return '<div class="sheet">' + "".join(out) + "</div>"

def nb(kind):
    g = {"browser": ("#58b0ff", "#1767e0", '<circle cx="512" cy="512" r="250" fill="none" stroke="#fff" stroke-width="56"/><path d="M640,384L566,566L384,640L458,458Z" fill="#fff"/>'),
         "mail": ("#7fd6ff", "#1b8fe8", '<rect x="250" y="340" width="524" height="344" rx="48" fill="#fff"/><path d="M276,378L512,560L748,378" fill="none" stroke="#1b8fe8" stroke-width="40"/>'),
         "term": ("#3a3d44", "#0e0f12", '<path d="M300,380L450,512L300,644" fill="none" stroke="#fff" stroke-width="60" stroke-linecap="round" stroke-linejoin="round"/><path d="M520,650H730" stroke="#fff" stroke-width="60" stroke-linecap="round"/>'),
         "notes": ("#fffbe6", "#ffd84d", '<path d="M300,400H724M300,512H724M300,624H600" stroke="#7a5b00" stroke-width="44" stroke-linecap="round"/>'),
         "music": ("#ff8493", "#e8284f", '<circle cx="420" cy="660" r="80" fill="#fff"/><circle cx="660" cy="610" r="80" fill="#fff"/><path d="M475,660V340L715,290V610" fill="none" stroke="#fff" stroke-width="50"/>'),
         "gear": ("#c4c8d0", "#6f7480", '<circle cx="512" cy="512" r="120" fill="none" stroke="#fff" stroke-width="80"/><circle cx="512" cy="512" r="250" fill="none" stroke="#fff" stroke-width="70" stroke-dasharray="90 67"/>')}[kind]
    return f'<svg class="ico" viewBox="0 0 1024 1024" aria-hidden="true"><defs><linearGradient id="nb{kind}" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="{g[0]}"/><stop offset="1" stop-color="{g[1]}"/></linearGradient></defs><path d="{F.SQ}" fill="url(#nb{kind})"/>{g[2]}</svg>'
def dock(key, dark):
    look = "dark" if dark else "default"
    hive = F.appicon(key, look, 56, uid=f"dock{int(dark)}").replace("<svg ", '<svg class="ico" ', 1)
    items = [nb("browser"), nb("mail"), nb("term"), hive, nb("notes"), nb("music"), nb("gear")]
    cells = "".join(f'<span>{s}{"<i class=dot></i>" if i == 3 else ""}</span>' for i, s in enumerate(items))
    return f'<div class="dockwrap{" dark" if dark else ""}"><div class="dock">{cells}</div></div>'
def menubar(key, mode):
    ink = "#1b1b1f" if mode == "light" else "#f2f1f6"
    cols = {"light": {}, "dark": {"permission": "#f0b429", "you": "#ff9a4d", "error": "#ff6b5e"}}[mode]
    xs = ""
    for st in F.SLOT:
        s = F.menubar(key, st, ink)
        if st in cols: s = s.replace(F.SLOT[st][1], cols[st])
        xs += f'<span class="mb-x" style="opacity:1" title="{F.SLOT[st][0]}">{s}</span>'
    return f'<div class="menubar {mode}"><span class="mb-left"><span>Hive</span><span>File</span><span>Edit</span><span>View</span></span>{xs}<span class="mb-clock">Dom 20 dez  19:42</span></div>'
def big_states(key):
    return '<div class="statesrow">' + "".join(f'<span>{F.menubar(key, st, "currentColor", 36)}{F.SLOT[st][0]}</span>' for st in F.SLOT) + "</div>"

WM = {"anel": ("Atkinson Hyperlegible Next", 650, "-0.01em", "Hive"), "hsinal": ("Instrument Sans", 600, "-0.02em", "hive"), "hcaixas": ("Inter", 650, "-0.02em", "Hive")}
def wordmark(key, ink, hl):
    fam, w, ls, txt = WM[key]
    if key == "hsinal":
        txt = 'h<span class="idot" style="--hl:' + hl + '">ı</span>ve'
    return f'<div class="wm" style="color:{ink}">{F.mark(key, 46, ink, hl)}<span style="font-family:\'{fam}\',sans-serif;font-weight:{w};letter-spacing:{ls}">{txt}</span></div>'

FIN = {
 "anel": dict(name="Anel", role="escolha provisória", idea="Seis paredes de uma célula, soltas: seis agentes à sua volta. A que acende é a que precisa de você.",
   why=["É a ideia do logo de hoje (muitos, e um chamando) dita com uma célula em vez de sete: aguenta 16 px.", "Dando a volta devagar, a parede acesa é o indicador de “trabalhando”: a marca e o estado são o mesmo desenho.", "É a que menos rompe com o que existe: quem conhece o Hive reconhece."],
   risk="Continua na família do hexágono, a mais cheia que existe, e sem a parede acesa lembra um anel de carregamento. O que a separa das outras é a parede acesa e os seis traços soltos; vale manter os dois sempre."),
 "hsinal": dict(name="H‑sinal", role="alternativa", idea="As duas paredes de uma célula e, no lugar da barra do H, o sinal do agente.",
   why=["É um H, é uma célula aberta e é um agente entre duas paredes, ao mesmo tempo. Nenhum hexágono fechado.", "Na barra de menus o ponto vira a forma do estado mais urgente.", "Três formas simples. Aguenta 16 px sem perder nada e tem silhueta própria no Dock."],
   risk="A ideia “H + hexágono” é parente do logo da HashiCorp (um H dentro de um contorno de hexágono); aqui não há contorno nem barra, mas o parentesco existe. Muito pequeno, lembra o ícone de “centralizar” dos programas de desenho."),
 "hcaixas": dict(name="H de caixas", role="alternativa", idea="Sete caixas formam o H. Uma está acesa.",
   why=["Abandona o hexágono de vez.", "É uma grade: funciona em qualquer tamanho.", "Nasceu junto com a direção C, que foi descartada; fica aqui só como registro."],
   risk="Letra feita de blocos é o caminho do Conductor (um “C” de blocos brancos sobre preto), concorrente direto. A busca também achou um registro de marca nos EUA descrito como “sete quadrados azuis em forma de H”. Pequeno, parece o ícone de “grade de apps”, e na barra de menus de uma tela comum a forma do estado quase não se lê entre as caixas."),
}
def spin(size, ink, hl):
    b, l = F.MARKS["anel"]
    segs = (l + b).replace("{c}", ink).split("/><path")
    segs = [x if x.startswith("<path") else "<path" + x for x in segs]; segs = [x if x.endswith("/>") else x + "/>" for x in segs]
    out = "".join(x.replace("<path", f'<path class="sp" style="--i:{i};--hl:{hl};--ink:{ink}"', 1) for i, x in enumerate(segs))
    return f'<svg viewBox="0 0 96 96" width="{size}" height="{size}" role="img" aria-label="Trabalhando">{out}</svg>'
def lockup(fam, weight, ink, hl, stacked=False):
    st = "flex-direction:column;gap:10px;font-size:34px" if stacked else ""
    return f'<div class="wm" style="color:{ink};{st}">{F.mark("anel", 46 if not stacked else 64, ink, hl)}<span style="font-family:\'{fam}\',sans-serif;font-weight:{weight};letter-spacing:-0.015em">Hive</span></div>'
def anel_extra():
    out = SRC.parent / "identity" / "img" / "logo" / "anel"; out.mkdir(parents=True, exist_ok=True)
    (out / "icon.svg").write_text(F.appicon("anel", "default", 1024, uid="file"))
    (out / "body.svg").write_text(F.layer("anel", "body")); (out / "lit.svg").write_text(F.layer("anel", "lit"))
    bg = F.PAL["anel"]
    def ext(h): return "extended-srgb:" + ",".join(f"{int(h[i:i+2], 16)/255:.5f}" for i in (1, 3, 5)) + ",1.00000"
    fonts = [("Atkinson Hyperlegible Next", 650, "direção A"), ("Instrument Sans", 600, "direção B"), ("Inter", 650, "direção D")]
    locks = "".join(f'<figure style="margin:0"><div class="stage dk" style="padding:20px">{lockup(f, w, "#f4f2ea", "#f0a72a")}</div><div class="stage lt" style="padding:20px;margin-top:8px">{lockup(f, w, "#19181a", "#d98a00")}</div><figcaption class="small" style="padding-top:6px">{f} · {d}</figcaption></figure>' for f, w, d in fonts)
    return f'''
<div class="grid g2" style="gap:22px;align-items:start;margin-top:8px">
  <div>
    <h4 style="margin-top:0">A marca em movimento</h4>
    <div class="stage dk" style="padding:22px"><div class="sizes" style="margin:0;align-items:center">{spin(72, "#5d5a55", "#f4f2ea")}{spin(28, "#5d5a55", "#f4f2ea")}{spin(16, "#5d5a55", "#f4f2ea")}</div></div>
    <p class="small">Uma parede clara dá a volta, uma por vez, a cada 2,4 segundos (o ritmo que o Hive já usa): é o indicador de “trabalhando”, nos tamanhos de 72, 28 e 16 px. Com “reduzir movimento” ligado no sistema, fica parada.</p>
    <h4>Corte pequeno, de 14 a 20 px</h4>
    <figure class="shot" style="margin:0"><img src="img/logo/anel-small-px.png" width="880" height="304" alt="O Anel a 14, 16 e 20 px: em cima o desenho normal, embaixo o corte pequeno" loading="lazy" style="image-rendering:pixelated"><figcaption>Numa tela comum (1x), ampliado: em cima o desenho normal, embaixo o corte pequeno, a 14, 16 e 20 px.</figcaption></figure>
    <p class="small">Abaixo de 20 px as seis paredes do desenho normal se fecham num círculo. Por isso a marca tem um segundo corte, com paredes mais finas e vãos mais largos, para a barra de título e para os lugares pequenos. A 14 px, mesmo assim, ela é mais um anel com uma parte acesa do que um hexágono: é o limite desta marca.</p>
    <h4>Fundo claro, como alternativa</h4>
    <div class="dockwrap" style="display:block;padding:18px"><div class="icons4" style="color:#fff;grid-template-columns:repeat(4,minmax(0,1fr))"><figure>{F.appicon("anel", "default", 150, uid="x1")}<figcaption>Escuro neutro (o proposto)</figcaption></figure><figure>{F.appicon("anel", "light", 150, uid="x2")}<figcaption>Claro</figcaption></figure></div></div>
    <p class="small">O fundo do ícone deixou de ser verde, pelo mesmo motivo da tonalidade da direção A. O brilho atrás da parede acesa também saiu: era enfeite.</p>
  </div>
  <div>
    <h4 style="margin-top:0">A palavra, na letra de cada direção</h4>
    <div class="grid g3" style="gap:10px">{locks}</div>
    <h4>Os arquivos</h4>
    <p class="small">Os três SVG já estão prontos nesta pasta: <a href="img/logo/anel/icon.svg">icon.svg</a> (o ícone inteiro, 1024 px), <a href="img/logo/anel/body.svg">body.svg</a> e <a href="img/logo/anel/lit.svg">lit.svg</a> (as duas camadas, em preto, como o Icon Composer pede). No <code>icon.json</code> mudam só três valores:</p>
    <pre style="font-size:12px;overflow:auto">"fill": {{ "linear-gradient": [ "{ext(bg["default"][0])}",
                                "{ext(bg["default"][1])}" ] }}
grupo "Lit"   → lit.svg,  cor "{ext("#f7b945")}"   (igual à de hoje)
grupo "Walls" → body.svg, cor "{ext("#e6e9ef")}"   (igual à de hoje)</pre>
    <p class="small">As duas camadas continuam de vidro, com o mesmo brilho, sombra e translucidez do ícone atual; a aparência “tingida” usa as mesmas regras de hoje (parede acesa a 100% de branco, as outras a 60%).</p>
  </div>
</div>'''

def finalist(key):
    f = FIN[key]
    looks = [("default", "Padrão"), ("dark", "Escuro"), ("clear", "Transparente"), ("tinted", "Tingido")]
    extra = anel_extra() if key == "anel" else ""
    icons = "".join(f'<figure>{F.appicon(key, lk, 150, uid="lk")}<figcaption>{cap}</figcaption></figure>' for lk, cap in looks)
    sizes = "".join(f'<figure>{F.appicon(key, "default", s, uid=f"sz{s}")}<span>{s}</span></figure>' for s in (128, 64, 32, 16))
    bgs = F.PAL[key]["default"]
    bgsvg = f'<svg viewBox="0 0 1024 1024"><defs><linearGradient id="ly{key}" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="{bgs[0]}"/><stop offset="1" stop-color="{bgs[1]}"/></linearGradient></defs><path d="{F.SQ}" fill="url(#ly{key})"/></svg>'
    def lay(which): return F.layer(key, which).replace('width="1024" height="1024" ', "").replace("#000000", "currentColor")
    why = "".join(f"<li>{w}</li>" for w in f["why"])
    return f'''
<div style="margin-top:26px"><h3 style="margin:0">{f["name"]} <span class="small" style="font-weight:400">· {f["role"]}</span></h3><p style="margin:4px 0 0">{f["idea"]}</p></div>
<div class="fin">
  <div>
    <div class="grid g2" style="gap:12px">
      <div class="stage dk">{F.mark(key, 150, "#f4f2ea", "#f0a72a")}</div>
      <div class="stage lt">{F.mark(key, 150, "#19181a", "#d98a00")}</div>
    </div>
    <ul style="margin-top:14px">{why}</ul>
    <p class="small"><b>Com o que se parece, sem enfeite:</b> {f["risk"]}</p>
    <h4>A palavra e as versões de uma cor</h4>
    <div class="grid g2" style="gap:12px">
      <div class="stage dk" style="padding:20px">{wordmark(key, "#f4f2ea", "#f0a72a")}</div>
      <div class="stage lt" style="padding:20px">{wordmark(key, "#19181a", "#d98a00")}</div>
      <div class="stage dk" style="padding:18px"><div class="sizes" style="margin:0">{"".join(f"<figure>{F.mark(key, s, '#ffffff', '#ffffff')}<span>{s}</span></figure>" for s in (64, 32, 16))}</div></div>
      <div class="stage lt" style="padding:18px"><div class="sizes" style="margin:0">{"".join(f"<figure>{F.mark(key, s, '#000000', '#000000')}<span>{s}</span></figure>" for s in (64, 32, 16))}</div></div>
    </div>
    <h4>Na barra de menus</h4>
    <div class="mbrow">{menubar(key, "light")}{menubar(key, "dark")}</div>
    <div class="grid g2" style="gap:12px"><figure style="margin:0"><img src="img/logo/{key}-mb-light.png" alt="Barra de menus clara, tela comum, ampliada" style="image-rendering:pixelated;width:100%;border-radius:6px"></figure><figure style="margin:0"><img src="img/logo/{key}-mb-dark.png" alt="Barra de menus escura, tela comum, ampliada" style="image-rendering:pixelated;width:100%;border-radius:6px"></figure></div>
    <p class="small">Em cima, no tamanho real (18 pt; numa tela Retina o macOS usa o desenho de 36 px). Embaixo, como fica numa tela comum (1x), ampliado. Da esquerda para a direita:</p>
    {big_states(key)}
    <p class="small">Calmo ou só trabalhando, o ícone é um “template”: uma cor só, que o macOS pinta de preto ou branco. Com um agente precisando de você, o meio muda de <b>forma</b> e ganha cor. As formas do meio seguem a família de estados da direção que você escolher; aqui estão as mais simples.</p>
  </div>
  <div>
    <h4 style="margin-top:0">Ícone do app, nas quatro aparências do macOS 26</h4>
    <div class="dockwrap" style="display:block;padding:18px"><div class="icons4" style="color:#fff">{icons}</div></div>
    <p class="small">Aproximações desenhadas aqui: o vidro de verdade é o macOS que aplica sobre as camadas.</p>
    <h4>Tamanhos</h4>
    <div class="stage" style="padding:18px"><div class="sizes" style="margin:0">{sizes}
      <figure><img src="img/logo/{key}-px.png" alt="32 e 16 px numa tela comum, ampliados" style="image-rendering:pixelated;height:128px;width:auto;border-radius:6px"><span>32 e 16 px em tela comum, ampliados 4×</span></figure></div></div>
    <h4>As camadas (como vai no <code>AppIcon.icon</code>)</h4>
    <div class="layers"><figure>{bgsvg}<figcaption>Fundo: um degradê, definido no <code>icon.json</code></figcaption></figure><figure>{lay("body")}<figcaption>Camada “corpo”: um SVG de uma cor, com vidro</figcaption></figure><figure>{lay("lit")}<figcaption>Camada “aceso”: um SVG, cor de âmbar, com vidro</figcaption></figure></div>
    <h4>No Dock</h4>
    <div class="mbrow">{dock(key, False)}{dock(key, True)}</div>
    <p class="small">Os vizinhos são ícones genéricos, desenhados só para dar escala.</p>
  </div>
</div>{extra}'''

LOOK = [
 ("Hive.com", "Quadrado laranja com três barras empilhadas", "longe", "longe", "longe"),
 ("Apache Hive", "Abelha-elefante amarela", "longe", "longe", "longe"),
 ("HiveMQ", "Círculo amarelo com uma abelha preta", "longe", "longe", "longe"),
 ("Honeycomb.io", "Punhado de hexágonos coloridos", "parente", "longe", "longe"),
 ("Hex", "Palavra “hex” em pixels cor-de-rosa", "longe", "longe", "parente"),
 ("Bumble", "Hexágono amarelo com três barras", "parente", "longe", "longe"),
 ("beehiiv · Hive Home", "Colmeia de faixas empilhadas", "longe", "longe", "longe"),
 ("Zed", "Um “Z” quadrado, azul", "longe", "longe", "longe"),
 ("HashiCorp", "Um H preto dentro de um contorno de hexágono", "parente", "parente", "longe"),
 ("HackerRank", "Um H ao lado de um retângulo verde", "longe", "parente", "longe"),
 ("Cursor", "Um cubo com silhueta de hexágono", "parente", "longe", "longe"),
 ("Conductor", "Um “C” de blocos brancos sobre preto", "longe", "longe", "perto"),
 ("Ícones genéricos", "Anel de carregamento · “centralizar” · grade de apps", "perto", "parente", "perto"),
]
def lookalike():
    cls = {"longe": "own", "parente": "near", "perto": "same"}
    rows = "".join(f'<tr><td><b>{n}</b></td><td>{d}</td>' + "".join(f'<td><span class="verdict {cls[v]}">{v}</span></td>' for v in (a, b, c)) + "</tr>" for n, d, a, b, c in LOOK)
    return f'<div class="tablewrap"><table><tr><th>Marca</th><th>O desenho dela</th><th>Anel</th><th>H‑sinal</th><th>H de caixas</th></tr>{rows}</table></div>'

def raster():
    """1x pictures (pixel honest): the menu bar strips and the 32/16 px app icons."""
    h = '<!doctype html><meta charset="utf-8"><style>body{margin:0;background:#888}.mb{display:inline-flex;gap:12px;padding:5px 10px;align-items:center}.l{background:#e4e2ea}.d{background:#24222c}.px{display:inline-flex;gap:8px;align-items:center;padding:8px}svg{display:block}</style>'
    for k in F.MARKS:
        for m, ink in (("light", "#1b1b1f"), ("dark", "#f2f1f6")):
            cols = {} if m == "light" else {"permission": "#f0b429", "you": "#ff9a4d", "error": "#ff6b5e"}
            xs = ""
            for st in F.SLOT:
                s = F.menubar(k, st, ink)
                if st in cols: s = s.replace(F.SLOT[st][1], cols[st])
                xs += s
            h += f'<div><div class="mb {m[0]}" id="{k}-mb-{m}">{xs}</div></div>'
        h += f'<div><div class="px l" id="{k}-px">{F.appicon(k, "default", 32, uid="r32")}{F.appicon(k, "default", 16, uid="r16")}</div></div>'
    (SRC / "logo" / "raster.html").write_text(h)

HTML = f'''<!-- status: ok -->
<header><span class="num">3 · Logo</span><h2>A marca: o Anel, por enquanto</h2>
<p class="sub">Dezesseis conceitos desenhados de verdade e três levados até o fim: ícone do app nas quatro aparências do macOS 26, tamanhos até 16 px, Dock, barra de menus com os estados, a palavra escrita e as versões de uma cor. Você escolheu o <b>Anel</b> por enquanto; ele vale para qualquer direção, porque a marca e a direção são escolhas separadas.</p></header>

<h3>3.1 O que a marca tem de fazer</h3>
<div class="grid g3">
  <div class="card flat"><h4>Dizer o que o Hive é</h4><p>Muitos agentes, e um chamando. Ou: alguém que observa. Não “abelha”, não “mel”, não “inteligência artificial”.</p></div>
  <div class="card flat"><h4>Viver a 16 px</h4><p>O lugar em que você mais vê o logo é a barra de menus, com 18 pontos de altura. Lá ele também mostra o estado dos agentes, e não pode depender só da cor.</p></div>
  <div class="card flat"><h4>Não ser mais um hexágono</h4><p>Hexágono, favo, abelha e amarelo sobre preto já são de muita gente. A marca pode lembrar a colmeia; não pode ser o clipart dela.</p></div>
</div>

<h3>3.2 Dezesseis conceitos</h3>
<p>Cada um aparece grande e nos tamanhos de 32 e 16 px, sobre escuro e sobre claro. O tamanho pequeno é o teste que mais elimina.</p>
{sheet()}

<h3>3.3 A escolha provisória: o Anel</h3>
<div class="note"><p><b>Você escolheu o Anel por enquanto (20/12).</b> Ele está desenvolvido por inteiro abaixo. As outras duas marcas que eu tinha levado até o fim ficam guardadas no item 3.4, como alternativas.</p></div>
{finalist("anel")}

<h3>3.4 Alternativas guardadas</h3>
<details class="discarded" style="border-style:solid"><summary>H‑sinal — a que eu tinha recomendado</summary>{finalist("hsinal")}</details>
<details class="discarded" style="border-style:solid"><summary>H de caixas — nasceu com a direção C, descartada</summary>{finalist("hcaixas")}</details>

<h3>3.5 Com quem cada uma se parece</h3>
<p>Comparei as três com as marcas que você citou e com as que a pesquisa mostrou. “Parente” quer dizer: usa a mesma ideia, mas ninguém confundiria. “Perto” quer dizer: alguém pode confundir numa olhada.</p>
{lookalike()}
<div class="note warn"><p><b>Isto não é uma liberação jurídica.</b> É uma comparação visual feita por mim, com buscas na web. Procurei marcas com “anel hexagonal de seis segmentos”, “duas barras e um ponto no meio” e “H de sete quadrados”: não achei nenhuma marca conhecida igual a nenhuma das três, mas achei o registro citado no H de caixas. O Anel é o que tem mais parentes, porque é um hexágono. Antes de divulgar um logo novo, vale uma busca de marca de verdade.</p></div>

<h3>3.6 O que muda no app</h3>
<p>Trocar o logo custa pouco (a tarefa 18.44 já deixou o caminho escrito):</p>
<ul>
  <li><code>src-tauri/icons/icon.svg</code> e as duas camadas em <code>AppIcon.icon/Assets/</code> (hoje <code>cells.svg</code> e <code>lit.svg</code>), mais o degradê do fundo no <code>icon.json</code>. A estrutura de duas camadas de vidro não muda.</li>
  <li><code>bun tauri icon</code> gera os PNG, o <code>.icns</code> e o <code>.ico</code>; o <code>Assets.car</code> é compilado pelo <code>actool</code> do Xcode 26 num runner do GitHub, porque este Mac não tem Xcode.</li>
  <li><code>src-tauri/src/tray.rs</code> desenha o ícone da barra de menus por código (36×36 px): desenho novo e testes novos.</li>
  <li>A marca na barra de título e na tela “sobre”, e as imagens do README.</li>
</ul>
<p class="small">Uma decisão sua muda aqui: na tarefa 18.5 você pediu que o ícone da barra de menus <em>só mudasse de cor</em>. A proposta muda também a forma do meio, para o estado não depender só da cor, e deixa a cor só para quando um agente precisa de você. Está nas <a href="#perguntas">perguntas</a>.</p>
'''
if __name__ == "__main__":
    raster()
    HTML = HTML.replace(f'<path d="{F.SQ}"', '<use href="#sqp"')
    HTML = HTML.replace("<h3>3.1", f'<svg width="0" height="0" style="position:absolute" aria-hidden="true"><defs><path id="sqp" d="{F.SQ}"/></defs></svg>\n<h3>3.1', 1)
    (SRC / "parts" / "30-logo.html").write_text(HTML)
    print("ok", len(HTML))
