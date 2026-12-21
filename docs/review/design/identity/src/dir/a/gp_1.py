from gp_lib import *

def s1():
    return f'''<header class="dirhead"><span class="letter">A</span><div><span class="num">4A</span><h2>Favo</h2>
<p class="sub">O layout de hoje com cara própria: superfícies neutras, um âmbar que só aparece quando é a sua vez, e a célula como a forma dos agentes.</p></div></header>

<h3>Em uma olhada</h3>
<div class="glance">
<div class="card"><b>O layout de hoje fica.</b>Árvore à esquerda, abas, terminal, painel à direita, barra de status. Muda o que está por cima: cor, letra, cantos, seleção, ícones de estado e a pele dos componentes.</div>
<div class="card"><b>Um agente é uma célula.</b>Os nove estados viram uma família só: um hexágono de canto macio, vazio, tracejado ou cheio. A diferença se lê sem cor. Fora dos estados, o hexágono só existe no logo.</div>
<div class="card"><b>Âmbar é só "é a sua vez".</b>Um lugar: o agente que espera por você (a célula, o rótulo e o número no sino). O botão principal, o foco, a seleção, os links e as marcas são neutros.</div>
<div class="card"><b>Superfícies neutras.</b>Hive Dark e Hive Light: cinzas quase sem cor, um pouco quentes. Nenhum valor vem do One Dark. Como nada mais na tela é quente, o âmbar aparece sozinho.</div>
<div class="card"><b>Letra feita para ler depressa.</b>Atkinson Hyperlegible Next na interface e Atkinson Hyperlegible Mono em nomes e teclas. 0 e O, 1, l e I não se confundem.</div>
<div class="card"><b>É a direção barata.</b>Nada de estrutura muda. Estimativa: 18 pontos nas passadas 33.3 a 33.9 (faixa de 12 a 20).</div>
</div>
<div class="note"><p><b>Princípios em que se apoia:</b> P3 (âmbar é você) e P2 (os estados são a assinatura). <b>O que se vê no primeiro segundo:</b> uma coluna de células calmas e, se alguém precisa de você, uma célula cheia de âmbar. É a única coisa quente na janela.</p></div>
'''

SCENES = [
 ("states-window", "A árvore com nove agentes, um em cada estado, e cinco subagentes."),
 ("diff", "Painel de Diff aberto ao lado do terminal."),
 ("settings", "Ajustes, seção Appearance."),
 ("settings-agents", "Ajustes, seção Agents: campos, seletores e caixas de marcar."),
 ("switcher", "O seletor de espaços aberto."),
 ("empty", "Estado vazio: uma linha e uma ação."),
 ("dialog", "Diálogo New worktree."),
 ("palette", "Paleta de comandos."),
 ("menu", "Menu de contexto de uma worktree e um aviso (toast)."),
]

def s2():
    grid = "".join(f"<div>{ba(k, c)}</div>" for k, c in SCENES)
    return f'''<h3>Telas</h3>
<p class="sub">Imagens do app de verdade, rodando com o tema e a folha de estilo desta direção (sem mexer no código). Arraste a linha: à esquerda está o Hive de hoje, à direita a Direção A. O botão troca todas as imagens entre escuro e claro.</p>
{seg("#a-shots", "Tema das telas")}
<div id="a-shots" data-mode="dark">
{ba("main", "Janela principal: árvore, abas, terminal e painel de arquivos.")}
<p class="lab" style="margin-top:22px">Recortes em tamanho real: a árvore com nove agentes, um em cada um dos nove estados (hoje e Direção A), o diálogo, o seletor de espaços e a barra de abas</p>
<div class="crops">{shot("states", "Hoje", "today", 264)}{shot("states", "Direção A", "a", 264)}{shot("dialog-crop", "New worktree", "a", 400)}
<div class="col">{shot("switcher-crop", "Seletor de espaços", "a", 348)}{shot("main-tabs", "A aba ativa toma a cor do painel; as outras ficam recolhidas.", "a", 380)}</div></div>
<div class="grid g2" style="margin-top:18px">{grid}</div>
</div>
<div class="note"><p><b>Duas perguntas feitas a cada tela.</b> "Isto ainda é o Zed com outra tinta?" A planta é a mesma de hoje, de propósito: é o que torna esta direção barata. O que deixa de ser Zed são as células no lugar dos ícones de prateleira, a letra, os neutros próprios, a hierarquia única de botões e o âmbar com um só significado. "Um designer de produto experiente chamaria isto de exagerado?" Na primeira versão, sim, em vários pontos; o que saiu está em "O que esta revisão cortou", no fim da seção.</p></div>
'''

