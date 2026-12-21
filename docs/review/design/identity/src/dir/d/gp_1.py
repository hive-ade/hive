"""Direction D's section, parts 1 to 5: header, screens, theme, type, shape."""
from gp_lib import *

def s1():
    cards = [
     ("O layout de hoje fica.", "Árvore, abas, terminal, painel e barra de status no mesmo lugar. Uma mudança de estrutura: a área de trabalho vira um painel embutido na janela, com uma linha fina e cantos de 10 px."),
     ("Uma cor, um sentido.", "Âmbar só aparece quando um agente precisa de você: no glifo dele, na aba dele, na contagem da barra de título e no ícone da barra de menus. Botão, foco, seleção e avisos são neutros."),
     ("Estados em sete formas.", "Uma família redonda que sai do logo (o Anel). A forma diz o estado, a cor diz de quem é a vez. Nenhum desenho dentro do círculo."),
     ("Na luminosidade de hoje.", f"Grafite neutro, sem azul: painel {D['--bg']}, janela {D['--bar']}. A Direção D mantém de propósito a luminosidade a que você está acostumado; A e B são quase pretas."),
     ("Inter e Geist Mono.", "Inter 13 px na interface, com três pesos. Geist Mono no terminal, no código e nos nomes de branch. As duas são OFL 1.1."),
     ("Custo: 22 pontos.", "Faixa de 16 a 24. Fica entre a A (18) e a B (cerca de 24): há uma peça de estrutura, o painel embutido."),
    ]
    study = [
     ("Superfícies no escuro", "<code>#08090a</code> <code>#0f1011</code> <code>#141516</code> <code>#191a1b</code> (4 níveis)", "<code>#101111</code> <code>#161616</code> <code>#18191a</code>", "site claro <code>#f7f7f4</code>; tinta com alfa", "não medido", f"3 níveis por luminosidade: <code>{D['--bar']}</code> <code>{D['--bg']}</code> <code>{D['--panel']}</code>. Mais claro que os vizinhos, de propósito."),
     ("Linhas", "branco 5% e 8% (<code>#ffffff0d</code>, <code>#ffffff14</code>), por dentro", "<code>#242728</code>; brilho <code>inset 0 1px #ffffff1a</code>", "tinta a 2,5%, 5%, 10% e 20%", "<code>inset 0 0 0 1px rgba(0,20,49,.18)</code>", "branco 8% e 13% no escuro; preto 7% e 12% no claro. Uma linha por borda, nunca linha com sombra."),
     ("Cantos", "4 · 6 · 8 · 12 · 16 (mais usados: 8, 4, 6)", "4 · 6 · 8 · 12 (janela 20)", "2 · 4 · 8 · 12 · 16", "0,25 a 0,5 em (6 a 8 px)", "4 · 6 · 8 · 10, concêntricos: o canto de dentro é o de fora menos a folga."),
     ("Letra da interface", "Inter Variable; 13 px (−0,01 em), 14 e 15; pesos 400, 510, 590", "Inter; 12, 13, 14 px; peso 500 domina", "11, 12 e 13 px no produto", "fonte do sistema", "Inter 13 e 12 px, −0,01 em na moldura; pesos 400, 500 e 600."),
     ("Sombra", "quase nenhuma em repouso; o que flutua: <code>0 4px 32px #08090a99</code>", "anel <code>0 0 0 2px #ffffff80</code> e brilho por dentro", "<code>0 0 1rem #00000005, 0 0 .5rem #00000002</code>", "três camadas a 10%", "só no que flutua (menu, diálogo, paleta, aviso), em duas camadas."),
     ("Movimento", "100 ms e 250 ms; fundo em 150 a 160 ms, <code>cubic-bezier(.25,.46,.45,.94)</code>", "150 a 300 ms, <code>cubic-bezier(.23,1,.32,1)</code>", "140 ms e 250 ms, <code>cubic-bezier(0,0,.2,1)</code>", "100 a 200 ms, ease-out", "140 ms com a curva do Linear; 200 ms na troca de estado; um só movimento contínuo."),
     ("Foco", "anel de 2 px com 2 px de folga, na cor da marca (índigo)", "contorno de 2 px branco (<code>#fff9</code>)", "não medido", "<code>0 0 0 2px rgba(37,118,235,.75)</code>", "anel neutro de 2 px com 2 px de folga, na cor do texto."),
     ("Cor de destaque", "índigo <code>#5e6ad2</code>: marca e foco, pouco mais", "vermelho <code>#ff6363</code>; o botão principal é branco", "laranja <code>#f54e00</code>; o botão é da cor do texto", "azul <code>#2576eb</code>", "âmbar, e só em “precisa de você”. O botão principal é neutro invertido."),
     ("Desfoque", "<code>blur(8px)</code> e <code>saturate(1.8) blur(20px)</code> no que flutua", "<code>blur(10px)</code> e <code>blur(24px) saturate(1.5)</code>", "não medido", "não medido", "nenhum. Foi testado atrás dos diálogos e não se lia na captura."),
     ("Como mostra estado", "ícones redondos pequenos, forma e cor (observado)", "texto e ícone pequeno (observado)", "não se aplica", "círculo de marcar (observado)", "família redonda própria, três cores, nunca só pela cor."),
    ]
    rows = "".join(f"<tr><td><b>{a}</b></td><td>{b}</td><td>{c}</td><td>{d}</td><td>{e}</td><td>{f}</td></tr>" for a, b, c, d, e, f in study)
    return f'''<div id="d-s1"><header class="dirhead"><span class="letter">D</span><div><span class="num">4D</span><h2>Moderna</h2>
<p class="sub">Nada chama atenção, a não ser um agente que precisa de você.</p></div></header>

<h3>Em uma olhada</h3>
<div class="glance">{"".join(f'<div class="card"><b>{t}</b>{x}</div>' for t, x in cards)}</div>
<div class="note"><p><b>O que a revisão independente encontrou nesta direção (20/12).</b> Três coisas que esta seção não dizia e agora diz.</p>
<p><b>1. Parada, ela parece um modelo pronto.</b> Sem nenhum agente chamando, a Direção D é grafite neutro, linhas finas, Inter e Geist Mono e um botão principal branco. É o que os geradores de app por IA entregam por padrão: o outro jeito de parecer “feito por IA”. O teste está em <a href="#d-s10">Custo e riscos</a>.</p>
<p><b>2. Diálogo, menu, seletor, aviso, dica e Ajustes ganharam uma pele, não um desenho.</b> Mudam cores, cantos e medidas; a estrutura dessas peças é a de hoje. A <a href="#r">seção 6</a> mostra essas peças desenhadas.</p>
<p><b>3. A regra das três cores muda o mapa de estados do <code>docs/hive.md</code>.</b> E numa aba a Direção D pura não distingue permissão, plano e pergunta. A lista completa do que muda está em <a href="#d-s9">O que muda</a>.</p>
<p>A Direção D fica na página como a opção “só contenção”: o mínimo de desenho, descrito como ele é.</p></div>
<div class="note"><p><b>Princípios em que se apoia:</b> P1 (a atenção é o produto) e P4 (observar, não comandar); P3 (âmbar é você) vale sem exceção. <b>O que se vê no primeiro segundo:</b> uma janela calma, cinza, bem alinhada. Se um agente espera por você, há um disco âmbar na árvore e um número âmbar no alto. Mais nada tem cor.</p>
<p><b>Por que existe:</b> a direção anterior punha um conceito em cada peça e foi descartada. Esta faz o contrário: poucas ideias, medidas com cuidado. O teste de cada tela foi “um designer de produto experiente chamaria isto de exagerado?”.</p></div>

<h4>O que faz um app parecer atual, medido</h4>
<p class="sub">Antes de desenhar, li as folhas de estilo públicas de quatro produtos. A última coluna é o que esta direção adota.</p>
<div class="tablewrap study"><table>
<tr><th></th><th>Linear</th><th>Raycast</th><th>Cursor</th><th>Things</th><th>Direção D</th></tr>
{rows}
</table></div>
<p class="src"><b>Fontes e limites.</b> Valores lidos do CSS de linear.app (51 folhas), raycast.com, cursor.com e culturedcode.com, em 20/12/2026. É o CSS dos sites: o do Linear usa os mesmos tokens do app; Raycast e Things são apps nativos, então o site só indica o gosto da casa. “Observado” quer dizer visto em imagens, não medido. O Arc não foi medido (não há CSS público do app). Do macOS 26 usei uma regra, lida nas notas da sessão 310 da WWDC25: cantos concêntricos, o raio de dentro é o raio de fora menos a folga. O raio de janela de 26 pt vem da imprensa (Macworld) e não foi medido.</p>
</div>'''

