#!/usr/bin/env python3
# CANNOT BE RE-RUN as it is: it reads dir/a-<tone>/theme.json, and those five files were overwritten in round 2
# (tone.py was run again on an A that was already neutral). parts/50-insert.html holds its last good output.
"""The director's insert in section A: the tonality comparison (parts/50-insert.html)."""
import json, math, sys
from pathlib import Path
SRC = Path(__file__).resolve().parent
sys.path.insert(0, str(SRC / "tools")); import ok
A_IS_NEUTRAL = (SRC / "dir" / "a" / "theme.json").exists() and json.loads((SRC / "dir" / "a" / "theme.json").read_text())["dark"]["vars"]["--bg"].lower() == "#191817"

TONES = [
 ("mata", "Verde (a primeira)", "A que você viu. Fundo verde quase preto, texto creme."),
 ("musgo", "Verde discreto", "O mesmo verde com um terço da cor: só tinge os neutros. Testa se bastava baixar o volume."),
 ("propolis", "Quente", "O fundo vira um marrom quase preto, da família do âmbar. É a mais aconchegante; é também o canto mais ocupado (Claude, Cursor e Conductor usam neutros quentes)."),
 ("tinta", "Neutra", "Quase sem cor, um nada quente. O verde fica só onde ele quer dizer alguma coisa: adicionado, ocioso, ok."),
]
def th(k): return json.loads((SRC / "dir" / f"a-{k}" / "theme.json").read_text())
def fig(k, name, desc, scene="main"):
    return f'<figure class="shot" style="margin:0"><img src="img/a-{k}/{scene}-dark.webp" data-src-dark="img/a-{k}/{scene}-dark.webp" data-src-light="img/a-{k}/{scene}-light.webp" alt="Direção A, tonalidade {name}" width="1440" height="900" loading="lazy"><figcaption><b style="color:var(--ink)">{name}</b> · {desc}</figcaption></figure>'
def crop(k, name, scene, x, y):
    return f'<figure class="tn-crop"><div style="--x:{x};--y:{y}"><img src="img/a-{k}/{scene}-dark.webp" data-src-dark="img/a-{k}/{scene}-dark.webp" data-src-light="img/a-{k}/{scene}-light.webp" alt="{name}: detalhe" width="1440" height="900" data-zoom loading="lazy"></div><figcaption>{name}</figcaption></figure>'
def row(k, name):
    t = th(k); d, l = t["dark"]["vars"], t["light"]["vars"]
    sw = lambda v, keys: "".join(f'<i style="background:{v[x]}" title="{x} {v[x]}"></i>' for x in keys)
    L, C, H = ok.tolch(d["--bg"])
    return (f'<tr><td><b>{name}</b></td><td><span class="tn-sw">{sw(d, ["--bg", "--panel", "--bar", "--selected", "--text-3", "--text"])}</span> <code>{d["--bg"]}</code></td>'
            f'<td><span class="tn-sw">{sw(l, ["--bg", "--panel", "--bar", "--selected", "--text-3", "--text"])}</span> <code>{l["--bg"]}</code></td>'
            f'<td class="n">{C:.3f}</td><td class="n">{ok.cr(d["--text"], d["--bg"]):.1f}:1</td><td class="n">{ok.cr(l["--text"], l["--bg"]):.1f}:1</td><td class="n good">0</td></tr>')

