from gp_lib import *
from gp_2 import tree, BR

def s8():
    return f'''<h3>Componentes</h3>
<p class="sub">Vivos: passe o ponteiro, clique, use Tab. Cada peça existe hoje no Hive; aqui ela ganha a pele da direção. A hierarquia de botões é uma só e não usa cor: <b>fundo cheio com borda firme</b> e palavra mais pesada para a ação principal (uma por tela), <b>contorno fino</b> para a alternativa, <b>fantasma</b> para o resto.</p>
{seg("#a-comp")}
<div id="a-comp" data-mode="dark" class="stack">
<div class="pair">
<div class="spec pad panel"><p class="cap">Botões</p>
<div class="rowflex"><button class="btn pri" type="button">Create worktree <span class="kbd">↵</span></button><button class="btn sec" type="button">Cancel</button><button class="btn gho" type="button">{ph("Play")} Run</button><button class="btn dan" type="button">Delete worktree</button></div>
<div class="rowflex" style="margin-top:12px"><span class="btn pri foc">Em foco</span><span class="btn dis">Desligado</span></div>
<p class="cap" style="margin-top:18px">Campos</p>
<div class="grid g2" style="gap:12px">
<label class="fld">Worktree name<span class="inp">coupon-codes</span></label>
<label class="fld">Em foco<span class="inp foc">coupon-codes</span></label>
<label class="fld">Com erro<span class="inp err">coupon codes</span><span class="errt">A name cannot contain spaces.</span></label>
<label class="fld">Busca<span class="inp sans"><span class="rowflex" style="gap:8px">{ph("MagnifyingGlass")}<span class="ph">Find files</span></span><span class="kbd">⌘P</span></span></label>
</div>
<p class="cap" style="margin-top:18px">Marcar e escolher</p>
<div class="rowflex" style="gap:18px"><span class="chk"><i class="on"></i>Start claude in the terminal</span><span class="chk"><i></i>Open a terminal</span><span class="segm"><span class="on">Names</span><span>Contents</span></span></div>
<p class="small" style="margin-top:10px;color:var(--text-3)">Marcado e escolhido usam a tinta do texto, não o âmbar.</p>
</div>
<div class="spec pad"><p class="cap">Seletor aberto e menu de contexto</p>
<div class="rowflex" style="align-items:flex-start;gap:16px">
<div style="width:210px"><label class="fld">Theme<span class="inp sans foc">Hive Dark<span style="color:var(--text-3)">⌄</span></span></label>
<div class="pop" style="margin-top:6px"><div class="it on">Hive Dark<span style="margin-left:auto">✓</span></div><div class="it">Hive Light</div><div class="it">One Dark</div><div class="it">One Light</div></div></div>
<div class="pop" style="width:220px"><div class="it on">{ph("Terminal")}New terminal here<span class="kbd">⌘T</span></div><div class="it">{ph("Play")}Run: test</div><div class="it">{ph("Copy")}Copy path</div><hr><div class="it">{ph("Binoculars")}Review in a new worktree…</div><hr><div class="it dng">{ph("Trash")}Delete…</div></div>
</div>
<p class="cap" style="margin-top:18px">Avisos</p>
<div class="stack" style="gap:8px;max-width:420px"><div class="toast"><span>Pushed fix-login to origin</span><span class="x">×</span></div><div class="toast err"><span>Could not push: the remote has new commits. <span class="act">Pull</span></span><span class="x">×</span></div></div>
<p class="small" style="margin-top:10px;color:var(--text-3)">O aviso é o de hoje; a faixa da esquerda fica neutra, e na cor do erro quando é erro.</p>
</div></div>
<div class="pair">
<div class="spec pad" style="background:var(--bar)"><p class="cap">Diálogo</p>
<div class="dlg" style="max-width:420px;margin:0 auto"><header><b>New worktree</b><span style="color:var(--text-3)">×</span></header><div class="bd">
<label class="fld">Worktree name<span class="inp foc">coupon-codes</span></label>
<label class="fld">Base branch<span class="inp sans"><span class="rowflex" style="gap:8px">{BR}<span class="mono" style="font-size:12.5px">main</span></span><span style="color:var(--text-3)">⌄</span></span></label>
<span class="chk"><i class="on"></i>Start claude in the terminal</span></div>
<footer><button class="btn sec" type="button">Cancel</button><button class="btn pri" type="button">Create worktree</button></footer></div></div>
<div class="spec"><p class="cap" style="padding:18px 18px 0">Estado vazio: uma linha e uma ação</p>
<div class="empty"><b>No project open</b><button class="btn pri" type="button">Add project <span class="kbd">⇧⌘O</span></button></div></div>
</div>
<div class="pair"><div class="spec" style="max-width:none">{tree()}</div>
<div class="spec pad panel"><p class="cap">Paleta de comandos</p>
<div class="dlg"><div style="padding:10px 12px;border-bottom:1px solid var(--border-subtle)" class="rowflex">{ph("MagnifyingGlass")}<span style="color:var(--text-3)">Type a command, agent, worktree or text in files…</span></div>
<div style="padding:4px"><div class="pop" style="border:0;box-shadow:none;padding:0;background:transparent"><div class="grp">Commands</div><div class="it on" style="box-shadow:inset 2px 0 0 var(--text-2)">Open settings<span class="kbd">⌘,</span></div><div class="it">New worktree<span class="kbd">⌘N</span></div><div class="it">Go to the next pending agent<span class="kbd">⇧⌘J</span></div><div class="it">Split terminal<span class="kbd">⇧⌘D</span></div></div></div></div>
<p class="small" style="margin-top:10px;color:var(--text-3)">A lista e a ordem são as de hoje. Muda a pele: o trilho neutro na linha escolhida e as teclas.</p></div></div>
</div>
'''