SCENES = [("main", "Janela principal: três agentes, um pedindo permissão, um trabalhando e um esperando por você."), ("states-window", "Os nove estados na árvore, com cinco subagentes; nenhum terminal aberto."),
          ("diff", "Diff de um arquivo, com o painel Diff."), ("settings", "Ajustes, seção Appearance."), ("switcher", "Seletor de espaços aberto; terminal vazio."),
          ("empty", "Primeiro uso: nenhum projeto."), ("dialog", "Diálogo New worktree."), ("palette", "Paleta de comandos."), ("menu", "Menu de contexto e aviso.")]
def s2():
    return f'''<div id="d-s2"><h3>Telas</h3>
<p class="sub">As mesmas telas de hoje, capturadas do app com o tema e a pele desta direção. Arraste a linha: à esquerda está o Hive de hoje, à direita a Direção D. O botão troca todas as imagens entre escuro e claro.</p>
{seg("#d-shots", "Tema das telas")}
<div id="d-shots" data-mode="dark">
{ba(*SCENES[0])}
<h4>De perto</h4>
<div class="crops">{crop2("states-window", 0, 36, 264, 712, "Os nove estados na árvore: projeto discreto, worktree em mono, agente em primeiro plano.")}
<div class="col">{crop2("main", 264, 36, 600, 150, "Abas: a ativa é um preenchimento neutro; o glifo do agente vai junto.")}{crop2("dialog", 460, 120, 520, 400, "Diálogo: campos de 28 px, anel de foco neutro.")}</div>
<div class="col">{crop2("switcher", 0, 0, 300, 250, "Seletor de espaços aberto.")}{crop2("dialog", 740, 700, 240, 66, "Botão principal neutro invertido.")}{crop2("main", 1052, 36, 388, 230, "Painel direito: cabeçalho, busca, segmentado.")}</div></div>
<h4>As outras telas</h4>
<div class="grid g2">{"".join("<div>" + ba(s, c) + "</div>" for s, c in SCENES[1:])}</div>
</div>
<div class="note"><p><b>O painel embutido fica.</b> Comparei com os painéis planos de hoje nas capturas. Com o painel, a árvore e a barra de título viram uma superfície só, e quatro linhas divisórias viram uma borda. O terminal e o painel direito leem como o lugar do trabalho; o resto é moldura. Custo: 8 px na direita da janela e barras de 36 px em vez de 34. A sombra do painel, que estava na primeira versão, saiu: ele não flutua.</p>
<p><b>Densidade igual à de hoje.</b> As alturas de linha não mudam. As linhas têm 4 px de recuo para o canto arredondado, e o recuo foi descontado dos espaços internos.</p>
<p><b>O tempo nunca é cortado.</b> Hoje, quando a segunda linha de um agente não cabe, o tempo vira “3…” ou some. Aqui o nome do estado e o tempo ficam sempre inteiros. Quem cede é a atividade; se ainda faltar espaço, o contexto (“ctx 23%”) sai da linha. Na árvore de 264 px isso acontece em três linhas, as de permissão, plano e pergunta, que têm os nomes mais longos. O nome do estado não é abreviado porque, nesta direção, é ele que diz qual dos três pedidos é.</p></div>
</div>'''