def s3():
    surf = [("--bg", "fundo"), ("--panel", "painel"), ("--bar", "barra"), ("--hover", "sob o ponteiro"), ("--selected", "selecionado"), ("--selected-hover", "selecionado + ponteiro"), ("--border", "linha"), ("--border-subtle", "linha fraca"), ("--tree-line", "linha da árvore, borda de campo")]
    text = [("--text", "texto"), ("--text-2", "texto 2"), ("--text-3", "texto 3"), ("--text-4", "decorativo")]
    states = [("--state-working", "trabalhando"), ("--state-subagents", "com subagentes"), ("--state-permission", "permissão, plano, pergunta"), ("--state-you", "esperando você"), ("--state-error", "erro"), ("--state-idle", "ocioso"), ("--state-ended", "encerrado")]
    git = [("--git-added", "adicionado"), ("--git-modified", "modificado"), ("--git-deleted", "removido"), ("--git-renamed", "renomeado"), ("--diff-added", "diff +"), ("--diff-removed", "diff −"), ("--diff-modified", "diff ~"), ("--diff-renamed", "diff →")]
    syn = [("--syn-plain", "texto"), ("--syn-keyword", "palavra-chave"), ("--syn-name", "nome"), ("--syn-function", "função"), ("--syn-constant", "constante"), ("--syn-type", "tipo"), ("--syn-operator", "operador"), ("--syn-string", "texto entre aspas"), ("--syn-comment", "comentário"), ("--syn-invalid", "inválido")]
    def block(v, names, on="--bg", floor=True):
        return swatches([sw(n, v[k], f"{cr(v[k], v[on]):.1f}:1" if floor and len(v[k]) == 7 else "") for k, n in names])
    def theme(v, t, name, mode):
        ansi_names = ["black", "red", "green", "yellow", "blue", "magenta", "cyan", "white"]
        ansi = "".join(f'<span><i style="background:{t[n]}"></i>{n}</span>' for n in ansi_names) + "".join(f'<span><i style="background:{t["bright" + n.capitalize()]}"></i>bright</span>' for n in ansi_names)
        amber = [sw("âmbar (preenchimento)", v["--amber"], f'tinta {v["--amber-ink"]} {cr(v["--amber-ink"], v["--amber"]):.1f}:1', True),
                 sw("borda do âmbar", v["--amber-edge"], f'{cr(v["--amber-edge"], v["--bg"]):.1f}:1'),
                 sw("anel de foco (neutro)", v["--focus"], f'{cr(v["--focus"], v["--bg"]):.1f}:1'), sw("tinta de links e marcas", v["--accent"], f'{cr(v["--accent"], v["--bg"]):.1f}:1'), sw("botão desligado", v["--accent-disabled"])]
        return f'''<div><h4>{name}</h4>
<p class="lab">Superfícies e linhas</p>{block(v, surf, floor=False)}
<p class="lab">Texto (contraste sobre o fundo)</p>{block(v, text)}
<p class="lab">Âmbar e marcas neutras</p>{swatches(amber)}
<p class="lab">Estados</p>{block(v, states)}
<p class="lab">Git e diff</p>{block(v, git)}
<p class="lab">Sintaxe</p>{block(v, syn)}
<p class="lab">Terminal: as 16 cores ANSI</p><div class="spec" data-mode="{mode}"><div class="ansi">{ansi}</div></div></div>'''
    amber2 = f'''<div class="amber2" id="a-amber" data-mode="dark">
<div class="spec"><div class="demo" style="gap:10px">{st("waiting_permission", 24)}{st("waiting_plan", 24)}{st("waiting_answer", 24)}<span class="count">2</span></div><small>O único lugar: um agente espera por você: a célula cheia, o rótulo "waiting for…" e o contador de pendências.</small></div>
<div class="spec"><div class="demo"><span class="btn pri">Create worktree</span></div><small>O botão principal <b>não</b> é âmbar. Fundo cheio, borda firme e palavra mais pesada. Na versão anterior ele era âmbar e se lia como um botão de aviso.</small></div>
<div class="spec" style="padding-left:0;padding-right:0"><div class="demo" style="display:flex;flex-direction:column;gap:8px;align-items:stretch;height:auto"><div class="trow wt" data-sel style="padding-left:12px">{ph("GitBranch")}<span class="name">fix-login</span></div><div style="padding:0 12px"><span class="inp foc" style="width:130px">fix-login</span></div></div><small style="padding:0 12px">O que <b>não</b> é âmbar: o trilho do item selecionado e o anel de foco são neutros.</small></div>
</div>'''
    term = '''<pre class="term"><span style="color:var(--t-blue)">~/projects/shop/.claude/worktrees/fix-login</span> <span style="color:var(--t-magenta)">fix-login</span> ❯ bun test src/auth
<span style="color:var(--t-green)">✓</span> session › keeps the cookie on same-site <span style="color:var(--t-brightBlack)">[1.42ms]</span>
<span style="color:var(--t-red)">✗</span> session › survives the OAuth hop on Safari
  <span style="color:var(--t-red)">error</span>: expected <span style="color:var(--t-yellow)">"lax"</span> to be <span style="color:var(--t-yellow)">"strict"</span>
  <span style="color:var(--t-cyan)">at</span> <u>session.test.ts:88</u>
<span style="color:var(--t-yellow)">warn</span>: 2 snapshots are obsolete   <span class="selx">12 pass</span>  <b style="color:var(--t-brightRed)">1 fail</b>
<span style="color:var(--t-magenta)">✻</span> Updating the test… <span style="color:var(--t-brightBlack)">(42s · ↓ 3.1k tokens · esc to interrupt)</span>
<span class="cur"></span></pre>'''
    code = '''<pre class="code"><span class="ln hunk" data-n=""><span class="sg"> </span>@@ -40,6 +40,7 @@ export function setSession(res, token, opts) {</span><span class="ln" data-n="40"><span class="sg"> </span><span style="color:var(--syn-comment);font-style:italic">// Safari drops a Strict cookie on a cross-site redirect.</span></span><span class="ln" data-n="41"><span class="sg"> </span><span style="color:var(--syn-keyword)">const</span> <span style="color:var(--syn-name)">cookie</span> <span style="color:var(--syn-operator)">=</span> <span style="color:var(--syn-function)">serialize</span>(token, {</span><span class="ln rem" data-n="42"><span class="sg">−</span>  sameSite<span style="color:var(--syn-operator)">:</span> <span style="color:var(--syn-string)">"<em>strict</em>"</span>,</span><span class="ln add" data-n="42"><span class="sg">+</span>  sameSite<span style="color:var(--syn-operator)">:</span> <span style="color:var(--syn-string)">"<em>lax</em>"</span>,</span><span class="ln add" data-n="43"><span class="sg">+</span>  secure<span style="color:var(--syn-operator)">:</span> opts.secure <span style="color:var(--syn-operator)">??</span> <span style="color:var(--syn-constant)">true</span>,</span><span class="ln act" data-n="44"><span class="sg"> </span>  maxAge<span style="color:var(--syn-operator)">:</span> <span style="color:var(--syn-constant)">60</span> <span style="color:var(--syn-operator)">*</span> <span style="color:var(--syn-constant)">60</span> <span style="color:var(--syn-operator)">*</span> <span style="color:var(--syn-constant)">24</span>,</span><span class="ln" data-n="45"><span class="sg"> </span>}) <span style="color:var(--syn-keyword)">as</span> <span style="color:var(--syn-type)">SessionCookie</span>;</span></pre>'''
    return f'''<h3>Tema</h3>
<p class="sub">O par padrão desta direção: <b>Hive Dark</b> e <b>Hive Light</b>, na tonalidade neutra (a recomendada no bloco Tonalidade, acima). O verde da primeira versão dividia o matiz com "adicionado", "ocioso" e "ok", e brigava com os rosas e vermelhos. Uma superfície neutra deixa todos os sinais à mesma distância, e o âmbar passa a ser a única coisa quente da tela. One Dark e One Light continuam na lista, como temas opcionais.</p>
<div class="pair">{theme(D, DT, "Hive Dark", "dark")}{theme(L, LT, "Hive Light", "light")}</div>

<h4>Onde o âmbar aparece: um lugar</h4>
{seg("#a-amber")}
{amber2}
<p>A primeira versão usava âmbar também no trilho da seleção, no anel de foco e no logo da barra de título. Olhando as telas, neutros ficam mais quietos e deixam a regra exata: <b>âmbar na janela quer dizer que um agente espera por você</b>. Nesta revisão o botão principal também deixou de ser âmbar: um botão âmbar se lia como aviso, e a regra fica com um significado só. Botão principal, aba ativa, caixa marcada, item escolhido, links e o cursor do terminal usam a tinta do texto.</p>
<h4>O custo da regra: para onde vai cada uso de hoje</h4>
<p>Hoje a cor de destaque aparece em 36 declarações da folha de estilo, o anel de foco em 26 e o amarelo de permissão em outras 26, muitas vezes só para dizer "atenção". Contei uma a uma. Nesta direção cada uso vai para um destes lugares:</p>
<div class="tablewrap"><table><tr><th>O que a cor marca hoje</th><th class="n">Declarações</th><th>Na Direção A</th></tr>
<tr><td>Pedido de um agente (ícone, rótulo, contador, contorno do terminal dividido)</td><td class="n">4</td><td><b>Âmbar</b></td></tr>
<tr><td>A ação principal</td><td class="n">1</td><td>Neutro: fundo cheio, borda firme, palavra mais pesada</td></tr>
<tr><td>Foco do teclado e cursor em tabela</td><td class="n">26 + 5</td><td>Neutro: anel na tinta do texto</td></tr>
<tr><td>O item em que você está (árvore, painel, sessão, pull request)</td><td class="n">3</td><td>Neutro: trilho de 2 px</td></tr>
<tr><td>Links, ações em texto, vistos, caixas marcadas, barras de progresso</td><td class="n">17</td><td>Tinta do texto (links sublinhados)</td></tr>
<tr><td>Onde soltar ao arrastar</td><td class="n">6</td><td>Tinta do texto, linha de 2 px</td></tr>
<tr><td>Em andamento, sem pedir nada (checagens rodando, reconectando, pausado)</td><td class="n">3</td><td>Azul de "trabalhando"</td></tr>
<tr><td>Achado da busca em tabela</td><td class="n">3</td><td>Azul da busca</td></tr>
<tr><td>Avisos que pedem um gesto seu (conflito, campo, sessão expirada, uso alto)</td><td class="n">16 + 4</td><td>Laranja de "esperando você"</td></tr>
<tr><td>Outros (faixa do aviso, citação, botão de busca ligado)</td><td class="n">4</td><td>Neutro</td></tr></table></div>
<p class="small">Nas imagens do app acima essa troca já está aplicada.</p>
<p><b>No tema claro</b> o âmbar vivo não tem contraste sobre um fundo claro (1,6:1). Por isso ele é só <i>preenchimento</i> (as células cheias e o selo do sino, com tinta escura por cima e uma borda âmbar mais funda: sem a borda, o preenchimento sozinho não se sustenta no claro), e o rótulo "waiting for…" usa um âmbar profundo ({L["--state-permission"]}, {cr(L["--state-permission"], L["--bg"]):.1f}:1 sobre o fundo).</p>

<h4>Terminal e código</h4>
{seg("#a-tc")}
<div class="pair" id="a-tc" data-mode="dark"><div class="spec">{term}</div><div class="spec">{code}</div></div>
<p class="small">Amostras vivas, com as cores do tema. No diff, linha adicionada e removida têm sinal (+ e −) além da cor, e o trecho alterado dentro da linha ganha um fundo mais forte. O verde e o rosa-avermelhado têm claridades diferentes, para quem não separa verde de vermelho.</p>

<h4>Pisos de contraste</h4>
<p>Resultado da checagem automática sobre o par: <b>{failing().split()[0]} pares abaixo do piso</b> (texto ≥ 4,5:1 e ícones, estados e foco ≥ 3:1 em cada superfície; cada cor ANSI ≥ 4,5:1 no fundo do terminal; cada cor de sintaxe ≥ 4,5:1 no fundo do editor). Nos temas de hoje a mesma checagem aponta 72 pares abaixo do piso.</p>
<details><summary>Ver as tabelas de contraste e de daltonismo simulado</summary>
{contrast_html()}
<p class="small">ΔE é a distância entre duas cores (OKLab × 100): abaixo de 5, ficam difíceis de separar. Onde dois estados se aproximam sob daltonismo, a <i>forma</i> separa: nenhum estado depende só da cor (ver "Estados dos agentes").</p>
</details>
'''

