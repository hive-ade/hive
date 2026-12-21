"""Round 2, direction D: the generators' text and picture fixes, part 2 (gp_2: states, components, what changes,
the "made by AI" test, risks, not verified). Run once from dir/d."""
from pathlib import Path
HERE = Path(__file__).resolve().parent.parent
def rep(t, old, new, n=1):
    assert t.count(old) >= 1, old[:70]
    return t.replace(old, new, n)

p = HERE / "gp_2.py"; t = p.read_text()

# ── s6: the three requests in a tab, the real capture of the nine states, the amber disc's numbers ──
t = rep(t, '''O tipo está escrito na linha de baixo, que é onde se lê de qualquer jeito.</li>''',
'''O tipo está escrito na linha de baixo, que é onde se lê de qualquer jeito. <b>O custo:</b> numa aba não há linha de baixo. Ali a Direção D pura não distingue permissão, plano e pergunta: os três são o mesmo disco âmbar. O <code>docs/hive.md</code> decide o contrário (“os três 🟡 … se distinguem pelo ícone”); está marcado em <a href="#d-s9">O que muda</a>.</li>''')
t = rep(t, '''</ul>
<h4>Em cada superfície</h4>''',
'''</ul>
<h4>Os nove estados, capturados do app</h4>
<p>A mesma árvore, hoje e na Direção D. De cima para baixo: com subagentes, pede permissão, é a sua vez, pede aprovar o plano, erro, encerrado, trabalhando, ocioso, fez uma pergunta. Há também cinco linhas de subagente, em 11 px.</p>
{seg("#d-nine", "Tema das capturas")}
<div class="crops" id="d-nine" data-mode="dark">{tree_shot("today", "Hoje: nove estados, sete cores, ícones Phosphor.")}{tree_shot("d", "Direção D: os mesmos nove estados em sete formas e três cores.")}
<div class="col" style="max-width:440px"><p><b>O que olhar.</b></p><ul>
<li>Os três discos cheios (permissão, plano, pergunta) são idênticos. A frase ao lado é que diz qual é.</li>
<li>“Trabalhando” e “com subagentes” são o mesmo anel pontilhado; o segundo tem um anel pequeno dentro.</li>
<li>Erro é o único vermelho e o único com ×. Encerrado é um traço.</li>
<li>Nas linhas de subagente, em 11 px, o anel pontilhado ainda se lê como anel, mas os segmentos não se contam.</li>
<li>O tempo aparece inteiro em todas as linhas. Nas três linhas de pedido o “ctx” saiu para o nome do estado caber; hoje, nessas linhas, o tempo é que é cortado.</li>
</ul></div></div>
<h4>Em cada superfície</h4>''')
t = rep(t, '''No tema claro o disco âmbar tem uma borda mais escura, que é o que garante os 3:1 sobre branco.</p>''',
'''No tema claro o disco âmbar tem uma borda mais escura, e é ela que garante os 3:1: o preenchimento vivo sozinho tem {amber_light()[0]}:1 a {amber_light()[1]}:1; a borda tem {amber_light()[2]}:1 no pior caso.</p>''')

# ── s8: the components are a skin ──
t = rep(t, '''A segunda linha de cada grupo mostra os estados forçados, para comparar parados.</p>''',
'''A segunda linha de cada grupo mostra os estados forçados, para comparar parados.</p>
<div class="note"><p><b>Estas peças são uma pele.</b> Botão, campo, menu, diálogo, aviso, dica e estado vazio têm aqui cores, cantos e medidas novas sobre a estrutura de hoje. O diálogo é um cartão no centro com rótulos empilhados. O menu tem um ícone em cada linha. O aviso é um cartão no canto, com um ×. O estado vazio é logo, título, frase e botão. Nenhuma dessas peças tem uma decisão que seja só do Hive. A <a href="#r">seção 6</a> mostra essas peças desenhadas; a Direção D pura fica com o que está aqui.</p></div>''')

