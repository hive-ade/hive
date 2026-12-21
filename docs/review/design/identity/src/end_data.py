"""The facts and the director's texts for sections 0, 5, 6 (closing) and 7.  `@@` marks a value still waiting for a
fork's report: none may be left when the page is published."""
import sys
from pathlib import Path
sys.path.insert(0, str(Path(__file__).resolve().parent / "logo"))
import final as _final, anel2 as _anel2

def _old(size):   # option A as it was on the sheet the human picked from: six loose walls on a ring, one lit
    import json as _json, re as _re
    mark = _json.loads(_re.search(r'^const MARK = (".*");$', (Path(__file__).resolve().parent / "dir/a/patch.js").read_text(), _re.M).group(1))
    return f'<svg viewBox="0 0 96 96" width="{size}" height="{size}" fill="none" role="img" aria-label="Opção A, como estava na folha" style="--hl:#f0a72a">{mark}</svg>'
def _new(size):   # the fixed drawing
    return _anel2.svg2(size, extra='role="img" aria-label="Opção A, corrigida"')
# the name with its picture, for running text: the human knows it as "opção A" of the logo sheet
ANEL = f'<span class="anelref">Opção A (o Anel) {_new(18)}</span>'
ANEL_FIG = f'<div class="anelfig"><figure>{_old(56)}<figcaption>Opção A, como estava na folha de logos</figcaption></figure><span aria-hidden="true">→</span><figure>{_new(56)}<figcaption>Opção A (o Anel), corrigida</figcaption></figure></div>'

C = {
 "a": {"cost": "18 pontos (12 a 20)", "piece_color": "Âmbar só para quem espera você"},
 "b": {"cost": "cerca de 24 pontos"},
 "d": {"cost": "22 pontos (16 a 24)"},
 "zed_sentence": "<b>60 das 104 cores</b> do arquivo do tema escuro têm exatamente o valor de uma cor do tema do Zed (38 de 57, contando só as cores opacas que pintam a interface)",
 "r": {
  "cost": "@@", "cost_sum": "@@", "cost_rows": [], "cost_note": "@@",
  "identity": [4, "Pelos estados, que se leem sem cor, e por componentes com estrutura própria: o pé com a linha de fato, o menu que diz no que você clicou, o aviso que sai da barra de status. Continua contida: a identidade está em como as peças se comportam, não num grafismo."],
  "zed": [5, "Muda a construção da janela e também a estrutura dos componentes. É a que menos lembra o Zed, e não troca o Zed por outro parente."],
  "reading": [5, "A mesma base da D: fundo neutro na luminosidade de hoje. A letra do terminal e do código não muda (Hive Mono)."],
  "states": [5, "Os cinco grupos se leem a 11 px até num cinza só: muda a massa e a silhueta, não só a cor. Permissão, plano e pergunta mantêm um recorte cada. Limite: a 11 px os três recortes só se separam olhando de perto."],
  "ai": "Responde peça por peça na seção 6: o que é do Hive e por que não é o padrão do modelo.",
  "risk": "Médio. Custa mais que as outras e mexe em mais padrões do protótipo (#32). E você ainda não a viu no app de verdade.",
  "piece_frame": "A da D, com as abas como orelhas do painel",
  "piece_states": "Células redesenhadas, em três cores: quanto mais tinta, mais o agente depende de você. Sem desenho dentro",
  "piece_color": "A da D",
  "piece_components": "Estrutura própria em cada um (seção 6)",
  "piece_type": "Atkinson Hyperlegible Next, escolhida por medida (seção 6). Terminal e código: não mudam",
  "piece_new": "Nenhuma peça nova na janela. A fileira de estados da B é a primeira que eu testaria depois",
  "ai_rows": [], "open": [],
 },
 "moves": [],
 "recommendation": "<h3>Minha recomendação</h3><p>@@</p>",
 "summary_rec": "<p>@@</p>",
 "round2": ["@@"],
 "questions": [],
}

