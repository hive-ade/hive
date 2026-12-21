#!/usr/bin/env python3
"""Writes the page part of R's state family: parts/r/10-states.html and css/r-s.css.   python3 part.py [wip|ok]"""
import json, sys
from pathlib import Path
HERE = Path(__file__).resolve().parent; SRC = HERE.parent.parent.parent
G = json.loads((HERE / "glyphs.json").read_text())
T = json.loads((SRC / "dir/r-s/theme.json").read_text())
status = sys.argv[1] if len(sys.argv) > 1 else "ok"
DOC = "docs/" + "hive.md"
COL = {"idle": "--state-idle", "working": "--state-working", "with_subagents": "--state-subagents", "waiting_you": "--state-you",
       "waiting_permission": "--state-permission", "waiting_plan": "--state-permission", "waiting_answer": "--state-permission",
       "error": "--state-error", "ended": "--state-ended"}
LABEL = {"idle": "idle", "working": "working", "with_subagents": "running subagents", "waiting_you": "waiting for you",
         "waiting_permission": "waiting for permission", "waiting_plan": "waiting for plan approval", "waiting_answer": "waiting for your answer",
         "error": "error", "ended": "ended"}
WHY = {"idle": "Célula vazia, traço fino e apagado.",
       "working": "Célula com um miolo cheio, clara. O miolo respira.",
       "with_subagents": "A mesma célula com três miolos pequenos.",
       "waiting_you": "Meia célula de âmbar. É a sua vez, mas nada está travado.",
       "waiting_permission": "Célula cheia com uma barra.",
       "waiting_plan": "Célula cheia com duas linhas, como uma lista curta.",
       "waiting_answer": "Célula cheia com um ponto de interrogação.",
       "error": "A célula partida em quatro por dois cortes que vão até a borda.",
       "ended": "Não há célula. Só um traço."}
GROUPS = [("Parado", ["idle"]), ("Trabalhando", ["working", "with_subagents"]),
          ("Precisa de você", ["waiting_you", "waiting_permission", "waiting_plan", "waiting_answer"]), ("Erro", ["error"]), ("Encerrado", ["ended"])]
KEYS = ["--bar", "--bg", "--hover", "--selected", "--border-subtle", "--text", "--text-2", "--text-3", "--amber", "--amber-edge", "--amber-ink",
        "--state-idle", "--state-working", "--state-subagents", "--state-you", "--state-permission", "--state-error", "--state-ended"]
def vars_(m): return ";".join(f"{k}:{T[m]['vars'][k]}" for k in KEYS)
def cell(st, size, extra=""):
    return f'<svg class="rs-g{extra}" data-state="{st}" viewBox="0 0 16 16" width="{size}" height="{size}" fill="none" style="color:var({COL[st]})" role="img" aria-label="{LABEL[st]}">{G[st]}</svg>'

