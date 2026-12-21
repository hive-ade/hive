#!/usr/bin/env python3
"""Fork T's two parts of section 6: parts/r/40-type.html (the letter, measured) and parts/r/50-themes.html (R and D
under other themes), from screen.json (screen.mjs), numbers.json (the tree, measured in the app) and the pictures.
  python3 gen_t.py [wip|ok]"""
import json, sys
from pathlib import Path
HERE = Path(__file__).resolve().parent; SRC = HERE.parents[2]
st = sys.argv[1] if len(sys.argv) > 1 else "wip"
S = json.loads((HERE / "screen.json").read_text()); N = json.loads((HERE / "numbers.json").read_text())
HIVE_MD = "docs/" + "hive.md"
num = lambda x, d=1: f"{x:.{d}f}".replace(".", ",")
def seg(target): return f'<div class="toolbar"><span class="lbl">Tema das imagens</span><div class="seg" data-target="#{target}" data-attr="mode"><button data-value="dark" aria-pressed="true">Escuro</button><button data-value="light" aria-pressed="false">Claro</button></div></div>'
def dl(path, alt, ext="webp"): return f'<img src="img/{path}-dark.{ext}" data-src-dark="img/{path}-dark.{ext}" data-src-light="img/{path}-light.{ext}" alt="{alt}" loading="lazy">'

SANS = [  # id, name, what it is, is it a generator's default
 ("plex", "IBM Plex Sans", "hoje; a letra da interface do Zed é derivada dela", "é a do Zed"),
 ("inter", "Inter", "a da direção D", "sim"),
 ("atkinson", "Atkinson Hyperlegible Next", "a da direção A", "não"),
 ("instrument", "Instrument Sans", "a da direção B, na largura normal", "não"),
 ("instrument90", "Instrument Sans, largura 90", "a da direção B, como foi mostrada", "não"),
 ("hubot", "Hubot Sans", "candidata extra: a letra do GitHub", "não, mas é a cara de outra marca"),
 ("schibsted", "Schibsted Grotesk", "candidata extra", "não"),
]
ZERO = {"plex": False, "inter": False, "atkinson": True, "instrument": False, "instrument90": False, "hubot": True, "schibsted": False}
PICK = "atkinson"
def yes(b): return '<td class="good">sim</td>' if b else '<td class="bad">não</td>'
rows = ""
for i, name, what, tpl in SANS:
    s, n = S[i], N[f"sans.{i}.dark"]; il = s["pairs"]["Il"]
    tab = "sempre" if s["tnumDefault"] else "quando pedido"
    if i == "schibsted": tab += ", mas afasta o ponto"
    dot = "ver a imagem" if i == "instrument90" else f'{round(100 * s["dot"]["max"] / 255)}%'
    cut = "nenhum" if not n["cut"] else f'{len(n["cut"])} de 9'
    rows += (f'<tr{" class=rt-pick" if i == PICK else ""}><td><b>{name}</b><br><small>{what}</small></td>'
             f'<td class="n {"good" if il > .5 else "bad"}">{num(il, 2)}</td>{yes(ZERO[i])}'
             f'<td class="n">{num(n["avg"])} <small>(mín. {n["mn"]})</small></td><td class="n">{round(n["namesW"])}</td>'
             f'<td class="n">{cut}</td><td>{tab}</td><td class="n">{dot}</td><td>{tpl}</td></tr>')
A, P, I_, X = N["sans.atkinson.dark"], N["sans.plex.dark"], N["sans.inter.dark"], N["sans.instrument90.dark"]
more = lambda a, b: num(100 * (b - a) / a)   # how much wider b is than a, in %

faces = "".join(
    f'<figure class="shot rt-face{" rt-pick" if i == PICK else ""}"><div class="rt-crop">{dl(f"r/t-face-{i}", f"A árvore do Hive em {name}")}</div>'
    f'<figcaption><b>{name}</b><br>{num(N[f"sans.{i}.dark"]["avg"])} caracteres por nome</figcaption></figure>' for i, name, _, _ in SANS)
status = "".join(
    f'<figure class="plain rt-px"><div>{dl(f"r/t-status-{i}", f"v0.37.1 em {name}, ampliado")}</div><figcaption>{name}</figcaption></figure>' for i, name, _, _ in SANS)