C["round2"] = [
 "<b>A recomendação era uma montagem</b> (a folha da D com os desenhos da A). Virou uma direção desenhada peça por peça: <a href='#r'>seção 6</a>.",
 "<b>Os estados:</b> toda captura mostra agora os nove de verdade, com erro e encerrado. A família nova se lê a 11 px sem depender da cor.",
 f"<b>O logo, {ANEL},</b> parecia um ícone de carregamento. Foi corrigido, com uma regra só: <a href='#logo'>seção 3</a>.",
 "<b>O teste “parece feito por IA?”</b> ganhou a segunda metade, o modelo pronto. A D e a mistura caíam nela: <a href='#teste-ia'>seção 2</a>.",
 "<b>As decisões que cada direção muda</b> estão numa lista só: <a href='#mudancas'>seção 5</a>.",
 "<b>A recomendada em One Dark, One Light e num tema seu:</b> o que é identidade fixa e o que o tema troca.",
]
C["questions"] = [
 {"title": "Qual direção?",
  "body": "<p>A (Favo), B (Sinal), D (Moderna) ou a recomendada da seção 6, que parte da D e desenha os estados, os componentes e a letra. Dá para levar peças de uma para outra (tabela “As peças são independentes”, na seção 5).</p>",
  "rec": "@@"},
 {"title": "Os estados podem perder cor?",
  "body": "<p>Hoje cada estado tem a sua cor (tabela “Mapeamento de estados” do <code>docs/hive.md</code>): verde parado, azul trabalhando, roxo com subagentes, amarelo para permissão, plano e pergunta, laranja para “aguardando você”, vermelho no erro, cinza encerrado.</p><p>Na D e na recomendada, os temas do Hive usam só três: <b>neutro</b> (parado, trabalhando, com subagentes, encerrado), <b>âmbar</b> (os três pedidos e “aguardando você”) e <b>vermelho</b> (erro). Trabalhando, com subagentes e parado perdem a cor. O laranja deixa de existir: “aguardando você” passa a dividir o âmbar com os pedidos, e se distingue deles pela forma (meia célula; os pedidos são a célula cheia com um recorte). Na barra de menus, o ícone fica calmo enquanto os agentes só trabalham; hoje ele fica azul.</p><p>Na A e na B as sete cores ficam.</p>",
  "rec": "sim, três cores. A pergunta do app é “quem precisa de mim?”, e com três cores a resposta é uma cor só na tela. A forma já separa os nove estados sem cor nenhuma (prova na seção 6). E o que você perde é pouco: num tema seu, ou em One Dark, as sete cores continuam. Se sentir falta do azul em “trabalhando”, dá para devolver só essa cor sem desmontar o resto."},
 {"title": "A tonalidade e a luminosidade do tema escuro",
  "body": "<p>O verde saiu. Sobram duas escolhas: o matiz dos neutros (a seção A mostra quatro) e o quanto o fundo é escuro. Você está acostumado com um fundo mais claro (o de hoje tem luminosidade 0,29; a primeira proposta tinha 0,21).</p>",
  "rec": "neutro, na luminosidade de hoje, como na D e na recomendada. Se preferir o tom levemente quente da A, ele cabe na mesma construção: é só o matiz dos neutros."},
 {"title": "O logo: a Opção A (o Anel) fica, com o desenho corrigido?",
  "body": ANEL_FIG + "<p>Na folha de logos você escolheu a Opção A por enquanto. Nesta página ela se chama “o Anel”. A revisão mostrou um problema que eu não tinha visto: seis traços soltos em roda, um mais claro, são um quadro de uma animação de carregamento. A seção 3 mostra a correção: cinco paredes unidas numa peça só, com cantos de hexágono, e a sexta solta, no alto à direita.</p><p>A regra agora é uma só: a marca é sempre a célula inteira, e a sexta parede nunca some nem fica mais apagada que o resto. Ela é âmbar onde a marca tem cor (ícone do app, tela Sobre) e da cor do resto onde a marca tem uma cor só (barra de menus). Dentro da janela a marca não aparece: saiu da barra de título e da tela vazia. Limite assumido: abaixo de 16 px, numa cor só, ela é um hexágono com um corte.</p>",
  "rec": f"ficar com a {ANEL}, corrigida. Antes de divulgar, uma busca de marca de verdade: a comparação da seção 3 não é uma liberação jurídica."},
 {"title": "O ícone da barra de menus",
  "body": ANEL_FIG + "<p>Na versão anterior eu propunha mudar a <em>forma</em> do ícone com o estado, o que mexia na tarefa 18.5 (“só muda de cor”). Testado no tamanho real, não se sustenta: acender só a sexta parede dá um sinal de 5 por 2 pixels.</p><p>A proposta agora mantém a sua regra: o logo (a Opção A, o Anel) muda de cor por inteiro (âmbar quando um agente precisa de você, vermelho no erro), como o hexágono de hoje. Só o desenho muda (30.11). O preço é o de hoje: na barra de menus o estado se lê só pela cor. A alternativa que muda de forma, com as células de estado, está desenhada na seção 3; ela é parecida com o hexágono cheio que já saiu dessa barra uma vez.</p>",
  "rec": f"manter a 18.5 como está, com a {ANEL} no lugar do hexágono. Se ler só pela cor incomodar no uso, a alternativa das células já está desenhada."},
 {"title": "A letra: sai a IBM Plex da interface?",
  "body": "<p>Muda só a última frase da decisão #55 (“a interface continua em IBM Plex Sans”). A seção 6 mede seis letras na linha de agente de verdade. A Atkinson Hyperlegible Next é a única que separa <code>I</code> de <code>l</code>, tem zero cortado e não é a letra de outra marca. E não é larga: vinte nomes longos ocupam 1,7% menos que na IBM Plex e 8,7% menos que na Inter. A IBM Plex Sans empata com ela na leitura de nomes; sai só por ser a letra do Zed.</p><p>No terminal e no código nada muda: a Geist Mono tem a mesma largura da Hive Mono e separa pior <code>l</code> de <code>1</code>. A Inter e a Geist Mono saíram da proposta.</p>",
  "rec": "na interface, Atkinson Hyperlegible Next. No terminal e no código, a Hive Mono fica. Se você preferir não mexer em letra nenhuma agora, a IBM Plex Sans é a única outra que passa na medida."},
 {"title": "Os estados dos agentes podem ser desenhos nossos?",
  "body": "<p>A decisão #54 diz: só Phosphor, e nenhum SVG desenhado à mão além do logo. Todas as direções desenham os nove estados; todo o resto continua Phosphor, no peso de hoje.</p>",
  "rec": "sim, só para os estados (e o logo). É a exceção que mais dá identidade pelo menor custo."},
 {"title": "O tema novo vira o padrão? E quem já usa One Dark?",
  "body": "<p>Muda as decisões #23 e #32 (One Dark, com a linguagem visual do Zed, como referência). A seção 6 mostra a recomendada em One Dark, em One Light e num tema de exemplo. A construção, as formas das células e a estrutura dos componentes se mantêm em qualquer tema. As cores, não: em One Dark os estados voltam às sete cores do One Dark, e o amarelo é dividido com “modificado” e com os avisos.</p><p>Ou seja: “três cores” e “âmbar só quando um agente precisa de você” são propriedades dos temas Hive Dark e Hive Light, não da identidade. São quatro escolhas:</p><ol><li>Quem já tem o Hive instalado muda de tema sozinho?</li><li>One Dark e One Light continuam sendo a base dos temas de usuário?</li><li>A letra, os cantos e as alturas novas valem para todos os temas da casa?</li><li>A regra do âmbar vale num tema de outra pessoa?</li></ol>",
  "rec": "(1) não: quem já usa fica com o tema que tem, e só instalações novas começam em Hive Dark; (2) sim; (3) sim, é isso que mantém a identidade em qualquer tema; (4) vale no par do Hive; num tema de outra pessoa o serviço dá um aviso, nunca uma recusa."},
 {"title": "A construção do protótipo pode mudar?",
  "body": "@@", "rec": "@@"},
 {"title": "Por onde começar nas passadas 33.3 a 33.9?",
  "body": "<p>A identidade não pede passadas novas: entra nas que já existem. O que precisa vir primeiro, dentro da 33.3: (1) o par de temas e a letra; (2) o componente de estado, em todos os lugares, e o ícone da barra de menus. Depois, cada passada veste a sua área com as peças da seção 6. O logo (procedimento da 18.44) pode ir em qualquer momento.</p>",
  "rec": "aprovar essa ordem e parar depois do passo 2, para você olhar no app de verdade antes do resto. Uma captura de protótipo engana menos que um desenho, mas ainda engana."},
]