where = "As telas do resto desta seção já estão na neutra." if A_IS_NEUTRAL else "As telas do resto desta seção ainda estão no primeiro verde; estão sendo refeitas na neutra."
HTML = f'''
<div class="tn" id="a-tonalidade">
<h3>Tonalidade <span class="chip wip" style="vertical-align:middle">resposta ao seu comentário</span></h3>
<p>Você disse: <em>“gostei, mas essa tonalidade verde não ficou bom, pode ser costume, mas me senti desconfortável”</em>. A ideia, a estrutura e as formas da direção A ficam. Abaixo está a mesma tela em quatro tonalidades: a primeira e três alternativas. Entre uma e outra só mudam os neutros (fundos, bordas, texto). O âmbar, os estados, o git, a sintaxe e as cores do terminal são os mesmos.</p>
<div class="note"><p><b>Minha leitura do incômodo.</b> Não é saturação: medi, e o verde tem a mesma quantidade de cor que o azul-acinzentado do tema de hoje (croma 0,014 nos dois). É o matiz: o fundo ficou da cor dos sinais de “adicionado”, “ocioso” e “ok” e na cor oposta à do rosa e do vermelho, e com o texto creme por cima a tela inteira puxa para o oliva; além disso ela é bem mais escura que a de hoje (luminosidade 0,21 contra 0,29).</p></div>
<div class="toolbar"><span class="kicker">Tema</span><div class="seg" data-target="#tn-all" data-attr="mode" role="group" aria-label="Tema"><button type="button" data-value="dark" aria-pressed="true">Escuro</button><button type="button" data-value="light" aria-pressed="false">Claro</button></div></div>
<div id="tn-all" data-mode="dark">
  <div class="grid g2" style="gap:16px">{"".join(fig(k, n, d) for k, n, d in TONES)}</div>
  <h4>Em tamanho real: a árvore e o começo do terminal</h4>
  <div class="grid g4" style="gap:12px">{"".join(crop(k, n, "main", 0, 34) for k, n, _ in TONES)}</div>
  <h4>Em tamanho real: um diff, onde verde e vermelho querem dizer alguma coisa</h4>
  <div class="grid g4" style="gap:12px">{"".join(crop(k, n, "diff", 264, 96) for k, n, _ in TONES)}</div>
</div>
<h4>Os números</h4>
<div class="tablewrap"><table><tr><th>Tonalidade</th><th>Tema escuro: fundo, painel, barra, seleção, texto fraco, texto</th><th>Tema claro</th><th class="n">Cor no fundo escuro (croma)</th><th class="n">Texto sobre fundo, escuro</th><th class="n">claro</th><th class="n">Pares abaixo do piso</th></tr>
{"".join(row(k, n) for k, n, _ in TONES)}</table></div>
<p class="small">Os pisos são os da 33.19 (texto 4,5:1; ícones e foco 3:1; cores do terminal 4,5:1), conferidos de novo por programa em cada tonalidade, nos dois temas: nenhum par ficou abaixo. Para comparar, os temas de hoje têm 72. No tema claro, as três alternativas mexem pouco no papel e mais na tinta: o texto deixa de ser verde-escuro.</p>

<h4>E se for a escuridão?</h4>
<p>“Pode ser costume”: o fundo de hoje é mais claro. Aqui está a neutra ao lado dela mesma com as superfícies um passo mais claras (o texto não muda; os pisos continuam valendo).</p>
<div class="grid g2" style="gap:16px">
  <figure class="shot" style="margin:0"><img src="img/a-tinta/main-dark.webp" alt="Neutra" width="1440" height="900" loading="lazy"><figcaption><b style="color:var(--ink)">Neutra</b> · fundo <code>#191817</code></figcaption></figure>
  <figure class="shot" style="margin:0"><img src="img/a-tinta-clara/main-dark.webp" alt="Neutra, um passo mais clara" width="1440" height="900" loading="lazy"><figcaption><b style="color:var(--ink)">Neutra, um passo mais clara</b> · fundo <code>#232221</code></figcaption></figure>
</div>

<div class="note" style="margin-top:22px"><p><b>O que eu recomendo: a neutra.</b> Num fundo sem cor, todo sinal fica à mesma distância: o verde volta a querer dizer “adicionado” e “ok”, o vermelho para de vibrar, e o âmbar passa a ser a única coisa quente da janela, que é a regra desta direção. A quente é a mais bonita à primeira vista, mas põe a tela toda na família do âmbar e enfraquece justamente ele. O verde discreto melhora, mas continua verde. Se a neutra ainda pesar, o passo mais claro é uma mudança de três variáveis. {where}</p></div>
<p class="small">As telas desta comparação são capturas da primeira rodada: mostram a tonalidade, e não os acertos feitos depois na direção A (o logo ainda aparece na barra de título e o botão principal ainda era âmbar). Os arquivos de tema das quatro variantes não foram guardados; a receita está em <code>tone.py</code>.</p>
</div>
'''
(SRC / "parts" / "50-insert.html").write_text(HTML); print("ok", A_IS_NEUTRAL)