def s9():
    keep = [
     ("A planta da janela", "Árvore à esquerda, barra de abas, terminal, painel à direita com trilho de ícones, barra de status."),
     ("A densidade", "Alturas de linha de 18 a 26 px, corpo de 13 px. Oito agentes cabem numa olhada (P5)."),
     ("Linhas finas como estrutura", "Sem cartões nem sombras entre os painéis. Só o tom muda."),
     ("Hive Mono no terminal e no código", "IBM Plex Mono com ligaduras (#55). É a única peça tipográfica do tempo do Zed que fica."),
     ("Phosphor regular", "Os 99 ícones de hoje continuam. Só os estados dos agentes ganham desenho próprio."),
     ("Sino de pendências, avisos, paleta, barra de status", "As peças são as de hoje, com as cores novas."),
     ("One Dark e One Light", "Continuam na lista de temas, como opção. Deixam de ser o padrão."),
     ("Atalhos (#35)", "Nenhum atalho muda."),
    ]
    out = [
     ("One Dark / One Light como cara padrão", "Hive Dark e Hive Light: neutros próprios. Nenhum valor de cor vem do tema do Zed."),
     ("IBM Plex Sans na interface", "Atkinson Hyperlegible Next, com Atkinson Hyperlegible Mono em nomes e teclas."),
     ("Azul para tudo (foco, botão, seleção, marcado)", "Âmbar num lugar só (quem espera por você); o resto é neutro, inclusive o botão principal."),
     ("Ícones de estado de prateleira e a rodinha de carregando", "A família da célula, com o traço que percorre a parede."),
     ("Abas quadradas separadas por linhas", "Abas com os cantos de cima arredondados; a ativa encosta no painel."),
     ("Botão secundário cinza cheio", "Contorno. Uma hierarquia só, sem cor: fundo cheio com borda firme, contorno, fantasma."),
     ("Caixa de marcar do sistema", "Caixa própria, na tinta do texto."),
     ("Hexágono de três células na barra de título", "O Anel de seis paredes, a sua escolha provisória na seção Logo."),
    ]
    tk = "".join(f"<tr><td><b>{a}</b></td><td>{b}</td></tr>" for a, b in keep)
    to = "".join(f"<tr><td><b>{a}</b></td><td>{b}</td></tr>" for a, b in out)
    return f'''<h3>O que fica do Zed, o que sai</h3>
<div class="grid g2">
<div><h4>Fica</h4><div class="tablewrap"><table>{tk}</table></div></div>
<div><h4>Sai → entra</h4><div class="tablewrap"><table>{to}</table></div></div>
</div>
<div class="grid g2" style="margin-top:14px">
<div class="card"><h4>O que o arquivo de tema ainda pode trocar</h4><p>Tudo o que já pode hoje (28.16): cores, as 16 cores do terminal, fontes, tamanhos de texto, espaços, alturas de linha, cantos e espessura das bordas. Um tema do usuário continua valendo inteiro.</p>
<p>Entram <b>três chaves novas, opcionais</b>: <code>--amber</code> (preenchimento da célula cheia e do selo do sino), <code>--amber-ink</code> (tinta sobre o âmbar) e <code>--amber-edge</code> (borda). Nos temas Hive, <code>--accent</code> passa a ser a tinta de links e marcas e <code>--focus</code> o anel de foco, os dois neutros. Um tema que não define as chaves novas (One Dark, os seus) cai no que já tem: a célula cheia usa <code>--state-permission</code>. O botão principal usa <code>--selected</code> e <code>--text-2</code>, que todo tema já define. Nada quebra. Num tema seu, as cores dos estados são as do seu tema: o que continua igual é a forma das células.</p></div>
<div class="card"><h4>O que é identidade fixa</h4><p>A forma das células e o que cada estado faz com ela; os tempos e curvas de movimento; a estrutura dos componentes (trilho da seleção, abas, hierarquia dos botões); a regra do âmbar (só quem espera por você); o logo. Um tema troca a cor do âmbar, não onde ele aparece.</p></div>
</div>
<h4>Decisões que esta direção muda</h4>
<div class="tablewrap"><table>
<tr><th>Decisão</th><th>Hoje</th><th>Com a Direção A</th></tr>
<tr><td><b>muda #23</b></td><td>Tema escuro inicial com a linguagem visual do Zed (One Dark como referência); One Light opcional.</td><td>O padrão passa a ser Hive Dark e Hive Light, de neutros próprios. One Dark e One Light ficam como temas opcionais.</td></tr>
<tr><td><b>muda o item 5 de "Decisões de produto"</b></td><td>"Linguagem visual do Zed (decidido)".</td><td>A densidade e o minimalismo ficam; a referência de cores deixa de ser o One Dark.</td></tr>
<tr><td><b>muda #32</b></td><td>O protótipo como referência de paleta (estilo Zed/One Dark), de formas dos estados (triângulo, círculo com X, ponto pulsando…) e de tipografia.</td><td>Paleta, formas dos estados e letra da interface passam a ser as desta direção. Layout, telas e glossário do protótipo continuam valendo. O ritmo de 2,4 s do "trabalhando" foi mantido.</td></tr>
<tr><td><b>muda #54 (em parte)</b></td><td>Ícones só do Phosphor, para estados e sistema; nenhum SVG desenhado à mão além do logo.</td><td>Phosphor fica em tudo, menos nos 9 estados dos agentes, que passam a ser desenhos próprios (as células).</td></tr>
<tr><td><b>muda #55 (em parte)</b></td><td>Hive Mono no terminal e no editor; "a interface continua em IBM Plex Sans".</td><td>Hive Mono fica onde está. A interface troca IBM Plex Sans por Atkinson Hyperlegible Next e Mono (OFL 1.1, embutidas).</td></tr>
<tr><td><b>muda #32 (peças)</b></td><td>No app de hoje, que segue o protótipo: abas quadradas com divisória, botão principal na cor de destaque, botão secundário cheio, faixa colorida no aviso, estado vazio com logo, parágrafo e exemplo, caixa de marcar do sistema.</td><td>Abas com os cantos de cima arredondados, botão principal neutro (fundo cheio e borda firme), secundário de contorno, faixa do aviso neutra (vermelha só no erro), estado vazio com uma linha e uma ação, caixa de marcar própria.</td></tr>
<tr><td><b>muda a cor de "modificado" do Git</b> (valor do tema padrão; arquivos de tema da 28.16)</td><td>Amarelo (<code>#dec184</code> no One Dark).</td><td>Azul, o mesmo valor de "trabalhando". O amarelo fica só para quem espera por você. A paleta para daltônicos da 28.6 não muda.</td></tr>
<tr><td><b>não muda o mapeamento de estados</b> (documento de decisões, tabela "Mapeamento de estados")</td><td>Sete cores para nove estados. Permissão, plano e pergunta têm a mesma cor e se distinguem pelo ícone.</td><td>Igual: sete cores, uma para cada grupo de hoje (os valores são novos), e os três pedidos com a mesma cor e recortes diferentes. A ordem de urgência não muda.</td></tr>
<tr><td><b>ajusta a 18.5</b> (tarefa, não decisão numerada)</td><td>O ícone da barra de menus só muda de cor.</td><td>Usa a célula de estado: o logo quando calmo, a célula cheia com número quando alguém precisa de você.</td></tr>
<tr><td><b>18.44</b> (troca do ícone do app)</td><td colspan="2">A troca da marca para o Anel vem da seção Logo, não desta direção. Aqui ela só aparece na barra de título.</td></tr>
<tr><td><b>não muda #35</b></td><td colspan="2">Todos os atalhos ficam como estão. Nenhuma tela, painel ou fluxo muda de lugar.</td></tr>
</table></div>
'''