CSS = f"""/* R, the state family (fork S). Every class starts with rs-. */
#rs .rs-stage{{{vars_('dark')};background:var(--bar);color:var(--text);border-radius:12px;padding:18px 20px;font-family:var(--sans)}}
#rs[data-mode="light"] .rs-stage{{{vars_('light')};border:1px solid var(--border-subtle)}}
#rs .rs-g{{overflow:visible;flex:none;--r-fill:var(--amber);--r-edge:var(--amber-edge);--r-ink:var(--amber-ink)}}
#rs .rs-nine{{display:flex;flex-wrap:wrap;gap:10px}}
#rs .rs-group{{flex:1 1 auto;background:var(--bg);border-radius:8px;padding:12px 14px 14px}}
#rs .rs-group>b{{display:block;font:600 12px/1.2 var(--sans);color:var(--text-2);margin-bottom:12px}}
#rs .rs-group>div{{display:flex;gap:18px}}
#rs .rs-one{{width:118px}}
#rs .rs-one .rs-sizes{{display:flex;align-items:center;gap:12px;height:44px}}
#rs .rs-one code{{display:block;font:500 12px/1.3 var(--sans);color:var(--text);background:none;border:0;padding:0;margin:8px 0 3px}}
#rs .rs-stack figure{{margin:0 0 14px}}
#rs figure.rs-nat img{{width:auto;max-width:100%}}
#rs .rs-one span{{display:block;font:400 12px/1.35 var(--sans);color:var(--text-3)}}
#rs .rs-trees{{display:flex;gap:14px;overflow-x:auto;align-items:flex-start;padding-bottom:4px}}
#rs .rs-trees figure{{margin:0;flex:none;width:264px}}
#rs .rs-trees img{{display:block;width:264px;height:auto;border-radius:8px;border:1px solid var(--line);cursor:zoom-in}}
#rs .rs-trees figcaption{{font-size:12.5px;line-height:1.4;margin-top:8px}}
#rs .rs-pair{{display:grid;grid-template-columns:repeat(auto-fit,minmax(300px,1fr));gap:16px;align-items:start}}
#rs .rs-pair figure{{margin:0}}
#rs .rs-line{{display:flex;align-items:center;gap:8px;background:var(--bg);border-radius:6px;padding:7px 12px;font:400 13px/18px var(--sans);color:var(--text-2);max-width:640px}}
#rs .rs-line b{{font-weight:500;color:var(--text)}}
#rs .rs-line i{{font:400 11.5px/16px ui-monospace,Menlo,monospace;font-style:normal;color:var(--text-3);margin-left:auto;white-space:nowrap}}
#rs .rs-motion{{display:flex;gap:28px;align-items:center;flex-wrap:wrap}}
#rs .rs-motion div{{display:flex;align-items:center;gap:10px;font:400 13px/1.3 var(--sans);color:var(--text-2)}}
#rs .rs-motion .r-core{{transform-box:fill-box;transform-origin:center;animation:rs-breathe 2.8s ease-in-out infinite}}
#rs .rs-motion [data-state="with_subagents"] .r-core:nth-child(3){{animation-delay:-.93s}}
#rs .rs-motion [data-state="with_subagents"] .r-core:nth-child(4){{animation-delay:-1.87s}}
#rs .rs-motion .rs-call{{animation:rs-call 4s ease-out infinite}}
@keyframes rs-breathe{{0%,100%{{opacity:1;transform:scale(1)}}50%{{opacity:.5;transform:scale(.8)}}}}
@keyframes rs-call{{0%{{opacity:0;transform:scale(.6)}}4%,100%{{opacity:1;transform:scale(1)}}}}
@media (prefers-reduced-motion:reduce){{#rs .rs-motion .r-core,#rs .rs-motion .rs-call{{animation:none}}}}
#rs .rs-list li{{margin:6px 0}}
"""
(SRC / "css/r-s.css").write_text(CSS)

def img(name, alt, ext="png"):
    return f'<img src="img/r/{name}-dark.{ext}" data-src-dark="img/r/{name}-dark.{ext}" data-src-light="img/r/{name}-light.{ext}" alt="{alt}" loading="lazy">'
def tree(path, alt, cap, ext="webp"):
    return f'<figure><img data-zoom src="{path}-dark.{ext}" data-src-dark="{path}-dark.{ext}" data-src-light="{path}-light.{ext}" alt="{alt}" loading="lazy" width="264"><figcaption>{cap}</figcaption></figure>'

nine = ""
for name, sts in GROUPS:
    nine += f'<div class="rs-group"><b>{name}</b><div>' + "".join(
        f'<div class="rs-one"><div class="rs-sizes">{cell(s, 40)}{cell(s, 14)}{cell(s, 11)}</div><code>{LABEL[s]}</code><span>{WHY[s]}</span></div>' for s in sts) + "</div></div>"

