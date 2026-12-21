from common import *
from s3 import agent, wt
def componentes():
    return f'''<h3>Componentes</h3>
<p>As peças comuns com as mesmas regras: a cor do texto no lugar da cor de destaque, cantos de 2 px, linhas de 1 px. Passe o mouse e use o Tab: o foco é um anel de 2 px na cor do texto, com 2 px de respiro, igual em todo lugar.</p>
<div class="toolbar"><span class="lbl">Ao vivo</span>{seg("#b-comp")}</div>
<div id="b-comp" data-mode="dark" class="spec"><div class="comp">
<div><span class="eyebrow">Botões</span>
<div class="rowf"><button class="btn primary">Create worktree <kbd>↵</kbd></button><button class="btn secondary">Cancel</button><button class="btn ghost">{ph("plus", 14)}Project</button></div>
<div class="rowf"><button class="btn danger">Delete worktree</button><button class="btn primary" disabled>Commit</button><button class="btn secondary focus">Focused</button></div>
<p style="margin:0;font-size:12px;color:var(--text-2)">Um botão principal por tela. Ação destrutiva: contorno vermelho, sem preenchimento.</p></div>
<div><span class="eyebrow">Campos</span>
<label class="fld"><span>Worktree name</span><input class="inp focus" value="coupon-codes" aria-label="Worktree name"></label>
<label class="fld"><span>Project</span><div class="sel"><span>shop</span>{ph("chevron", 12)}</div></label>
<div class="rowf"><span class="chk"><i data-on>{ph("check", 10)}</i>Open a terminal</span><span class="chk"><i></i>Start claude</span><span class="chk"><span class="swt" data-on></span>Ligatures</span></div></div>
<div><span class="eyebrow">Menu</span>
<div class="menu"><div class="mi">{ph("terminal", 14)}New terminal here<kbd>⇧⌘T</kbd></div><div class="mi" data-active>{ph("play", 14)}Run: test</div><div class="mi">{ph("folder", 14)}Reveal in Finder</div><hr><div class="mi danger">{ph("trash", 14)}Delete…</div></div></div>
<div><span class="eyebrow">Diálogo</span>
<div class="dlg"><header><span>Delete worktree</span>{ph("close", 14)}</header><div class="body"><span style="color:var(--text-2)">Delete <span class="mono" style="color:var(--text);font-size:12.5px">fix-login</span> and its folder? 1 agent is still running there.</span></div><footer><button class="btn secondary">Cancel</button><button class="btn danger">Delete</button></footer></div></div>
<div><span class="eyebrow">Aviso, dica e link</span>
<div class="toast"><span>Pushed <span class="mono" style="font-size:12.5px">fix-login</span> to origin</span><span class="x">{ph("close", 12)}</span></div>
<div class="toast" style="box-shadow:inset 2px 0 0 var(--state-error)"><span>Push refused: the branch is behind</span><span class="x">{ph("close", 12)}</span></div>
<div class="rowf"><span class="tip">Next pending <kbd>F8</kbd></span><a class="lnk" href="#b">Open settings file</a></div></div>
<div><span class="eyebrow">Alternador e linha selecionada</span>
<div class="rowf"><span class="segc"><span data-on>Names</span><span>Contents</span></span></div>
<div class="tree" style="width:100%;border:1px solid var(--border-subtle)">{wt("fix-login", '<span>↑3 ↓1</span><span class="add">+4</span><span class="del">−1</span>')}{agent("working", "Fix the login redirect on Safari", "working", "9m · Updating the test", "ctx 69%", True)}{agent("waiting_permission", "Rate-limit the login endpoint", "waiting for permission", "3m", "ctx 23%")}</div></div>
<div style="grid-column:1/-1"><span class="eyebrow">Janela vazia: uma linha e uma ação</span>
<div class="empty"><h5>No project open</h5><button class="btn primary">Add project <kbd>⇧⌘O</kbd></button></div></div>
</div></div>'''