# ── s9: what a theme can change, what is fixed, D under One Dark and One Light, and the complete list of what changes ──
a = t.index('<h4>O que o arquivo de tema (28.16) ainda pode trocar</h4>')
b = t.index("</table></div>\n</div>'''", a) + len("</table></div>\n")
ROWS = [
 ("muda #23", "Tema escuro inicial com a linguagem visual do Zed (One Dark como referência); One Light opcional.",
  "O padrão passa a ser Hive Dark e Hive Light. One Dark e One Light ficam como temas opcionais. Não está decidido aqui se uma instalação que hoje está no One Dark padrão passa para o Hive Dark: é uma pergunta da seção 7."),
 ("muda o mapa de estados: as cores<br><small><code>docs/hive.md</code>, “Mapeamento de estados”, linhas 279 a 293</small>",
  "Sete cores: ocioso verde, trabalhando azul, com subagentes roxo, os três pedidos amarelo, aguardando você laranja, erro vermelho, encerrado cinza.",
  "Três famílias. Trabalhando, com subagentes, ocioso e encerrado ficam neutros: perdem o azul, o roxo e o verde. “Aguardando você” (urgência média) passa a usar o mesmo âmbar dos três pedidos (urgência alta). O que os separa é a forma: anel com ponto contra disco cheio."),
 ("muda o mapa de estados: os três pedidos<br><small>a mesma seção: “Os três 🟡 têm a mesma cor e urgência e se distinguem pelo ícone”</small>",
  "Permissão, plano e pergunta têm a mesma cor e um ícone cada um.",
  "Os três são o mesmo disco cheio. O tipo está só na frase ao lado. <b>Numa aba, onde não há frase, a Direção D pura não distingue os três.</b>"),
 ("muda #32: paleta, formas e letra", "O protótipo é a referência de paleta, das formas dos estados (sete desenhos: triângulo com “!”, disco com ×, anel com ponto, disco que pulsa, três discos ligados, disco com visto, quadrado), de letra e de medidas.",
  "Paleta, formas dos estados e letra passam a ser as desta direção. Do protótipo fica uma forma: o anel com ponto de “aguardando você”. Layout, telas e glossário do protótipo continuam valendo."),
 ("muda #32: medidas", "Barras de 34 px, campos de 30 px, linha de projeto de 26 px, linha de subagente de 18 px, cantos 3/4/6/8, anel de foco de 1 px.",
  "Barras de 36 px, campos de 28 px, linha de projeto de 28 px, linha de subagente de 20 px, cantos 4/6/8/10, anel de foco de 2 px com 2 px de folga."),
 ("muda #32: construção", "Painéis planos lado a lado, separados por linhas de 1 px.",
  "A área de trabalho (terminal e painel direito) vira um painel embutido, com canto de 10 px e 8 px de moldura à direita. Árvore, barra de título e barra de status viram uma superfície só."),
 ("muda #32: abas", "Abas retangulares de 34 px, com uma divisória entre elas; a ativa tem a cor do fundo.",
  "Abas de 28 px com canto de 6 px, sem divisórias; a ativa tem um preenchimento neutro."),
 ("muda #32: a cor de destaque", "Azul no botão principal, no anel de foco e nos links. A frase do estado em amarelo (pedidos) ou vermelho (erro).",
  "Botão principal neutro invertido (claro no escuro, escuro no claro), foco na cor do texto, links sublinhados. A frase do estado fica neutra; a cor fica só no glifo."),
 ("muda #32: primeiro uso e contagem", "A tela de primeiro uso mostra um caminho de exemplo. A contagem de pendentes é um selo sobre o sino (no protótipo, um botão âmbar “N pendentes”).",
  "Uma frase e uma ação, sem o exemplo. A contagem é um número âmbar ao lado do sino cinza."),
 ("muda #54 (só os estados)", "Ícones só do Phosphor, para estados e sistema; nenhum SVG desenhado à mão além do logo.",
  "Phosphor fica em tudo, menos nos nove estados dos agentes, que passam a ser sete formas desenhadas à mão."),
 ("muda #55", "Hive Mono (IBM Plex Mono com as ligaduras do Fira Code) no terminal e no editor; a interface em IBM Plex Sans.",
  "Inter na interface e Geist Mono no terminal e no editor (OFL 1.1, embutidas). Manter a Hive Mono é possível e não custa nada; perde-se o parentesco com a Inter."),
 ("ajusta a 18.5<br><small>tarefa, não decisão numerada</small>", "O hexágono da barra de menus só muda de cor: preto, como imagem modelo, quando calmo; na cor do estado quando não.",
  "O Anel como imagem modelo. Quando alguém precisa de você a forma também muda: ponto no centro e segmento âmbar; no erro, × e segmento vermelho."),
 ("ajusta a 10.3<br><small>tarefa; o protótipo não tem aviso</small>", "O aviso tem uma faixa de cor na borda esquerda: vermelha no erro, na cor de destaque na informação.",
  "Cartão com linha fina, sem faixa. O erro leva o glifo de erro."),
 ("ajusta a 28.6 e a 28.24<br><small>tarefas</small>", "No git, “modificado” é amarelo e “renomeado” é azul (One Dark e One Light).",
  "Só em Hive Dark e Hive Light: “modificado” passa a azul e “renomeado” a verde-água, para o amarelo não aparecer fora de “precisa de você”. One Dark e One Light ficam como estão."),
 ("ajusta o formato do tema<br><small><code>docs/themes.md</code> (28.16)</small>", "Uma cor para os pedidos: <code>states.permission</code>.",
  "Uma chave a mais, para o preenchimento do disco no tema claro."),
 ("padrões do app de hoje<br><small>sem decisão numerada</small>", "Avisos de conflito, de pasta, de uso e de host em amarelo. Ponto de “conectado” verde. Destaque de busca amarelo. Rótulos de grupo em maiúsculas nos Ajustes.",
  "Avisos em texto neutro, com o ícone que já têm. Ponto de “conectado” cinza. Destaque de busca em azul discreto. Rótulos em caixa normal."),
 ("a linha do agente<br><small>sem decisão numerada</small>", "Quando a segunda linha não cabe, o tempo e a atividade são cortados juntos (“3…”).",
  "O nome do estado e o tempo nunca são cortados; a atividade cede primeiro e depois o contexto sai da linha."),
]
rows = "".join(f"<tr><td><b>{a_}</b></td><td>{b_}</td><td>{c_}</td></tr>" for a_, b_, c_ in ROWS)
new = '''<h4>O que o arquivo de tema ainda pode trocar</h4>
<p>O formato de hoje (<code>docs/themes.md</code>) já cobre: todas as cores (superfícies, texto, linhas, as sete cores de estado, git, diff, sintaxe e as 16 do terminal), as famílias de letra, a escala de cantos, a largura do anel de foco e as alturas de barras, linhas, botões e campos. Hive Dark e Hive Light seriam dois arquivos nesse formato.</p>
<p><b>Falta uma chave.</b> O formato tem uma cor só para os pedidos (<code>states.permission</code>). No tema claro o disco usa duas: o âmbar vivo por dentro e o âmbar escuro na borda. O arquivo de tema precisa de uma chave nova para o preenchimento. Sem ela, o disco claro fica inteiro no âmbar escuro. Os degraus de hover e seleção por superfície seriam derivados do par que o tema declara; no protótipo estão escritos à mão para Hive Dark e Hive Light.</p>
<h4>O que é identidade fixa e o que o tema troca</h4>
<p><b>Fixo, com qualquer tema:</b> as sete formas dos estados, o painel embutido, as abas, a contagem como número, o logo, as durações e a curva do movimento. <b>Do tema:</b> todas as cores e as letras.</p>
<p><b>“Três cores” e “âmbar só para você” são dos temas Hive Dark e Hive Light, não da identidade.</b> Com One Dark, One Light ou um tema seu, as formas ficam e as cores voltam a ser as do tema: o disco de pedido fica no amarelo do tema, “é a sua vez” volta a ser laranja, ocioso volta a ser verde, e o amarelo continua em “modificado” no git. O anel de quem trabalha fica neutro em qualquer tema: o azul de “trabalhando” e o roxo de “com subagentes” são as duas cores de estado do tema que a Direção D não usa. A letra também é a do tema (IBM Plex Sans).</p>
<div class="grid g2">''' + "{od('dark', 'Direção D com o tema One Dark: os nove estados. As formas são as da D; as cores e a letra são do One Dark.')}{od('light', 'Direção D com o tema One Light, a mesma tela.')}" + '''</div>
<p class="src">Capturas do app com a folha de estilo e o desenho dos estados da Direção D sobre os dois temas embutidos, sem o par de temas da direção. A <a href="#r">seção 6</a> mostra a recomendada e a D também com um tema de usuário.</p>

<h4>O que muda</h4>
<p class="sub">Cada linha é uma decisão do <code>docs/hive.md</code>, um padrão do protótipo ou a escolha registrada de uma tarefa que a Direção D muda. A coluna do meio é o que vale hoje.</p>
<div class="tablewrap"><table>
<tr><th>Muda</th><th>Hoje</th><th>Com a Direção D</th></tr>
''' + rows.replace("{", "{{").replace("}", "}}") + '''
<tr><td><b>não muda #35</b></td><td colspan="2">Todos os atalhos ficam como estão.</td></tr>
<tr><td><b>não muda #34</b></td><td colspan="2">Os textos da interface e o glossário ficam como estão.</td></tr>
</table></div>
'''
t = t[:a] + new + t[b:]
t = rep(t, "def s9():", '''def od(mode, cap):
    src = f"img/d/od-states-window-{mode}.webp"
    return f'<figure class="shot"><img src="{src}" alt="{esc(cap)}"{dims(src)} loading="lazy"><figcaption>{cap}</figcaption></figure>'
def s9():''')