AI = [
 ("Exagero: um conceito em cada elemento", "em parte", "O hexágono saiu de contador, marcadores e avisos; ficou nos nove estados e no logo. Mas os três pedidos ainda usam pictogramas dentro da célula."),
 ("Exagero: um pictograma para tudo", "não", "Os 14 ícones próprios saíram. O Phosphor fica."),
 ("Exagero: brilho, degradê, vidro", "não", "Nenhum."),
 ("Exagero: movimento de enfeite", "não", "Só se move o traço de quem trabalha e a chegada de um pedido, uma vez."),
 ("Exagero: metáfora nas palavras", "não", "O vocabulário de abelha saiu do texto. Os textos do app são os de hoje."),
 ("Modelo pronto: cinza neutro e linhas finas como a ideia inteira", "em parte", "Os neutros são próprios e um pouco quentes, mas a janela é a de hoje: de longe lê-se como o mesmo app, mais escuro."),
 ("Modelo pronto: Inter ou Geist por padrão", "não", "Atkinson Hyperlegible Next e Mono."),
 ("Modelo pronto: botão principal branco invertido", "não", "Era âmbar e se lia como aviso. Agora é neutro: fundo cheio, borda firme, palavra mais pesada."),
 ("Modelo pronto: abas em pílula", "não", "Abas com os cantos de cima arredondados; a ativa encosta no painel."),
 ("Modelo pronto: cartão central com rótulos empilhados", "sim", "O diálogo é o de hoje com outra pele. Não foi redesenhado."),
 ("Modelo pronto: estado vazio de ícone, título, texto e botão", "em parte", "Saíram o ícone, o parágrafo e o exemplo. Fica uma linha e um botão, ainda no centro."),
 ("Modelo pronto: aviso em cartão no canto, com X", "sim", "É o cartão de hoje, com a faixa neutra."),
 ("Modelo pronto: ícone em toda linha de menu", "sim", "O menu de contexto é o de hoje."),
 ("Modelo pronto: rótulos pequenos em maiúsculas espaçadas", "sim", "Os títulos de grupo de Ajustes (LAYOUT) são os de hoje."),
 ("Modelo pronto: selos em pílula", "em parte", "Só o número do sino, num selo redondo."),
]