MONO = [("hivemono", "Hive Mono", "hoje, no terminal e no código (IBM Plex Mono com ligaduras)", "sim, já feitas (7.11)"),
        ("plexmono", "IBM Plex Mono", "hoje, nos nomes de branch da interface", "não usa"),
        ("geistmono", "Geist Mono", "a da direção D e da combinação anterior", "não; seria refazer a 7.11"),
        ("atkinsonmono", "Atkinson Hyperlegible Mono", "a irmã da letra escolhida", "não; seria refazer a 7.11")]
cols = lambda i: int(800 // S[i]["pxPerChar"])
mrows = ""
for i, name, what, lig in MONO:
    s, n = S[i], N[f"mono.{i}.dark"]
    mrows += (f'<tr{" class=rt-pick" if i in ("hivemono", "plexmono") else ""}><td><b>{name}</b><br><small>{what}</small></td><td class="n">{num(s["pxPerChar"], 2)}</td>'
              f'<td class="n">{cols(i)}</td><td class="n">{n["avg"]:.0f}</td><td class="n">{num(s["pairs"]["l1"], 2)}</td><td class="n">{num(s["pairs"]["Il"], 2)}</td><td>{lig}</td></tr>')
terms = "".join(f'<figure class="shot rt-term"><div class="rt-crop">{dl(f"r/t-term-{i}", f"O terminal em {name}")}</div><figcaption>{name}</figcaption></figure>' for i, name, _, _ in MONO)

type_html = f'''<!-- status: {st} -->
<h3 id="r-letra">A letra: medida, depois escolhida</h3>
<p class="rt-lead">A revisão pediu duas coisas: reconsiderar com honestidade a dupla Inter + Geist Mono, e dar à Atkinson (ou à que ficar) um motivo positivo, mostrado na árvore de 264 px. Medi sete letras de interface e quatro monoespaçadas dentro do próprio Hive, no WebKit, com as linhas reais da árvore.</p>
<div class="note"><p><b>Decisão.</b> A interface passa para a <b>Atkinson Hyperlegible Next</b>. O terminal, o código e os nomes de branch <b>ficam como hoje</b> (Hive Mono e IBM Plex Mono). A Inter e a Geist Mono saem da proposta.</p>
<p><b>O motivo, positivo.</b> Quase todo texto do Hive é um identificador: nome de branch, caminho, hash, versão. Das sete letras, a Atkinson é a única que separa <code>I</code>, <code>l</code> e <code>1</code>, corta o zero e não é a cara de outra marca. E ainda cabe mais que a letra de hoje: {num(A["avg"])} caracteres de um nome longo, contra {num(P["avg"])} da IBM Plex Sans e {num(I_["avg"])} da Inter.</p></div>

<h4>As sete letras, em números</h4>
<div class="tablewrap"><table>
<tr><th>Letra</th><th class="n">I e l diferentes<br><small>0 = iguais, 1 = nada em comum</small></th><th>Zero cortado</th><th class="n">Caracteres que cabem<br><small>média de 20 nomes longos</small></th><th class="n">Largura dos 20 nomes<br><small>px, a 13 px</small></th><th class="n">Tempo cortado<br><small>nos 9 estados, layout de hoje</small></th><th>Algarismos alinhados</th><th class="n">Tinta do ponto<br><small>11 px, 1x</small></th><th>Padrão de gerador?</th></tr>
{rows}
</table></div>
<p class="small">Como ler cada coluna. <b>I e l:</b> os dois desenhados a 120 px, na mesma linha de base e encostados à esquerda; a fração da tinta que um tem e o outro não. Abaixo de 0,2 são o mesmo traço. <b>Caracteres que cabem:</b> vinte nomes longos e realistas (dez de branch, dez de sessão) postos no título de uma linha de agente da árvore real (198 px livres, 13 px); quantos caracteres aparecem antes das reticências. <b>Tempo cortado:</b> em quantos dos nove estados o tempo (“3m”, “12m”) não aparece inteiro, com o layout de hoje; a parte dos estados desta seção corrige isso pelo layout, não pela letra. <b>Tinta do ponto:</b> o pixel mais escuro que um ponto final deixa a 11 px numa tela comum. As medidas deram igual no tema escuro e no claro.</p>

<h4>A revisão dizia que a Atkinson era a mais larga na árvore. A medida diz o contrário</h4>
<p>Os mesmos vinte nomes ocupam {round(A["namesW"])} px na Atkinson, {round(P["namesW"])} px na IBM Plex Sans ({more(A["namesW"], P["namesW"])}% a mais) e {round(I_["namesW"])} px na Inter ({more(A["namesW"], I_["namesW"])}% a mais). Só a Instrument Sans apertada para 90% é mais estreita ({round(X["namesW"])} px), e ela paga por isso: <code>I</code> e <code>l</code> são o mesmo traço, e o ponto de “v0.37.1” quase some numa tela comum, como a revisão viu na direção B.</p>

<h4>Os caracteres que se confundem</h4>
{seg("rt-spec")}
<div id="rt-spec" data-mode="dark"><figure class="shot">{dl("r/t-specimen-sans", "Os caracteres parecidos nas sete letras", "png")}<figcaption>As sete letras, desenhadas pelo WebKit. À esquerda, a 26 px: <code>I l 1 |</code>, <code>0 O</code>, <code>rn m</code>. À direita, a 13 px, o tamanho da interface. Na Inter e na Instrument, <code>ILLEGAL-l1I</code> tem três traços iguais. A Atkinson e a Hubot são as duas que cortam o zero.</figcaption></figure></div>

<h4>A mesma árvore, em cada letra, no tamanho real</h4>
{seg("rt-faces")}
<div class="rt-strip" id="rt-faces" data-mode="dark">{faces}</div>
<p class="rt-cap">Sete recortes de 264 px, em tamanho real: o topo da árvore, com quatro dos nove agentes (clique para ver a árvore inteira, com os nove). Só a letra da interface muda; os nomes de branch estão na monoespaçada. As células de estado destas sete imagens são as da direção D; as novas estão na parte dos estados.</p>

<h4>O ponto de “v0.37.1” numa tela comum</h4>
{seg("rt-status")}
<div class="rt-pxrow" id="rt-status" data-mode="dark">{status}</div>
<p class="rt-cap">Sete recortes do canto direito da barra de status, capturados a 1x e ampliados quatro vezes sem suavizar. Os dois pontos aparecem nas sete; na Instrument a 90% o primeiro quase encosta no zero. Na Schibsted, com algarismos alinhados, o ponto ganha um espaço de cada lado.</p>

<h4>A monoespaçada fica como está</h4>
<div class="tablewrap"><table>
<tr><th>Letra</th><th class="n">Largura de uma coluna<br><small>px, a 13 px</small></th><th class="n">Colunas num terminal<br><small>de 800 px</small></th><th class="n">Nome de branch na árvore<br><small>caracteres, em 146 px</small></th><th class="n">l e 1 diferentes</th><th class="n">I e l diferentes</th><th>Ligaduras e ícones Nerd Font</th></tr>
{mrows}
</table></div>
<p>As quatro marcam o zero. A Geist Mono tem exatamente a largura da de hoje, separa pior <code>l</code> de <code>1</code> e não tem as ligaduras nem os ícones que a tarefa 7.11 montou: trocar por ela custa trabalho e não compra nada que se meça. A Atkinson Mono é a mais clara das quatro, mas cada coluna é 5% mais larga: num terminal de 800 px são {cols("atkinsonmono")} colunas em vez de {cols("hivemono")}, e um caractere a menos em cada nome de branch. No terminal, colunas valem mais que estilo, e o princípio 4 diz que a identidade não mora ali.</p>
{seg("rt-monos")}
<div id="rt-monos" data-mode="dark">
<figure class="shot">{dl("r/t-specimen-mono", "Os caracteres parecidos nas quatro monoespaçadas", "png")}<figcaption>As quatro monoespaçadas, os mesmos caracteres. A Hive Mono é a IBM Plex Mono com ligaduras, por isso as duas primeiras linhas são iguais.</figcaption></figure>
<div class="rt-terms">{terms}</div>
</div>
<p class="rt-cap">Em cima, as quatro monoespaçadas com os mesmos caracteres. Embaixo, quatro recortes do terminal em tamanho real, um por letra, com a mesma sessão: na Atkinson Mono cada linha vai mais longe para a direita.</p>

<h4>Inter + Geist Mono, com honestidade</h4>
<p>A Inter é boa: é a letra mais testada em telas e tem tudo que uma interface pede. O que ela custa ao Hive são duas coisas medidas e uma de identidade. Medidas: é a mais larga das sete ({more(A["namesW"], I_["namesW"])}% a mais que a Atkinson nos mesmos nomes) e desenha <code>I</code> e <code>l</code> como o mesmo traço. De identidade: Inter com Geist Mono é a dupla que os geradores de aplicativo entregam sem ninguém pedir; numa janela cinza com linhas finas, é metade do “feito por IA”. A Inter tem uma variante que separa <code>I</code> de <code>l</code>, ligada por código; não a medi.</p>
<p>A IBM Plex Sans de hoje passa nos identificadores tão bem quanto a Atkinson ({num(S["plex"]["pairs"]["Il"], 2)} contra {num(S["atkinson"]["pairs"]["Il"], 2)}). Ela sai por outro motivo: a letra da interface do Zed é derivada dela, e sair do Zed é o pedido. A Atkinson guarda o que a Plex fazia de certo para o Hive, corta o zero e cabe um pouco mais.</p>

<h4>O que muda</h4>
<ul>
<li><b>muda #55</b>, só na última frase. <code>{HIVE_MD}</code>, linha 265: “A interface continua em IBM Plex Sans”; e a linha 138: “IBM Plex Sans na interface”. A interface passa a Atkinson Hyperlegible Next (OFL 1.1; um arquivo de 34 KB com os pesos de 200 a 800; hoje são três arquivos da Plex, 71 KB).</li>
<li><b>Não muda</b> a outra metade da #55: a Hive Mono no terminal e no editor, com as ligaduras e os ícones.</li>
<li>Um arquivo de tema continua podendo trocar qualquer letra (<code>fonts.ui.family</code>): veja “Sob outro tema”, logo abaixo.</li>
</ul>
<h4>Custo</h4>
<div class="tablewrap"><table><tr><th>Passada</th><th>Peça</th><th class="n">Pontos</th></tr>
<tr><td class="n">33.3</td><td>Embutir a Atkinson (um arquivo, e a licença na lista de terceiros), trocar o valor de <code>fonts.ui.family</code> nos temas de fábrica, pedir algarismos alinhados no corpo da página, tirar o pacote da Plex Sans se nenhum tema de fábrica ficar com ela</td><td class="n">1</td></tr>
<tr><td class="n">33.9</td><td>Passar por todas as telas procurando rótulo cortado e tecla desalinhada com a largura nova; conferir no Windows</td><td class="n">1</td></tr>
<tr><td class="n">33.4 a 33.8</td><td>Nada: a letra entra pelo tema</td><td class="n">0</td></tr>
<tr><td></td><td><b>Total da letra</b></td><td class="n"><b>2</b></td></tr></table></div>
<h4>Não verificado</h4>
<ul>
<li>As medidas são do WebKit sem janela, no macOS, a 1x. Não é a janela do Tauri, e não medi o Windows, que desenha letras de outro jeito.</li>
<li>Só o alfabeto latino. Não testei nomes com acentos nem outros alfabetos.</li>
<li>Os vinte nomes são inventados para parecer reais. Com outros nomes os números mudam um pouco.</li>
<li>A variante da Inter que separa <code>I</code> de <code>l</code> não foi medida.</li>
</ul>
'''
(SRC / "parts/r/40-type.html").write_text(type_html)

# ── themes ──
def fig(path, alt, cap, cls="shot"): return f'<figure class="{cls}"><img src="img/{path}" alt="{alt}" loading="lazy"><figcaption>{cap}</figcaption></figure>'
def four(key, name):
    mains = (fig(f"{key}/t-own-main-dark.webp", f"{name} no tema Hive Dark", "<b>Hive Dark</b>, o tema da própria direção. Três cores de estado; âmbar só em quem precisa de você.")
           + fig(f"{key}/t-one-main-dark.webp", f"{name} sob One Dark", "<b>One Dark</b>, o escuro de fábrica de hoje. A construção e as formas ficam; as cores, a letra e os raios são os do One Dark.")
           + fig(f"{key}/t-one-main-light.webp", f"{name} sob One Light", "<b>One Light</b>, o claro de fábrica de hoje.")
           + fig(f"{key}/t-user-main-dark.webp", f"{name} sob o tema de exemplo Tide", "<b>Tide</b>, um arquivo de tema de usuário feito para este teste: outras cores em tudo, outra letra, cantos retos."))
    states = "".join(f'<figure class="shot rt-face"><img src="img/{key}/{f}" alt="{name}: os nove estados, {t}" loading="lazy"><figcaption><b>{t}</b></figcaption></figure>'
                     for f, t in (("t-own-states-dark.webp", "Hive Dark"), ("t-one-states-dark.webp", "One Dark"), ("t-one-states-light.webp", "One Light"), ("t-user-states-dark.webp", "Tide")))
    return mains, states
rm, rs = four("r", "A recomendada"); dm, ds = four("d", "A direção D")
tide = (SRC / "dir/user-theme/tide.json").read_text().replace("&", "&amp;").replace("<", "&lt;")
themes_html = f'''<!-- status: {st} -->
<h3 id="r-temas">Sob outro tema: o que é da identidade e o que é do tema</h3>
<p class="rt-lead">A página dizia que “um arquivo de tema continua podendo trocar tudo”, e nunca mostrou. A revisão cobrou. Aqui estão a recomendada e a direção D sob o One Dark, sob o One Light e sob um tema de usuário, com a mesma folha de estilo e nenhum ajuste por tema.</p>
<div class="note"><p><b>O que se vê.</b> A construção, as formas das células e a estrutura dos componentes passam por qualquer tema. As cores não: sob o One Dark os estados voltam a ter as sete cores do One Dark, o amarelo volta a aparecer no git e nos avisos, e a letra volta a ser a IBM Plex Sans. “Três cores” e “âmbar só quando um agente precisa de você” são propriedades do par <b>Hive Dark / Hive Light</b>, não da identidade.</p></div>

<h4>A recomendada: a janela principal sob quatro temas</h4>
<div class="grid g2">{rm}</div>
<p class="rt-cap">Quatro capturas da mesma tela, com a mesma folha de estilo. Camadas da recomendada presentes nestas capturas: a base, as células de estado (ainda em trabalho quando capturei) e a letra; os componentes novos entram na captura final. No One Dark a moldura é mais clara que o painel, o contrário do Hive Dark: a relação de tons é do tema.</p>
<h4>A recomendada: os nove estados sob os quatro temas</h4>
<div class="rt-strip">{rs}</div>
<p class="rt-cap">Quatro recortes da árvore, em tamanho real, cada um com os nove estados. As formas são as mesmas nos quatro. No One Dark e no One Light cada estado tem a cor que a decisão de hoje dá (verde, azul, amarelo, laranja, vermelho, roxo, cinza); no Tide, permissão é rosa e “aguardando você” é lilás. É por isso que a forma tem de bastar sozinha.</p>

<h4>A direção D: as mesmas duas provas</h4>
<div class="grid g2">{dm}</div>
<div class="rt-strip">{ds}</div>
<p class="rt-cap">A direção D sob os mesmos quatro temas: quatro janelas e quatro árvores com os nove estados. No D puro, permissão, plano e pergunta são o mesmo disco, em qualquer tema: só o texto os separa.</p>

<h4>O que quebrou, e o conserto</h4>
<p>A folha da recomendada usa três variáveis que só o tema do Hive define (<code>--amber</code>, <code>--amber-edge</code>, <code>--error-ink</code>). Sob o One Dark elas não existem. Capturei sem e com conserto. Sem: as células continuam aparecendo, porque o navegador cai na cor do próprio estado, mas o recorte dentro das células cheias perde a tinta escura e fica claro sobre amarelo. O conserto é uma regra só (<code>45-fallback.css</code>): na falta da variável, vale a cor de estado do tema. No produto a regra é mais simples: <b>as células só usam as cores de estado que todo tema já tem</b> (<code>states.*</code>), mais uma tinta para o recorte.</p>

<h4>O que é fixo e o que um tema troca</h4>
<div class="tablewrap"><table>
<tr><th style="width:50%">Identidade: igual sob qualquer tema</th><th>Do tema: um arquivo troca (a tabela de chaves da 28.16)</th></tr>
<tr><td>A construção: moldura e painel embutido, onde ficam as abas, a barra de status, o painel direito</td><td>Todas as cores da interface (31 chaves), do git (4), do diff (10, mais a versão para daltônicos), da sintaxe (10) e da presença (9)</td></tr>
<tr><td>As nove formas das células de estado, o tamanho e o movimento delas</td><td><b>As sete cores dos estados</b> (<code>states.permission</code>, <code>you</code>, <code>error</code>, <code>working</code>, <code>subagents</code>, <code>idle</code>, <code>ended</code>)</td></tr>
<tr><td>A estrutura dos componentes: a linha de fato, as linhas de chave e valor, a tecla ao lado de cada ação, a célula na frente de tudo que fala de um agente</td><td>As 26 cores do terminal, incluindo as 16 ANSI</td></tr>
<tr><td>A marca e onde ela aparece</td><td>As famílias de letra (interface, monoespaçada da interface, código, terminal) e os tamanhos de texto (8)</td></tr>
<tr><td>As palavras e a ordem das coisas</td><td>A escala de espaços (8), as alturas de barras, linhas, botões e campos (11), os quatro raios e as duas larguras de borda</td></tr>
</table></div>
<p>Ou seja: a letra, os raios e as alturas da recomendada entram como <b>valores de fábrica</b>, e um arquivo de tema pode trocá-los, como a 28.16 decidiu. O Tide das capturas troca a letra e zera os raios de propósito, para isso ficar à vista. Uma ressalva: nestas capturas as alturas das linhas são as da folha do protótipo, que passa por cima do tema; no produto elas seriam chaves do tema como as outras.</p>
<details class="rt-file"><summary>O arquivo de tema usado no teste (<code>tide.json</code>, no formato da 28.16)</summary><pre><code>{tide}</code></pre><p class="small">Resolvido como o serviço faz: as chaves do arquivo por cima do One Dark, pela mesma tabela de chaves (<code>crates/hive/src/theme/keys.rs</code>). As 38 variáveis e as 21 cores de terminal que ele gera foram enviadas ao app pelo transporte de teste.</p></details>

<h4>O que isso quer dizer para quem já usa o Hive</h4>
<p>Uma instalação que fica no One Dark recebe a construção nova, as células novas e os componentes novos, com as cores do One Dark. Nela o mapeamento de cores dos estados da decisão de hoje continua inteiro: sete cores, laranja separado do amarelo. O que ela <b>não</b> recebe é a regra do âmbar: no One Dark o amarelo de “permissão” é o mesmo do “modificado” do git e dos avisos.</p>
<p>Um tema de usuário sem <code>extends</code> herda do tema de fábrica da sua aparência, que hoje é o One Dark ou o One Light. Se a raiz mudasse para o Hive Dark, todo arquivo de usuário que só troca algumas cores mudaria de cara sem ninguém tocar nele.</p>

<h4>As perguntas que isto deixa, com a minha recomendação</h4>
<ol>
<li><b>Quem já está no One Dark muda sozinho para o Hive Dark?</b> Recomendo que não. Instalação nova começa no Hive Dark e no Hive Light. Instalação que já existe fica com o tema que tem e vê o par novo em primeiro lugar na lista de Ajustes. Trocar as cores de alguém sem ele pedir não combina com o Hive.</li>
<li><b>A raiz dos temas de usuário continua sendo o One Dark e o One Light?</b> Recomendo que sim. O Hive Dark e o Hive Light entram como mais dois temas de fábrica, escritos no mesmo formato; quem quiser partir deles escreve <code>"extends": "hive-dark"</code>.</li>
<li><b>A letra nova vale para todos os temas de fábrica, ou só para o par Hive?</b> Recomendo para todos: letra, raios e alturas são da identidade e mudam também no One Dark e no One Light; só as cores ficam diferentes. Nas capturas acima o One Dark ainda está com a Plex, que é o que o arquivo dele diz hoje.</li>
<li><b>“Âmbar só para você” tem de valer num tema de usuário?</b> Não dá para obrigar: o arquivo escolhe as cores. Recomendo que valha no par Hive e que o serviço, que já avisa de contraste baixo, dê uma dica quando a cor de <code>states.permission</code> for igual a outra cor do mesmo tema. Dica, nunca recusa.</li>
</ol>

<h4>O que muda</h4>
<ul>
<li><b>muda #23</b> (<code>{HIVE_MD}</code>, linha 233: “Tema escuro inicial, linguagem visual do Zed (One Dark como referência); tema claro One Light opcional”): o tema inicial de uma instalação nova passa a ser o Hive Dark, com o Hive Light como claro.</li>
<li><b>muda o padrão de <code>appearance.theme</code>, <code>dark_theme</code> e <code>light_theme</code></b> (hoje <code>one-dark</code>, <code>one-dark</code> e <code>one-light</code>, em <code>hive-protocol</code>), só para um arquivo de ajustes novo.</li>
<li><b>28.16 e 30.5b, a tabela de chaves:</b> nenhuma chave some. Pode entrar uma: a tinta do recorte dentro de uma célula cheia. No teste peguei emprestada a <code>presence.ink</code>.</li>
<li><b>Não muda</b> o mapeamento de estados para quem fica no One Dark ou no One Light.</li>
</ul>
<h4>Custo</h4>
<div class="tablewrap"><table><tr><th>Passada</th><th>Peça</th><th class="n">Pontos</th></tr>
<tr><td class="n">33.3</td><td>Hive Dark e Hive Light como dois arquivos de tema de fábrica no formato da 28.16 (os dois arquivos, a lista de fábrica do serviço, os vetores de contraste e os testes); padrão novo só para instalação nova; as células usando só <code>states.*</code> e a tinta do recorte</td><td class="n">3</td></tr>
<tr><td class="n">33.7</td><td>A lista de temas em Ajustes com quatro temas de fábrica, o par Hive primeiro</td><td class="n">0,5</td></tr>
<tr><td class="n">33.9</td><td>A referência de chaves para quem escreve tema; a dica de “mesma cor que permissão”, se você quiser</td><td class="n">1</td></tr>
<tr><td></td><td><b>Total dos temas</b></td><td class="n"><b>4,5</b></td></tr></table></div>
<h4>Não verificado</h4>
<ul>
<li>O tema de usuário foi resolvido por um script meu que segue a tabela de chaves do serviço, não pelo serviço. O exemplo <code>dusk</code>, que o próprio serviço resolve nos testes, só troca três cores e não servia para a prova.</li>
<li>Não rodei a checagem de contraste do serviço no Tide: ele é um exemplo para as capturas, não um tema proposto.</li>
<li>Não sei se o arquivo de ajustes de uma instalação que nunca trocou de tema guarda <code>one-dark</code> escrito ou deixa a chave de fora. Disso depende como separar “escolheu o One Dark” de “nunca escolheu”.</li>
<li>Só as telas principal e de estados. Diálogos, Ajustes, menus e avisos sob outros temas ficam para a captura final, com os componentes novos.</li>
</ul>
'''
(SRC / "parts/r/50-themes.html").write_text(themes_html)
(SRC / "css/r-t.css").write_text('''/* fork T: the letter and the themes (section 6) */
.rt-lead{font-size:17px;line-height:1.5;color:var(--ink-2);max-width:76ch}
.rt-cap{font-size:13px;color:var(--ink-3);max-width:96ch;margin:6px 0 24px}
.rt-strip{display:flex;gap:12px;overflow-x:auto;padding:4px 2px 10px;margin:14px 0 6px}
.rt-face{flex:none;width:264px;margin:0}
.rt-face img{display:block;width:264px;max-width:none;height:auto}
.rt-face .rt-crop{height:432px;overflow:hidden}
.rt-face figcaption{font-size:12.5px}
figure.rt-pick{outline:2px solid var(--mark);outline-offset:2px}
tr.rt-pick td{background:var(--mark-bg)}
.rt-pxrow{display:flex;flex-wrap:wrap;gap:14px;margin:14px 0 6px}
.rt-px{margin:0}
.rt-px div{width:384px;height:96px;overflow:hidden;border-radius:8px;border:1px solid var(--line)}
.rt-px img{display:block;width:384px;height:auto;image-rendering:pixelated}
.rt-terms{display:grid;grid-template-columns:1fr 1fr;gap:12px;margin-top:14px}
.rt-term{margin:0}
.rt-term .rt-crop{height:300px;overflow:hidden}
figure.shot.rt-term img{display:block;width:auto;max-width:none}
.rt-file pre{max-height:340px;overflow:auto;font-size:12px;background:var(--card);border:1px solid var(--line);border-radius:10px;padding:12px 14px}
.rt-file summary{cursor:pointer;margin:14px 0 8px}
''')
print("wrote parts/r/40-type.html, parts/r/50-themes.html, css/r-t.css", st)
