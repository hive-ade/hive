#!/usr/bin/env python3
"""Section 3 (logo): the sheet of sixteen concepts and the three finalists, fully developed."""
import sys, subprocess
from pathlib import Path
SRC = Path(__file__).resolve().parent
sys.path.insert(0, str(SRC / "logo"))
import struct
import marks as MK
import final as F
import anel_figs as A

VERDICT = {
 "hoje": ("hoje", "no", "Vira mancha a 16 px e é mais um favo de hexágonos."),
 "trio": ("descartado", "no", "Aguenta o tamanho pequeno, mas três hexágonos é desenho de prateleira."),
 "habitada": ("descartado", "no", "Hexágono com um ponto dentro: já existe às dezenas."),
 "anel": ("Opção A · escolha provisória", "", "Aqui está como você escolheu em 20/12. O desenho consertado está no item 3.3."),
 "hsinal": ("alternativa", "alt", ""),
 "hcaixas": ("descartado", "no", "Nasceu com a direção C, que você descartou. Fica só aqui, como registro."),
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

WM = {"anel": ("Atkinson Hyperlegible Next", 650, "-0.01em", "Hive"), "hsinal": ("Instrument Sans", 600, "-0.02em", "hive")}
def wordmark(key, ink, hl):
    fam, w, ls, txt = WM[key]
    if key == "hsinal":
        txt = 'h<span class="idot" style="--hl:' + hl + '">ı</span>ve'
    return f'<div class="wm" style="color:{ink}">{F.mark(key, 46, ink, hl)}<span style="font-family:\'{fam}\',sans-serif;font-weight:{w};letter-spacing:{ls}">{txt}</span></div>'

FIN = {
 "hsinal": dict(name="H‑sinal", role="alternativa", idea="As duas paredes de uma célula e, no lugar da barra do H, o sinal do agente.",
   why=["É um H, é uma célula aberta e é um agente entre duas paredes, ao mesmo tempo. Nenhum hexágono fechado.", "Na barra de menus o ponto vira a forma do estado mais urgente.", "Três formas simples. Aguenta 16 px sem perder nada e tem silhueta própria no Dock."],
   risk="A ideia “H + hexágono” é parente do logo da HashiCorp (um H dentro de um contorno de hexágono); aqui não há contorno nem barra, mas o parentesco existe. Muito pequeno, lembra o ícone de “centralizar” dos programas de desenho."),
}
IMG = SRC.parent / "identity" / "img" / "logo"
def px(name, k, alt):
    """A pixel-honest picture, enlarged k times with no smoothing."""
    w, h = struct.unpack(">II", (IMG / name).read_bytes()[16:24])
    return f'<img src="img/logo/{name}" width="{round(w*k)}" height="{round(h*k)}" alt="{alt}" loading="lazy" style="image-rendering:pixelated;max-width:100%;height:auto;display:block">'
def lockup(fam, weight, ink, hl, stacked=False):
    st = "flex-direction:column;gap:10px;font-size:34px" if stacked else ""
    return f'<div class="wm" style="color:{ink};{st}">{F.mark("anel", 46 if not stacked else 64, ink, hl)}<span style="font-family:\'{fam}\',sans-serif;font-weight:{weight};letter-spacing:-0.015em">Hive</span></div>'
def trial(pair_, name, verdict, ok=False):
    return (f'<figure class="lg2-trial{" ok" if ok else ""}"><div class="stage dk" style="padding:14px">{F.pair(pair_, 84, "#f4f2ea", "#f0a72a")}</div>'
            f'<figcaption><b>{name}</b>{verdict}</figcaption></figure>')
def light_once(size):
    b, l = F.anel()
    return (f'<svg viewBox="0 0 96 96" width="{size}" height="{size}" role="img" aria-label="A sexta parede acende">{b.replace("{c}", "currentColor")}'
            f'{l.replace("{c}", "currentColor").replace("<path", "<path class=\"lg2-door\"", 1)}</svg>')
def anel_files():
    out = IMG / "anel"; out.mkdir(parents=True, exist_ok=True)
    (out / "icon.svg").write_text(F.appicon("anel", "default", 1024, uid="file"))
    (out / "icon-small.svg").write_text(F.appicon("anel", "default", 1024, uid="files", small=True))
    (out / "body.svg").write_text(F.layer("anel", "body")); (out / "lit.svg").write_text(F.layer("anel", "lit"))
    b, l = F.anel_small()
    (out / "menubar.svg").write_text(f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="-3.5 -3.5 103 103" width="36" height="36" role="img" aria-label="Hive">{b.replace("{c}", "#000000")}{l.replace("{c}", "#000000")}</svg>')
def ext(h): return "extended-srgb:" + ",".join(f"{int(h[i:i+2], 16)/255:.5f}" for i in (1, 3, 5)) + ",1.00000"

def anel_fixed():
    anel_files()
    from anel2 import anel3, anelx, anelz
    bg = F.PAL["anel"]
    looks = [("default", "Padrão"), ("dark", "Escuro"), ("clear", "Transparente"), ("tinted", "Tingido")]
    icons = "".join(f'<figure>{F.appicon("anel", lk, 150, uid="lk")}<figcaption>{cap}</figcaption></figure>' for lk, cap in looks)
    bgsvg = f'<svg viewBox="0 0 1024 1024"><defs><linearGradient id="lyanel" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="{bg["default"][0]}"/><stop offset="1" stop-color="{bg["default"][1]}"/></linearGradient></defs><path d="{F.SQ}" fill="url(#lyanel)"/></svg>'
    def lay(which): return F.layer("anel", which).replace('width="1024" height="1024" ', "").replace("#000000", "currentColor")
    fonts = [("Atkinson Hyperlegible Next", 650, "direção A"), ("Instrument Sans", 600, "direção B"), ("Inter", 650, "direção D")]
    locks = "".join(f'<figure style="margin:0"><div class="stage dk" style="padding:20px">{lockup(f, w, "#f4f2ea", "#f0a72a")}</div><div class="stage lt" style="padding:20px;margin-top:8px">{lockup(f, w, "#19181a", "#d98a00")}</div><figcaption class="small" style="padding-top:6px">{f} · {d}</figcaption></figure>' for f, w, d in fonts)
    cells_src = "os desenhos do fork dos estados, como estavam quando esta seção foi gerada" if A.s_cells() else "desenhadas aqui a partir da descrição da família nova (a seção 6 tem as definitivas)"
    big_cells = "".join(f'<figure>{A.cell(st, 30, "d", "#141316")}<span>{lab}</span></figure>' for st, lab in A.STATES)
    mbstates = "".join(f'<span>{A.mb(st, "l", 30, "whole").replace(A.MBINK["l"], "currentColor")}{lab}</span>' for st, lab in A.MB)
    dock_big = lambda cls, look: f'<div class="lg2-dock {cls}">{A.dockrow(64, look, False, uid=cls + "b")}</div>'
    return f"""
<div class="note warn"><p><b>O que a revisão independente achou, e ela tem razão.</b> O Anel como eu o entreguei era seis traços iguais e soltos em volta de um centro, um deles mais claro: é um quadro de uma animação de carregamento. A página dizia “sempre com a parede acesa”, e o Anel aparecia <em>sem</em> ela na barra de título, na tela vazia e na barra de menus. A 16 px virava um anel com uma lasca, e o Dock de exemplo tinha vizinhos inventados, fora de escala. Este item conserta os quatro pontos. A ideia que você escolheu fica: <b>uma célula de seis paredes, uma delas acesa</b>.</p></div>

<h4>O que mudou no desenho</h4>
<div class="lg2-ba">
  <figure><div class="stage dk">{F.mark_old(150, "#f4f2ea", "#f0a72a")}</div><div class="stage lt">{F.mark_old(150, "#19181a", "#d98a00")}</div><figcaption>Como você escolheu em 20/12: seis paredes soltas.</figcaption></figure>
  <figure class="now"><div class="stage dk">{F.mark("anel", 150, "#f4f2ea", "#f0a72a")}</div><div class="stage lt">{F.mark("anel", 150, "#19181a", "#d98a00")}</div><figcaption><b>Consertado:</b> cinco paredes unidas numa peça só, com cantos de hexágono. A sexta continua solta, no mesmo lugar.</figcaption></figure>
</div>
<p>Um anel de carregamento é feito de <b>traços iguais</b>, e gira. Aqui há uma peça grande e uma pequena, com cantos, e nada gira. É a mesma célula, a mesma parede acesa (em cima, à direita), a mesma cor. Só as cinco paredes apagadas deixaram de ser traços.</p>
<p class="small">Dito claro: o desenho consertado ficou parente de “A entrada”, da folha acima (uma célula aberta com um ponto do lado de fora), que eu tinha deixado de reserva por lembrar um “C”. Aqui a sexta parede ocupa a abertura, então a forma se lê como um hexágono inteiro, não como a letra.</p>
<p class="small">Testei três outros caminhos antes de ficar com este:</p>
<div class="lg2-trials">
  {trial(F.anel(), "Parede no lugar", "O escolhido. O olho completa o hexágono e a parede solta fica clara.", True)}
  {trial(anelz(push=5.5, R=34, sw=12.5, g=0.18, g_door=0.14, rad=2.6), "Parede empurrada para fora", "Grande, parece uma tampa se abrindo. A 16 px o empurrão é menos de um pixel e só borra o desenho.")}
  {trial(anel3(), "Unidas, com pontas redondas", "É o desenho mais perto do de 20/12. Pequeno e de uma cor só, as aberturas somem e sobra um anel.")}
  {trial(anelx(gap=5), "Corte reto nos dois cantos", "A parede solta vira uma cunha com duas pontas. Parece uma seta, não uma parede.")}
</div>

<h4>A regra, em uma frase</h4>
<div class="lg2-rule"><p>A marca é sempre a célula inteira, com cinco paredes unidas e a sexta solta, e a sexta parede nunca some nem fica mais apagada que as outras: é âmbar onde a marca tem cor, e da cor do resto onde a marca é de uma cor só.</p></div>
<div class="tablewrap"><table>
<tr><th>Onde</th><th>Como a marca aparece</th><th>Por quê</th></tr>
<tr><td><b>Ícone do app</b> (Dock, Finder, alternador de apps)</td><td>Paredes claras, a sexta âmbar.</td><td>É a marca inteira, com a cor dela.</td></tr>
<tr><td><b>Tela “Sobre”, README, a palavra escrita</b></td><td>O mesmo desenho, a sexta âmbar.</td><td>São os lugares em que o Hive se apresenta.</td></tr>
<tr><td><b>Barra de menus</b></td><td>Uma cor só. Calmo: a cor do sistema. Um agente precisa de você: a marca inteira âmbar. Erro: vermelha. Serviço parado: apagada.</td><td>É a regra de hoje (a sua decisão da tarefa 18.5: o ícone só muda de cor), com o desenho novo.</td></tr>
<tr><td><b>Dentro da janela</b></td><td><b>Não aparece.</b> Nem na barra de título, nem na tela vazia.</td><td>Dentro da janela, âmbar é só de agente que precisa de você. Logo no canto de cima é costume de site; no Mac, o lugar da marca é o Dock e a barra de menus.</td></tr>
</table></div>
<p class="small">Hoje a barra de título mostra o ícone ao lado da palavra “Hive” (<code>src/shell/TitleBar.tsx</code>). Na proposta fica só a palavra. A tela vazia deixa de ter a marca: ela ganha um desenho próprio na seção 6.</p>

<h4>Tamanhos, pixel a pixel</h4>
<div class="grid g2" style="gap:12px">
  <figure class="shot">{px("anel2-sizes-d.png", 3, "O Anel em sete tamanhos, numa tela comum, sobre escuro: como escolhido, consertado, e consertado com o corte pequeno")}<figcaption>Sobre escuro, numa tela comum (1x), ampliado 3×.</figcaption></figure>
  <figure class="shot">{px("anel2-sizes-l.png", 3, "O mesmo, sobre claro")}<figcaption>Sobre claro, numa tela comum (1x), ampliado 3×.</figcaption></figure>
</div>
<details class="discarded" style="border-style:solid;margin:8px 0 12px"><summary>Ver os mesmos tamanhos numa tela Retina (2x)</summary>
<div class="grid g2" style="gap:12px;margin-top:10px">
  <figure class="shot">{px("anel2-sizes-d@2x.png", 1.5, "Os mesmos sete tamanhos numa tela Retina, sobre escuro")}<figcaption>Sobre escuro, tela Retina (2x), no mesmo tamanho da figura de cima.</figcaption></figure>
  <figure class="shot">{px("anel2-sizes-l@2x.png", 1.5, "Os mesmos sete tamanhos numa tela Retina, sobre claro")}<figcaption>Sobre claro, tela Retina (2x), no mesmo tamanho da figura de cima.</figcaption></figure>
</div></details>
<p class="small">Cada figura tem seis linhas e sete tamanhos (12, 14, 16, 18, 20, 24 e 32 px). Linhas 1 e 2: como você escolheu, com cor e de uma cor só. Linhas 3 e 4: o desenho consertado, um só para todos os tamanhos. Linhas 5 e 6: o consertado com o <b>corte pequeno</b> até 20 px.</p>
<p><b>Um desenho só de 24 px para cima.</b> De 20 px para baixo a marca precisa de um segundo corte: ela ocupa a caixa inteira e as duas aberturas são mais largas, senão fecham. É o corte da barra de menus e do ícone do app pequeno. <b>O limite, sem enfeite:</b> a 12 e 14 px, de uma cor só, ela é um hexágono com um entalhe em cima; a parede solta só se lê de 16 px para cima. Na proposta a marca não é usada abaixo de 16 px.</p>
<div class="stage" style="padding:18px;color:var(--ink)"><div class="sizes" style="margin:0">{"".join(f"<figure>{F.mark('anel', s, 'currentColor', '#d98a00', 'style=color:var(--ink)')}<span>{s}</span></figure>" for s in (256, 128, 64, 32))}</div></div>

<h4>Parece um anel de carregamento?</h4>
<div class="grid g2" style="gap:12px">
  <figure class="shot">{px("anel2-spin-d.png", 4, "Três desenhos de carregamento, o Anel de 20/12 e o Anel consertado, a 16 e 18 px, sobre escuro")}<figcaption>Tela comum (1x), ampliado 4×, sobre escuro.</figcaption></figure>
  <figure class="shot">{px("anel2-spin-l.png", 4, "O mesmo, sobre claro")}<figcaption>Tela comum (1x), ampliado 4×, sobre claro.</figcaption></figure>
</div>
<p class="small">Dois grupos de seis desenhos, a 16 px e a 18 px. Da esquerda para a direita: três formas de carregamento que eu desenhei para comparar (raios, anel tracejado, arco sobre trilho), o Anel de 20/12 de uma cor só, o Anel consertado de uma cor só, e o consertado com a parede âmbar.</p>
<p><b>Minha leitura.</b> O Anel de 20/12, de uma cor só, é igual ao anel tracejado ao lado dele: a revisão tinha razão. O consertado não é mais um deles: é uma peça com cantos e uma parede ao lado, parada. <b>O que ele ainda é:</b> a 16 px e de uma cor só, ele fica perto de um hexágono comum com um corte. Quem o separa dos outros hexágonos é a parede solta, sempre no mesmo lugar, e ela só aparece bem numa tela Retina ou com cor.</p>

<h4>Na barra de menus, nas medidas de verdade</h4>
<div class="grid g2" style="gap:12px">
  <figure class="shot">{px("anel2-mb-l.png", 2, "Seis barras de menus claras numa tela comum: os quatro estados numa barra de 24 pontos e dois numa de 22")}<figcaption>Barra clara, tela comum (1x), ampliada 2×.</figcaption></figure>
  <figure class="shot">{px("anel2-mb-d.png", 2, "O mesmo, na barra escura")}<figcaption>Barra escura, tela comum (1x), ampliada 2×.</figcaption></figure>
  <figure class="shot">{px("anel2-mb-l@2x.png", 1, "As mesmas seis barras claras numa tela Retina")}<figcaption>Barra clara, tela Retina (2x), no mesmo tamanho.</figcaption></figure>
  <figure class="shot">{px("anel2-mb-d@2x.png", 1, "As mesmas seis barras escuras numa tela Retina")}<figcaption>Barra escura, tela Retina (2x), no mesmo tamanho.</figcaption></figure>
</div>
<p class="small">Cada figura tem seis barras. As quatro primeiras têm 24 pontos de altura (a barra do macOS de hoje) e mostram, de cima para baixo: calmo, um agente precisa de você (a marca inteira fica âmbar), erro (vermelha) e serviço parado (apagada). As duas últimas têm 22 pontos (a barra antiga): calmo e precisa de você. O ícone do Hive é o segundo dos cinco, da esquerda para a direita; os outros quatro são formas neutras desenhadas só para dar escala, porque o desenho dos ícones de outros programas não pode ir para o repositório. O ícone tem 18 pontos, com a marca ocupando 16.</p>
<p>Quando um agente precisa de você, como o ícone avisa? Comparei quatro jeitos, com os mesmos quatro estados em cada linha (calmo, precisa de você, erro, serviço parado):</p>
<div class="grid g2" style="gap:12px">
  <figure class="shot">{px("anel2-mbv-l.png", 5, "Quatro linhas de ícones na barra clara: o hexágono de hoje, só a parede colorida, a marca inteira colorida, e as células de estado")}<figcaption>Barra clara, tela comum (1x), ampliado 5×.</figcaption></figure>
  <figure class="shot">{px("anel2-mbv-d.png", 5, "O mesmo, na barra escura")}<figcaption>Barra escura, tela comum (1x), ampliado 5×.</figcaption></figure>
</div>
<div class="tablewrap"><table>
<tr><th>Linha</th><th>O que é</th><th>Minha leitura</th></tr>
<tr><td class="n">1</td><td><b>Hoje</b>: um contorno de hexágono que muda de cor (tarefas 18.5 e 30.11).</td><td>Funciona. É um hexágono qualquer.</td></tr>
<tr><td class="n">2</td><td><b>Só a parede muda de cor.</b> Era a minha primeira ideia: a parede acesa é o agente que chama.</td><td><span class="verdict same">não passa</span> Numa tela comum o aviso tem 5 pixels por 2. Não se vê de relance.</td></tr>
<tr><td class="n">3</td><td><b>A marca inteira muda de cor.</b> A regra de hoje, com o desenho novo.</td><td><span class="verdict own">recomendo</span> Vê-se de relance e mantém a sua decisão da 18.5: o mesmo ícone, só a cor muda.</td></tr>
<tr><td class="n">4</td><td><b>As células de estado</b> entram no lugar da marca: célula cheia âmbar, célula partida vermelha.</td><td>É a mais forte e a única que não depende só da cor. Mas é o “hexágono cheio” que você recusou em 20/10 (tarefa 18.5). Fica como pergunta.</td></tr>
</table></div>
<div class="statesrow lg2-mbs">{mbstates}</div>
<p><b>O Anel se sustenta na barra de menus?</b> Sim, com duas condições. Calmo, ele não é mais um anel de carregamento: é a célula com a parede ao lado, parada, de uma cor só. E o aviso é a marca inteira mudando de cor, como hoje, não só a parede. <b>O preço, dito claro:</b> na barra de menus o estado se lê só pela cor, como hoje; quem não distingue âmbar de vermelho lê o estado no menu que o ícone abre, que lista os agentes pelo nome. Se você preferir que a forma também mude, a linha 4 é o caminho e muda a decisão da 18.5.</p>
<p class="small">Duas coisas novas aqui, para você saber: “serviço parado” (a marca apagada) não existe hoje; e na direção recomendada “trabalhando” não tem cor própria, então o ícone fica calmo enquanto os agentes só trabalham (hoje ele fica azul). A segunda vem das cores de estado da direção, não do logo.</p>

<h4>No Dock, na escala de verdade</h4>
<p>O macOS desenha a forma do ícone menor que o quadro dele: ela ocupa 824 de 1024. Num quadro de 16 px a forma tem 13 px e a marca, uns 8. As figuras abaixo respeitam isso. Os vizinhos são formas neutras nas cores comuns do Dock, desenhadas aqui: o desenho dos ícones de outros programas não pode ir para o repositório.</p>
<div class="grid g2" style="gap:12px">
  {dock_big("dkd", "default")}{dock_big("dkk", "dark")}
  <figure class="shot">{px("anel2-dock-dkd.png", 3, "O ícone do Hive entre vizinhos neutros, a 32 e 16 px, sobre um papel de parede claro: com a marca normal e com o corte pequeno")}<figcaption>Tela comum (1x), ampliado 3×. De cima para baixo: 32 px com a marca normal, 32 px com o corte pequeno, 16 px com a marca normal, 16 px com o corte pequeno.</figcaption></figure>
  <figure class="shot">{px("anel2-dock-dkk.png", 3, "O mesmo, sobre um papel de parede escuro, com a aparência escura do ícone")}<figcaption>O mesmo, com a aparência escura do ícone.</figcaption></figure>
</div>
<p><b>O ícone pequeno usa o corte pequeno.</b> De 32 px para baixo a marca cresce dentro do quadro (de 60% para 70% da forma) e usa o corte de aberturas largas. A 16 px o ícone é um quadro escuro com um anel claro e um ponto âmbar em cima, à direita: é o que cabe em 13 pixels, e os vizinhos também são manchas nesse tamanho. O que o identifica ali é o conjunto escuro, claro e âmbar. <span class="small">O Icon Composer gera todos os tamanhos a partir de um desenho só; o corte pequeno entra pelos PNG e pelo <code>.icns</code> que o <code>bun tauri icon</code> gera, usados onde o sistema pede tamanhos fixos. Não verifiquei se o Dock do macOS 26 usa esses arquivos a 16 px.</span></p>

<h4>Ao lado dos estados</h4>
<div class="grid g2" style="gap:12px">
  <figure class="shot">{px("anel2-cells-d.png", 4, "A marca de uma cor e com a parede âmbar, e os nove estados, a 14 e 16 px, sobre escuro")}<figcaption>Tela comum (1x), ampliado 4×, sobre escuro.</figcaption></figure>
  <figure class="shot">{px("anel2-cells-l.png", 4, "O mesmo, sobre claro")}<figcaption>Tela comum (1x), ampliado 4×, sobre claro.</figcaption></figure>
</div>
<div class="stage dk" style="padding:16px;margin-top:12px"><div class="sizes" style="margin:0;align-items:center;color:#c9c5bc"><figure>{F.mark("anel", 34, "#f4f2ea", "#f0a72a")}<span>a marca</span></figure><span style="width:18px"></span>{big_cells}</div></div>
<p class="small">Em cada figura, duas linhas (14 e 16 px): a marca de uma cor, a marca com a parede âmbar e, depois do espaço, os nove estados ({cells_src}). Embaixo, os mesmos desenhos grandes.</p>
<p><b>Nenhum estado se confunde com a marca.</b> A marca é a única forma aberta e de traço grosso. “Trabalhando” é uma célula fechada com um miolo; “ocioso” é uma célula fechada, fina e apagada, e é o mais parecido. Eles nunca ficam lado a lado: a marca não entra na janela, e na barra de menus só a marca aparece.</p>

<h4>Movimento</h4>
<div class="grid g2" style="gap:12px;align-items:center">
  <div class="stage dk lg2-light" style="padding:22px"><div class="sizes" style="margin:0;align-items:center">{light_once(72)}{light_once(32)}{light_once(18)}</div></div>
  <div><p><b>A marca não gira, em lugar nenhum.</b> A animação que estava aqui (uma parede clara dando a volta) saiu: era ela que fazia do logo um indicador de carregamento.</p><p>O único movimento é a sexta parede acendendo, uma vez, em 140 milésimos de segundo, quando um agente passa a precisar de você. <span class="small">Nesta página ela repete a cada 5 segundos só para você ver; com “reduzir movimento” ligado no sistema, fica parada.</span> Na barra de menus não há movimento: o ícone troca de cor de uma vez.</p></div>
</div>

<h4>Ícone do app, nas quatro aparências do macOS 26</h4>
<div class="fin" style="margin-top:6px">
  <div>
    <div class="dockwrap" style="display:block;padding:18px"><div class="icons4" style="color:#fff">{icons}</div></div>
    <p class="small">Aproximações desenhadas aqui: o vidro de verdade é o macOS que aplica sobre as camadas. O fundo é o escuro neutro de antes; o brilho atrás da parede acesa continua fora.</p>
    <h4>As camadas (como vai no <code>AppIcon.icon</code>)</h4>
    <div class="layers"><figure>{bgsvg}<figcaption>Fundo: um degradê, definido no <code>icon.json</code></figcaption></figure><figure>{lay("body")}<figcaption>Camada “corpo”: as cinco paredes unidas</figcaption></figure><figure>{lay("lit")}<figcaption>Camada “aceso”: a sexta parede, âmbar</figcaption></figure></div>
  </div>
  <div>
    <h4 style="margin-top:0">A palavra, na letra de cada direção</h4>
    <div class="grid g3" style="gap:10px">{locks}</div>
    <h4>Os arquivos</h4>
    <p class="small">Cinco SVG prontos nesta pasta: <a href="img/logo/anel/icon.svg">icon.svg</a> (o ícone inteiro, 1024 px), <a href="img/logo/anel/icon-small.svg">icon-small.svg</a> (o corte para 32 px e menos), <a href="img/logo/anel/body.svg">body.svg</a> e <a href="img/logo/anel/lit.svg">lit.svg</a> (as duas camadas, em preto, como o Icon Composer pede) e <a href="img/logo/anel/menubar.svg">menubar.svg</a> (o corte da barra de menus, 36 px, de uma cor). No <code>icon.json</code> mudam só três valores:</p>
    <pre style="font-size:12px;overflow:auto">"fill": {{ "linear-gradient": [ "{ext(bg["default"][0])}",
                                "{ext(bg["default"][1])}" ] }}
grupo "Lit"   → lit.svg,  cor "{ext("#f7b945")}"   (igual à de hoje)
grupo "Walls" → body.svg, cor "{ext("#e6e9ef")}"   (igual à de hoje)</pre>
    <p class="small">As duas camadas continuam de vidro, com o mesmo brilho, sombra e translucidez do ícone atual; a aparência “tingida” usa as mesmas regras de hoje (parede acesa a 100% de branco, as outras a 60%).</p>
  </div>
</div>"""

def finalist(key):
    f = FIN[key]
    looks = [("default", "Padrão"), ("dark", "Escuro"), ("clear", "Transparente"), ("tinted", "Tingido")]
    extra = ""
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
 ("Hive.com", "Quadrado laranja com três barras empilhadas", "longe", "longe"),
 ("Apache Hive", "Abelha-elefante amarela", "longe", "longe"),
 ("HiveMQ", "Círculo amarelo com uma abelha preta", "longe", "longe"),
 ("Honeycomb.io", "Punhado de hexágonos coloridos", "parente", "longe"),
 ("Bumble", "Hexágono amarelo com três barras", "parente", "longe"),
 ("beehiiv · Hive Home", "Colmeia de faixas empilhadas", "longe", "longe"),
 ("Zed", "Um “Z” quadrado, azul", "longe", "longe"),
 ("HashiCorp", "Um H preto dentro de um contorno de hexágono", "parente", "parente"),
 ("Chainlink", "Um contorno grosso de hexágono, azul (citado de memória, sem busca nova)", "parente", "longe"),
 ("HackerRank", "Um H ao lado de um retângulo verde", "longe", "parente"),
 ("Cursor", "Um cubo com silhueta de hexágono", "parente", "longe"),
 ("Anel de carregamento", "Traços iguais em volta de um centro, girando", "longe", "longe"),
 ("Outros ícones genéricos", "Porca sextavada · “atualizar” · “centralizar”", "parente", "parente"),
]
def lookalike():
    cls = {"longe": "own", "parente": "near", "perto": "same"}
    rows = "".join(f'<tr><td><b>{n}</b></td><td>{d}</td>' + "".join(f'<td><span class="verdict {cls[v]}">{v}</span></td>' for v in (a, b)) + "</tr>" for n, d, a, b in LOOK)
    return f'<div class="tablewrap"><table><tr><th>Marca</th><th>O desenho dela</th><th>Opção A (o Anel), consertada</th><th>H‑sinal</th></tr>{rows}</table></div>'

def raster():
    """1x pictures (pixel honest). The Anel's are in logo/anel_figs.py (raster2.html, shot by logo/raster2.sh);
    this keeps the alternative's menu bar strip and 32/16 px icon (raster.html)."""
    A.raster_html()
    h = '<!doctype html><meta charset="utf-8"><style>body{margin:0;background:#888}.mb{display:inline-flex;gap:12px;padding:5px 10px;align-items:center}.l{background:#e4e2ea}.d{background:#24222c}.px{display:inline-flex;gap:8px;align-items:center;padding:8px}svg{display:block}</style>'
    for k in ("hsinal",):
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
<header><span class="num">3 · Logo</span><h2>A marca: a Opção A (o Anel), consertada</h2>
<p class="sub">Dezesseis conceitos desenhados de verdade. Na folha de logos você escolheu a <b>Opção A</b> por enquanto (20/12); nesta página ela se chama <b>o Anel</b>. Uma revisão independente mostrou que, do jeito que eu o entreguei, ele se lia como um anel de carregamento e contrariava a própria regra. Esta seção mostra o conserto: o desenho, a regra, a barra de menus e o Dock nas medidas de verdade. A marca vale para qualquer direção.</p></header>

<h3>3.1 O que a marca tem de fazer</h3>
<div class="grid g3">
  <div class="card flat"><h4>Dizer o que o Hive é</h4><p>Muitos agentes, e um chamando. Ou: alguém que observa. Não “abelha”, não “mel”, não “inteligência artificial”.</p></div>
  <div class="card flat"><h4>Viver a 16 px</h4><p>O lugar em que você mais vê o logo é a barra de menus, com um ícone de 18 pontos. Lá ele também avisa quando um agente precisa de você.</p></div>
  <div class="card flat"><h4>Não ser mais um favo</h4><p>O que já tem dono é o <b>favo</b> (vários hexágonos juntos), o hexágono fechado como logo, a abelha e o amarelo sobre preto. O que pode ser do Hive é mais estreito: <b>uma célula só, com uma parede solta e acesa</b>, e a família de estados desenhada sobre ela.</p></div>
</div>

<h3>3.2 Dezesseis conceitos</h3>
<p>Cada um aparece grande e nos tamanhos de 32 e 16 px, sobre escuro e sobre claro. O tamanho pequeno é o teste que mais elimina.</p>
{sheet()}

<h3>3.3 A Opção A (o Anel), consertada</h3>
{anel_fixed()}

<h3>3.4 Alternativa guardada</h3>
<p class="small">O “H de caixas” saiu daqui: nasceu com a direção C, que você descartou, e fica só na folha do item 3.2.</p>
<details class="discarded" style="border-style:solid"><summary>H‑sinal — a que eu tinha recomendado antes da sua escolha</summary>{finalist("hsinal")}</details>

<h3>3.5 Com quem cada uma se parece</h3>
<p>Comparei o Anel consertado e a alternativa com as marcas que você citou e com as que a pesquisa da primeira rodada mostrou. “Parente” quer dizer: usa a mesma ideia, mas ninguém confundiria. “Perto” quer dizer: alguém pode confundir numa olhada.</p>
{lookalike()}
<p class="small">O que mudou nesta tabela: com as paredes unidas, o Anel deixou de estar “perto” do anel de carregamento. Em troca ficou mais parente dos contornos de hexágono (HashiCorp, Chainlink, a porca sextavada): o que o separa deles é a parede solta e âmbar.</p>
<div class="note warn"><p><b>Isto não é uma liberação jurídica.</b> É uma comparação visual feita por mim. As buscas na web são da primeira rodada (“anel hexagonal de seis segmentos”, “duas barras e um ponto no meio”); para o desenho consertado (“contorno de hexágono com um lado solto”) <b>não fiz busca nova</b>. Antes de divulgar a marca, vale uma busca de marca registrada de verdade.</p></div>

<h3>3.6 O que muda no app, e quanto custa</h3>
<ul>
  <li><b>Ícone do app</b> (cerca de 2 pontos, tarefa própria): <code>src-tauri/icons/icon.svg</code> e as duas camadas em <code>AppIcon.icon/Assets/</code> (hoje <code>cells.svg</code> e <code>lit.svg</code>), mais o degradê do fundo no <code>icon.json</code>. <code>bun tauri icon</code> gera os PNG, o <code>.icns</code> e o <code>.ico</code>; o <code>Assets.car</code> é compilado pelo <code>actool</code> do Xcode 26 num runner do GitHub, porque este Mac não tem Xcode. É o caminho que a tarefa 18.44 deixou escrito.</li>
  <li><b>Ícone da barra de menus</b> (cerca de 2 pontos, na passada 33.3): <code>src-tauri/src/tray.rs</code> desenha o ícone por código (36×36 px). Entra o desenho novo, com a parede solta, e os testes dele. A regra de cor não muda.</li>
  <li><b>Barra de título e “Sobre”</b> (cerca de 1 ponto, na passada 33.3): o ícone sai da barra de título (<code>src/shell/TitleBar.tsx</code>) e a tela “Sobre” e as imagens do README ganham a marca nova.</li>
</ul>
<p><b>Total: cerca de 5 pontos</b>, 3 deles dentro da passada 33.3 e 2 numa tarefa própria para o ícone do app.</p>
<div class="tablewrap"><table>
<tr><th>Decisão</th><th>O que acontece com ela</th></tr>
<tr><td><b>18.44</b> — o logo de sete células, com a de cima à direita acesa</td><td><b>Muda:</b> a marca passa a ser uma célula só, com a parede de cima à direita solta e acesa.</td></tr>
<tr><td><b>30.11</b> — “o ícone da barra de menus é um hexágono só, de novo”</td><td><b>Muda o desenho:</b> continua um hexágono só, agora com a sexta parede solta.</td></tr>
<tr><td><b>18.5</b> — “quero que esse mesmo ícone apenas mude de cor”</td><td><b>Fica como está</b> na minha recomendação (a marca inteira muda de cor). Só muda se você escolher as células de estado na barra de menus (linha 4 da comparação).</td></tr>
<tr><td>O ícone ao lado da palavra “Hive” na barra de título</td><td><b>Sai.</b> Não achei no <code>docs/hive.md</code> uma decisão que peça esse ícone; não conferi o protótipo.</td></tr>
</table></div>
'''
if __name__ == "__main__":
    raster()
    HTML = HTML.replace(f'<path d="{F.SQ}"', '<use href="#sqp"')
    HTML = HTML.replace("<h3>3.1", f'<svg width="0" height="0" style="position:absolute" aria-hidden="true"><defs><path id="sqp" d="{F.SQ}"/></defs></svg>\n<h3>3.1', 1)
    (SRC / "parts" / "30-logo.html").write_text(HTML)
    print("ok", len(HTML))