def s10():
    rows = [
     ("33.3", "Moldura: barra de título, árvore, barra de status", "Componente das células (9 estados, 3 tamanhos, movimento e movimento reduzido); trilho neutro da seleção; selo âmbar no sino; logo novo na barra; fontes da interface embutidas com a licença.", 4),
     ("33.4", "Abas e terminais", "Pele das abas; paleta do terminal (já é dado do tema); cursor e seleção.", 2),
     ("33.5", "Editor e diff", "Cores de sintaxe e de diff são dados do tema; conferir linha ativa, busca e os sinais + e − no diff; tirar a cor de destaque de links, do cursor de tabela e dos achados.", 3),
     ("33.6", "Painel direito", "Trilho de ícones com o mesmo trilho da seleção; campo de busca; segmentado; árvore de arquivos; alvos de arrastar e avisos nas cores novas.", 3),
     ("33.7", "Diálogos, paleta, menus, avisos", "Hierarquia de botões; campos; seletor; caixa de marcar própria; menu; faixa neutra do aviso.", 3),
     ("33.8", "Ajustes", "Navegação com trilho; grupos; reaproveita as peças da 33.7.", 1),
     ("33.9", "Temas", "Hive Dark e Hive Light como embutidos e padrão; três chaves novas com queda para as antigas; documentação dos temas; One Dark e One Light mantidos; refazer as imagens de referência dos testes.", 2),
    ]
    t = "".join(f"<tr><td class='n'>{a}</td><td><b>{b}</b></td><td>{c}</td><td class='n'>{d}</td></tr>" for a, b, c, d in rows)
    total = sum(r[3] for r in rows)
    cuts = [
     "<b>O verde dos neutros.</b> As superfícies são agora cinzas quase sem cor. Os nomes inventados dos temas saíram: são Hive Dark e Hive Light.",
     "<b>Âmbar de cinco lugares para um.</b> Saiu do trilho da seleção, do anel de foco e do logo na barra de título e, na segunda revisão, do botão principal, que se lia como aviso. Fica só em quem espera por você.",
     "<b>Hexágono fora dos estados e do logo.</b> O contador de pendências volta a ser o sino com um selo redondo; as marcas hexagonais dos avisos e do erro de campo saíram.",
     "<b>Os 14 ícones próprios.</b> O Phosphor fica em tudo, menos nos nove estados.",
     "<b>O halo que pulsava</b> na chegada de um pedido e os fundos em degradê das maquetes de notificação. Não há degradê, brilho nem vidro.",
     "<b>Cantos.</b> Diálogos de 10 para 8 px, abas de 7 para 6 px. Controles até 6, menus e diálogos até 8.",
     "<b>Estado vazio.</b> Saíram o logo grande, o parágrafo e o caminho de exemplo. Fica uma linha e uma ação.",
     "<b>Ideias que ninguém pediu.</b> A linha \"2 need you · 3 working\" na barra de status, o grupo \"Agents that need you\" na paleta e a chave de ligar e desligar, que o app nem tem.",
     "<b>O vocabulário de abelha</b> no texto. \"Favo\" fica só como nome da direção.",
    ]
    return f'''<h3>Custo e riscos</h3>
<p class="sub">A mais barata: nada estrutural. Quase tudo é folha de estilo e dados do tema; o trabalho novo de verdade é o componente das células.</p>
<div class="tablewrap"><table><tr><th class="n">Passada</th><th>Onde</th><th>O que se faz</th><th class="n">Pontos</th></tr>{t}
<tr><td></td><td><b>Total</b></td><td>Faixa provável: 12 a 20 pontos, conforme o capricho nas células. Um ponto a menos que a primeira versão: os 14 ícones próprios saíram.</td><td class="n"><b>{total}</b></td></tr></table></div>
<h4>O que esta revisão cortou</h4>
<p>O teste foi um só: "um designer de produto experiente chamaria isto de exagerado?" O que não passou:</p>
<ul class="cols2">{"".join(f"<li>{c}</li>" for c in cuts)}</ul>
<h4>O teste "parece feito por IA", agora com as duas metades</h4>
<p>Depois da revisão independente o teste ganhou uma segunda metade. A primeira procura o exagero (o que derrubou a Direção C). A segunda procura o modelo pronto: a interface que os geradores de aplicativo entregam por padrão. A Direção A, sinal por sinal:</p>
<div class="tablewrap"><table><tr><th>Sinal</th><th>Na Direção A</th><th>O que foi feito</th></tr>
{"".join(f"<tr><td>{a}</td><td><b>{b}</b></td><td>{c}</td></tr>" for a, b, c in AI)}
</table></div>
<p class="small">Resumo honesto: na metade do exagero, resta um ponto (os pictogramas dentro das células). Na metade do modelo pronto, a A não responde: diálogo, menu, aviso e Ajustes são os de hoje com outra pele. Quem desenha essas peças é a seção 6.</p>
<h4>Riscos</h4>
<ul class="cols2">
<li><b>É a janela de hoje, mais escura.</b> A planta, as peças e a hierarquia são as mesmas. Com superfícies e seleção neutras, o que diz "Hive" são as células, a letra e o âmbar raro. De longe, ainda lembra o Zed. É a natureza desta direção, não um defeito a consertar: custo baixo em troca de manter o layout. Se a queixa principal é a planta ou as peças genéricas, esta direção sozinha não resolve.</li>
<li><b>Os pictogramas nas células.</b> Cadeado, linhas e interrogação dentro de um hexágono âmbar viram um borrão em tamanho real. É "um conceito em cada elemento" em miniatura. A seção 6 mostra a família redesenhada sem pictogramas; se você escolher a A, ela leva essa família.</li>
<li><b>O contexto sai da linha nos nomes longos.</b> O nome do estado e o tempo nunca são cortados (P5). Com esta letra, mais larga, "waiting for plan approval" e "waiting for your answer" não cabem em 264 px junto com o tempo e o "ctx": nessas duas linhas o "ctx" não aparece. Ele precisaria de outro lugar (a dica da linha, por exemplo), o que hoje não existe. Na Direção B os três cabem.</li>
<li><b>"Modificado" e "trabalhando" dividem o mesmo azul.</b> O ponto de worktree alterada e a célula de quem trabalha têm a mesma cor. A forma separa, mas é uma cor com dois sentidos.</li>
<li><b>O âmbar de preencher, no tema claro, tem 1,64:1 contra o fundo.</b> Ele se sustenta pela borda âmbar escura e pela tinta escura por cima. Sem a borda, a célula cheia some no claro.</li>
<li><b>A tonalidade.</b> O par usa os neutros recomendados no bloco Tonalidade. Se você escolher outra, só os neutros mudam, e os pisos de contraste são conferidos de novo.</li>
<li><b>A regra do âmbar custa trabalho.</b> São cerca de 60 declarações de cor a remapear, espalhadas pelas passadas. E no tema claro há dois âmbares (o de preencher e o de traço): é o que mantém o contraste, mas é uma regra a mais para quem escreve um tema.</li>
<li><b>Largura da letra.</b> Atkinson é um pouco mais larga que a IBM Plex Sans. Testei os números da árvore em Mono e os nomes longos cortaram antes; voltei atrás. Vale repetir o teste de nomes longos na 33.3.</li>
<li><b>Ícone colorido na barra de menus.</b> O macOS adapta sozinho só ícones monocromáticos. A célula cheia leva borda escura para valer nas duas barras; precisa ser conferida no sistema de verdade.</li>
<li><b>Laranja e carmim sob tritanopia</b> (ΔE 5 no escuro). A forma separa (ponto × cruz), mas é o par mais próximo da família.</li>
<li><b>Imagens de referência dos testes.</b> Toda passada refaz as suas; está contado nos pontos.</li>
</ul>
'''