def s4():
    return f'''<h3>Tipografia</h3>
<p class="sub">Interface em <b>Atkinson Hyperlegible Next</b>; nomes de worktree e branch, abas de terminal e teclas em <b>Atkinson Hyperlegible Mono</b>. Não é uma letra diferente por ser diferente: as duas nasceram no Braille Institute, para leitura com baixa visão, e cada letra é desenhada para não ser confundida com a vizinha. Num app em que se bate o olho em oito agentes, isso é função.</p>
{seg("#a-typ")}
<div class="typ" id="a-typ" data-mode="dark">
<div class="spec pad"><p class="cap">Atkinson Hyperlegible Next · 200 a 800, variável</p>
<p class="big">Eight agents,<br>one glance.</p>
<p class="big amb" style="margin-top:14px;font-weight:500">0O 1lI 5S 8B rn m cl d</p>
<div class="scale" style="margin-top:14px">
<div><small>15 / 600</small><span style="font-size:15px;font-weight:600">New worktree</span></div>
<div><small>13 / 400</small><span>Rate-limit the login endpoint</span></div>
<div><small>13 / 600</small><span style="font-weight:600">shop</span></div>
<div><small>12 / 400</small><span style="font-size:12px;color:var(--text-2)">waiting for permission · Updating the test</span></div>
<div><small>11 / 500</small><span style="font-size:11px;color:var(--text-2);font-weight:500;letter-spacing:.02em">Local branches · Remote</span></div>
</div></div>
<div class="spec pad"><p class="cap">Atkinson Hyperlegible Mono · 200 a 800, variável</p>
<p class="bigm">fix-login<br>0O 1lI {{}}[]() =&gt;</p>
<div class="scale" style="margin-top:14px">
<div><small>12.5 nome</small><span class="mono" style="font-size:12.5px">feat-checkout-coupon-codes-v2</span></div>
<div><small>12.5 aba</small><span class="mono" style="font-size:12.5px">zsh — ~/projects/shop</span></div>
<div><small>11 árvore</small><span style="font-size:11px">↑3 ↓1 <span style="color:var(--git-added)">+4</span> <span style="color:var(--git-deleted)">−1</span> · ctx 23% · 11m <span style="color:var(--text-3)">(letra da interface, algarismos alinhados)</span></span></div>
<div><small>10.5 tecla</small><span><span class="kbd">⇧⌘J</span> <span class="kbd">⌘K</span> <span class="kbd">esc</span></span></div>
</div>
<p class="cap" style="margin-top:14px">Terminal e código: Hive Mono (fica)</p>
<p style="font:12.5px/18px 'Hive Mono',monospace">const ok = a !== b &amp;&amp; x &gt;= 0; // -&gt; =&gt;</p>
</div></div>
<div class="grid g2" style="margin-top:14px">
<div class="card"><h4>Licença e origem</h4><p>As duas famílias são livres: <b>SIL Open Font License 1.1</b>. Podem ser embutidas no app e distribuídas com ele, com o arquivo da licença junto. Origem: os repositórios <code>googlefonts/atkinson-hyperlegible-next</code> e <code>googlefonts/atkinson-hyperlegible-next-mono</code> no GitHub (conferidos hoje; o arquivo <code>OFL.txt</code> está na raiz de cada um). Os arquivos usados aqui vieram dos pacotes <code>@fontsource-variable/atkinson-hyperlegible-next</code> e <code>…-mono</code>, versão 5.3.1, cada um com seu <code>LICENSE</code>.</p></div>
<div class="card"><h4>O que continua do tempo do Zed</h4><p>O terminal e o editor seguem com a <b>Hive Mono</b> (IBM Plex Mono com as ligaduras da Fira Code, decisão #55). É a única peça tipográfica do Hive atual que esta direção mantém: trocá-la mexe na grade do terminal, no empacotamento da fonte e nos testes de imagem, e não muda quem o Hive parece ser. Trocar depois custa cerca de 2 pontos.</p></div>
</div>
'''