def _blocks():
    import re
    h = contrast_html()
    return re.findall(r'<div class="tablewrap">.*?</table></div>', h, flags=re.S)
def cvd_tables():
    b = _blocks(); return b[2] + b[5]
def all_pairs():
    b = _blocks()
    return ("<h4>Escuro: contraste em cada superfície</h4>" + b[0] + b[1] + "<h4>Claro: contraste em cada superfície</h4>" + b[3] + b[4])
def worst():
    def f(x): return f"{int(x * 100) / 100:.2f}".replace(".", ",")
    out = []
    for ap, name in (("dark", "escuro"), ("light", "claro")):
        rows, v, t = C.rows(T, ap); sg = C.singles(v, t)
        tx = min([r for _, _, _, lst, fl in rows if fl == 4.5 for _, r in lst] + [r for _, r, fl in sg if fl == 4.5])
        nt = min([r for _, _, _, lst, fl in rows if fl == 3.0 for _, r in lst] + [r for _, r, fl in sg if fl == 3.0])
        out.append(f"no {name}, o pior caso de texto é {f(tx)}:1 e o de ícone ou estado é {f(nt)}:1")
    n = failing().split()[0]
    return f"{n} pares abaixo do piso nos dois temas; " + "; ".join(out) + "."
def amber_note():
    f0, f1, e0, eb = amber_light()
    return (f'<p><b>O disco âmbar no tema claro depende da borda.</b> O preenchimento vivo (<code>{L["--amber"]}</code>) tem só {f0}:1 a {f1}:1 contra os fundos claros: sozinho não passaria do piso de 3:1. '
            f'Quem cumpre o piso é a borda de 1 px em âmbar escuro (<code>{L["--amber-edge"]}</code>): {eb}:1 no painel e {e0}:1 no pior caso, a linha selecionada. '
            f'A alternativa seria pintar o disco inteiro com o âmbar escuro; ele passaria sozinho, mas no claro viraria ocre.</p>')