def zed():
    return f'''<h3>O que fica do Zed, o que sai</h3>
<div class="cols"><div>
<h4>Fica</h4>
<ul class="small"><li>O <b>layout</b>: barra de título, árvore à esquerda, abas e terminais no meio, painel à direita com a lateral de ícones, barra de status. Nenhuma região muda de lugar.</li><li>A <b>densidade</b> e o uso pelo teclado. Os atalhos da decisão #35 não mudam.</li><li>Os <b>ícones do Phosphor</b> (#54), menos os de estado.</li><li>A <b>fonte monoespaçada</b> de hoje, na interface, no terminal e no editor (#55).</li><li><b>One Dark e One Light</b>, como temas opcionais nas configurações.</li><li>O <b>arquivo de tema</b> (28.16) e as suas chaves, sem chave nova.</li></ul>
<h4>Sai</h4>
<ul class="small"><li>O <b>One Dark como padrão</b>: os valores de hoje são os do Zed, um por um.</li><li>A <b>IBM Plex Sans</b>, que é a fonte de interface do Zed.</li><li>O <b>azul de destaque</b> em botão, foco e seleção.</li><li>Os <b>ícones de estado de biblioteca</b> (escudo, balão, círculo pontilhado).</li><li>Cantos de 4–6 px e sombras largas em menus e diálogos.</li></ul>
</div><div>
<h4>O que o arquivo de tema ainda troca, e o que é fixo</h4>
<p class="small"><b>Um tema troca:</b> todas as cores (inclusive pôr uma cor de destaque, se a pessoa quiser), as fontes e tamanhos, os espaços, o raio dos cantos, as bordas, as cores do terminal e da sintaxe. Igual a hoje.</p>
<p class="small"><b>Um tema não troca:</b> a forma dos ícones de estado, a fileira de estados na barra de título, a linha de estado nas abas, a ordem de urgência e a regra de que estado é forma e cor, nunca só cor. Por isso o app continua reconhecível com One Dark ou com um tema feito em casa.</p>
<p class="small">Hive Dark e Hive Light entram como arquivos no mesmo formato dos embutidos e passam pelo mesmo verificador de contraste (28.6), com zero avisos.</p>
<h4>Decisões que esta direção move</h4>
<ul class="small" style="list-style:none;padding:0">
<li><span class="muda">muda #23</span> O padrão deixa de ser “linguagem visual do Zed, One Dark como referência” e vira Hive Dark / Hive Light. One Dark e One Light ficam como opção.</li>
<li><span class="muda">muda #32</span> A paleta e a fonte de interface do protótipo deixam de ser a referência. Layout, comportamento e glossário do protótipo continuam valendo.</li>
<li><span class="muda">muda #54</span> Só para os nove ícones de estado, que passam a ser desenhados para o Hive. O resto continua Phosphor.</li>
<li><span class="muda">muda #55</span> Só a última frase, “a interface continua em IBM Plex Sans”: vira Instrument Sans. Hive Mono e a monoespaçada da interface não mudam.</li>
<li><span class="muda">muda §4</span> “Estado propagado + contador de pendências”: a barra de título ganha a fileira de estados, ao lado do sino. Sino, selo, caixa de entrada e F8 ficam como estão.</li>
<li><span class="muda">muda abas</span> A aba de um agente que chama você ou que falhou ganha uma linha de 2 px (âmbar, laranja ou vermelha). A aba ativa não tem linha: é a que tem a cor do painel, como hoje. É peça nova; não há decisão numerada sobre isso.</li>
<li><span class="muda">muda 18.5</span> O ícone da barra de menus deixa de “só mudar de cor”: o centro mostra também a forma do estado. A troca da marca para o Anel (<span class="muda">muda 18.44</span>) vem da seção Logo, não desta direção.</li>
<li><span class="muda">muda a cor de “modificado”</span> Só no tema padrão: “modificado” no Git deixa de ser amarelo e vira azul. É um valor do tema, não uma decisão numerada; a paleta para daltônicos da 28.6 continua existindo e não muda.</li>
<li><span class="muda">muda #32 (peças)</span> Do app de hoje, que segue o protótipo, mudam de pele: o botão secundário (cheio → contorno), os cantos (2 px nos controles, 3 px no que flutua, nenhum nos painéis) e a janela vazia (uma linha e uma ação, sem a marca e sem o parágrafo).</li>
<li><b>Não muda o mapeamento de estados</b> do documento de decisões (tabela “Mapeamento de estados”): as sete cores ficam, uma para cada grupo de hoje, com valores novos. Permissão, plano e pergunta continuam com a mesma cor e se distinguem pelo recorte do losango. A ordem de urgência é a mesma.</li>
<li><b>Não muda:</b> #35 (atalhos), #34 (interface em inglês e glossário), #37 (lógica no Rust: a ordem da fileira vem do serviço, como a do sino).</li>
</ul></div></div>'''