THEME = "Hive Dark e Hive Light viram o par padrão. One Dark e One Light ficam na lista."
DRAWN = "Os nove estados são desenhos nossos. Todo o resto continua Phosphor."
BLUE = "Azul. O amarelo fica só para quem espera você."
C["moves"] = [
 {"id": "#23 · #32", "name": "Tema padrão e linguagem visual", "today": "Tema escuro inicial com a linguagem visual do Zed, One Dark como referência; One Light opcional.",
  "a": (1, THEME), "b": (1, THEME), "d": (1, THEME), "r": (1, THEME)},
 {"id": "#32", "name": "Construção da janela (protótipo)", "today": "Painéis planos lado a lado, separados por linhas de 1 px.",
  "a": (0, ""), "b": (1, "Cantos retos, e uma peça nova: a fileira de estados na barra de título."), "d": (1, "O painel de trabalho fica recuado dentro da moldura, com cantos de 10 px. Algumas medidas mudam 2 px (barras 36, campos 28)."), "r": (1, "Painel recuado e medidas da D.")},
 {"id": "#32", "name": "Abas (protótipo)", "today": "Retângulos de 34 px em fila, com divisórias.",
  "a": (0, ""), "b": (1, "Uma linha de 2 px na aba, só quando o agente dela chama você ou falha."), "d": (1, "Abas arredondadas de 28 px, com preenchimento neutro."), "r": (1, "@@")},
 {"id": "10.3", "name": "Aviso", "today": "Cartão no canto, com uma faixa colorida.",
  "a": (0, "Só a pele."), "b": (0, "Só a pele."), "d": (1, "Sai a faixa colorida."), "r": (1, "Uma linha que sobe da barra de status e fica presa a ela, sem cartão, faixa nem ícone. O canto, o limite de três e os 4 s que você definiu ficam. Se “presa à barra” parecer mensagem na barra de status, que a 10.3 proíbe, o mesmo bloco funciona com 8 px de folga.")},
 {"id": "7.7", "name": "Ícones nos menus de contexto", "today": "Cada item do menu tem um ícone (um pedido seu, de 2026-09-25).",
  "a": (0, ""), "b": (0, ""), "d": (0, ""), "r": (1, "Saem. O menu é só texto e começa dizendo no que você clicou. A versão com ícones está capturada ao lado, para você comparar.")},
 {"id": "#32", "name": "Cor de destaque (protótipo)", "today": "Azul no botão principal, no foco e nos links.",
  "a": (1, "Neutra. O âmbar fica só para quem espera você."), "b": (1, "Nenhuma: botão e foco em tinta."), "d": (1, "Neutra invertida: botão claro sobre escuro."), "r": (1, "@@")},
 {"id": "#32", "name": "Diálogos, menus, ajustes e telas vazias (protótipo)", "today": "Diálogo em cartão no centro, com rótulos empilhados; menu com ícones; ajustes num cartão flutuante; tela vazia com ícone, título, texto e botão.",
  "a": (0, "Só a pele."), "b": (0, "Só a pele."), "d": (0, "Só a pele."), "r": (1, "@@")},
 {"id": "Mapeamento de estados", "name": "A cor de cada estado (<code>docs/hive.md</code>, tabela dos estados)", "today": "Sete cores: verde parado, azul trabalhando, roxo com subagentes, amarelo nos três pedidos, laranja aguardando você, vermelho erro, cinza encerrado.",
  "a": (0, "As mesmas sete, com valores novos."), "b": (0, "As mesmas sete, com valores novos."),
  "d": (1, "Três cores. Trabalhando, com subagentes, parado e encerrado ficam neutros. “Aguardando você” (laranja, urgência média) passa a usar o âmbar dos três pedidos. Na barra de menus, o ícone fica calmo enquanto os agentes só trabalham (hoje fica azul)."),
  "r": (1, "Como na D, nos temas Hive Dark e Hive Light. “Aguardando você” se distingue dos pedidos pela forma: meia célula, e não a célula cheia.")},
 {"id": "Mapeamento de estados", "name": "“Os três amarelos se distinguem pelo ícone”", "today": "Permissão, plano e pergunta têm a mesma cor e um ícone cada.",
  "a": (0, "Um desenho em cada célula."), "b": (0, "Uma silhueta para cada um."),
  "d": (1, "Os três são o mesmo disco; o tipo vem escrito ao lado. Numa aba não dá para saber qual é."),
  "r": (0, "Um recorte em cada célula cheia: uma barra, duas linhas, um “?”.")},
 {"id": "#52", "name": "A linha do agente: atividade e tempo no estado", "today": "“3m · Editing src/x.ts” depois do nome do estado. Em 264 px o tempo é cortado (“3…”).",
  "a": (1, "Só a forma: o nome do estado e o tempo nunca são cortados; a atividade cede primeiro."), "b": (0, "Cabe como está, na letra estreita."),
  "d": (1, "Só a forma, como na A."), "r": (1, "Só a forma: o tempo vai para a direita, numa coluna, e nunca é cortado; “ctx” sobe para a linha do título.")},
 {"id": "#54", "name": "Ícones só do Phosphor", "today": "Phosphor para estados e sistema; nenhum SVG desenhado à mão além do logo.",
  "a": (1, DRAWN), "b": (1, DRAWN), "d": (1, DRAWN), "r": (1, DRAWN)},
 {"id": "#55", "name": "Letras", "today": "Interface em IBM Plex Sans. Terminal e editor em Hive Mono (IBM Plex Mono com ligaduras).",
  "a": (1, "Interface em Atkinson Hyperlegible Next. Terminal: não muda."), "b": (1, "Interface em Instrument Sans. Terminal: não muda."),
  "d": (1, "Interface em Inter. Propõe Geist Mono no terminal, opcional."), "r": (1, "Só a última frase da decisão: a interface passa para Atkinson Hyperlegible Next. Terminal e código continuam em Hive Mono.")},
 {"id": "18.5", "name": "Ícone da barra de menus: como mostra o estado", "today": "O hexágono só muda de cor.",
  "a": (0, "Continua só mudando de cor."), "b": (0, "Continua só mudando de cor."), "d": (0, "Continua só mudando de cor."), "r": (0, "Continua só mudando de cor.")},
 {"id": "30.11", "name": "Ícone da barra de menus: o desenho", "today": "Um hexágono em contorno.",
  "a": (1, "A Opção A (o Anel) no lugar do hexágono."), "b": (1, "A Opção A (o Anel)."), "d": (1, "A Opção A (o Anel)."), "r": (1, "A Opção A (o Anel).")},
 {"id": "barra de título", "name": "O logo dentro da janela", "today": "O logo fica ao lado do nome, na barra de título, e na tela vazia.",
  "a": (1, "Sai: a marca não é enfeite dentro da janela."), "b": (1, "Sai."), "d": (1, "Sai."), "r": (1, "Sai.")},
 {"id": "18.44", "name": "Logo", "today": "A colmeia de sete células arredondadas.",
  "a": (1, "A Opção A da folha (o Anel), no desenho corrigido da seção 3."), "b": (1, "A Opção A (o Anel), corrigida."), "d": (1, "A Opção A (o Anel), corrigida."), "r": (1, "A Opção A (o Anel), corrigida.")},
 {"id": "28.6 · 28.24", "name": "Cor de “modificado” no git (um valor do tema; a paleta de daltonismo não muda)", "today": "Amarelo, o mesmo de “aguardando permissão”.",
  "a": (1, BLUE), "b": (1, BLUE), "d": (1, BLUE), "r": (1, BLUE)},
 {"id": "28.16", "name": "Arquivos de tema", "today": "Um arquivo de tema parte de One Dark ou de One Light e troca o que quiser.",
  "a": (0, "O formato não muda."), "b": (0, "O formato não muda."), "d": (1, "Uma chave nova, para o preenchimento do disco no tema claro."), "r": (1, "Talvez uma chave nova, para a tinta do recorte dentro das células cheias. O formato não muda. Num tema seu, as cores dos estados são as do seu tema.")},
 {"id": "#35", "name": "Atalhos", "today": "Cmd+Shift+letra, capturados mesmo com o foco no terminal.",
  "a": (0, ""), "b": (0, ""), "d": (0, ""), "r": (0, "As teclas passam a aparecer ao lado das ações; nenhuma muda.")},
]