def s3():
    def block(v, t, mode):
        o = STEPS[mode]
        surf = swatches([sw("janela", v["--bar"], "barra de título, árvore, status"), sw("painel", v["--bg"], "terminal, abas, painel direito"), sw("elevado", v["--panel"], "menu, diálogo, aviso"),
                         sw("hover", v["--hover"]), sw("seleção", v["--selected"]), sw("linha", v["--border"], "com alfa"), sw("linha fraca", v["--border-subtle"], "com alfa")])
        text = swatches([sw("texto", v["--text"]), sw("texto 2", v["--text-2"]), sw("texto 3", v["--text-3"]), sw("texto 4", v["--text-4"], "só separadores"),
                         sw("botão principal", v["--accent"], "neutro invertido"), sw("foco", v["--focus"])])
        sig = swatches([sw("âmbar", v["--amber"], "o disco"), sw("âmbar, borda e texto", v["--amber-edge"], "3:1 em toda superfície"), sw("erro", v["--state-error"]),
                        sw("anel aceso", v["--text"], "trabalhando"), sw("anel em repouso", v["--state-ended"]), sw("ocioso", v["--state-idle"])])
        git = swatches([sw("adicionado", v["--git-added"]), sw("modificado", v["--git-modified"]), sw("removido", v["--git-deleted"]), sw("renomeado", v["--git-renamed"])]
                       + [sw(k, v[f"--syn-{k}"]) for k in ("keyword", "function", "string", "constant", "type", "comment")])
        return f"<h4>{'Hive Dark' if mode == 'dark' else 'Hive Light'}</h4>{surf}{text}{sig}{git}"
    def steps_row(mode, v):
        o = STEPS[mode]
        if mode == "dark":
            return (f"<tr><td>Escuro</td><td><code>{v['--bar']}</code> → <code>{o['window'][0]}</code> → <code>{o['window'][1]}</code></td>"
                    f"<td><code>{v['--bg']}</code> → <code>{o['pane'][0]}</code> → <code>{o['pane'][1]}</code></td><td><code>{v['--panel']}</code> → <code>{v['--hover']}</code> → <code>{v['--selected']}</code></td></tr>")
        return (f"<tr><td>Claro</td><td><code>{v['--bar']}</code> → <code>{v['--hover']}</code> → <code>{v['--selected']}</code></td>"
                f"<td><code>{v['--bg']}</code> → <code>{o['pane'][0]}</code> → <code>{o['pane'][1]}</code></td><td><code>{v['--panel']}</code> → <code>{o['pane'][0]}</code> → <code>{o['pane'][1]}</code></td></tr>")
    amber = f'''<div class="trio" id="d-amber" data-mode="dark">
<div class="dz flush"><div class="tree" style="padding:8px 4px"><div class="tr ag" style="padding-left:10px">{st("waiting_permission")}<div><b>Rate-limit the login endpoint</b><small><i>waiting for permission</i><u>ctx 23%</u></small></div></div></div></div>
<div class="dz flush"><div class="pane-in" style="border-radius:10px 10px 0 0;border-bottom:0"><div class="tabbar"><span class="tab">{st("waiting_permission")}Rate-limit the login endpoint</span><span class="tab on">{st("working")}Fix the login redirect</span></div></div></div>
<div class="dz flush"><div class="tbar">{mark(16, "var(--amber-edge)")}Hive<span class="cnt">{ph("Bell", 14)}<b>2</b></span></div></div>
</div>'''
    return f'''<div id="d-s3"><h3>Tema</h3>
<p class="sub">Dois temas, Hive Dark e Hive Light. Cinzas sem cor (R, G e B a no máximo 1 passo um do outro), separados só por luminosidade. Nenhum valor vem do One Dark.</p>
<div class="note"><p><b>A Direção D mantém a luminosidade de hoje de propósito.</b> O painel do terminal tem L 0,28 em OKLCH; o One Dark de hoje tem 0,29. A e B são quase pretas (L 0,21 e 0,17). Muda o tom, que deixa de ser azul-acinzentado, e não o peso da janela.</p></div>
<div class="pair"><div>{block(D, DT, "dark")}</div><div>{block(L, LT, "light")}</div></div>

<h4>Onde o âmbar aparece: quatro lugares, um sentido</h4>
<p>O glifo do agente na árvore, o mesmo glifo na aba dele, o segmento do logo com o número da contagem na barra de título, e o ícone da barra de menus (em “Estados dos agentes”). Em todos quer dizer a mesma coisa: há um agente parado esperando você. O sino ao lado do número fica cinza.</p>
{seg("#d-amber")}{amber}
<p><b>A frase do estado fica neutra.</b> “waiting for permission” sai do amarelo de hoje e passa à cor do texto principal, no peso normal. O glifo já carrega a cor; uma linha com duas coisas âmbar disputaria com ela mesma. A palavra diz o tipo, o disco diz que é com você.</p>
<p><b>O que deixa de ser âmbar.</b> Avisos que hoje usam o amarelo dos estados (conta sem login, conflito no editor, progresso pausado, host com problema) passam a texto neutro com o ícone que já têm. O destaque de busca passa a azul discreto. O ponto de “conectado” deixa de ser verde.</p>

<h4>Hover e seleção com o mesmo peso em cada superfície</h4>
<p>Um só par de cores de hover e seleção ficaria forte demais na árvore (que está na superfície mais escura) ou fraco demais nos menus. Cada superfície tem os seus dois degraus, na mesma distância. O tema declara o pior caso, que é o que o teste de contraste confere; os outros dois pares têm sempre mais contraste que ele.</p>
<div class="tablewrap"><table><tr><th></th><th>Janela → hover → seleção</th><th>Painel → hover → seleção</th><th>Elevado → hover → seleção</th></tr>{steps_row("dark", D)}{steps_row("light", L)}</table></div>

<h4>Pisos de contraste</h4>
<p><b>{worst()}</b> Os pisos: texto a 4,5:1, ícones, estados e foco a 3:1, em cada superfície onde aparecem; as 16 cores do terminal e as de sintaxe a 4,5:1 no fundo do terminal.</p>
<p>No escuro, manter a luminosidade de hoje tem um preço: o texto 3 precisa ser claro o bastante para a seleção mais clara ({D["--selected"]}), então a distância entre texto, texto 2 e texto 3 é menor que na A e na B.</p>
{amber_note()}
{cvd_tables()}
<p><b>Daltonismo.</b> Permissão, plano, pergunta e “sua vez” usam o mesmo âmbar, e trabalhando e “com subagentes” o mesmo cinza: a tabela mostra distância zero entre eles, e é a forma que os separa. No tema claro, âmbar e vermelho ficam próximos na deuteranopia (ΔE 3,4); por isso o erro tem um × e o âmbar não tem nada dentro.</p>
<details><summary>Ver todos os pares</summary>{all_pairs()}</details>
</div>'''