def custo():
    rows = [
     ("33.3", "Barra de título, árvore, barra de status", "Os dois temas e a fonte embutida; o componente dos ícones de estado (9 formas, testes); a fileira de estados (peça nova: ordem, clique, teclado, o que fazer quando não cabe); a linha de estado do agente sem cortar números; ícone da barra de menus com o estado no centro (<code>tray.rs</code>).", 8),
     ("33.4", "Abas, terminais e divisões", "A linha de estado na aba; as cores do terminal; cursor e seleção. A fonte do terminal não muda.", 3),
     ("33.5", "Editor, diff e revisões", "Cores da sintaxe e do diff (modificado em azul). Estrutura igual.", 3),
     ("33.6", "Painel da direita", "Linhas, filtros e seleção com as regras novas. Ícones iguais.", 2),
     ("33.7", "Diálogos, paleta, menus, avisos", "Borda e sombra curta; botão principal em preto e branco; foco de 2 px. Quase tudo por variável.", 3),
     ("33.8", "Configurações", "Seletor de tema com os dois novos no topo; a janela vazia com uma linha e uma ação.", 2),
     ("33.9", "Temas, palavras e acessibilidade", "Os dois temas como arquivos do formato 28.16; verificador com 0 avisos; página de referência; movimento reduzido conferido.", 3),
    ]
    tr = "".join(f'<tr><td><b>{a}</b></td><td>{b}</td><td>{c}</td><td class="pts">{d}</td></tr>' for a, b, c, d in rows)
    return f'''<h3>Custo e riscos</h3>
<div class="tablewrap"><table><tr><th>Passe</th><th>Onde</th><th>O que se constrói ou se refaz</th><th class="n">Pontos</th></tr>{tr}
<tr><td></td><td><b>Total</b></td><td>Mais que trocar o tema, menos que mexer no layout.</td><td class="pts"><b>≈ 24</b></td></tr></table></div>
<p class="small">Os nomes dos passes seguem a lista comum às direções; no <code>TODO.md</code>, o 33.8 é o passe dos fluxos e o 33.9 o de palavras e acessibilidade. O trabalho de tema cabe neles sem mudar as reservas.</p>
<div class="cols"><div>
<h4>Riscos</h4>
<ul class="small">
<li><b>É discreta.</b> A identidade está em poucas peças: os ícones de estado, a fileira e a linha da aba. Numa tela sem agentes (configurações, um diálogo), o app é neutro, parecido com outros apps escuros. É o preço de não enfeitar.</li>
<li><b>Os ícones de estado precisam de desenho fino</b> a 12 px e de teste em tela comum (não Retina), principalmente os três losangos, que só diferem pelo recorte.</li>
<li><b>Âmbar no tema claro vira ocre</b> para ter 4.5:1.</li>
<li><b>A fileira e o sino.</b> A fileira escrevia “2 need you” ao lado do selo do sino: o mesmo número duas vezes. O texto saiu e o número fica só no sino. Ainda assim são duas peças vizinhas sobre o mesmo assunto (o agora × o que você ainda não viu), e isso precisa ficar claro no uso.</li>
<li><b>Diálogo, menu, aviso e Ajustes são os de hoje com outra pele.</b> O botão principal em branco sobre fundo escuro é o mesmo dos modelos prontos. Veja o teste abaixo e a seção 6.</li>
</ul></div><div>
<h4>O que a revisão cortou</h4>
<ul class="small">
<li><b>Os nomes dos temas</b> “Grafite” e “Papel”: agora Hive Dark e Hive Light.</li>
<li><b>A segunda fonte</b> (Martian Mono, para rótulos e números). Testei também no terminal: pesa mais que a Hive Mono e não tem as ligaduras. Uma fonte nova basta.</li>
<li><b>Os rótulos em maiúsculas</b> na árvore, nos painéis, nos campos, na barra de status e no nome do app. Tudo voltou a ser como hoje.</li>
<li><b>Os ícones próprios</b> para o resto da interface (ficou o Phosphor) e o ícone novo para “agente”.</li>
<li><b>As casas com borda e o fundo colorido</b> em volta dos ícones da fileira, e os textos “2 NEED YOU” em âmbar e “ALL QUIET”. Ficou uma fileira simples e um traço. Na segunda revisão saiu também o texto “2 need you”, que repetia o sino.</li>
<li><b>A linha em toda aba de agente.</b> Na aba ativa ela se lia como “aba ativa”. Ficou só em quem chama você ou falhou.</li>
<li><b>O clarão</b> de 300 ms quando um agente passa a precisar de você.</li>
<li><b>A marca no meio da janela vazia</b>, o ponto de conexão quadrado e o sublinhado no alternador.</li>
<li><b>A marca das duas paredes</b> (H-sinal) deu lugar ao Anel, a escolha provisória; segue como alternativa na folha de logos.</li>
</ul></div></div>
<h4>O teste “parece feito por IA”, agora com as duas metades</h4>
<p class="small">Depois da revisão independente o teste ganhou uma segunda metade. A primeira procura o exagero (o que derrubou a Direção C). A segunda procura o modelo pronto: a interface que os geradores de aplicativo entregam por padrão. A Direção B, sinal por sinal:</p>
<div class="tablewrap"><table><tr><th>Sinal</th><th>Na Direção B</th><th>O que foi feito</th></tr><tr><td>Exagero: um conceito em cada elemento</td><td><b>não</b></td><td>Duas peças novas e só duas. As casas com borda e os fundos coloridos da primeira versão saíram.</td></tr><tr><td>Exagero: um pictograma para tudo</td><td><b>em parte</b></td><td>O Phosphor fica. Os estados são formas simples, mas os três losangos se separam por um recorte pequeno, que em tamanho real é quase um borrão.</td></tr><tr><td>Exagero: brilho, degradê, vidro</td><td><b>não</b></td><td>Nenhum.</td></tr><tr><td>Exagero: movimento de enfeite</td><td><b>não</b></td><td>Só o arco de quem trabalha gira. O clarão de 300 ms saiu.</td></tr><tr><td>Exagero: metáfora nas palavras</td><td><b>não</b></td><td>Os textos do app são os de hoje.</td></tr><tr><td>Modelo pronto: cinza neutro e linhas finas como a ideia inteira</td><td><b>sim</b></td><td>Fundo quase preto com linhas finas é o visual de muitos apps escuros. O que é da B são os estados, a fileira e a linha da aba; numa tela sem agentes, sobra o modelo.</td></tr><tr><td>Modelo pronto: Inter ou Geist por padrão</td><td><b>não</b></td><td>Instrument Sans na largura 90.</td></tr><tr><td>Modelo pronto: botão principal branco invertido</td><td><b>sim</b></td><td>É a regra da direção (a cor de destaque é a do texto) e não mudou. É o mesmo botão dos modelos prontos. A seção 6 mostra um botão principal que não é branco nem âmbar.</td></tr><tr><td>Modelo pronto: abas em pílula</td><td><b>não</b></td><td>Abas retas, como hoje.</td></tr><tr><td>Modelo pronto: cartão central com rótulos empilhados</td><td><b>sim</b></td><td>O diálogo é o de hoje com borda e sombra novas.</td></tr><tr><td>Modelo pronto: estado vazio de ícone, título, texto e botão</td><td><b>em parte</b></td><td>Saíram a marca e o parágrafo. Fica uma linha e um botão.</td></tr><tr><td>Modelo pronto: aviso em cartão no canto, com X</td><td><b>sim</b></td><td>É o cartão de hoje.</td></tr><tr><td>Modelo pronto: ícone em toda linha de menu</td><td><b>sim</b></td><td>O menu de contexto é o de hoje.</td></tr><tr><td>Modelo pronto: rótulos pequenos em maiúsculas espaçadas</td><td><b>em parte</b></td><td>Os que esta direção tinha criado saíram. Ficam os de hoje (os títulos de grupo de Ajustes).</td></tr><tr><td>Modelo pronto: selos em pílula</td><td><b>em parte</b></td><td>Só o número do sino, num selo quadrado.</td></tr></table></div>
<p class="small">Resumo honesto: na metade do exagero a B passa, com uma ressalva (os recortes dos losangos). Na metade do modelo pronto ela é a mais exposta das três: a regra “sem cor” produz, fora dos agentes, exatamente o app escuro, neutro e de botão branco que os geradores entregam. Diálogo, menu, aviso e Ajustes não foram redesenhados em nenhuma direção; quem faz isso é a seção 6.</p>'''