# ── s10: cost notes, the test with both halves, risks, not verified ──
t = rep(t, '''<h4>O que esta revisão cortou</h4>''',
'''<p class="src">O ícone do app (o procedimento da tarefa 18.44) não está nestes pontos: é da marca e custa o mesmo em qualquer direção; a seção 3 diz quanto. Separar o tempo da atividade na linha do agente é uma mudança pequena no componente da árvore e cabe nos 8 pontos da 33.3.</p>
<h4>O que esta revisão cortou</h4>''')
SIM, NAO, PARTE = '<td class="bad">sim</td>', "<td>não</td>", '<td class="bad">em parte</td>'
TEST = [("h", "Exagero"),
 ("Um conceito em cada peça", NAO, ""), ("Um pictograma para tudo", NAO, "Os estados não têm desenho dentro; o resto são os ícones de hoje."), ("Brilho", NAO, ""), ("Gradiente", NAO, ""),
 ("Movimento de enfeite", NAO, "Só o anel de quem trabalha se move."), ("Metáfora nas palavras", NAO, "Os textos são os de hoje."),
 ("h", "Modelo pronto"),
 ("Grafite neutro e linhas finas como a ideia inteira", SIM, "Todas as telas."), ("Inter e Geist por padrão", SIM, "Inter e Geist Mono."),
 ("Botão principal branco invertido", SIM, "Diálogo e primeiro uso."), ("Abas em pílula", PARTE, "Abas arredondadas (canto de 6 px) com preenchimento."),
 ("Cartão no centro com rótulos empilhados", SIM, "New worktree e Ajustes."), ("Estado vazio de ícone, título, frase e botão", SIM, "Primeiro uso."),
 ("Aviso em cartão no canto, com ×", SIM, "O aviso; sem ícone, a não ser no erro."), ("Um ícone em cada linha de menu", SIM, "Menu de contexto e lista dos Ajustes."),
 ("Cantos de 6 a 10 px em tudo", SIM, "Botão, campo, aba, menu, diálogo, painel."),
 ("Rótulos pequenos em maiúsculas", NAO, "Tirados nesta direção."), ("Selos em pílula", NAO, "A contagem é um número."),
]
trs = "".join(f'<tr><th colspan="3">{r[1]}</th></tr>' if r[0] == "h" else f"<tr><td>{r[0]}</td>{r[1]}<td>{r[2]}</td></tr>" for r in TEST)
t = rep(t, '''<h4>Riscos</h4>
<ul>
<li><b>Anonimato: é o risco real.</b>''',
'''<h4>O teste “feito por IA”, com as duas metades</h4>
<p>A primeira metade procura exagero: foi o que derrubou a direção C. A segunda procura o modelo pronto: o que um gerador de app entrega quando ninguém decide nada. A Direção D passa na primeira e falha na segunda.</p>
<div class="tablewrap"><table><tr><th>Sinal</th><th>Na Direção D</th><th>Onde se vê</th></tr>''' + trs + '''</table></div>
<p><b>Resultado:</b> nenhum dos 6 sinais de exagero; 8 dos 11 sinais de modelo pronto, e mais um em parte.</p>
<h4>Riscos</h4>
<ul>
<li><b>Parece um modelo pronto: é o risco principal.</b> Você descartou a direção C por parecer “100% feito por IA”. A Direção D tem a outra forma do mesmo problema. Grafite neutro, linhas finas, cantos de 6 a 10 px, Inter com Geist Mono e botão principal branco são a saída padrão dos geradores de app por IA. O teste acima encontra 8 de 11 sinais. O que é só do Hive aqui são os estados, a regra do âmbar e o logo. Diálogo, menu, aviso, seletor, dica e Ajustes são peças de prateleira com outra cor. Se você gosta da calma da D mas quer que ela seja do Hive, a <a href="#r">seção 6</a> é essa tentativa.</li>
<li><b>Numa aba, três pedidos iguais.</b> Permissão, plano e pergunta são o mesmo disco; na aba não há a frase que os separa.</li>
<li><b>O contexto some em três linhas.</b> Para o tempo nunca ser cortado, o “ctx” sai das linhas de permissão, plano e pergunta na árvore de 264 px.</li>
<li><b>Anonimato entre os vizinhos.</b>''')
t = rep(t, '''</ul>
</div>
<script>(function(){{var r=document.getElementById("d")''',
'''</ul>
<h4>Não verificado</h4>
<ul>
<li>O movimento reduzido e a janela em segundo plano não foram capturados: estão descritos, e as amostras desta página obedecem à preferência do sistema.</li>
<li>As capturas são do WebKit do Playwright em 1×, no transporte de teste; não são da janela do Tauri.</li>
<li>O Arc não foi medido; do macOS 26 usei só material público.</li>
<li>Nas capturas dos Ajustes o seletor de tema mostra “One Dark” e “One Light”: são dados do transporte de teste, não nomes desta direção.</li>
<li>Com One Dark e One Light, os degraus de hover e seleção por superfície ainda são os dos temas Hive, escritos à mão no protótipo. Não capturei uma linha selecionada nesses temas.</li>
<li>As ligaduras de código, que hoje vêm da Hive Mono, não foram conferidas na Geist Mono.</li>
<li>A paleta para daltônicos do git e do diff (28.6) não foi redesenhada para Hive Dark e Hive Light.</li>
<li>Divisões de terminal, tela cheia e painel direito fechado não foram capturados com o painel embutido.</li>
<li>Numa árvore mais estreita que 264 px, o tempo pode sair da linha junto com o contexto. Não testei outras larguras.</li>
</ul>
</div>
<script>(function(){{var r=document.getElementById("d")''')
p.write_text(t)
print("gp_2 ok")