H = f"""<!-- status: {status} -->
<div id="rs" data-mode="dark">
<h3>6.1 · Os estados: uma célula, cinco leituras</h3>
<p class="sub">A revisão apontou que, na primeira recomendação, “trabalhando”, “com subagentes” e “parado” eram o mesmo hexágono cinza com um detalhe pequeno dentro. Conferi nas capturas e é verdade. Esta parte refaz a família inteira.</p>

<div class="note"><p><b>A regra, em três frases.</b> Todo estado é a célula do Anel, o hexágono do logo. O que muda de um estado para outro é quanta tinta a célula tem: vazia quando o agente está parado, com um miolo quando ele trabalha, cheia de âmbar quando ele depende de você. Erro e encerrado quebram a forma: a célula partida em quatro, e um traço sem célula.</p></div>

<div class="toolbar"><span class="lbl">Tema das figuras desta parte</span><div class="seg" data-target="#rs" data-attr="mode"><button data-value="dark" aria-pressed="true">Escuro</button><button data-value="light" aria-pressed="false">Claro</button></div></div>

<div class="rs-stage"><div class="rs-nine">{nine}</div></div>
<p class="small">Os nove estados, cada um em 40, 14 e 11 px. 14 px é o tamanho na árvore e nas abas; 11 px é o da linha de um subagente. Os nomes em inglês são os que o app mostra.</p>

<h4>Como se lê num relance</h4>
<ul class="rs-list">
<li><b>Anel vazio e apagado:</b> parado. Não há nada para ver.</li>
<li><b>Anel com miolo, claro:</b> trabalhando. Com subagentes é o mesmo anel com três miolos; os dois são o mesmo grupo de propósito, e as linhas dos subagentes aparecem logo abaixo.</li>
<li><b>Massa de âmbar:</b> precisa de você. Meia célula é “sua vez, sem pressa” (urgência média no <code>{DOC}</code>). Célula cheia é “travado em você” (urgência alta), e a marca dentro diz o que ele pede: barra para permissão, duas linhas para o plano, interrogação para a pergunta.</li>
<li><b>Quatro pedaços vermelhos:</b> erro. Os cortes vão até a borda, então a silhueta muda; não é uma marca dentro de um círculo.</li>
<li><b>Um traço:</b> encerrado. A célula some.</li>
</ul>
<p>A cor reforça, mas não carrega a leitura: cada grupo tem uma silhueta ou uma massa diferente. Isso importa por dois motivos. Quem não distingue vermelho de âmbar continua lendo. E num tema do usuário as cores são as do tema, não as nossas (veja a parte dos temas, mais abaixo).</p>

<h4>No tamanho real</h4>
<div class="rs-stack">
<figure class="shot">{img("s-sizes", "Os nove estados em 14 e 11 px sobre as cinco superfícies do tema, um pixel de tela por pixel, ampliado quatro vezes")}<figcaption>Monitor comum (um pixel de tela por pixel). Nove estados, em 14 e 11 px, sobre as cinco superfícies em que aparecem: moldura, painel, linha sob o cursor, linha selecionada, selecionada sob o cursor. A figura foi ampliada 4× com pixels duros e encolhe para caber na página: clique para ver os pixels.</figcaption></figure>
<figure class="shot">{img("s-sizes-2x", "Os nove estados em 14 e 11 px sobre três superfícies, com dois pixels de tela por pixel, ampliado duas vezes")}<figcaption>Tela Retina (dois pixels de tela por pixel). Nove estados, em 14 e 11 px, sobre moldura, painel e linha selecionada. Ampliada 2×; clique para ver os pixels.</figcaption></figure>
</div>
<p class="small">Contraste medido com a tinta de cada estado sobre cada superfície, nos dois temas: o menor é 3,04:1 (o contorno âmbar da “sua vez” sobre a linha selecionada sob o cursor, no claro). O piso para ícones é 3:1. No tema claro o preenchimento âmbar tem só 1,3 a 1,9:1 contra o fundo; quem dá a forma é o contorno (3,0 a 4,5:1) e a marca escura dentro (9,5:1). <code>contrast.py</code> no par de temas com esta camada: 0 pares abaixo do piso.</p>

<h4>As provas</h4>
<figure class="shot">{img("s-proofs", "A família em um cinza só, com deuteranopia e protanopia simuladas, e desfocada")}<figcaption>Quatro provas, cada uma com os nove estados em 14 e 11 px sobre moldura e linha selecionada, ampliadas 3× (clique para ver os pixels): em um cinza só (sem cor nenhuma); com deuteranopia simulada; com protanopia simulada; desfocada, que é o que sobra de uma olhada rápida.</figcaption></figure>
<p><b>O que eu vejo nelas.</b> Em um cinza só, os cinco grupos continuam separados: vazio, miolo, massa, pedaços, traço. Desfocado, “trabalhando” e “com subagentes” viram a mesma mancha (é o mesmo grupo), e as três células cheias também; o grupo se lê, o detalhe não. <b>Limite honesto em 11 px:</b> a barra, as duas linhas e a interrogação só se separam olhando com atenção. Nesse tamanho você lê “precisa de mim”; o que ele pede está no texto ao lado e, na aba, na dica ao passar o cursor.</p>

<h4>Ao lado das outras duas famílias</h4>
<figure class="shot">{img("s-families", "Três famílias de estados lado a lado, em cor e em um cinza só: a montagem antiga, a da Direção D e a nova")}<figcaption>Três famílias, cada uma com os nove estados em 14 e 11 px sobre moldura e linha selecionada, em cor (esquerda) e em um cinza só (direita), ampliadas 3×: a montagem antiga (as células da A nas cores da D), a família da D e a nova (marcada R).</figcaption></figure>
<div class="rs-trees">
{tree("img/today/states", "A árvore de hoje com os nove estados", "<b>Hoje.</b> Nove estados, ícones do Phosphor em sete cores. O tempo é cortado em três linhas (“3…”, “1”, “1..”).")}
{tree("img/r/s-oldmix-states", "A árvore da montagem antiga, com sete estados", "<b>Montagem antiga.</b> Captura anterior à revisão: mostra sete estados, sem erro e sem encerrado. Trabalhando, subagentes e parado são o mesmo hexágono cinza.")}
{tree("img/d/states", "A árvore da Direção D com os nove estados", "<b>Direção D.</b> Nove estados. Permissão, plano e pergunta são o mesmo disco.")}
{tree("img/r/states", "A árvore da recomendada com os nove estados", "<b>Recomendada.</b> Nove estados, com a família nova e a coluna de tempos à direita.")}
</div>
<p class="small">As quatro árvores estão em tamanho real (264 px de largura). Três delas mostram a mesma cena: nove agentes, um em cada estado, mais cinco subagentes. A da montagem antiga é a captura velha, com sete. Clique para ampliar.</p>
<div class="note"><p><b>Meu veredito.</b> Contra a montagem antiga, a diferença é clara: “trabalhando” e “parado” agora diferem pela massa, não por um detalhe.</p>
<p>Contra a família da D, é mais apertado, e digo onde. Em cor, as duas se leem num relance; os discos da D são até mais nítidos em 11 px, porque um círculo pequeno desenha melhor que um hexágono pequeno (em 11 px a célula já é quase um anel). A nova ganha em dois pontos que a revisão cobrou. Primeiro, “trabalhando” contra “parado”: na D é um anel tracejado contra um anel liso, e em 11 px o tracejado quase some; na nova é um anel com miolo contra um anel vazio. Segundo, sem cor: na D, permissão, plano e pergunta são o mesmo disco; na nova cada um tem a sua marca. Em nenhum par que testei a nova ficou pior que a D. Se você preferir o redondo da D, a regra da massa funciona igual com discos; o que eu não manteria é o tracejado.</p></div>

<h4>O que testei e tirei</h4>
<figure class="shot">{img("s-tried", "Desenhos testados e descartados para subagentes, erro e plano, ao lado dos que ficaram")}<figcaption>Em cada linha, o desenho que ficou (primeira coluna) e os descartados, em 14 e 11 px, ampliados 3×. Subagentes: quatro descartados. Erro: três. Plano: um.</figcaption></figure>
<ul class="rs-list">
<li><b>Subagentes com uma célula menor encostada:</b> em 11 px vira uma lupa. Com duas, vira o ícone de compartilhar. Ficaram três miolos dentro da célula.</li>
<li><b>Erro com um corte só:</b> lê como duas barras inclinadas e, sem cor, fica perto da barra da permissão. Ficaram dois cortes em cruz, que todo mundo já lê como erro.</li>
<li><b>Plano com um triângulo:</b> parece um botão de “play”, um controle que mandaria o agente andar. O Hive observa, não manda (princípio 4). Ficaram duas linhas.</li>
</ul>

<h4>Onde a célula aparece</h4>
<p>A célula vem sempre na frente do que fala de um agente, no mesmo lugar: na linha da árvore, na aba, numa linha de aviso.</p>
<figure class="shot rs-nat"><img src="img/r/main-tabs-dark.webp" data-src-dark="img/r/main-tabs-dark.webp" data-src-light="img/r/main-tabs-light.webp" alt="A barra de abas com duas abas, cada uma com a célula do seu agente" loading="lazy"><figcaption>Captura: a barra de abas com duas abas. A primeira é de um agente esperando permissão (célula cheia com barra); a segunda, de um agente trabalhando (anel com miolo).</figcaption></figure>
<div class="rs-stage" style="margin-top:14px"><div class="rs-line">{cell("waiting_permission", 14)}<span><b>Rate-limit the login endpoint</b> is waiting for permission</span><i>Bash(bun test src/auth) · 3m</i></div></div>
<p class="small">Desenho, não captura: uma linha de aviso com a célula na frente. O aviso de verdade é desenhado na parte dos componentes.</p>

<h4>O tempo não é mais cortado</h4>
<p>Hoje a linha do estado é “nome do estado, tempo · atividade, contexto usado”. Numa árvore de 264 px, quando o nome do estado é comprido, o tempo é o que some: “waiting for plan approval 1”. O tempo é justamente o que responde “há quanto tempo ele espera por mim?”.</p>
<p>Na recomendada a linha de cima diz <b>quem</b> (título do agente e contexto usado) e a de baixo diz <b>o estado</b> (nome, atividade, há quanto tempo). O tempo fica no fim da linha, alinhado à direita, na mesma coluna dos tempos dos subagentes. Ele nunca encolhe: quem cede primeiro é a atividade, depois o título.</p>
<div class="rs-pair">
<figure class="shot">{img("s-time-before", "Hoje: o tempo cortado depois de waiting for plan approval")}<figcaption>Hoje, ampliado 2×: “waiting for plan approval 1”, e o resto do tempo some.</figcaption></figure>
<figure class="shot">{img("s-time-after", "Recomendada: 12m inteiro, alinhado à direita")}<figcaption>Recomendada, ampliado 2×, o mesmo trecho: “4m”, “42s” e “12m” inteiros, em coluna. O contexto usado subiu para a linha do título.</figcaption></figure>
</div>
<p class="small">Um resto a resolver na implementação: quando sobra pouco espaço, a atividade aparece como “Pla…”, que não diz nada. Abaixo de uns seis caracteres ela deveria sumir inteira.</p>

<h4>Movimento</h4>
<div class="rs-stage"><div class="rs-motion">
<div>{cell("working", 28)}<span>working: o miolo respira, um ciclo a cada 2,8 s</span></div>
<div>{cell("with_subagents", 28)}<span>running subagents: os três miolos respiram em sequência</span></div>
<div>{cell("waiting_permission", 28, " rs-call")}<span>um chamado chega uma vez (140 ms) e fica parado</span></div>
</div></div>
<p class="small">Só “trabalhando” se move (princípio 6). Nada gira: o giro de hoje sai. Com “reduzir movimento” ligado no sistema, e com a janela fora de foco, tudo fica parado; a figura acima obedece à mesma regra, então se o seu sistema está com movimento reduzido você a vê parada. Na figura o chamado se repete a cada 4 s só para você poder ver; no app ele acontece uma vez. As capturas são estáticas: o movimento não foi capturado.</p>

<h4>O que é do Hive aqui</h4>
<p><b>É do Hive:</b> a célula é a mesma forma do logo, e a tinta mede uma coisa que só o Hive mostra, o quanto um agente depende de você. A ordem de massa (vazia, miolo, meia, cheia) é a ordem de urgência do <code>{DOC}</code>. <b>Por que não é o padrão de um modelo pronto:</b> um modelo pronto usa um ícone de biblioteca por estado (escudo, lista, balão, círculo com X) ou um ponto colorido. Aqui não há pictograma, e a cor pode sumir sem perder a leitura. <b>Ficou comum de propósito:</b> a interrogação e o X do erro. São sinais que todo mundo já conhece, e inventar outros custaria leitura.</p>

<h4>O que muda</h4>
<ul class="rs-list">
<li><b>muda o mapeamento de estados</b> (<code>{DOC}</code>, linhas 279 a 293, e a linha 137, “estados com cor + forma”): a tabela dá uma cor a cada estado (verde parado, azul trabalhando, roxo com subagentes, amarelo nos três de urgência alta, laranja aguardando você, vermelho erro, cinza encerrado). Nos temas Hive Dark e Hive Light da recomendada, <b>trabalhando, com subagentes, parado e encerrado perdem a cor</b> (ficam em cinza; trabalhando é o mais claro), e <b>aguardando você passa a dividir o âmbar</b> dos três amarelos (difere pela meia célula). Erro continua vermelho. Em One Dark, One Light e num tema do usuário, as cores continuam sendo as do tema.</li>
<li><b>não muda</b> a regra da linha 281, “os três amarelos têm a mesma cor e urgência e se distinguem pelo ícone”: barra, duas linhas e interrogação. (A Direção D pura muda essa regra; a recomendada não.)</li>
<li><b>muda #54</b> (linha 264, “ícones só do Phosphor … para estados e sistema”; “nenhum SVG desenhado à mão além do logo”): os nove estados passam a ser desenhos próprios. Os ícones de sistema continuam Phosphor.</li>
<li><b>muda #52, só na forma</b> (linha 262, “3m · Editing src/x.ts”): a atividade vem antes e o tempo vai para o fim da linha, alinhado à direita; o contexto usado sobe para a linha do título. O que se mostra é o mesmo.</li>
<li>Atalhos (#35): nada muda.</li>
</ul>

<h4>Custo</h4>
<div class="tablewrap"><table>
<tr><th>Passada</th><th>Peça</th><th class="n">Pontos</th></tr>
<tr><td>33.3</td><td>O componente dos estados (<code>StateIcon</code>, em <code>src/shell/icons.tsx</code>): nove desenhos no lugar dos ícones do Phosphor, a variante de 11 px, as três variáveis de tinta e os testes</td><td class="n">2</td></tr>
<tr><td>33.3</td><td>A linha do agente na árvore: tempo à direita, contexto na linha do título, com os testes</td><td class="n">1</td></tr>
<tr><td>33.4, 33.6</td><td>Abas, lista de pendências e sessões usam o mesmo componente: nada a fazer além de conferir</td><td class="n">0</td></tr>
<tr><td>33.9</td><td>Movimento (o miolo que respira no lugar do giro, parado com movimento reduzido e fora de foco) e os nomes lidos por leitor de tela</td><td class="n">1</td></tr>
<tr><td colspan="2"><b>Total dos estados</b> (os quatro cinzas dos dois temas entram na conta do par de temas; o ícone da barra de menus está na parte do logo)</td><td class="n"><b>4</b></td></tr>
</table></div>

<h4>Não verificado</h4>
<ul class="rs-list">
<li>O movimento: as capturas são estáticas. A figura desta página usa o mesmo CSS, mas não é o app.</li>
<li>A janela de verdade em tela Retina: a prova em 2× é a folha de testes, não uma captura do app.</li>
<li>Tritanopia não foi simulada; deuteranopia e protanopia foram.</li>
<li>Ninguém além de mim leu estes desenhos: “num relance” é o meu julgamento sobre as figuras acima, não um teste com pessoas.</li>
<li>O custo de pintura de muitos miolos respirando ao mesmo tempo (oito agentes) não foi medido.</li>
<li>Tamanhos fora de 14 e 11 px (a barra de menus usa 16 a 18) ficam com a parte do logo.</li>
</ul>
</div>
"""
(SRC / "parts/r/10-states.html").write_text(H)
print("wrote parts/r/10-states.html", len(H) // 1024, "KB;", "css/r-s.css")