# ── the recommendation, rebuilt from this round's evidence ──
R = C["r"]
C["recommendation"] = """<h3 id="recomendacao">Minha recomendação: a da seção 6</h3>
<p>Na versão anterior eu recomendava “a construção da D com as células e a letra da A”, e dava o custo como “igual ao da D”. A revisão mostrou que isso não se sustentava: era a peça menos examinada da página, e o custo não tinha conta. Refiz a recomendação a partir do que foi medido e capturado nesta rodada.</p>
<ol>
  <li><b>A base é a da D:</b> painel recuado, luminosidade de hoje, âmbar só quando um agente precisa de você. É o que responde ao seu pedido de algo mais moderno e tira do Hive a forma do Zed. Mas a D sozinha é o modelo pronto; por isso ela não é a recomendação.</li>
  <li><b>Os estados são as células, redesenhadas.</b> O que foi verificado: a 14 e a 11 px, os cinco grupos se leem num cinza só e com daltonismo simulado. Contra os discos da D, as células empatam na leitura rápida (os discos são mais nítidos a 11 px) e ganham em “trabalhando contra parado” e nos três pedidos. Contra a primeira mistura, ganham com folga. Você gostou da A, e a célula era a assinatura dela.</li>
  <li><b>Os componentes ganham estrutura</b>, com três detalhes que se repetem. Cada um está capturado no app, com o que é do Hive e por que não é o padrão do modelo.</li>
  <li><b>A letra da interface é a Atkinson Hyperlegible Next</b>, por medida: é a única das seis que separa <code>I</code> de <code>l</code>, tem zero cortado, e ocupa menos largura que a IBM Plex e a Inter na linha de agente. A letra do terminal não muda.</li>
  <li><b>O logo é a Opção A (o Anel), corrigida</b>, com uma regra só, e fora da janela.</li>
</ol>
<p><b>O custo é a soma das peças:</b> @@COST. É mais que qualquer direção pura, porque só aqui o desenho dos componentes entra na conta; nas outras eles só trocam de pele. A conta, passada por passada, está no fim da seção 6.</p>
<p><b>O que eu não sei.</b> Você viu a A e gostou. Não viu a D nem esta recomendada. As capturas são do app de verdade com uma folha de protótipo por cima, a 1x e sem movimento. E esta é a direção que mais mexe em padrões do protótipo. Por isso a pergunta 9 separa as peças: dá para aprovar a base, os estados e a letra agora, e decidir os componentes depois de ver os estados no app.</p>
<p><b>Se você quiser menos:</b> a base da D com as células novas e a letra, sem os componentes (cerca de @@LESS pontos), ou a A como está (18). A B continua sendo a mais diferente das três; a fileira de estados dela é a primeira peça que eu testaria depois, no app de verdade.</p>"""
C["summary_rec"] = "<p>A <b>recomendada da seção 6</b>: a base da D (painel recuado, luminosidade de hoje, âmbar só quando um agente precisa de você), com os <b>estados redesenhados</b> para se lerem sem cor, <b>componentes com estrutura própria</b>, a letra escolhida por medida e o logo que você escolheu, a <b>Opção A (o Anel)</b>, corrigido. Custo somado: @@COST.</p>"
R["ai_rows"] = [
 ("Um conceito em cada elemento", "Não. São três detalhes que se repetem, cada um com uma função; fora eles, nada se repete."),
 ("Um desenho em miniatura para cada coisa", "Não. As células não têm desenho dentro: têm massa, e um recorte simples nos três pedidos. Menus, avisos e títulos não têm ícone."),
 ("Brilho, degradê, movimento de enfeite", "Não. Só se move a célula de quem trabalha e o que você aciona."),
 ("Grafite neutro e linhas finas como ideia única", "O grafite fica, de propósito: é a luminosidade a que você está acostumado. Mas as divisões grandes são degraus de superfície (moldura, painel), e a linha fina fica só dentro de listas."),
 ("Inter ou Geist por padrão", "Não. Atkinson Hyperlegible Next, escolhida por medida; o terminal continua em Hive Mono."),
 ("Botão principal branco invertido", "Não. Contorno, peso e a tecla ao lado."),
 ("Abas em pílula", "Não. A aba é uma orelha do painel: a ativa tem a cor do painel e se junta a ele."),
 ("Diálogo em cartão no centro, com rótulos empilhados", "Não. Um painel pequeno, com o formulário em tabela e, no pé, a linha de fato com o que vai existir no disco."),
 ("Tela vazia de ícone, título, texto e botão", "Não. Sem marca. O título, a ação com a tecla e a legenda dos nove estados."),
 ("Aviso em cartão no canto, com ícone e X", "Não. Uma linha que sobe da barra de status e fica presa a ela."),
 ("Um ícone em cada linha de menu; etiquetas em pílula", "Não. O menu é só texto e começa dizendo no que você clicou."),
]

import end_data_r2
end_data_r2.apply(C, ANEL)