def s4():
    I = "img/d"
    ty = f'''<div class="dz pane"><div class="ty">
<small>Título de diálogo · 14/600 · −0,006 em</small><span style="font:600 14px/20px Inter;letter-spacing:-.006em">New worktree</span>
<small>Agente · 13/500</small><span style="font-weight:500">Fix the login redirect on Safari</span>
<small>Interface · 13/400</small><span>Open a terminal in the new worktree</span>
<small>Segunda linha · 12/400</small><span class="t3" style="font-size:12px">working · 9m · Updating the test</span>
<small>Projeto · 12/500</small><span class="t2" style="font:500 12px/18px Inter">shop</span>
<small>Worktree · Geist Mono 12,5</small><span class="mono t2" style="font-size:12.5px">feat-checkout</span>
<small>Números alinhados</small><span>ctx 11% · +148 −27 · 1:08 · 0O 1lI</span>
<small>Tecla · 11/400</small><span><kbd>⇧⌘O</kbd> <kbd>esc</kbd> <kbd>↵</kbd></span>
</div></div>'''
    return f'''<div id="d-s4"><h3>Tipografia</h3>
<p class="sub">Inter na interface, Geist Mono no terminal, no código e nos nomes que são do git. Três pesos (400, 500, 600), números tabulares, frases em caixa normal: nenhum rótulo em maiúsculas.</p>
<div class="pair" id="d-type" data-mode="dark"><div>{seg("#d-type")}{ty}</div>
<div><p><b>Três níveis na árvore.</b> O projeto é discreto (12 px, peso 500, texto 2). A worktree é mono e secundária, porque é um nome do git. O agente é o primeiro plano: 13 px, peso 500, texto principal. Hoje os três têm quase o mesmo peso.</p>
<p><b>Espaçamento.</b> −0,01 em na moldura, o valor que o Linear usa em 13 px; −0,006 em nos títulos de 14 px. Sem isso a Inter ocupa mais largura que a IBM Plex Sans e a árvore cortaria nomes.</p>
<p><b>Tamanhos.</b> Os de hoje: 13 px na interface, 12 px na segunda linha, 12,5 px em mono.</p></div></div>

<h4>Geist Mono ou JetBrains Mono: no terminal de verdade</h4>
<div class="grid g2">{crop(I + "/main-dark.webp", 272, 76, 560, 250, "Geist Mono 12,5 px: recorte da janela principal desta direção.")}{crop(I + "/mono-jetbrains-dark.webp", 272, 76, 560, 250, "JetBrains Mono 12,5 px, na mesma tela.")}</div>
<p><b>Escolhida: Geist Mono.</b> Tem o mesmo esqueleto da Inter, então um nome de branch em mono e um título ao lado parecem a mesma voz. A JetBrains Mono tem a altura de x maior: na árvore, “main” parece um tamanho acima de “shop”, e o terminal fica mais apertado na vertical. As duas se leem bem em 12,5 px: a diferença é de textura, não de legibilidade. Se você preferir a JetBrains, a troca é uma linha no tema. O recuo “Symbols Nerd Font” continua para os símbolos do prompt.</p>
<p><b>Leitura honesta.</b> Inter e Geist Mono são hoje o par de letras mais comum em apps gerados por IA. Foram escolhidas pela medida (largura, pesos, números tabulares), mas o efeito na janela é o de um modelo pronto. A <a href="#r">seção 6</a> compara as letras com medidas na árvore de 264 px. Se você ficar com a Direção D, vale usar a letra que sair de lá.</p>
<h4>Licenças</h4>
<p>Conferidas no arquivo LICENSE de cada pacote: <b>Inter</b> (The Inter Project Authors, 2016), <b>Geist Mono</b> (The Geist Project Authors, 2024) e <b>JetBrains Mono</b> (The JetBrains Mono Project Authors, 2020), as três sob SIL Open Font License 1.1. Podem ser embutidas no app com o texto da licença junto.</p>
</div>'''

def s5():
    return f'''<div id="d-s5"><h3>Forma e ícones</h3>
<p class="sub">Uma escala de cantos, um ritmo de 4 px, uma linha fina. Sombra só no que flutua.</p>
<div id="d-shape" data-mode="dark">{seg("#d-shape")}
<div class="pair"><div class="dz pane"><p class="cap">Cantos: 4 · 6 · 8 · 10</p><div class="radii">
<div><i style="width:22px;height:22px;border-radius:4px"></i>4 · item de menu, tecla, caixa</div>
<div><i style="width:64px;height:28px;border-radius:6px"></i>6 · botão, campo, aba, linha</div>
<div><i style="width:84px;height:48px;border-radius:8px"></i>8 · menu, aviso</div>
<div><i style="width:104px;height:64px;border-radius:10px"></i>10 · diálogo, painel</div></div>
<div class="sep"></div><p class="cap">Concêntricos: 10 por fora, 4 de folga, 6 por dentro</p><span class="nest"><span>Appearance</span></span></div>
<div class="dz pane"><p class="cap">Alturas, em passos de 4 px</p>
<div class="col"><span class="btn secondary" style="height:36px;border-radius:0;box-shadow:inset 0 -1px 0 var(--border-subtle);width:100%;justify-content:flex-start">36 · barra de título, de abas e de painel</span>
<span class="btn secondary" style="width:100%;justify-content:flex-start">28 · botão, campo, aba, linha de projeto</span>
<span class="btn secondary" style="height:24px;width:100%;justify-content:flex-start;font-size:12px">24 · linha de worktree, botão discreto, barra de status</span>
<span class="btn secondary" style="height:20px;width:100%;justify-content:flex-start;font-size:11px">20 · linha de subagente</span></div></div></div>
<div class="pair" style="margin-top:14px"><div class="dz pane"><p class="cap">O que flutua: uma receita de sombra, em duas camadas</p><div class="row" style="gap:22px;align-items:flex-start;padding:6px 6px 22px">
<div class="menu" style="width:170px"><span>{ph("TerminalWindow")}New terminal here</span><span class="on">{ph("Copy")}Copy path</span><i></i><span class="danger">{ph("Trash")}Delete…</span></div>
<div class="tip">Refresh <kbd>⌘R</kbd></div></div></div>
<div class="dz pane"><p class="cap">Ícones: Phosphor regular, 14 px, como hoje</p><div class="row t2" style="gap:14px">{"".join(ph(n, 14) for n in ("Folder", "GitBranch", "Terminal", "MagnifyingGlass", "Plus", "ArrowsClockwise", "Gear", "Bell", "X", "CaretDown"))}</div>
<div class="sep"></div><p class="t3" style="font-size:12px">Nenhum conjunto próprio de ícones. Só os nove estados dos agentes são desenho do Hive.</p></div></div></div>
<ul>
<li><b>Linha.</b> 1 px com alfa, a mesma sobre qualquer superfície. Um elemento tem borda ou tem preenchimento, não os dois com sombra por cima.</li>
<li><b>Sombra.</b> <code>0 1px 2px</code> e <code>0 8px 24px</code> para menu, seletor, dica e aviso; <code>0 2px 6px</code> e <code>0 20px 56px</code> para diálogo e paleta. Nada que esteja parado na janela tem sombra, nem o painel embutido.</li>
<li><b>Sem gradiente, brilho ou vidro.</b> O desfoque atrás dos diálogos foi testado e saiu.</li>
<li><b>Ícones em 14 px.</b> Testei 16 px na árvore; os nomes passaram a ser cortados antes. Voltou a 14.</li>
</ul>
</div>'''
